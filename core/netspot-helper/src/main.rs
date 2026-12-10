//! netspot-helper: the only NetSpot component that runs as root. The desktop app talks to it over a Unix socket.
//!
//! It accepts a small fixed set of JSON commands (no shell, no file paths from the client) and refuses
//! peers that are not a real login user.

mod netcfg_linux;
mod probe;
mod state;
mod tunnel;
mod wifi_linux;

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
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::Mutex;
use tun2proxy::CancellationToken;

use state::Active;

/// Set by `NETSPOT_VERSION=1.2.3 cargo build` (build-deb.sh and the CI do this); falls back to Cargo.toml.
pub const VERSION: &str = match option_env!("NETSPOT_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

const SOCKET: &str = "/run/netspot/helper.sock";
/// Development only: `NETSPOT_DEV_SOCKET=/tmp/x.sock netspot-helper` runs without root (scan and status work, connecting does not).
const DEV_SOCKET_ENV: &str = "NETSPOT_DEV_SOCKET";

#[derive(Deserialize, Debug)]
#[serde(tag = "op", rename_all = "lowercase")]
enum Cmd {
    Status,
    Scan {
        #[serde(default)]
        rescan: bool,
    },
    Connect(Box<ConnectReq>),
    Disconnect,
    Forget { ssid: String },
}

#[derive(Deserialize, Debug)]
struct ConnectReq {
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

struct App {
    active: Mutex<Option<Active>>,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_target(false).init();
    if std::env::args().nth(1).as_deref() == Some("--cleanup") {
        netcfg_linux::cleanup_stale().await;
        return;
    }
    let dev_socket = std::env::var(DEV_SOCKET_ENV).ok().filter(|s| !s.is_empty());
    let socket: String = dev_socket.clone().unwrap_or_else(|| SOCKET.to_string());
    if dev_socket.is_none() {
        if unsafe { libc::geteuid() } != 0 {
            eprintln!("netspot-helper must run as root (it is installed as a systemd service)");
            std::process::exit(1);
        }
        netcfg_linux::cleanup_stale().await;
        let _ = std::fs::create_dir_all("/run/netspot");
    }
    let _ = std::fs::remove_file(&socket);
    let listener = match UnixListener::bind(&socket) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("cannot listen on {socket}: {e}");
            std::process::exit(1);
        }
    };
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o666));
    }
    tracing::info!("netspot-helper {} ready", VERSION);

    let app = Arc::new(App { active: Mutex::new(None) });
    let term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
    let a2 = app.clone();
    tokio::spawn(async move {
        if let Some(mut t) = term {
            t.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
        shutdown(&a2).await;
        std::process::exit(0);
    });

    loop {
        let Ok((stream, _)) = listener.accept().await else { continue };
        let app = app.clone();
        tokio::spawn(async move {
            if let Err(e) = serve(stream, app).await {
                tracing::debug!("client: {e}");
            }
        });
    }
}

async fn shutdown(app: &App) {
    if let Some(a) = app.active.lock().await.take() {
        stop_active(a).await;
    }
}

async fn serve(mut stream: UnixStream, app: Arc<App>) -> Result<()> {
    // Only real login users may drive the network.
    let uid = stream.peer_cred()?.uid();
    if !(uid == 0 || (1000..60000).contains(&uid)) {
        bail!("refused uid {uid}");
    }
    let mut line = String::new();
    BufReader::new((&mut stream).take(16 * 1024)).read_line(&mut line).await?;
    let reply = match serde_json::from_str::<Cmd>(line.trim()) {
        Ok(cmd) => match handle(cmd, &app).await {
            Ok(v) => v,
            Err(e) => json!({"ok": false, "error": format!("{e:#}")}),
        },
        Err(e) => json!({"ok": false, "error": format!("bad command: {e}")}),
    };
    stream.write_all(reply.to_string().as_bytes()).await?;
    stream.write_all(b"\n").await?;
    Ok(())
}

async fn handle(cmd: Cmd, app: &Arc<App>) -> Result<Value> {
    match cmd {
        Cmd::Status => {
            let g = app.active.lock().await;
            Ok(match g.as_ref() {
                Some(a) => {
                    let mut v = serde_json::to_value(a.status())?;
                    v["ok"] = json!(true);
                    v
                }
                None => json!({"ok": true, "connected": false, "version": VERSION,
                               "ssid": wifi_linux::current_ssid().await.unwrap_or_default()}),
            })
        }
        Cmd::Scan { rescan } => {
            let nets = wifi_linux::scan(rescan).await?;
            let gw = match wifi_linux::wifi_device().await {
                Ok(dev) => wifi_linux::gateway_of(&dev).await,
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
            wifi_linux::forget(&ssid).await?;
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
                    let st = active.status();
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

async fn stop_active(a: Active) {
    a.cancel.cancel();
    let _ = tokio::time::timeout(Duration::from_secs(3), a.task).await;
    netcfg_linux::teardown(&a.teardown).await;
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
    let gw_text = wifi_linux::connect(&req.ssid, &req.password, &req.security, req.autoconnect).await?;
    let gw: Ipv4Addr = if req.host.is_empty() {
        gw_text.parse().map_err(|_| anyhow!("unusable gateway {gw_text}"))?
    } else {
        req.host.parse().map_err(|_| anyhow!("host must be an IPv4 address"))?
    };
    let port = if req.port == 0 { DEFAULT_PORT } else { req.port };
    let wifi_dev = wifi_linux::wifi_device().await?;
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

    let mut teardown = netcfg_linux::Teardown::default();
    let cancel = CancellationToken::new();
    let counters = Arc::new(tunnel::Counters::default());
    let mtu = req.mtu.min(1420);

    if req.anti_throttle {
        netcfg_linux::set_ttl(&mut teardown, req.ttl, req.hop_limit);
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
            if let Err(e) = netcfg_linux::route_and_dns(&en.dns, &host_s, &wifi_dev).await {
                netcfg_linux::teardown(&teardown).await;
                return Err(e);
            }
            if !req.ipv6 {
                netcfg_linux::block_ipv6(&mut teardown).await;
            }
            let params = tunnel::WgParams { secret, server: PublicKey::from(server), endpoint: SocketAddr::new(gw.into(), port) };
            let (c, cn) = (cancel.clone(), counters.clone());
            tokio::spawn(async move {
                if let Err(e) = tunnel::run_wireguard(dev, params, tun_mtu, c, cn).await {
                    tracing::warn!("tunnel ended: {e}");
                }
            })
        }
        _ => {
            let url = format!("{kind}://{gw}:{port}");
            let dev = tunnel::create_device(Ipv4Addr::new(10, 0, 0, 33), Ipv4Addr::new(255, 255, 255, 0), mtu).inspect_err(|_| restore_on_error(&teardown))?;
            if let Err(e) = netcfg_linux::route_and_dns("10.0.0.1", &host_s, &wifi_dev).await {
                netcfg_linux::teardown(&teardown).await;
                return Err(e);
            }
            if !req.ipv6 {
                netcfg_linux::block_ipv6(&mut teardown).await;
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
        netcfg_linux::teardown(&teardown).await;
        bail!("the tunnel could not start");
    }
    Ok(Active {
        cancel,
        ssid: req.ssid,
        host: gw.to_string(),
        port,
        mode: display_mode.into(),
        since: Instant::now(),
        counters,
        teardown,
        task,
    })
}

fn restore_on_error(td: &netcfg_linux::Teardown) {
    if td.ttl_changed {
        futures_block(netcfg_linux::teardown(td));
    }
}

fn futures_block<F: std::future::Future<Output = ()>>(f: F) {
    tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(f));
}
