//! netspot-helper: the only NetSpot component that runs with full privileges. The desktop app talks to it over a
//! Unix socket (Linux) or a named pipe (Windows). It accepts a small fixed set of JSON commands: no shell, no file
//! paths from the client.

mod app;
mod probe;
mod state;
mod tunnel;

#[cfg(unix)]
#[path = "netcfg_linux.rs"]
mod netcfg;
#[cfg(unix)]
#[path = "wifi_linux.rs"]
mod wifi;
#[cfg(unix)]
mod server_unix;

#[cfg(windows)]
#[path = "netcfg_windows.rs"]
mod netcfg;
#[cfg(windows)]
#[path = "wifi_windows.rs"]
mod wifi;
#[cfg(windows)]
mod server_windows;

/// Set by `NETSPOT_VERSION=1.2.3 cargo build` (build-deb.sh and the CI do this); falls back to Cargo.toml.
pub const VERSION: &str = match option_env!("NETSPOT_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

#[cfg(unix)]
#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_target(false).init();
    if std::env::args().nth(1).as_deref() == Some("--cleanup") {
        netcfg::cleanup_stale().await;
        return;
    }
    server_unix::run().await;
}

#[cfg(windows)]
fn main() {
    tracing_subscriber::fmt().with_target(false).with_ansi(false).init();
    match std::env::args().nth(1).as_deref() {
        Some("--cleanup") => {
            tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(netcfg::cleanup_stale());
        }
        // From a console (an administrator prompt) instead of the service manager.
        Some("--console") => {
            tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(server_windows::run_console());
        }
        _ => {
            if let Err(e) = server_windows::run_as_service() {
                eprintln!("netspot-helper is a Windows service. Start it with `sc start NetSpotHelper`, or run with --console as administrator. ({e})");
                std::process::exit(1);
            }
        }
    }
}
