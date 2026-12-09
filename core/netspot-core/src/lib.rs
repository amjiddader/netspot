//! NetSpot host engine.
//!
//! Host mode `wireguard`: a userspace WireGuard server (no TUN, no root) that NATs every device's traffic through
//! ordinary sockets of the phone, with an ad-blocking DNS resolver inside the tunnel.
//! Host mode `proxy`: a SOCKS5 and HTTP proxy on the same port.
//! In both modes the same TCP port also answers the NetSpot control line, which is how clients detect and enroll.

pub mod blocklist;
pub mod dot;
pub mod engine;
pub mod fetch;
pub mod lists;
pub mod nat;
pub mod proxy;
pub mod wg_server;

#[cfg(feature = "jni")]
mod jni_api;
