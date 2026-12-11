//! Network plumbing for the tunnel on Windows: routes and DNS through `netsh` / `route`, TTL through the registry.

use anyhow::Result;

use crate::wifi::run;

pub const TUN_NAME: &str = "netspot0";
const TCPIP_KEY: &str = r"HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters";
const TCPIP6_KEY: &str = r"HKLM\SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters";
const BACKUP_KEY: &str = r"HKLM\SOFTWARE\NetSpot\Backup";
/// Address of the host route added for the phone, kept so teardown can remove exactly that route.
static HOST_ROUTE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[derive(Default)]
pub struct Teardown {
    pub v6_blocked: bool,
    pub ttl_changed: bool,
}

/// Routes and the resolver on top of the Wintun adapter that the `tun` crate created.
pub async fn route_and_dns(dns: &str, host: &str, wifi_dev: &str) -> Result<()> {
    // The tunnel's own packets to the NetSpot host must keep using Wi-Fi, never the tunnel.
    let gw = crate::wifi::gateway_of(wifi_dev).await.unwrap_or_else(|| host.to_string());
    let _ = run("route", &["delete", host]).await;
    run("route", &["add", host, "mask", "255.255.255.255", &gw, "metric", "1"]).await?;
    *HOST_ROUTE.lock().unwrap() = Some(host.to_string());
    // Two halves override the default route without deleting it. They go away with the adapter.
    // Gateway 0.0.0.0 means "on-link": the adapter itself is the next hop, whatever address it was given.
    let idx = if_index().await;
    run("route", &["add", "0.0.0.0", "mask", "128.0.0.0", "0.0.0.0", "if", &idx, "metric", "1"]).await?;
    run("route", &["add", "128.0.0.0", "mask", "128.0.0.0", "0.0.0.0", "if", &idx, "metric", "1"]).await?;
    run("netsh", &["interface", "ipv4", "set", "dnsservers", &format!("name={TUN_NAME}"), "static", dns, "primary"]).await?;
    // Lower interface metric on the tunnel so Windows asks its DNS server first.
    let _ = run("netsh", &["interface", "ipv4", "set", "interface", &format!("name={TUN_NAME}"), "metric=1"]).await;
    let _ = run("ipconfig", &["/flushdns"]).await;
    Ok(())
}

async fn if_index() -> String {
    // `netsh interface ipv4 show interfaces` lists "Idx  Met  MTU  State  Name".
    let out = run("netsh", &["interface", "ipv4", "show", "interfaces"]).await.unwrap_or_default();
    for line in out.lines() {
        if line.trim_end().ends_with(TUN_NAME) {
            if let Some(idx) = line.split_whitespace().next() {
                return idx.to_string();
            }
        }
    }
    "1".to_string()
}

pub async fn block_ipv6(td: &mut Teardown) {
    let ok = run("netsh", &["interface", "ipv6", "set", "interface", &format!("name={TUN_NAME}"), "routerdiscovery=disabled"]).await.is_ok();
    // A route to the whole IPv6 space on a link that goes nowhere makes applications fall back to IPv4 at once.
    let a = run("netsh", &["interface", "ipv6", "add", "route", "::/1", "interface=1", "metric=1"]).await.is_ok();
    let b = run("netsh", &["interface", "ipv6", "add", "route", "8000::/1", "interface=1", "metric=1"]).await.is_ok();
    td.v6_blocked = ok || a || b;
}

async fn reg_query(key: &str, name: &str) -> Option<String> {
    let out = run("reg", &["query", key, "/v", name]).await.ok()?;
    out.lines().find(|l| l.trim_start().starts_with(name)).and_then(|l| l.split_whitespace().last()).map(str::to_string)
}

pub async fn set_ttl(td: &mut Teardown, ttl: u8, hop: u8) {
    // Remember the old values once (empty = value not set), so teardown can put them back exactly.
    if reg_query(BACKUP_KEY, "saved").await.is_none() {
        let old4 = reg_query(TCPIP_KEY, "DefaultTTL").await.unwrap_or_default();
        let old6 = reg_query(TCPIP6_KEY, "DefaultCurHopLimit").await.unwrap_or_default();
        let _ = run("reg", &["add", BACKUP_KEY, "/v", "ttl4", "/t", "REG_SZ", "/d", &old4, "/f"]).await;
        let _ = run("reg", &["add", BACKUP_KEY, "/v", "ttl6", "/t", "REG_SZ", "/d", &old6, "/f"]).await;
        let _ = run("reg", &["add", BACKUP_KEY, "/v", "saved", "/t", "REG_SZ", "/d", "1", "/f"]).await;
    }
    let a = run("reg", &["add", TCPIP_KEY, "/v", "DefaultTTL", "/t", "REG_DWORD", "/d", &ttl.to_string(), "/f"]).await.is_ok();
    let b = run("reg", &["add", TCPIP6_KEY, "/v", "DefaultCurHopLimit", "/t", "REG_DWORD", "/d", &hop.to_string(), "/f"]).await.is_ok();
    // Windows reads these when the interface comes up. Setting the interface values applies it to the live tunnel.
    let _ = run("netsh", &["interface", "ipv4", "set", "subinterface", &format!("{TUN_NAME}"), &format!("mtu={}", 1380), "store=active"]).await;
    td.ttl_changed = a || b;
}

async fn restore_ttl() {
    let Some(_) = reg_query(BACKUP_KEY, "saved").await else { return };
    for (key, name, backup) in [(TCPIP_KEY, "DefaultTTL", "ttl4"), (TCPIP6_KEY, "DefaultCurHopLimit", "ttl6")] {
        match reg_query(BACKUP_KEY, backup).await {
            Some(v) if !v.is_empty() && v != "REG_SZ" => {
                let _ = run("reg", &["add", key, "/v", name, "/t", "REG_DWORD", "/d", &v, "/f"]).await;
            }
            _ => {
                let _ = run("reg", &["delete", key, "/v", name, "/f"]).await;
            }
        }
    }
    let _ = run("reg", &["delete", BACKUP_KEY, "/f"]).await;
}

pub async fn teardown(td: &Teardown) {
    // DNS first: the adapter keeps a static resolver after the connection ends unless it is reset, and other
    // networks may then be sent to a server that no longer answers.
    let _ = run("netsh", &["interface", "ipv4", "set", "dnsservers", &format!("name={TUN_NAME}"), "dhcp"]).await;
    let _ = run("netsh", &["interface", "ipv4", "set", "interface", &format!("name={TUN_NAME}"), "metric=auto"]).await;
    // Routes. They belong to the adapter, but the host route to the phone does not, so it is removed by address.
    let _ = run("route", &["delete", "0.0.0.0", "mask", "128.0.0.0"]).await;
    let _ = run("route", &["delete", "128.0.0.0", "mask", "128.0.0.0"]).await;
    // The guard is released before awaiting (a std mutex guard must not be held across an await).
    let host = HOST_ROUTE.lock().unwrap().take();
    if let Some(h) = host {
        let _ = run("route", &["delete", &h]).await;
    }
    if td.v6_blocked {
        let _ = run("netsh", &["interface", "ipv6", "delete", "route", "::/1", "interface=1"]).await;
        let _ = run("netsh", &["interface", "ipv6", "delete", "route", "8000::/1", "interface=1"]).await;
    }
    if td.ttl_changed {
        restore_ttl().await;
    }
    let _ = run("ipconfig", &["/flushdns"]).await;
}

/// Removes anything a previous helper process left behind.
pub async fn cleanup_stale() {
    teardown(&Teardown { v6_blocked: true, ttl_changed: true }).await;
}

pub async fn ttl_values() -> (String, String) {
    (
        reg_query(TCPIP_KEY, "DefaultTTL").await.map(|v| i64::from_str_radix(v.trim_start_matches("0x"), 16).map(|n| n.to_string()).unwrap_or(v)).unwrap_or_else(|| "128".into()),
        reg_query(TCPIP6_KEY, "DefaultCurHopLimit").await.map(|v| i64::from_str_radix(v.trim_start_matches("0x"), 16).map(|n| n.to_string()).unwrap_or(v)).unwrap_or_else(|| "128".into()),
    )
}
