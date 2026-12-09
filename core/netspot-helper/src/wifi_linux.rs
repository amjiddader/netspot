//! Wi-Fi control through NetworkManager (`nmcli` and connection keyfiles).

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use tokio::process::Command;

#[derive(Serialize, Debug, Clone)]
pub struct Network {
    pub ssid: String,
    pub signal: u8,
    pub secured: bool,
    pub security: String,
    pub connected: bool,
}

pub async fn run(prog: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(prog)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .await
        .with_context(|| format!("cannot run {prog}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        bail!("{prog} {}: {}", args.first().copied().unwrap_or(""), err.trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Splits one line of `nmcli -t` output on unescaped colons.
fn split_terse(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            ':' => fields.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    fields.push(cur);
    fields
}

pub async fn wifi_device() -> Result<String> {
    let out = run("nmcli", &["-t", "-f", "DEVICE,TYPE", "device"]).await?;
    for line in out.lines() {
        let f = split_terse(line);
        if f.len() >= 2 && f[1] == "wifi" {
            return Ok(f[0].clone());
        }
    }
    bail!("no Wi-Fi adapter found")
}

pub async fn scan(rescan: bool) -> Result<Vec<Network>> {
    scan_with(if rescan { "yes" } else { "auto" }).await
}

async fn scan_with(rescan_arg: &str) -> Result<Vec<Network>> {
    let dev = wifi_device().await?;
    let out = run(
        "nmcli",
        &["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "device", "wifi", "list", "ifname", &dev, "--rescan", rescan_arg],
    )
    .await?;
    let mut best: Vec<Network> = Vec::new();
    for line in out.lines() {
        let f = split_terse(line);
        if f.len() < 4 || f[1].trim().is_empty() {
            continue;
        }
        let signal: u8 = f[2].parse().unwrap_or(0);
        let security = f[3].trim().to_string();
        let n = Network {
            ssid: f[1].clone(),
            signal,
            secured: !security.is_empty() && security != "--",
            security,
            connected: f[0].trim() == "*",
        };
        match best.iter_mut().find(|b| b.ssid == n.ssid) {
            Some(b) => {
                if n.connected || (!b.connected && n.signal > b.signal) {
                    *b = n;
                }
            }
            None => best.push(n),
        }
    }
    best.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.signal.cmp(&a.signal)));
    Ok(best)
}

fn profile_id(ssid: &str) -> String {
    let mut h: u32 = 2166136261;
    for b in ssid.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    format!("netspot-{h:08x}")
}

fn profile_path(id: &str) -> PathBuf {
    PathBuf::from(format!("/etc/NetworkManager/system-connections/{id}.nmconnection"))
}

fn key_escape(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        match c {
            '\\' => out.push_str("\\\\"),
            ' ' if i == 0 => out.push_str("\\s"),
            _ => out.push(c),
        }
    }
    if out.ends_with(' ') {
        out.pop();
        out.push_str("\\s");
    }
    out
}

fn new_uuid() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::getrandom(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

pub fn validate_ssid(ssid: &str) -> Result<()> {
    if ssid.is_empty() || ssid.len() > 32 || ssid.chars().any(|c| c.is_control()) {
        bail!("invalid network name");
    }
    Ok(())
}

/// Joins `ssid`. An empty password reuses an existing NetSpot profile or joins an open network.
pub async fn connect(ssid: &str, password: &str, security: &str, autoconnect: bool) -> Result<String> {
    validate_ssid(ssid)?;
    if !password.is_empty() && (password.len() < 8 || password.len() > 63 || password.chars().any(|c| c.is_control())) {
        bail!("the password must be 8 to 63 characters");
    }
    let dev = wifi_device().await?;
    let id = profile_id(ssid);
    let path = profile_path(&id);
    let secured = !security.is_empty() && security != "--";
    if !path.exists() || !password.is_empty() || autoconnect != profile_autoconnect(&path) {
        if secured && password.is_empty() && !path.exists() {
            bail!("this network needs a password");
        }
        let old_psk = if password.is_empty() { read_psk(&path) } else { None };
        let mut text = format!(
            "[connection]\nid={id}\nuuid={}\ntype=wifi\nautoconnect={autoconnect}\n\n[wifi]\nmode=infrastructure\nssid={}\n",
            new_uuid(),
            key_escape(ssid)
        );
        if secured {
            let psk = if !password.is_empty() { Some(password.to_string()) } else { old_psk };
            let psk = psk.ok_or_else(|| anyhow!("this network needs a password"))?;
            let km = if security.contains("WPA3") && !security.contains("WPA2") { "sae" } else { "wpa-psk" };
            text.push_str(&format!("\n[wifi-security]\nkey-mgmt={km}\npsk={}\n", key_escape(&psk)));
        }
        text.push_str("\n[ipv4]\nmethod=auto\n\n[ipv6]\nmethod=auto\n");
        write_private(&path, &text)?;
        run("nmcli", &["connection", "reload"]).await?;
    }
    run("nmcli", &["connection", "up", "id", &id, "ifname", &dev]).await.map_err(|e| {
        anyhow!("could not join {ssid}: {e}")
    })?;
    for _ in 0..40 {
        if let Some(gw) = gateway_of(&dev).await {
            return Ok(gw);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    bail!("joined {ssid} but the network gave no address")
}

fn profile_autoconnect(path: &PathBuf) -> bool {
    std::fs::read_to_string(path).map(|t| t.contains("autoconnect=true")).unwrap_or(false)
}

fn read_psk(path: &PathBuf) -> Option<String> {
    let t = std::fs::read_to_string(path).ok()?;
    let v = t.lines().find_map(|l| l.strip_prefix("psk="))?;
    Some(v.replace("\\s", " ").replace("\\\\", "\\"))
}

fn write_private(path: &PathBuf, text: &str) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    f.write_all(text.as_bytes())?;
    Ok(())
}

pub async fn forget(ssid: &str) -> Result<()> {
    validate_ssid(ssid)?;
    let id = profile_id(ssid);
    let path = profile_path(&id);
    if path.exists() {
        let _ = run("nmcli", &["connection", "down", "id", &id]).await;
        std::fs::remove_file(&path)?;
        run("nmcli", &["connection", "reload"]).await?;
    }
    Ok(())
}

/// Default gateway of `dev`, if it has one.
pub async fn gateway_of(dev: &str) -> Option<String> {
    let out = run("ip", &["-4", "-o", "route", "show", "default", "dev", dev]).await.ok()?;
    let line = out.lines().next()?;
    let mut it = line.split_whitespace();
    while let Some(w) = it.next() {
        if w == "via" {
            return it.next().map(str::to_string);
        }
    }
    None
}

pub async fn current_ssid() -> Option<String> {
    scan_with("no").await.ok()?.into_iter().find(|n| n.connected).map(|n| n.ssid)
}
