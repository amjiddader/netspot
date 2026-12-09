//! Detects what runs on the gateway of the network we joined.

use std::net::Ipv4Addr;
use std::time::Duration;

use netspot_proto::{encode_request, Hello, Request};
use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;

#[derive(Serialize, Debug, Clone, Default)]
pub struct Probe {
    pub gateway: String,
    pub port: u16,
    pub netspot: bool,
    /// `auto`, `wireguard`, `proxy`, `socks5` (a proxy that is not NetSpot) or empty when nothing answered.
    pub mode: String,
    pub name: String,
}

async fn connect(gw: Ipv4Addr, port: u16) -> Option<TcpStream> {
    timeout(Duration::from_secs(3), TcpStream::connect((gw, port))).await.ok()?.ok()
}

pub async fn hello(gw: Ipv4Addr, port: u16) -> Option<Hello> {
    let mut s = connect(gw, port).await?;
    s.write_all(encode_request(&Request::Hello).as_bytes()).await.ok()?;
    let mut line = String::new();
    let mut r = BufReader::new(&mut s).take(4096);
    timeout(Duration::from_secs(3), r.read_line(&mut line)).await.ok()?.ok()?;
    let h: Hello = serde_json::from_str(line.trim()).ok()?;
    (h.app == "netspot").then_some(h)
}

async fn socks5_alive(gw: Ipv4Addr, port: u16) -> bool {
    let Some(mut s) = connect(gw, port).await else { return false };
    if s.write_all(&[5, 1, 0]).await.is_err() {
        return false;
    }
    let mut rep = [0u8; 2];
    matches!(timeout(Duration::from_secs(3), s.read_exact(&mut rep)).await, Ok(Ok(_))) && rep == [5, 0]
}

pub async fn probe(gw: Ipv4Addr, port: u16) -> Probe {
    let mut p = Probe { gateway: gw.to_string(), port, ..Default::default() };
    if let Some(h) = hello(gw, port).await {
        p.netspot = true;
        p.mode = h.mode;
        p.name = h.name;
    } else if socks5_alive(gw, port).await {
        p.mode = "socks5".into();
    }
    p
}
