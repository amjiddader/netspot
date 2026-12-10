//! Network plumbing for the tunnel on Linux: routes, DNS, TTL, IPv6 block. Everything created here is
//! tied to the device or recorded in `Teardown`, and `cleanup_stale` removes leftovers after a crash.

use anyhow::Result;

use crate::wifi::run;

pub const TUN_NAME: &str = "netspot0";
const STATE_DIR: &str = "/run/netspot";
const TTL_BACKUP: &str = "/run/netspot/ttl.bak";
const V4_TTL: &str = "/proc/sys/net/ipv4/ip_default_ttl";
const V6_HOP: &str = "/proc/sys/net/ipv6/conf/all/hop_limit";

#[derive(Default)]
pub struct Teardown {
    pub v6_blocked: bool,
    pub ttl_changed: bool,
}

/// The TUN device itself is created (and configured) by the `tun` crate and disappears when its descriptor closes,
/// so a crash cannot leave a stale interface. This adds the routes and the resolver on top of it.
pub async fn route_and_dns(dns: &str, host: &str, wifi_dev: &str) -> Result<()> {
    // The tunnel's own packets to the NetSpot host must keep using Wi-Fi, never the tunnel.
    run("ip", &["route", "replace", &format!("{host}/32"), "dev", wifi_dev]).await?;
    // Two halves override the default route without deleting it. They go away with the device.
    run("ip", &["route", "add", "0.0.0.0/1", "dev", TUN_NAME]).await?;
    run("ip", &["route", "add", "128.0.0.0/1", "dev", TUN_NAME]).await?;
    set_dns(dns).await
}

async fn set_dns(dns: &str) -> Result<()> {
    run("resolvectl", &["dns", TUN_NAME, dns]).await?;
    // `~.` makes this link the resolver for every name, `default-route` keeps it ahead of the Wi-Fi link.
    run("resolvectl", &["domain", TUN_NAME, "~."]).await?;
    let _ = run("resolvectl", &["default-route", TUN_NAME, "yes"]).await;
    let _ = run("resolvectl", &["flush-caches"]).await;
    Ok(())
}

pub async fn block_ipv6(td: &mut Teardown) {
    // `unreachable` answers at once, so applications fall back to IPv4 without waiting for a timeout.
    let a = run("ip", &["-6", "route", "add", "unreachable", "::/1", "metric", "1"]).await.is_ok();
    let b = run("ip", &["-6", "route", "add", "unreachable", "8000::/1", "metric", "1"]).await.is_ok();
    td.v6_blocked = a || b;
}

pub async fn set_ttl(td: &mut Teardown, ttl: u8, hop: u8) {
    let old4 = std::fs::read_to_string(V4_TTL).unwrap_or_default();
    let old6 = std::fs::read_to_string(V6_HOP).unwrap_or_default();
    let _ = std::fs::create_dir_all(STATE_DIR);
    if !std::path::Path::new(TTL_BACKUP).exists() {
        let _ = std::fs::write(TTL_BACKUP, format!("{}\n{}\n", old4.trim(), old6.trim()));
    }
    let a = std::fs::write(V4_TTL, ttl.to_string()).is_ok();
    let b = std::fs::write(V6_HOP, hop.to_string()).is_ok();
    td.ttl_changed = a || b;
}

fn restore_ttl() {
    if let Ok(text) = std::fs::read_to_string(TTL_BACKUP) {
        let mut it = text.lines();
        if let Some(v) = it.next().filter(|v| !v.is_empty()) {
            let _ = std::fs::write(V4_TTL, v);
        }
        if let Some(v) = it.next().filter(|v| !v.is_empty()) {
            let _ = std::fs::write(V6_HOP, v);
        }
        let _ = std::fs::remove_file(TTL_BACKUP);
    }
}

pub async fn teardown(td: &Teardown) {
    let _ = run("ip", &["link", "del", TUN_NAME]).await;
    if td.v6_blocked {
        let _ = run("ip", &["-6", "route", "del", "unreachable", "::/1", "metric", "1"]).await;
        let _ = run("ip", &["-6", "route", "del", "unreachable", "8000::/1", "metric", "1"]).await;
    }
    if td.ttl_changed {
        restore_ttl();
    }
    let _ = run("resolvectl", &["flush-caches"]).await;
}

/// Removes anything a previous helper process left behind.
pub async fn cleanup_stale() {
    teardown(&Teardown { v6_blocked: true, ttl_changed: true }).await;
}

pub async fn ttl_values() -> (String, String) {
    (
        std::fs::read_to_string(V4_TTL).unwrap_or_default().trim().to_string(),
        std::fs::read_to_string(V6_HOP).unwrap_or_default().trim().to_string(),
    )
}
