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

/// Runs until `cancel` fires or the host stops answering for too long.
pub async fn run_wireguard(dev: tun::AsyncDevice, p: WgParams, mtu: u16, cancel: CancellationToken, counters: Arc<Counters>) -> Result<()> {
    let mut tunn = Tunn::new(p.secret, p.server, None, Some(25), 1, None).map_err(|e| anyhow!("wireguard: {e}"))?;
    let udp = UdpSocket::bind("0.0.0.0:0").await?;
    udp.connect(p.endpoint).await?;
    let mut out = vec![0u8; mtu as usize + 256];
    let mut from_net = vec![0u8; 4096];
    let mut from_tun = vec![0u8; mtu as usize + 64];
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    let mut last_rx = std::time::Instant::now();

    if let TunnResult::WriteToNetwork(b) = tunn.format_handshake_initiation(&mut out, false) {
        udp.send(b).await?;
    }
    loop {
        tokio::select! {
            _ = cancel.cancelled() => return Ok(()),
            _ = tick.tick() => {
                if last_rx.elapsed() > Duration::from_secs(120) {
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
                let n = r?;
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
