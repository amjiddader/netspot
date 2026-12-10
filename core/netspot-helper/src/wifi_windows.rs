//! Wi-Fi control on Windows through `netsh wlan` (ships with every Windows install; no extra dependency).
//!
//! `netsh` prints localized text on non-English systems. The keys used here (`SSID n :`, `Signal`, `Authentication`,
//! `State`) are matched by their position and by the colon, never by a translated word.

use std::process::Stdio;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use tokio::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize, Debug, Clone)]
pub struct Network {
    pub ssid: String,
    pub signal: u8,
    pub secured: bool,
    pub security: String,
    pub connected: bool,
}

pub async fn run(prog: &str, args: &[&str]) -> Result<String> {
    let mut cmd = Command::new(prog);
    // `creation_flags` exists on tokio's Command directly on Windows. It stops a console window flashing for every call.
    cmd.args(args).stdin(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
    let out = cmd
        .output()
        .await
        .with_context(|| format!("cannot run {prog}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stdout);
        bail!("{prog} {}: {}", args.first().copied().unwrap_or(""), err.trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Name of the first Wi-Fi interface (the `Name` line of `netsh wlan show interfaces`).
pub async fn wifi_device() -> Result<String> {
    let out = run("netsh", &["wlan", "show", "interfaces"]).await.map_err(|_| anyhow!("no Wi-Fi adapter found (is the WLAN service running?)"))?;
    for line in out.lines() {
        if let Some((k, v)) = line.split_once(':') {
            // The first field of an interface block is its name, a single token without spaces in the key.
            if k.trim().len() <= 12 && !v.trim().is_empty() && !line.contains("SSID") && k.trim().chars().all(|c| c.is_alphabetic() || c == ' ') && !k.trim().is_empty() {
                return Ok(v.trim().to_string());
            }
        }
    }
    bail!("no Wi-Fi adapter found")
}

fn percent(v: &str) -> u8 {
    v.trim().trim_end_matches('%').trim().parse().unwrap_or(0)
}

/// Parses `netsh wlan show networks mode=bssid` output.
fn parse_networks(text: &str, connected: Option<&str>) -> Vec<Network> {
    let mut nets: Vec<Network> = Vec::new();
    let mut cur: Option<Network> = None;
    for line in text.lines() {
        let t = line.trim();
        let Some((k, v)) = t.split_once(':') else { continue };
        let k = k.trim();
        let v = v.trim();
        // "SSID 1 : name" starts a block. "BSSID 1" lines contain the same text, so require the key to start with SSID.
        if k.starts_with("SSID ") && k[5..].trim().chars().all(|c| c.is_ascii_digit()) {
            if let Some(n) = cur.take() {
                nets.push(n);
            }
            cur = Some(Network { ssid: v.to_string(), signal: 0, secured: false, security: String::new(), connected: connected == Some(v) });
        } else if let Some(n) = cur.as_mut() {
            let kl = k.to_ascii_lowercase();
            if v.ends_with('%') {
                n.signal = n.signal.max(percent(v));
            } else if kl.starts_with("authentication") || (kl.len() < 20 && (v.starts_with("WPA") || v == "Open" || v.starts_with("OWE"))) {
                if v != "Open" {
                    n.secured = true;
                    n.security = v.replace("-Personal", "").replace("-Enterprise", "");
                }
            }
        }
    }
    if let Some(n) = cur {
        nets.push(n);
    }
    nets.retain(|n| !n.ssid.is_empty());
    let mut best: Vec<Network> = Vec::new();
    for n in nets {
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
    best
}

pub async fn current_ssid() -> Option<String> {
    let out = run("netsh", &["wlan", "show", "interfaces"]).await.ok()?;
    let mut state_connected = false;
    let mut ssid = None;
    for line in out.lines() {
        let t = line.trim();
        if let Some((k, v)) = t.split_once(':') {
            let k = k.trim();
            if k == "SSID" {
                ssid = Some(v.trim().to_string());
            }
            // "State : connected" is the only value that equals "connected" in any language we ship against.
            if v.trim().eq_ignore_ascii_case("connected") {
                state_connected = true;
            }
        }
    }
    if state_connected { ssid.filter(|s| !s.is_empty()) } else { None }
}

pub async fn scan(rescan: bool) -> Result<Vec<Network>> {
    if rescan {
        // Asks the driver to scan again; the list below then includes the fresh results. Failure is not fatal.
        let _ = run("netsh", &["wlan", "show", "networks"]).await;
        tokio::time::sleep(Duration::from_millis(800)).await;
    }
    let cur = current_ssid().await;
    let out = run("netsh", &["wlan", "show", "networks", "mode=bssid"]).await.map_err(|_| anyhow!("no Wi-Fi adapter found (is Wi-Fi turned on?)"))?;
    Ok(parse_networks(&out, cur.as_deref()))
}

pub fn validate_ssid(ssid: &str) -> Result<()> {
    if ssid.is_empty() || ssid.len() > 32 || ssid.chars().any(|c| c.is_control()) {
        bail!("invalid network name");
    }
    Ok(())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

fn profile_name(ssid: &str) -> String {
    let mut h: u32 = 2166136261;
    for b in ssid.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    format!("netspot-{h:08x}")
}

fn profile_xml(name: &str, ssid: &str, password: &str, security: &str, autoconnect: bool) -> String {
    let auth = if security.is_empty() || security == "--" {
        None
    } else if security.contains("WPA3") && !security.contains("WPA2") {
        Some("WPA3SAE")
    } else {
        Some("WPA2PSK")
    };
    let sec = match auth {
        None => "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".to_string(),
        Some(a) => format!(
            "<authEncryption><authentication>{a}</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
            xml_escape(password)
        ),
    };
    let mode = if autoconnect { "auto" } else { "manual" };
    format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{name}</name><SSIDConfig><SSID><name>{}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>{mode}</connectionMode><MSM><security>{sec}</security></MSM></WLANProfile>",
        xml_escape(ssid)
    )
}

pub async fn connect(ssid: &str, password: &str, security: &str, autoconnect: bool) -> Result<String> {
    validate_ssid(ssid)?;
    if !password.is_empty() && (password.len() < 8 || password.len() > 63 || password.chars().any(|c| c.is_control())) {
        bail!("the password must be 8 to 63 characters");
    }
    let name = profile_name(ssid);
    let secured = !security.is_empty() && security != "--";
    let known = run("netsh", &["wlan", "show", "profile", &format!("name={name}")]).await.is_ok();
    if !known || !password.is_empty() {
        if secured && password.is_empty() && !known {
            bail!("this network needs a password");
        }
        // With no new password the stored profile (and its key) stays as it is.
        if !password.is_empty() || !secured {
            let dir = std::env::temp_dir().join("netspot-wlan");
            std::fs::create_dir_all(&dir)?;
            let file = dir.join(format!("{name}.xml"));
            std::fs::write(&file, profile_xml(&name, ssid, password, security, autoconnect))?;
            let r = run("netsh", &["wlan", "add", "profile", &format!("filename={}", file.display()), "user=all"]).await;
            let _ = std::fs::remove_file(&file); // the file held the password
            r.map_err(|e| anyhow!("could not store the network: {e}"))?;
        }
    }
    run("netsh", &["wlan", "connect", &format!("name={name}"), &format!("ssid={ssid}")]).await.map_err(|e| anyhow!("could not join {ssid}: {e}"))?;
    let dev = wifi_device().await.unwrap_or_default();
    for _ in 0..40 {
        if current_ssid().await.as_deref() == Some(ssid) {
            if let Some(gw) = gateway_of(&dev).await {
                return Ok(gw);
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    bail!("joined {ssid} but the network gave no address")
}

pub async fn forget(ssid: &str) -> Result<()> {
    validate_ssid(ssid)?;
    let _ = run("netsh", &["wlan", "delete", "profile", &format!("name={}", profile_name(ssid))]).await;
    Ok(())
}

/// Default gateway of the Wi-Fi interface `dev`.
pub async fn gateway_of(dev: &str) -> Option<String> {
    let out = run("netsh", &["interface", "ipv4", "show", "config", &format!("name={dev}")]).await.ok()?;
    for line in out.lines() {
        if let Some((_, v)) = line.split_once(':') {
            let v = v.trim();
            if v.parse::<std::net::Ipv4Addr>().is_ok() && line.to_ascii_lowercase().contains("gateway") {
                return Some(v.to_string());
            }
        }
    }
    None
}

