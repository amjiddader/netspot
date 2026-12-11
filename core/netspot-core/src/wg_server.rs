//! Multi-peer userspace WireGuard server on one UDP port.
//!
//! Every enrolled device gets its own `Tunn` and an address `10.77.0.N`. Incoming datagrams are matched to a
//! peer by the WireGuard receiver index (the top 24 bits equal the peer's slot), handshake initiations are tried
//! against each peer until one accepts. Decrypted IP packets go to the NAT router; packets from the router are
//! encrypted for the peer that owns the destination address.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::Duration;

use boringtun::noise::{Packet, Tunn, TunnResult};
use boringtun::x25519::{PublicKey, StaticSecret};
use bytes::BytesMut;
use tokio::net::UdpSocket;
use tokio::sync::mpsc::{Receiver, Sender};
use tracing::{debug, warn};

pub const MAX_PEERS: usize = 250;
/// The server sends an empty packet to each device this often. A device that hears nothing for much longer knows the host is gone,
/// and an idle tunnel does not look dead to the device or to the phone's Wi-Fi.
pub const KEEPALIVE_SECS: u16 = 25;

pub struct Peer {
    pub slot: u8,
    pub pubkey: [u8; 32],
    pub addr: Ipv4Addr,
    pub block_ads: bool,
    pub dns: Option<SocketAddr>,
    pub dns_tls_host: Option<String>,
    tunn: Tunn,
    endpoint: Option<SocketAddr>,
    last_seen: std::time::Instant,
}

#[derive(Default)]
pub struct Stats {
    pub rx: AtomicU64,
    pub tx: AtomicU64,
}

pub struct PeerTable {
    inner: Mutex<Inner>,
}

struct Inner {
    secret: StaticSecret,
    peers: HashMap<u8, Peer>,
}

#[derive(Clone, Debug)]
pub struct PeerPolicy {
    pub block_ads: bool,
    pub dns: Option<SocketAddr>,
}

impl PeerTable {
    pub fn new(secret: StaticSecret) -> Arc<Self> {
        Arc::new(Self { inner: Mutex::new(Inner { secret, peers: HashMap::new() }) })
    }

    /// Adds or replaces the peer with this public key. Returns the tunnel address.
    pub fn enroll(&self, pubkey: [u8; 32], policy: PeerPolicy, dns_tls_host: Option<String>) -> Result<Ipv4Addr, &'static str> {
        let mut inner = self.inner.lock().unwrap();
        // Same device enrolling again keeps its slot.
        let existing = inner.peers.values().find(|p| p.pubkey == pubkey).map(|p| p.slot);
        let slot = match existing {
            Some(s) => s,
            None => {
                // Drop peers that have been silent for a day before declaring the table full.
                if inner.peers.len() >= MAX_PEERS {
                    inner.peers.retain(|_, p| p.last_seen.elapsed() < Duration::from_secs(86_400));
                }
                (2..=(MAX_PEERS as u8 + 1)).find(|s| !inner.peers.contains_key(s)).ok_or("host is full")?
            }
        };
        let tunn = Tunn::new(inner.secret.clone(), PublicKey::from(pubkey), None, Some(KEEPALIVE_SECS), slot as u32, None)
            .map_err(|_| "bad key")?;
        let addr = Ipv4Addr::new(netspot_proto::WG_NET[0], netspot_proto::WG_NET[1], netspot_proto::WG_NET[2], slot);
        inner.peers.insert(
            slot,
            Peer {
                slot,
                pubkey,
                addr,
                block_ads: policy.block_ads,
                dns: policy.dns,
                dns_tls_host,
                tunn,
                endpoint: None,
                last_seen: std::time::Instant::now(),
            },
        );
        Ok(addr)
    }

    pub fn policy_for(&self, addr: Ipv4Addr) -> Option<(PeerPolicy, Option<String>)> {
        let o = addr.octets();
        if o[..3] != netspot_proto::WG_NET {
            return None;
        }
        let inner = self.inner.lock().unwrap();
        inner.peers.get(&o[3]).map(|p| (PeerPolicy { block_ads: p.block_ads, dns: p.dns }, p.dns_tls_host.clone()))
    }

    pub fn connected(&self, within: Duration) -> usize {
        let inner = self.inner.lock().unwrap();
        inner.peers.values().filter(|p| p.endpoint.is_some() && p.last_seen.elapsed() < within).count()
    }
}

fn dst_v4(packet: &[u8]) -> Option<Ipv4Addr> {
    if packet.len() >= 20 && packet[0] >> 4 == 4 {
        Some(Ipv4Addr::new(packet[16], packet[17], packet[18], packet[19]))
    } else {
        None
    }
}

/// Runs the server until `rx_towg` closes or the UDP socket fails.
pub async fn run(
    table: Arc<PeerTable>,
    sock: UdpSocket,
    tx_fromwg: Sender<BytesMut>,
    mut rx_towg: Receiver<BytesMut>,
    stats: Arc<Stats>,
) -> anyhow::Result<()> {
    let mut each_sec = tokio::time::interval(Duration::from_secs(1));
    let mut recv_buf = [0u8; 4096];
    let mut out = [0u8; 4096 + 64];
    loop {
        tokio::select! {
            _ = each_sec.tick() => {
                let mut inner = table.inner.lock().unwrap();
                for p in inner.peers.values_mut() {
                    if let TunnResult::WriteToNetwork(b) = p.tunn.update_timers(&mut out) {
                        if let Some(ep) = p.endpoint {
                            let _ = sock.try_send_to(b, ep);
                        }
                    }
                }
            }
            r = sock.recv_from(&mut recv_buf) => {
                let (n, from) = r?;
                stats.rx.fetch_add(n as u64, Ordering::Relaxed);
                let datagram = &recv_buf[..n];
                let mut to_net: Vec<(Vec<u8>, SocketAddr)> = Vec::new();
                let mut to_inet: Vec<BytesMut> = Vec::new();
                {
                    let mut inner = table.inner.lock().unwrap();
                    let candidates: Vec<u8> = match Tunn::parse_incoming_packet(datagram) {
                        Ok(Packet::PacketData(d)) => vec![(d.receiver_idx >> 8) as u8],
                        Ok(Packet::HandshakeResponse(r)) => vec![(r.receiver_idx >> 8) as u8],
                        Ok(Packet::PacketCookieReply(c)) => vec![(c.receiver_idx >> 8) as u8],
                        Ok(Packet::HandshakeInit(_)) => inner.peers.keys().copied().collect(),
                        Err(_) => Vec::new(),
                    };
                    for slot in candidates {
                        let Some(p) = inner.peers.get_mut(&slot) else { continue };
                        let mut accepted = false;
                        let mut res = p.tunn.decapsulate(Some(from.ip()), datagram, &mut out);
                        loop {
                            match res {
                                TunnResult::Done => break,
                                TunnResult::Err(e) => {
                                    debug!("peer {slot}: {e:?}");
                                    break;
                                }
                                TunnResult::WriteToNetwork(b) => {
                                    accepted = true;
                                    to_net.push((b.to_vec(), from));
                                    // Drain queued packets by feeding an empty datagram.
                                    res = p.tunn.decapsulate(None, &[], &mut out);
                                    continue;
                                }
                                TunnResult::WriteToTunnelV4(b, src) => {
                                    accepted = true;
                                    // A peer may only send from its own tunnel address.
                                    if src == p.addr {
                                        to_inet.push(BytesMut::from(&b[..]));
                                    }
                                    break;
                                }
                                TunnResult::WriteToTunnelV6(..) => {
                                    accepted = true;
                                    break;
                                }
                            }
                        }
                        if accepted {
                            p.endpoint = Some(from);
                            p.last_seen = std::time::Instant::now();
                            break;
                        }
                    }
                }
                for (b, to) in to_net {
                    stats.tx.fetch_add(b.len() as u64, Ordering::Relaxed);
                    let _ = sock.send_to(&b, to).await;
                }
                for pkt in to_inet {
                    // Never wait for the router: this loop also runs the handshakes and keepalives of every device.
                    match tx_fromwg.try_send(pkt) {
                        Ok(()) => {}
                        Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => debug!("router is busy, dropped a packet"),
                        Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => return Ok(()),
                    }
                }
            }
            pkt = rx_towg.recv() => {
                let Some(pkt) = pkt else { return Ok(()) };
                let Some(dst) = dst_v4(&pkt) else { continue };
                let o = dst.octets();
                if o[..3] != netspot_proto::WG_NET {
                    continue;
                }
                let send = {
                    let mut inner = table.inner.lock().unwrap();
                    match inner.peers.get_mut(&o[3]) {
                        Some(p) => match (p.tunn.encapsulate(&pkt, &mut out), p.endpoint) {
                            (TunnResult::WriteToNetwork(b), Some(ep)) => Some((b.to_vec(), ep)),
                            (TunnResult::Err(e), _) => {
                                warn!("encapsulate for {dst}: {e:?}");
                                None
                            }
                            _ => None,
                        },
                        None => None,
                    }
                };
                if let Some((b, ep)) = send {
                    stats.tx.fetch_add(b.len() as u64, Ordering::Relaxed);
                    let _ = sock.send_to(&b, ep).await;
                }
            }
        }
    }
}
