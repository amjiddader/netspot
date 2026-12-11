//! Linux transport: a Unix socket at `/run/netspot/helper.sock`, root only, any real login user may talk to it.

use std::sync::Arc;

use anyhow::{bail, Result};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

use crate::app::{handle, shutdown, App, Cmd};

const SOCKET: &str = "/run/netspot/helper.sock";
/// Development only: `NETSPOT_DEV_SOCKET=/tmp/x.sock netspot-helper` runs without root (scan and status work, connecting does not).
const DEV_SOCKET_ENV: &str = "NETSPOT_DEV_SOCKET";

pub async fn run() {
    let dev_socket = std::env::var(DEV_SOCKET_ENV).ok().filter(|s| !s.is_empty());
    let socket: String = dev_socket.clone().unwrap_or_else(|| SOCKET.to_string());
    if dev_socket.is_none() {
        if unsafe { libc::geteuid() } != 0 {
            eprintln!("netspot-helper must run as root (it is installed as a systemd service)");
            std::process::exit(1);
        }
        crate::netcfg::cleanup_stale().await;
        let _ = std::fs::create_dir_all("/run/netspot");
    }
    let _ = std::fs::remove_file(&socket);
    let listener = match UnixListener::bind(&socket) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("cannot listen on {socket}: {e}");
            std::process::exit(1);
        }
    };
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o666));
    }
    tracing::info!("netspot-helper {} ready", crate::VERSION);

    let app = Arc::new(App { active: tokio::sync::Mutex::new(None) });
    crate::app::spawn_reaper(app.clone());
    let term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
    let a2 = app.clone();
    tokio::spawn(async move {
        if let Some(mut t) = term {
            t.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
        shutdown(&a2).await;
        std::process::exit(0);
    });

    loop {
        let Ok((stream, _)) = listener.accept().await else { continue };
        let app = app.clone();
        tokio::spawn(async move {
            if let Err(e) = serve(stream, app).await {
                tracing::debug!("client: {e}");
            }
        });
    }
}

async fn serve(mut stream: UnixStream, app: Arc<App>) -> Result<()> {
    // Only real login users may drive the network.
    let uid = stream.peer_cred()?.uid();
    if !(uid == 0 || (1000..60000).contains(&uid)) {
        bail!("refused uid {uid}");
    }
    let mut line = String::new();
    BufReader::new((&mut stream).take(16 * 1024)).read_line(&mut line).await?;
    let reply = match serde_json::from_str::<Cmd>(line.trim()) {
        Ok(cmd) => match handle(cmd, &app).await {
            Ok(v) => v,
            Err(e) => json!({"ok": false, "error": format!("{e:#}")}),
        },
        Err(e) => json!({"ok": false, "error": format!("bad command: {e}")}),
    };
    stream.write_all(reply.to_string().as_bytes()).await?;
    stream.write_all(b"\n").await?;
    Ok(())
}
