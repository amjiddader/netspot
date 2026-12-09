//! Minimal HTTPS GET used to download blocklists. https only, size capped, follows a few redirects.

use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::rustls::pki_types::ServerName;

const MAX_BYTES: usize = 24 * 1024 * 1024;

pub async fn get(url: &str) -> Result<String> {
    let mut url = url.to_string();
    for _ in 0..4 {
        match get_once(&url).await? {
            Reply::Body(b) => return Ok(String::from_utf8_lossy(&b).into_owned()),
            Reply::Redirect(next) => url = next,
        }
    }
    bail!("too many redirects")
}

enum Reply {
    Body(Vec<u8>),
    Redirect(String),
}

fn split_url(url: &str) -> Result<(String, u16, String)> {
    let rest = url.strip_prefix("https://").ok_or_else(|| anyhow!("only https:// lists are allowed"))?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>()?),
        None => (authority.to_string(), 443),
    };
    if host.is_empty() || host.bytes().any(|b| b <= b' ') || path.bytes().any(|b| b <= b' ') {
        bail!("bad url");
    }
    Ok((host, port, path.to_string()))
}

async fn get_once(url: &str) -> Result<Reply> {
    let (host, port, path) = split_url(url)?;
    let work = async {
        let tcp = tokio::net::TcpStream::connect((host.as_str(), port)).await?;
        let connector = tokio_rustls::TlsConnector::from(crate::dot::tls_config());
        let name = ServerName::try_from(host.clone()).map_err(|_| anyhow!("bad host"))?;
        let mut tls = connector.connect(name, tcp).await?;
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: NetSpot/1.0\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n"
        );
        tls.write_all(req.as_bytes()).await?;
        let mut raw = Vec::new();
        let mut chunk = [0u8; 16384];
        loop {
            let n = tls.read(&mut chunk).await.unwrap_or(0);
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&chunk[..n]);
            if raw.len() > MAX_BYTES + 65536 {
                bail!("list too large");
            }
        }
        parse_response(&raw)
    };
    tokio::time::timeout(Duration::from_secs(60), work).await.map_err(|_| anyhow!("timeout"))?
}

fn parse_response(raw: &[u8]) -> Result<Reply> {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(|| anyhow!("bad response"))?;
    let head = String::from_utf8_lossy(&raw[..end]).into_owned();
    let body = &raw[end + 4..];
    let mut lines = head.lines();
    let status: u16 = lines.next().and_then(|l| l.split_whitespace().nth(1)).and_then(|s| s.parse().ok()).ok_or_else(|| anyhow!("bad status"))?;
    let mut location = None;
    let mut chunked = false;
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim();
            if k == "location" {
                location = Some(v.to_string());
            }
            if k == "transfer-encoding" && v.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            }
        }
    }
    if matches!(status, 301 | 302 | 303 | 307 | 308) {
        return Ok(Reply::Redirect(location.ok_or_else(|| anyhow!("redirect without location"))?));
    }
    if status != 200 {
        bail!("http status {status}");
    }
    let data = if chunked { dechunk(body)? } else { body.to_vec() };
    if data.len() > MAX_BYTES {
        bail!("list too large");
    }
    Ok(Reply::Body(data))
}

fn dechunk(mut b: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let eol = b.windows(2).position(|w| w == b"\r\n").ok_or_else(|| anyhow!("bad chunk"))?;
        let size_s = String::from_utf8_lossy(&b[..eol]);
        let size = usize::from_str_radix(size_s.split(';').next().unwrap_or("").trim(), 16)?;
        b = &b[eol + 2..];
        if size == 0 {
            return Ok(out);
        }
        if b.len() < size + 2 {
            bail!("truncated chunk");
        }
        out.extend_from_slice(&b[..size]);
        b = &b[size + 2..];
    }
}
