//! Userspace NAT: turns IP packets from WireGuard peers into ordinary host sockets.
//!
//! The files in this directory are adapted from `libwgslirpy` 0.2.0 by Vitaly Shukela
//! (https://github.com/vi/wgslirpy), licensed MIT OR Apache-2.0.
//! Changes: module layout, `tracing` kept, DNS replies come from the system resolver.

pub mod channelized_smoltcp_device;
pub mod router;
pub mod serve_dns;
pub mod serve_pingable;
pub mod serve_tcp;
pub mod serve_udp;

pub(crate) const TEAR_OF_ALLOCATION_SIZE: usize = 65536;

/// Aborts the task when dropped, so dropping the router closes every listener.
pub(crate) struct ArmedJoinHandle(pub tokio::task::JoinHandle<()>);

impl Drop for ArmedJoinHandle {
    fn drop(&mut self) {
        self.0.abort();
    }
}
