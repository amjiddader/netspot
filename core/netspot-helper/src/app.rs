//! Commands from the desktop app and the connect sequence. Platform neutral: the platform parts live in `wifi` and `netcfg`.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use base64::Engine as _;
use boringtun::x25519::{PublicKey, StaticSecret};
use netspot_proto::{encode_request, Enrolled, Request, DEFAULT_PORT};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Mutex;
use tun2proxy::CancellationToken;

use crate::state::Active;
use crate::{netcfg, probe, tunnel, wifi};

#[derive(Deserialize, Debug)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Cmd {
    Status,
    Scan {
        #[serde(default)]
        rescan: bool,
    },
    Connect(Box<ConnectReq>),
    Disconnect,
    Forget { ssid: String },
}

#[derive(Deserialize, Debug, Clone)]
pub struct ConnectReq {
    ssid: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    security: String,
    #[serde(default)]
    autoconnect: bool,
    /// `auto`, `wireguard`, `socks5`, `http`.
    #[serde(default = "auto")]
    mode: String,
    /// Manual host and port, used with `socks5` / `http`, or to override the detected gateway.
    #[serde(default)]
    host: String,
    #[serde(default)]
    port: u16,
    #[serde(default)]
    dns: String,
    #[serde(default)]
    dns_tls: bool,
    #[serde(default)]
    dns_host: String,
    #[serde(default = "yes")]
    block_ads: bool,
    #[serde(default = "yes")]
    anti_throttle: bool,
    #[serde(default = "ttl_default")]
    ttl: u8,
    #[serde(default = "ttl_default")]
    hop_limit: u8,
    #[serde(default = "mtu_default")]
    mtu: u16,
    #[serde(default)]
    ipv6: bool,
}

fn auto() -> String {
    "auto".into()
}
fn yes() -> bool {
    true
}
fn ttl_default() -> u8 {
    65
}
fn mtu_default() -> u16 {
    1380
}

pub struct App {
    pub active: Mutex<Option<Active>>,
}

pub async fn shutdown(app: &App) {
    if let Some(a) = app.active.lock().await.take() {
        stop_active(a).await;
    }
}

pub async fn handle(cmd: Cmd, app: &Arc<App>) -> Result<Value> {
    match cmd {
        Cmd::Status => {
            let g = app.active.lock().await;
            Ok(match g.as_ref().filter(|a| a.alive()) {
                Some(a) => {
                    let mut v = serde_json::to_value(a.status().await)?;
                    v["ok"] = json!(true);
                    v
                }
                None => json!({"ok": true, "connected": false, "version": crate::VERSION,
                               "ssid": wifi::current_ssid().await.unwrap_or_default()}),
            })
        }
        Cmd::Scan { rescan } => {
            let nets = wifi::scan(rescan).await?;
            let gw = match wifi::wifi_device().await {
                Ok(dev) => wifi::gateway_of(&dev).await,
                Err(_) => None,
            };
            // Only the network we are already on can be checked for a NetSpot host.
            let mut verified = String::new();
            if let (Some(gw), Some(cur)) = (gw.and_then(|g| g.parse::<Ipv4Addr>().ok()), nets.iter().find(|n| n.connected)) {
                if probe::hello(gw, DEFAULT_PORT).await.is_some() {
                    verified = cur.ssid.clone();
                }
            }
            Ok(json!({"ok": true, "networks": nets, "netspot": verified}))
        }
        Cmd::Forget { ssid } => {
            wifi::forget(&ssid).await?;
            Ok(json!({"ok": true}))
        }
        Cmd::Disconnect => {
            if let Some(a) = app.active.lock().await.take() {
                stop_active(a).await;
            }
            Ok(json!({"ok": true}))
        }
        Cmd::Connect(req) => {
            let mut guard = app.active.lock().await;
            if let Some(a) = guard.take() {
                stop_active(a).await;
            }
            match connect(*req).await {
                Ok(active) => {
                    let st = active.status().await;
                    *guard = Some(active);
                    let mut v = serde_json::to_value(st)?;
                    v["ok"] = json!(true);
                    Ok(v)
                }
                Err(e) => Err(e),
            }
        }
    }
}

/// Stops a connection and restores everything it changed. Safe to call twice, and it also works when the tunnel
/// task is stuck: the task is abandoned after 3 seconds, and the network settings are removed either way.
pub async fn stop_active(a: Active) {
    a.cancel.cancel();
    let Active { task, teardown, torn_down, .. } = a;
    if tokio::time::timeout(Duration::from_secs(3), task).await.is_err() {
        tracing::warn!("the tunnel did not stop in time; removing its settings anyway");
    }
    if !torn_down.swap(true, std::sync::atomic::Ordering::SeqCst) {
        netcfg::teardown(&teardown).await;
    }
}

/// Why the reaper wants to end the current connection.
enum Ending {
    /// The user joined another Wi-Fi in the system settings. Do not fight that choice.
    Moved,
    /// The tunnel died or the link was lost (sleep, screen lock, the phone's radio napping). Bring it back.
    Lost(&'static str),
}

/// Watches the current connection. When the user moved to another Wi-Fi it restores the normal network at once.
/// When the tunnel or the Wi-Fi link was lost (typically after the computer slept or the screen locked) it restores the
/// network and then rebuilds the same connection by itself, retrying for a few minutes, so a running download survives.
pub fn spawn_reaper(app: Arc<App>) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut away = 0u32;
        let mut last = std::time::SystemTime::now();
        loop {
            tick.tick().await;
            // The wall clock jumps forward over a sleep. Right after waking, the Wi-Fi is still reassociating, so the
            // "away" count starts again instead of ending the connection.
            let now = std::time::SystemTime::now();
            let resumed = now.duration_since(last).map(|d| d > Duration::from_secs(10)).unwrap_or(true);
            last = now;
            let mut g = app.active.lock().await;
            let Some(a) = g.as_ref() else { away = 0; continue };
            if resumed {
                away = 0;
            }
            let mut why = if a.alive() { None } else { Some(Ending::Lost("the tunnel ended")) };
            if why.is_none() {
                match wifi::current_ssid().await {
                    Some(cur) if cur == a.ssid => away = 0,
                    Some(_) => {
                        // Three checks in a row (6 seconds) so a brief reconnect does not end the connection.
                        away += 1;
                        if away >= 3 { why = Some(Ending::Moved); }
                    }
                    None => {
                        // No network at all: the link is down or still coming back. Allow about a minute.
                        away += 1;
                        if away >= 30 { why = Some(Ending::Lost("the Wi-Fi link was lost")); }
                    }
                }
            }
            let Some(why) = why else { continue };
            let Some(old) = g.take() else { continue };
            away = 0;
            let req = old.req.clone();
            match why {
                Ending::Moved => {
                    tracing::info!("the Wi-Fi network was changed; restoring the network");
                    stop_active(old).await;
                }
                Ending::Lost(reason) => {
                    tracing::info!("{reason}; restoring the network and reconnecting");
                    stop_active(old).await;
                    drop(g);
                    reconnect(&app, req).await;
                    last = std::time::SystemTime::now();
                }
            }
        }
    });
}

/// Rebuilds a lost connection. Each attempt takes the lock, so a manual Connect or Disconnect from the user wins:
/// if something else became active in the meantime, this stops trying.
async fn reconnect(app: &Arc<App>, req: ConnectReq) {
    // The stored Wi-Fi profile already holds the password, so it is not kept in memory for the retries.
    let mut req = req;
    req.password.clear();
    let mut wait = 3u64;
    for attempt in 1..=12 {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        wait = (wait * 2).min(30);
        let mut g = app.active.lock().await;
        if g.is_some() {
            return;
        }
        match connect(req.clone()).await {
            Ok(active) => {
                tracing::info!("reconnected after {attempt} attempt(s)");
                *g = Some(active);
                return;
            }
            Err(e) => tracing::warn!("reconnect attempt {attempt} failed: {e}"),
        }
    }
    tracing::warn!("giving up on reconnecting");
}

fn gen_keypair() -> Result<(StaticSecret, String)> {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).map_err(|e| anyhow!("no randomness: {e}"))?;
    let secret = StaticSecret::from(b);
    let public = base64::engine::general_purpose::STANDARD.encode(PublicKey::from(&secret).as_bytes());
    Ok((secret, public))
}

async fn enroll(gw: Ipv4Addr, port: u16, public: &str, req: &ConnectReq) -> Result<Enrolled> {
    let r = Request::Enroll { pubkey: public.into(), block_ads: req.block_ads, dns: req.dns.clone(), dns_tls: req.dns_tls, dns_host: req.dns_host.clone() };
    let mut s = tokio::time::timeout(Duration::from_secs(5), tokio::net::TcpStream::connect((gw, port))).await??;
    s.write_all(encode_request(&r).as_bytes()).await?;
    let mut line = String::new();
    BufReader::new((&mut s).take(4096)).read_line(&mut line).await?;
    let e: Enrolled = serde_json::from_str(line.trim()).map_err(|_| anyhow!("the host sent an unexpected reply"))?;
    if !e.ok {
        bail!("the host refused: {}", e.error);
    }
    Ok(e)
}

async fn connect(req: ConnectReq) -> Result<Active> {
    if !matches!(req.mode.as_str(), "auto" | "wireguard" | "socks5" | "http") {
        bail!("unknown mode");
    }
    if req.ttl == 0 || req.hop_limit == 0 || !(576..=1500).contains(&req.mtu) {
        bail!("TTL must be 1 to 255 and MTU 576 to 1500");
    }
    if !req.dns.is_empty() && req.dns.parse::<Ipv4Addr>().is_err() {
        bail!("DNS server must be an IPv4 address");
    }
    let gw_text = wifi::connect(&req.ssid, &req.password, &req.security, req.autoconnect).await?;
    let gw: Ipv4Addr = if req.host.is_empty() {
        gw_text.parse().map_err(|_| anyhow!("unusable gateway {gw_text}"))?
    } else {
        req.host.parse().map_err(|_| anyhow!("host must be an IPv4 address"))?
    };
    let port = if req.port == 0 { DEFAULT_PORT } else { req.port };
    let wifi_dev = wifi::wifi_device().await?;
    let host_s = gw.to_string();

    // Decide what to run.
    let (kind, display_mode) = match req.mode.as_str() {
        "socks5" => ("socks5", "socks5"),
        "http" => ("http", "http"),
        "wireguard" => ("wireguard", "wireguard"),
        _ => {
            let p = probe::probe(gw, port).await;
            match (p.netspot, p.mode.as_str()) {
                (true, "wireguard" | "auto") => ("wireguard", "wireguard"),
                (true, "http") => ("http", "http"),
                (true, _) | (false, "socks5") => ("socks5", "socks5"),
                _ => ("direct", "direct"),
            }
        }
    };

    let mut teardown = netcfg::Teardown::default();
    let cancel = CancellationToken::new();
    let counters = Arc::new(tunnel::Counters::default());
    let mtu = req.mtu.min(1420);

    if req.anti_throttle {
        netcfg::set_ttl(&mut teardown, req.ttl, req.hop_limit).await;
    }

    let task: tokio::task::JoinHandle<()> = match kind {
        "direct" => {
            let c = cancel.clone();
            tokio::spawn(async move { c.cancelled().await })
        }
        "wireguard" => {
            let (secret, public) = gen_keypair()?;
            let en = enroll(gw, port, &public, &req).await.inspect_err(|_| restore_on_error(&teardown))?;
            let addr: Ipv4Addr = en.address.parse().map_err(|_| anyhow!("bad address from host"))?;
            let server: [u8; 32] = base64::engine::general_purpose::STANDARD
                .decode(&en.server_pubkey)
                .ok()
                .and_then(|v| v.try_into().ok())
                .ok_or_else(|| anyhow!("bad host key"))?;
            let tun_mtu = (en.mtu as u16).min(mtu).max(576);
            let dev = tunnel::create_device(addr, Ipv4Addr::new(255, 255, 255, 0), tun_mtu).inspect_err(|_| restore_on_error(&teardown))?;
            if let Err(e) = netcfg::route_and_dns(&en.dns, &host_s, &wifi_dev).await {
                netcfg::teardown(&teardown).await;
                return Err(e);
            }
            if !req.ipv6 {
                netcfg::block_ipv6(&mut teardown).await;
            }
            let dns_ip: Ipv4Addr = en.dns.parse().unwrap_or(Ipv4Addr::new(10, 77, 0, 1));
            let params = tunnel::WgParams { secret, server: PublicKey::from(server), endpoint: SocketAddr::new(gw.into(), port) };
            let (c, cn) = (cancel.clone(), counters.clone());
            tokio::spawn(async move {
                if let Err(e) = tunnel::run_wireguard(dev, params, tun_mtu, c, cn, dns_ip).await {
                    tracing::warn!("tunnel ended: {e}");
                }
            })
        }
        _ => {
            let url = format!("{kind}://{gw}:{port}");
            let dev = tunnel::create_device(Ipv4Addr::new(10, 0, 0, 33), Ipv4Addr::new(255, 255, 255, 0), mtu).inspect_err(|_| restore_on_error(&teardown))?;
            if let Err(e) = netcfg::route_and_dns("10.0.0.1", &host_s, &wifi_dev).await {
                netcfg::teardown(&teardown).await;
                return Err(e);
            }
            if !req.ipv6 {
                netcfg::block_ipv6(&mut teardown).await;
            }
            let c = cancel.clone();
            tokio::spawn(async move {
                if let Err(e) = tunnel::run_proxy(dev, &url, mtu, c).await {
                    tracing::warn!("tunnel ended: {e}");
                }
            })
        }
    };

    // Give the tunnel a moment to fail fast (bad host, refused port).
    tokio::time::sleep(Duration::from_millis(400)).await;
    if task.is_finished() {
        netcfg::teardown(&teardown).await;
        bail!("the tunnel could not start");
    }
    Ok(Active {
        torn_down: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        cancel,
        ssid: req.ssid.clone(),
        host: gw.to_string(),
        port,
        mode: display_mode.into(),
        since: Instant::now(),
        counters,
        teardown,
        task,
        req,
    })
}

fn restore_on_error(td: &netcfg::Teardown) {
    if td.ttl_changed {
        futures_block(netcfg::teardown(td));
    }
}

fn futures_block<F: std::future::Future<Output = ()>>(f: F) {
    tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(f));
}
