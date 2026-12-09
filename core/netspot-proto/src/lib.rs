//! The NetSpot control line spoken on the host's TCP port (default 4146).
//!
//! A client writes `NETSPOT <json>\n` and reads one JSON line back. The same port also serves the
//! SOCKS5 and HTTP proxy in proxy mode, so the first byte decides which protocol a connection speaks.

use serde::{Deserialize, Serialize};

pub const DEFAULT_PORT: u16 = 4146;
pub const PREFIX: &str = "NETSPOT ";
/// DNS server address inside the WireGuard network. Every enrolled device gets this as its resolver.
pub const VIRTUAL_DNS: [u8; 4] = [10, 77, 0, 1];
pub const WG_NET: [u8; 3] = [10, 77, 0];
pub const WG_MTU: u32 = 1380;

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Request {
    Hello,
    Enroll {
        /// Base64 x25519 public key of the client.
        pubkey: String,
        #[serde(default)]
        block_ads: bool,
        /// Upstream resolver the host uses for this device. Empty means the host's own resolver.
        #[serde(default)]
        dns: String,
        /// Use DNS over TLS (port 853) toward `dns`.
        #[serde(default)]
        dns_tls: bool,
        /// Server name to verify the DoT certificate against. Empty means verify the IP address itself.
        #[serde(default)]
        dns_host: String,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Hello {
    pub app: String,
    pub v: u32,
    /// `auto`, `wireguard`, `proxy`, `socks5` or `http`.
    pub mode: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Enrolled {
    pub ok: bool,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub server_pubkey: String,
    /// Address of the client inside the tunnel, for example `10.77.0.2`.
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub dns: String,
    #[serde(default)]
    pub mtu: u32,
}

pub fn encode_request(r: &Request) -> String {
    format!("{}{}\n", PREFIX, serde_json::to_string(r).unwrap_or_default())
}
