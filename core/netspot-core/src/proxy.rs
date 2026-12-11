//! One TCP port that speaks SOCKS5, HTTP proxy and the NetSpot control line. The first byte decides.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::engine::Shared;
use netspot_proto::{Enrolled, Hello, Request, PREFIX, VIRTUAL_DNS, WG_MTU};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const HEAD_LIMIT: usize = 16 * 1024;

pub async fn serve(listener: TcpListener, shared: Arc<Shared>) {
    loop {
        let Ok((stream, peer)) = listener.accept().await else { continue };
        let shared = shared.clone();
        tokio::spawn(async move {
            let _ = stream.set_nodelay(true);
            if let Err(e) = tokio::time::timeout(Duration::from_secs(3600 * 6), handle(stream, peer, shared)).await {
                tracing::debug!("connection from {peer} timed out: {e}");
            }
        });
    }
}

async fn handle(mut stream: TcpStream, peer: SocketAddr, shared: Arc<Shared>) {
    let mut first = [0u8; 1];
    let got = tokio::time::timeout(Duration::from_secs(10), stream.peek(&mut first)).await;
    if !matches!(got, Ok(Ok(1))) {
        return;
    }
    let res = match first[0] {
        0x05 if shared.socks => {
            let _guard = shared.conn_guard(peer.ip());
            socks5(&mut stream, &shared).await
        }
        b'N' => control(&mut stream, peer, &shared).await,
        b'A'..=b'Z' if shared.http => {
            let _guard = shared.conn_guard(peer.ip());
            http(&mut stream, &shared).await
        }
        _ => Ok(()),
    };
    if let Err(e) = res {
        tracing::debug!("{peer}: {e}");
    }
}

// ---------------------------------------------------------------- control line

async fn control(stream: &mut TcpStream, peer: SocketAddr, shared: &Shared) -> anyhow::Result<()> {
    let mut reader = BufReader::new(&mut *stream).take(2048);
    let mut line = String::new();
    tokio::time::timeout(Duration::from_secs(10), reader.read_line(&mut line)).await??;
    let json = line.trim_end().strip_prefix(PREFIX.trim_end()).map(str::trim).unwrap_or("");
    let reply = match serde_json::from_str::<Request>(json) {
        Ok(Request::Hello) => serde_json::to_string(&Hello {
            app: "netspot".into(),
            v: 1,
            mode: shared.mode_name().into(),
            name: shared.name.clone(),
        })?,
        Ok(Request::Enroll { pubkey, block_ads, dns, dns_tls, dns_host }) => {
            serde_json::to_string(&shared.enroll(peer.ip(), &pubkey, block_ads, &dns, dns_tls, &dns_host))?
        }
        Err(_) => serde_json::to_string(&Enrolled { ok: false, error: "bad request".into(), ..Default::default() })?,
    };
    stream.write_all(reply.as_bytes()).await?;
    stream.write_all(b"\n").await?;
    Ok(())
}

pub fn virtual_dns_string() -> String {
    let o = VIRTUAL_DNS;
    format!("{}.{}.{}.{}", o[0], o[1], o[2], o[3])
}

pub fn mtu() -> u32 {
    WG_MTU
}

// ---------------------------------------------------------------- shared helpers

fn forbidden(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_loopback() || v.is_unspecified() || v.is_link_local() || v.is_multicast() || v.is_broadcast(),
        IpAddr::V6(v) => v.is_loopback() || v.is_unspecified() || v.is_multicast() || (v.segments()[0] & 0xffc0) == 0xfe80,
    }
}

async fn dial(host: &str, port: u16) -> anyhow::Result<TcpStream> {
    let addrs: Vec<SocketAddr> = tokio::time::timeout(Duration::from_secs(6), tokio::net::lookup_host((host, port)))
        .await
        .map_err(|_| anyhow::anyhow!("name lookup timed out"))??
        .filter(|a| !forbidden(a.ip()))
        .collect();
    if addrs.is_empty() {
        anyhow::bail!("no allowed address for {host}");
    }
    let mut last = None;
    for a in addrs {
        match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(a)).await {
            Ok(Ok(s)) => {
                let _ = s.set_nodelay(true);
                return Ok(s);
            }
            Ok(Err(e)) => last = Some(anyhow::Error::from(e)),
            Err(_) => last = Some(anyhow::anyhow!("connect timeout")),
        }
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("connect failed")))
}

/// Copies `r` to `w` until either side ends, adding every chunk to the byte counters.
async fn counted<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(r: &mut R, w: &mut W, shared: &Shared, from_device: bool) {
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        match r.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if w.write_all(&buf[..n]).await.is_err() {
                    break;
                }
                if from_device {
                    shared.add_rx(n as u64)
                } else {
                    shared.add_tx(n as u64)
                }
            }
        }
    }
    let _ = w.shutdown().await;
}

/// `a` is the device, `b` the internet side.
async fn pipe(a: &mut TcpStream, b: &mut TcpStream, shared: &Shared) {
    let (mut ar, mut aw) = a.split();
    let (mut br, mut bw) = b.split();
    tokio::join!(counted(&mut ar, &mut bw, shared, true), counted(&mut br, &mut aw, shared, false));
}

// ---------------------------------------------------------------- SOCKS5

async fn socks5(s: &mut TcpStream, shared: &Shared) -> anyhow::Result<()> {
    let mut head = [0u8; 2];
    s.read_exact(&mut head).await?;
    let mut methods = vec![0u8; head[1] as usize];
    s.read_exact(&mut methods).await?;
    if !methods.contains(&0) {
        s.write_all(&[5, 0xff]).await?;
        return Ok(());
    }
    s.write_all(&[5, 0]).await?;

    let mut req = [0u8; 4];
    s.read_exact(&mut req).await?;
    if req[0] != 5 {
        return Ok(());
    }
    let host = match req[3] {
        1 => {
            let mut b = [0u8; 4];
            s.read_exact(&mut b).await?;
            std::net::Ipv4Addr::from(b).to_string()
        }
        3 => {
            let mut l = [0u8; 1];
            s.read_exact(&mut l).await?;
            let mut b = vec![0u8; l[0] as usize];
            s.read_exact(&mut b).await?;
            String::from_utf8_lossy(&b).into_owned()
        }
        4 => {
            let mut b = [0u8; 16];
            s.read_exact(&mut b).await?;
            std::net::Ipv6Addr::from(b).to_string()
        }
        _ => {
            s.write_all(&[5, 8, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
            return Ok(());
        }
    };
    let mut p = [0u8; 2];
    s.read_exact(&mut p).await?;
    let port = u16::from_be_bytes(p);
    if req[1] != 1 {
        s.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        return Ok(());
    }
    if shared.blocked(&host) {
        s.write_all(&[5, 2, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        return Ok(());
    }
    match dial(&host, port).await {
        Ok(mut up) => {
            s.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
            pipe(s, &mut up, shared).await;
        }
        Err(_) => {
            s.write_all(&[5, 4, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- HTTP proxy

async fn read_head(s: &mut TcpStream) -> anyhow::Result<(Vec<u8>, Vec<u8>)> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    loop {
        let n = tokio::time::timeout(Duration::from_secs(15), s.read(&mut chunk)).await??;
        if n == 0 {
            anyhow::bail!("closed before request");
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = buf.split_off(i + 4);
            return Ok((buf, rest));
        }
        if buf.len() > HEAD_LIMIT {
            anyhow::bail!("request head too large");
        }
    }
}

fn split_host_port(authority: &str, default_port: u16) -> Option<(String, u16)> {
    if let Some(rest) = authority.strip_prefix('[') {
        let (h, tail) = rest.split_once(']')?;
        let port = tail.strip_prefix(':').map(|p| p.parse().ok()).unwrap_or(Some(default_port))?;
        return Some((h.to_string(), port));
    }
    match authority.rsplit_once(':') {
        Some((h, p)) => Some((h.to_string(), p.parse().ok()?)),
        None => Some((authority.to_string(), default_port)),
    }
}

async fn http_error(s: &mut TcpStream, code: &str) {
    let msg = format!("HTTP/1.1 {code}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    let _ = s.write_all(msg.as_bytes()).await;
}

async fn http(s: &mut TcpStream, shared: &Shared) -> anyhow::Result<()> {
    let (head, rest) = read_head(s).await?;
    let text = String::from_utf8_lossy(&head).into_owned();
    let mut lines = text.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split(' ');
    let (method, target, version) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or("HTTP/1.1"));

    if method.eq_ignore_ascii_case("CONNECT") {
        let Some((host, port)) = split_host_port(target, 443) else {
            http_error(s, "400 Bad Request").await;
            return Ok(());
        };
        if shared.blocked(&host) {
            http_error(s, "403 Forbidden").await;
            return Ok(());
        }
        match dial(&host, port).await {
            Ok(mut up) => {
                s.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await?;
                if !rest.is_empty() {
                    up.write_all(&rest).await?;
                }
                pipe(s, &mut up, shared).await;
            }
            Err(_) => http_error(s, "502 Bad Gateway").await,
        }
        return Ok(());
    }

    let Some(url) = target.strip_prefix("http://") else {
        http_error(s, "400 Bad Request").await;
        return Ok(());
    };
    let (authority, path) = match url.find('/') {
        Some(i) => (&url[..i], &url[i..]),
        None => (url, "/"),
    };
    let Some((host, port)) = split_host_port(authority, 80) else {
        http_error(s, "400 Bad Request").await;
        return Ok(());
    };
    if shared.blocked(&host) {
        http_error(s, "403 Forbidden").await;
        return Ok(());
    }
    let mut out = format!("{method} {path} {version}\r\n");
    for l in lines {
        if l.is_empty() {
            continue;
        }
        let name = l.split(':').next().unwrap_or("").to_ascii_lowercase();
        if matches!(name.as_str(), "proxy-connection" | "proxy-authorization" | "connection") {
            continue;
        }
        out.push_str(l);
        out.push_str("\r\n");
    }
    out.push_str("Connection: close\r\n\r\n");
    match dial(&host, port).await {
        Ok(mut up) => {
            up.write_all(out.as_bytes()).await?;
            if !rest.is_empty() {
                up.write_all(&rest).await?;
            }
            pipe(s, &mut up, shared).await;
        }
        Err(_) => http_error(s, "502 Bad Gateway").await,
    }
    Ok(())
}
