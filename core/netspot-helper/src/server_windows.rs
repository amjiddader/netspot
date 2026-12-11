//! Windows transport: a named pipe `\\.\pipe\netspot-helper`, plus the Windows service wrapper.
//!
//! The service runs as LocalSystem. The pipe accepts local connections only, and only members of the
//! built-in Users group may open it (set when the pipe is created, see `PIPE_SDDL`).

use std::ffi::OsString;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{PipeMode, ServerOptions};

use crate::app::{handle, shutdown, App, Cmd};

pub const PIPE: &str = r"\\.\pipe\netspot-helper";
pub const SERVICE: &str = "NetSpotHelper";

/// The service, and administrators, get full control; authenticated users may read and write. Nobody remote.
const PIPE_SDDL: &str = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;AU)(D;;GA;;;NU)";

windows_service::define_windows_service!(ffi_service_main, service_main);

/// Runs under the service manager. Returns an error when the process was started from a console instead.
pub fn run_as_service() -> Result<(), windows_service::Error> {
    windows_service::service_dispatcher::start(SERVICE, ffi_service_main)
}

fn service_main(_args: Vec<OsString>) {
    use windows_service::service::*;
    use windows_service::service_control_handler::{self, ServiceControlHandlerResult};

    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    let handler = move |ev| match ev {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            let _ = stop_tx.send(true);
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let Ok(status) = service_control_handler::register(SERVICE, handler) else { return };
    let set = |state: ServiceState, accept: ServiceControlAccept| {
        let _ = status.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: accept,
            exit_code: ServiceExitCode::Win32(0),
            checkpoint: 0,
            wait_hint: Duration::from_secs(10),
            process_id: None,
        });
    };
    set(ServiceState::StartPending, ServiceControlAccept::empty());
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("runtime");
    set(ServiceState::Running, ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN);
    rt.block_on(run(stop_rx));
    set(ServiceState::Stopped, ServiceControlAccept::empty());
}

/// Console mode (for development, from an administrator prompt): runs until Ctrl+C.
pub async fn run_console() {
    let (tx, rx) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        let _ = tx.send(true);
    });
    run(rx).await;
}

async fn run(mut stop: tokio::sync::watch::Receiver<bool>) {
    crate::netcfg::cleanup_stale().await;
    let app = Arc::new(App { active: tokio::sync::Mutex::new(None) });
    crate::app::spawn_reaper(app.clone());
    tracing::info!("netspot-helper {} ready", crate::VERSION);
    let mut first = true;
    loop {
        let mut opts = ServerOptions::new();
        opts.first_pipe_instance(first).reject_remote_clients(true).pipe_mode(PipeMode::Byte).access_inbound(true).access_outbound(true);
        let server = match unsafe { create_pipe(&mut opts) } {
            Ok(s) => s,
            Err(e) => {
                tracing::error!("cannot create the pipe: {e}");
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        first = false;
        tokio::select! {
            _ = stop.changed() => break,
            r = server.connect() => {
                if r.is_err() { continue; }
                let app = app.clone();
                tokio::spawn(async move {
                    if let Err(e) = serve(server, app).await { tracing::debug!("client: {e}"); }
                });
            }
        }
    }
    shutdown(&app).await;
}

/// Creates a pipe instance with the security descriptor in `PIPE_SDDL`.
unsafe fn create_pipe(opts: &mut ServerOptions) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;

    let wide: Vec<u16> = PIPE_SDDL.encode_utf16().chain(std::iter::once(0)).collect();
    let mut sd = std::ptr::null_mut();
    if ConvertStringSecurityDescriptorToSecurityDescriptorW(wide.as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
    let r = opts.create_with_security_attributes_raw(PIPE, &mut sa as *mut _ as *mut _);
    LocalFree(sd as _);
    r
}

async fn serve(mut pipe: tokio::net::windows::named_pipe::NamedPipeServer, app: Arc<App>) -> anyhow::Result<()> {
    let mut line = String::new();
    BufReader::new((&mut pipe).take(16 * 1024)).read_line(&mut line).await?;
    let reply = match serde_json::from_str::<Cmd>(line.trim()) {
        Ok(cmd) => match handle(cmd, &app).await {
            Ok(v) => v,
            Err(e) => json!({"ok": false, "error": format!("{e:#}")}),
        },
        Err(e) => json!({"ok": false, "error": format!("bad command: {e}")}),
    };
    pipe.write_all(reply.to_string().as_bytes()).await?;
    pipe.write_all(b"\n").await?;
    pipe.flush().await?;
    let _ = pipe.disconnect();
    Ok(())
}
