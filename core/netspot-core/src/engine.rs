//! The host engine: starts and stops the listeners and answers status queries.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use base64::Engine as _;
use boringtun::x25519::{PublicKey, StaticSecret};
use serde::{Deserialize, Serialize};
use tokio::net::{TcpListener, UdpSocket};

use crate::blocklist::Blocklist;
use crate::nat::serve_dns::{DnsAction, DnsPolicy};
use crate::wg_server::{PeerPolicy, PeerTable, Stats};
use netspot_proto::{Enrolled, DEFAULT_PORT, VIRTUAL_DNS};

#[derive(Deserialize, Debug, Clone)]
pub struct Config {
    /// `auto`, `wireguard`, `proxy`, `socks5` or `http`.
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_bind")]
    pub bind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "yes")]
    pub block_ads: bool,
    #[serde(default)]
    pub list_urls: Vec<String>,
    #[serde(default)]
    pub cache_dir: String,
}

fn default_mode() -> String {
    "auto".into()
}
fn default_port() -> u16 {
    DEFAULT_PORT
}
fn default_bind() -> String {
    "0.0.0.0".into()
}
fn yes() -> bool {
    true
}

#[derive(Serialize, Default, Clone)]
pub struct Status {
    pub running: bool,
    pub mode: String,
    pub port: u16,
    pub devices: usize,
    pub rx: u64,
    pub tx: u64,
    pub rules: usize,
    pub public_key: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
}

/// State shared by every connection and the DNS policy.
pub struct Shared {
    pub name: String,
    pub socks: bool,
    pub http: bool,
    pub block_ads: bool,
    pub blocklist: Blocklist,
    pub table: Option<Arc<PeerTable>>,
    pub public_key: String,
    /// Open proxy connections per client address. A device counts while it has at least one.
    pub active: Mutex<std::collections::HashMap<IpAddr, usize>>,
    /// Bytes from devices (`rx`) and to devices (`tx`), for WireGuard and proxy traffic together.
    pub stats: Arc<Stats>,
}

pub struct ConnGuard(Arc<Shared>, IpAddr);
impl Drop for ConnGuard {
    fn drop(&mut self) {
        let mut m = self.0.active.lock().unwrap();
        if let Some(n) = m.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                m.remove(&self.1);
            }
        }
    }
}

impl Shared {
    /// `auto` (WireGuard on UDP plus SOCKS5 and HTTP on TCP, one port number), `wireguard`, `proxy`, `socks5` or `http`.
    pub fn mode_name(&self) -> &'static str {
        match (self.table.is_some(), self.socks, self.http) {
            (true, true, true) => "auto",
            (true, _, _) => "wireguard",
            (false, true, true) => "proxy",
            (false, true, false) => "socks5",
            _ => "http",
        }
    }

    pub fn conn_guard(self: &Arc<Self>, ip: IpAddr) -> ConnGuard {
        *self.active.lock().unwrap().entry(ip).or_insert(0) += 1;
        ConnGuard(self.clone(), ip)
    }

    /// Devices using this host right now: WireGuard peers seen recently plus addresses with an open proxy connection.
    pub fn device_count(&self) -> usize {
        let wg = self.table.as_ref().map(|t| t.connected(Duration::from_secs(150))).unwrap_or(0);
        wg + self.active.lock().unwrap().len()
    }

    pub fn add_rx(&self, n: u64) {
        self.stats.rx.fetch_add(n, Ordering::Relaxed);
    }

    pub fn add_tx(&self, n: u64) {
        self.stats.tx.fetch_add(n, Ordering::Relaxed);
    }

    pub fn blocked(&self, host: &str) -> bool {
        self.block_ads && self.blocklist.is_blocked(host)
    }

    pub fn enroll(&self, from: IpAddr, pubkey: &str, block_ads: bool, dns: &str, dns_tls: bool, dns_host: &str) -> Enrolled {
        let fail = |m: &str| Enrolled { ok: false, error: m.into(), ..Default::default() };
        let Some(table) = &self.table else { return fail("this host only offers the proxy") };
        let key: [u8; 32] = match base64::engine::general_purpose::STANDARD.decode(pubkey.trim()).ok().and_then(|v| v.try_into().ok()) {
            Some(k) => k,
            None => return fail("bad public key"),
        };
        let upstream = if dns.trim().is_empty() {
            None
        } else {
            match dns.trim().parse::<Ipv4Addr>() {
                Ok(ip) => Some(SocketAddr::new(ip.into(), 53)),
                Err(_) => return fail("bad dns address"),
            }
        };
        tracing::info!("enroll from {from}");
        if dns_tls && upstream.is_none() {
            return fail("encrypted dns needs a dns server address");
        }
        let tls_host = if dns_tls { Some(dns_host.trim().to_string()) } else { None };
        match table.enroll(key, PeerPolicy { block_ads, dns: upstream }, tls_host) {
            Ok(addr) => {
                let d = VIRTUAL_DNS;
                Enrolled {
                    ok: true,
                    error: String::new(),
                    server_pubkey: self.public_key.clone(),
                    address: addr.to_string(),
                    dns: format!("{}.{}.{}.{}", d[0], d[1], d[2], d[3]),
                    mtu: netspot_proto::WG_MTU,
                }
            }
            Err(e) => fail(e),
        }
    }
}

struct Policy {
    shared: Arc<Shared>,
}

impl DnsPolicy for Policy {
    fn action(&self, src: IpAddr, name: &str) -> DnsAction {
        let peer = match (src, &self.shared.table) {
            (IpAddr::V4(v4), Some(t)) => t.policy_for(v4),
            _ => None,
        };
        let Some((peer, tls_host)) = peer else { return DnsAction::Resolve { upstream: None, tls_host: None } };
        if self.shared.block_ads && peer.block_ads && self.shared.blocklist.is_blocked(name) {
            return DnsAction::Sinkhole;
        }
        DnsAction::Resolve { upstream: peer.dns, tls_host }
    }
}

/// Created once per process. Restarting the engine (for example after the phone lost its network) keeps the same key
/// and the same enrolled devices, so devices carry on without enrolling again.
struct Identity {
    table: Arc<PeerTable>,
    public_key: String,
}

fn identity() -> Option<&'static Identity> {
    static I: OnceLock<Option<Identity>> = OnceLock::new();
    I.get_or_init(|| {
        let mut secret_bytes = [0u8; 32];
        getrandom::getrandom(&mut secret_bytes).ok()?;
        let secret = StaticSecret::from(secret_bytes);
        let public_key = base64::engine::general_purpose::STANDARD.encode(PublicKey::from(&secret).as_bytes());
        Some(Identity { table: PeerTable::new(secret), public_key })
    })
    .as_ref()
}

struct Running {
    rt: tokio::runtime::Runtime,
    shared: Arc<Shared>,
    stats: Arc<Stats>,
    port: u16,
}

fn slot() -> &'static Mutex<Option<Running>> {
    static S: OnceLock<Mutex<Option<Running>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}

fn blocklist() -> &'static Blocklist {
    static B: OnceLock<Blocklist> = OnceLock::new();
    B.get_or_init(Blocklist::new)
}

fn err_status(msg: impl Into<String>) -> Status {
    Status { error: msg.into(), ..Default::default() }
}

pub fn start(cfg: Config) -> Status {
    let mut guard = slot().lock().unwrap();
    if guard.is_some() {
        return err_status("already running");
    }
    let (wg_enabled, socks, http) = match cfg.mode.as_str() {
        "auto" => (true, true, true),
        "wireguard" => (true, false, false),
        "proxy" => (false, true, true),
        "socks5" => (false, true, false),
        "http" => (false, false, true),
        other => return err_status(format!("unknown mode {other}")),
    };
    let bind_ip: IpAddr = match cfg.bind.parse() {
        Ok(ip) => ip,
        Err(_) => return err_status("bad bind address"),
    };
    let rt = match tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build() {
        Ok(rt) => rt,
        Err(e) => return err_status(format!("runtime: {e}")),
    };

    let Some(id) = identity() else { return err_status("no randomness") };
    let public_key = id.public_key.clone();

    if !cfg.cache_dir.is_empty() && !cfg.list_urls.is_empty() {
        crate::lists::load_cached(blocklist(), &PathBuf::from(&cfg.cache_dir), &cfg.list_urls);
    }

    let table = if wg_enabled { Some(id.table.clone()) } else { None };
    let stats = Arc::new(Stats::default());
    let shared = Arc::new(Shared {
        name: cfg.name.clone(),
        socks,
        http,
        block_ads: cfg.block_ads,
        blocklist: blocklist().clone(),
        table: table.clone(),
        public_key: public_key.clone(),
        active: Mutex::new(std::collections::HashMap::new()),
        stats: stats.clone(),
    });
    let addr = SocketAddr::new(bind_ip, cfg.port);

    let bound: Result<(), String> = rt.block_on(async {
        let tcp = TcpListener::bind(addr).await.map_err(|e| format!("tcp {addr}: {e}"))?;
        tokio::spawn(crate::proxy::serve(tcp, shared.clone()));
        if let Some(table) = table.clone() {
            let udp = UdpSocket::bind(addr).await.map_err(|e| format!("udp {addr}: {e}"))?;
            let (tx_fromwg, rx_fromwg) = tokio::sync::mpsc::channel(256);
            let (tx_towg, rx_towg) = tokio::sync::mpsc::channel(256);
            let st = stats.clone();
            tokio::spawn(async move {
                if let Err(e) = crate::wg_server::run(table, udp, tx_fromwg, rx_towg, st).await {
                    tracing::warn!("wireguard server stopped: {e}");
                }
            });
            let d = VIRTUAL_DNS;
            let dns_ip = Ipv4Addr::new(d[0], d[1], d[2], d[3]);
            let opts = crate::nat::router::Opts {
                dns_addr: Some(SocketAddr::new(dns_ip.into(), 53)),
                dns_policy: Some(Arc::new(Policy { shared: shared.clone() })),
                pingable: Some(dns_ip.into()),
                mtu: netspot_proto::WG_MTU as usize,
                tcp_buffer_size: 65535,
                incoming_udp: vec![],
                incoming_tcp: vec![],
            };
            tokio::spawn(async move {
                if let Err(e) = crate::nat::router::run(rx_fromwg, tx_towg, opts).await {
                    tracing::warn!("router stopped: {e}");
                }
            });
        }
        Ok(())
    });
    if let Err(e) = bound {
        rt.shutdown_timeout(Duration::from_millis(500));
        return err_status(e);
    }

    *guard = Some(Running { rt, shared, stats, port: cfg.port });
    drop(guard);
    status()
}

pub fn stop() {
    if let Some(r) = slot().lock().unwrap().take() {
        r.rt.shutdown_timeout(Duration::from_secs(2));
    }
}

pub fn status() -> Status {
    let g = slot().lock().unwrap();
    match g.as_ref() {
        None => Status { rules: blocklist().len(), ..Default::default() },
        Some(r) => Status {
            running: true,
            mode: r.shared.mode_name().into(),
            port: r.port,
            devices: r.shared.device_count(),
            rx: r.stats.rx.load(Ordering::Relaxed),
            tx: r.stats.tx.load(Ordering::Relaxed),
            rules: r.shared.blocklist.len(),
            public_key: r.shared.public_key.clone(),
            error: String::new(),
        },
    }
}

/// Opens a TCP connection to a well-known address on the phone's own internet. Used by the phone-side watchdog.
/// Returns the time it took in milliseconds, or -1 when neither address answered within `timeout_ms`.
/// Blocks the calling thread for at most about `timeout_ms`.
pub fn probe_internet(timeout_ms: u64) -> i64 {
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(_) => return -1,
    };
    rt.block_on(async {
        let t = std::time::Instant::now();
        // Cloudflare and Google resolvers, addressed by IP so a broken DNS cannot hide a working network.
        async fn reach(a: SocketAddr, ms: u64) -> bool {
            tokio::time::timeout(Duration::from_millis(ms), tokio::net::TcpStream::connect(a)).await.map(|r| r.is_ok()).unwrap_or(false)
        }
        let (a, b) = tokio::join!(reach(([1, 1, 1, 1], 443).into(), timeout_ms), reach(([8, 8, 8, 8], 443).into(), timeout_ms));
        if a || b { t.elapsed().as_millis() as i64 } else { -1 }
    })
}

/// Downloads the lists and reloads the blocklist. Blocks the calling thread.
pub fn sync_lists(cache_dir: &str, urls: &[String]) -> crate::lists::SyncReport {
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => return crate::lists::SyncReport { errors: vec![e.to_string()], ..Default::default() },
    };
    rt.block_on(crate::lists::sync(blocklist(), &PathBuf::from(cache_dir), urls))
}
