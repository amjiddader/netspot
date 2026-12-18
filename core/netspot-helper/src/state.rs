//! What the helper remembers about the running connection.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use serde::Serialize;
use tun2proxy::CancellationToken;

use crate::app::ConnectReq;
use crate::netcfg::Teardown;
use crate::tunnel::Counters;

pub struct Active {
    /// Set once the network settings of this connection have been restored. Teardown runs exactly once.
    pub torn_down: Arc<std::sync::atomic::AtomicBool>,
    pub cancel: CancellationToken,
    pub ssid: String,
    pub host: String,
    pub port: u16,
    pub mode: String,
    pub since: Instant,
    pub counters: Arc<Counters>,
    pub teardown: Teardown,
    pub task: tokio::task::JoinHandle<()>,
    /// What the user asked for, kept so a lost connection can be rebuilt the same way.
    pub req: ConnectReq,
}

#[derive(Serialize, Default)]
pub struct StatusOut {
    pub connected: bool,
    pub ssid: String,
    pub host: String,
    pub port: u16,
    pub mode: String,
    pub seconds: u64,
    pub rx: u64,
    pub tx: u64,
    pub ttl: String,
    pub hop_limit: String,
    pub version: String,
}

impl Active {
    /// True while the tunnel task is still running.
    pub fn alive(&self) -> bool {
        !self.task.is_finished()
    }

    pub async fn status(&self) -> StatusOut {
        let (ttl, hop_limit) = crate::netcfg::ttl_values().await;
        StatusOut {
            connected: !self.task.is_finished(),
            ssid: self.ssid.clone(),
            host: self.host.clone(),
            port: self.port,
            mode: self.mode.clone(),
            seconds: self.since.elapsed().as_secs(),
            rx: self.counters.rx.load(Ordering::Relaxed),
            tx: self.counters.tx.load(Ordering::Relaxed),
            ttl,
            hop_limit,
            version: crate::VERSION.into(),
        }
    }
}
