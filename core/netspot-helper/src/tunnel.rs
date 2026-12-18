//! The data path on the desktop: a TUN device whose packets go either through a WireGuard session with the
//! NetSpot host or through tun2proxy to a SOCKS5 / HTTP proxy.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use boringtun::noise::{Tunn, TunnResult};
use boringtun::x25519::{PublicKey, StaticSecret};
use tokio::net::UdpSocket;
use tun2proxy::CancellationToken;

use crate::netcfg::TUN_NAME;

#[derive(Default)]
pub struct Counters {
    pub rx: AtomicU64,
    pub tx: AtomicU64,
}

pub fn create_device(address: Ipv4Addr, netmask: Ipv4Addr, mtu: u16) -> Result<tun::AsyncDevice> {
    let mut cfg = tun::Configuration::default();
    cfg.tun_name(TUN_NAME).address(address).netmask(netmask).mtu(mtu).up();
    #[cfg(windows)]
    cfg.platform_config(|p| {
        // A service starts in System32, so load the driver DLL from next to our own exe by full path.
        if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())) {
            p.wintun_file(dir.join("wintun.dll").into_os_string());
        }
        // The same adapter is reused on every connect instead of leaving a new network entry behind each time.
        p.device_guid(0x6E7A1C52_4B0D_4C7B_9F39_5E1D2F0A8B42);
    });
    Ok(tun::create_as_async(&cfg)?)
}

pub struct WgParams {
    pub secret: StaticSecret,
    pub server: PublicKey,
    pub endpoint: SocketAddr,
}

/// How often the desktop checks that traffic really gets out through the phone, while the tunnel is otherwise idle.
const HEALTH_EVERY: Duration = Duration::from_secs(30);
/// After this many failed checks in a row the tunnel is torn down and set up again.
const HEALTH_FAILS: u32 = 3;

/// Sends a tiny DNS query to the resolver inside the tunnel (the NetSpot host answers it from the phone's own internet).
/// A reply proves the whole path works: this computer, the Wi-Fi link, the phone, and the phone's mobile data.
/// It also keeps the Wi-Fi link and the phone's radio awake, which an idle connection does not.
pub async fn tunnel_alive(dns_ip: Ipv4Addr) -> bool {
    use tokio::net::UdpSocket;
    // A fixed query for "example.com" type A. The answer is not used, only that one arrives.
    const QUERY: [u8; 29] = [
        0x4e, 0x53, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 3, b'c', b'o', b'm', 0, 0x00, 0x01, 0x00, 0x01,
    ];
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0").await else { return false };
    if sock.connect((dns_ip, 53)).await.is_err() || sock.send(&QUERY).await.is_err() {
        return false;
    }
    let mut buf = [0u8; 512];
    matches!(tokio::time::timeout(Duration::from_secs(6), sock.recv(&mut buf)).await, Ok(Ok(n)) if n >= 12 && buf[0] == 0x4e && buf[1] == 0x53)
}

/// Runs until `cancel` fires or the host stops answering for too long.
pub async fn run_wireguard(dev: tun::AsyncDevice, p: WgParams, mtu: u16, cancel: CancellationToken, counters: Arc<Counters>, dns_ip: Ipv4Addr) -> Result<()> {
    let mut tunn = Tunn::new(p.secret, p.server, None, Some(25), 1, None).map_err(|e| anyhow!("wireguard: {e}"))?;
    let udp = UdpSocket::bind("0.0.0.0:0").await?;
    udp.connect(p.endpoint).await?;
    let mut out = vec![0u8; mtu as usize + 256];
    let mut from_net = vec![0u8; 4096];
    let mut from_tun = vec![0u8; mtu as usize + 64];
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    let mut last_rx = std::time::Instant::now();
    let mut health = tokio::time::interval(HEALTH_EVERY);
    health.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    health.tick().await; // the first tick fires at once
    let (health_tx, mut health_rx) = tokio::sync::mpsc::channel::<bool>(2);
    let mut failed_checks = 0u32;
    let mut last_tick = std::time::SystemTime::now();

    if let TunnResult::WriteToNetwork(b) = tunn.format_handshake_initiation(&mut out, false) {
        udp.send(b).await?;
    }
    loop {
        tokio::select! {
            _ = cancel.cancelled() => return Ok(()),
            _ = health.tick() => {
                // Runs beside the loop so a slow answer never delays packets.
                let tx = health_tx.clone();
                tokio::spawn(async move { let _ = tx.send(tunnel_alive(dns_ip).await).await; });
            }
            Some(ok) = health_rx.recv() => {
                if ok { failed_checks = 0 } else {
                    failed_checks += 1;
                    tracing::warn!("health check {failed_checks}/{HEALTH_FAILS} failed");
                    // Ask the host to confirm the session; if the phone just woke up this brings the path back at once.
                    if let TunnResult::WriteToNetwork(b) = tunn.format_handshake_initiation(&mut out, true) { let _ = udp.send(b).await; }
                    if failed_checks >= HEALTH_FAILS { bail!("the connection through the phone stopped working"); }
                }
            }
            _ = tick.tick() => {
                // A gap this long between 250 ms ticks means the computer slept. Some platforms count sleep time in
                // `Instant`, so without this the 90 s check below would end the tunnel the moment the lid opens.
                let now = std::time::SystemTime::now();
                if now.duration_since(last_tick).map(|d| d > Duration::from_secs(5)).unwrap_or(true) {
                    last_rx = std::time::Instant::now();
                    failed_checks = 0;
                    if let TunnResult::WriteToNetwork(b) = tunn.format_handshake_initiation(&mut out, true) { let _ = udp.send(b).await; }
                }
                last_tick = now;
                // The host sends a keepalive every 25 s, so 90 s of silence means the phone or the Wi-Fi link is gone.
                if last_rx.elapsed() > Duration::from_secs(90) {
                    bail!("the NetSpot host stopped answering");
                }
                match tunn.update_timers(&mut out) {
                    TunnResult::WriteToNetwork(b) => { let _ = udp.send(b).await; }
                    TunnResult::Err(_) => {
                        if let TunnResult::WriteToNetwork(b) = tunn.format_handshake_initiation(&mut out, false) {
                            let _ = udp.send(b).await;
                        }
                    }
                    _ => {}
                }
            }
            r = udp.recv(&mut from_net) => {
                // While the Wi-Fi is down or just coming back, a connected UDP socket reports errors such as "connection
                // refused" or "network unreachable". They are temporary; the silence check decides when to give up.
                let n = match r {
                    Ok(n) => n,
                    Err(_) => { tokio::time::sleep(Duration::from_millis(200)).await; continue; }
                };
                last_rx = std::time::Instant::now();
                counters.rx.fetch_add(n as u64, Ordering::Relaxed);
                let mut res = tunn.decapsulate(None, &from_net[..n], &mut out);
                loop {
                    match res {
                        TunnResult::WriteToNetwork(b) => {
                            let _ = udp.send(b).await;
                            res = tunn.decapsulate(None, &[], &mut out);
                            continue;
                        }
                        TunnResult::WriteToTunnelV4(b, _) | TunnResult::WriteToTunnelV6(b, _) => {
                            let _ = dev.send(b).await;
                        }
                        _ => {}
                    }
                    break;
                }
            }
            r = dev.recv(&mut from_tun) => {
                let n = r?;
                if let TunnResult::WriteToNetwork(b) = tunn.encapsulate(&from_tun[..n], &mut out) {
                    counters.tx.fetch_add(b.len() as u64, Ordering::Relaxed);
                    let _ = udp.send(b).await;
                }
            }
        }
    }
}

/// Proxy mode: tun2proxy turns TUN packets into SOCKS5 / HTTP CONNECT requests with real host names (virtual DNS).
pub async fn run_proxy(dev: tun::AsyncDevice, proxy_url: &str, mtu: u16, cancel: CancellationToken) -> Result<()> {
    let mut args = tun2proxy::Args::default();
    args.proxy(tun2proxy::ProxyParameters::try_from(proxy_url).map_err(|e| anyhow!("proxy address: {e}"))?)
        .dns(tun2proxy::ArgDns::Virtual)
        .setup(false)
        .ipv6_enabled(false);
    args.mtu = mtu;
    tun2proxy::run(dev, mtu, args, cancel).await.map(|_| ()).map_err(|e| anyhow!("proxy tunnel: {e}"))
}
