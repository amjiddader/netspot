//! Routing and smoltcp-facing part of the library.
//! 
//! This moduile allows a pair of tokio::sync::mpsc channels that represent sent and transmitted IP bytes to be used to access outer
//! network using operating system's sockets.
//! 
//! "host" network represents operating system's sockets and communication counterparts that are accessed using them.
//! 
//! "internal" network represents senders and receivers of `BytesMut`-wrapped IP packet queues.

use std::net::{IpAddr, SocketAddr};

use bytes::BytesMut;
use hashbrown::HashMap;

use smoltcp::wire::{IpAddress, IpProtocol, Ipv4Packet, Ipv6Packet, UdpPacket};
use smoltcp::wire::{IpEndpoint, IpVersion, TcpPacket};

use tokio::sync::mpsc::{channel, Receiver, Sender};
use tracing::{debug, error, info, warn};

use super::{serve_dns, serve_pingable, serve_tcp, serve_udp, ArmedJoinHandle};

/// Packets a single flow may have waiting. Beyond this, packets are dropped instead of blocking other flows.
const FLOW_QUEUE: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum NatKey {
    Tcp {
        client_side: IpEndpoint,
        external_side: IpEndpoint,
    },
    Udp {
        client_side: IpEndpoint,
    },
    Pingable {
        client_side: IpAddress,
        external_side: IpAddress,
    },
}

impl std::fmt::Display for NatKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NatKey::Tcp {
                client_side,
                external_side,
            } => write!(f, "TCP {client_side} -> {external_side}"),
            NatKey::Udp { client_side } => write!(f, "UDP {client_side} -> *"),
            NatKey::Pingable {
                client_side,
                external_side,
            } => write!(f, "Pinger {client_side} -> {external_side}"),
        }
    }
}

/// Options regarding interaction with smoltcp and host sockets.
pub struct Opts {
    /// If UDP datagrams are directed at this socket address then attempt to reply to a DNS request internally instead of forwarding the datagram properly
    pub dns_addr: Option<SocketAddr>,

    /// Decides how each DNS query to `dns_addr` is answered (sinkhole, upstream, system resolver).
    pub dns_policy: Option<super::serve_dns::SharedPolicy>,

    /// If ICMP or ICMPv6 packet is directed at this address, route it to smoltcp's interface (which will reply to ICMP echo requests) instead of dropping it.
    pub pingable: Option<IpAddr>,

    /// Maximum transfer unit to use for smoltcp stack
    pub mtu: usize,

    /// Receive and send smoltcp TCP socket buffer sizes. Does not affect host socket buffer sizes.
    pub tcp_buffer_size: usize,

    /// Listen these UDP ports and direct content into the internal network.
    
    pub incoming_udp: Vec<PortForward>,

    /// Listen these TCP ports on host and direct connections into the internal network.
    pub incoming_tcp: Vec<PortForward>,
}

/// Instructions how to forward a port from host to our internal IP network.
pub struct PortForward {
    /// Which socket address to use to bind the host socket to.
    pub host: SocketAddr,

    /// Typically incoming connection or datagram address is also used as a source address within internal network.
    /// Setting `src` allows you to override this and just use source fixed address.
    /// 
    /// If port part is `0` and this port forward is used for `incoming_tcp`, the port number is filled in with nonzero value is some way.
    pub src: Option<SocketAddr>,

    /// Where within our internal network to forward connections or datagrams to.
    pub dst: SocketAddr,
}






/// Start the router using given options and a part of channels that represent internal network.
/// 
/// Dropping the resulting `Future` should abort the entire router.
pub async fn run(
    mut rx_from_wg: Receiver<BytesMut>,
    tx_to_wg: Sender<BytesMut>,
    opts: Opts,
) -> anyhow::Result<()> {
    let mtu = opts.mtu;
    let tcp_buffer_size = opts.tcp_buffer_size;
    let mut table = HashMap::<NatKey, Sender<BytesMut>>::new();

    for PortForward { host, src, dst } in opts.incoming_udp {
        let tx_to_wg2 = tx_to_wg.clone();
        let (tx_persocket_fromwg, rx_persocket_fromwg) = channel(FLOW_QUEUE);
        tokio::spawn(async move {
            if let Some(src) = src {
                info!(
                    "Permanent UDP forward from host {}: would send {} -> {}",
                    host, src, dst
                );
            } else {
                info!(
                    "Permanent UDP forward from host {}: would send * -> {}",
                    host, dst
                );
            }
            let ret = serve_udp::serve_udp(
                tx_to_wg2,
                rx_persocket_fromwg,
                dst.into(),
                Some(host),
                src.map(IpEndpoint::from),
            )
            .await;
            if let Err(e) = ret {
                warn!("Permanent UDP forward exited with error: {e}");
            }
        });
        let k = NatKey::Udp {
            client_side: dst.into(),
        };
        table.insert(k, tx_persocket_fromwg);
    }

    let (tx_closes, mut rx_closes): (Sender<NatKey>, Receiver<NatKey>) = channel(4);
    let (tx_opens, mut rx_opens): (
        Sender<(NatKey, Sender<BytesMut>)>,
        Receiver<(NatKey, Sender<BytesMut>)>,
    ) = channel(4);

    // To make dropping router's Future automatically close listening ports
    let mut tcp_auto_aborter : Vec<ArmedJoinHandle> = vec![];
    for PortForward { host, src, dst } in opts.incoming_tcp {
        let tx_to_wg2 = tx_to_wg.clone();
        let tcps = tokio::net::TcpListener::bind(host).await?;
        let tx_opens2 = tx_opens.clone();
        let tx_closes2 = tx_closes.clone();
        let jh = tokio::spawn(async move {
            if let Some(src) = src {
                info!(
                    "Permanent TCP forward from host {}: would connect {} -> {}",
                    host, src, dst
                );
            } else {
                info!(
                    "Permanent TCP forward from host {}: would connect * -> {}",
                    host, dst
                );
            }
            let mut counter : u16 = 1024;
            while let Ok((tcp, from)) = tcps.accept().await {
                let (tx_persocket_fromwg, rx_persocket_fromwg) = channel(FLOW_QUEUE);

                let tx_to_wg3 = tx_to_wg2.clone();
                let tx_closes3 = tx_closes2.clone();
                let mut src = src.unwrap_or(from);
                if src.port() == 0 {
                    src.set_port(counter);
                    counter = counter.wrapping_add(1);
                    if counter == 0 { counter = 1024 }
                }
                let k = NatKey::Tcp {
                    client_side: dst.into(),
                    external_side: src.into(),
                };
                tokio::spawn(async move {
                    info!("Incoming TCP connection from {} to {} on host side. Connecting from {} to {} within Wireguard.", from, host, src, dst);

                    let ret = serve_tcp::serve_tcp(
                        tx_to_wg3,
                        rx_persocket_fromwg,
                        IpEndpoint::from(src),
                        serve_tcp::ServeTcpMode::Incoming { tcp, client_addr: IpEndpoint::from(dst) },
                        mtu,
                        tcp_buffer_size,
                    )
                    .await;

                    if let Err(e) = ret {
                        warn!("TCP back connection from {from} exited with error: {e}");
                    }

                    info!("  Finished serving {from}");
                    let _ = tx_closes3.send(k).await;
                });
                if tx_opens2.send((k, tx_persocket_fromwg)).await.is_err() {
                    break;
                }
            }
            warn!("Finished listening TCP {host}");
        });
        tcp_auto_aborter.push(ArmedJoinHandle(jh));
    }

    enum SelectOutcome {
        PacketFromWg(Option<BytesMut>),
        ConnectionFinish(Option<NatKey>),
        IncomingTcpStart(Option<(NatKey, Sender<BytesMut>)>),
    }

    loop {
        let ret = tokio::select! {
            x = rx_from_wg.recv() => SelectOutcome::PacketFromWg(x),
            x = rx_closes.recv() => SelectOutcome::ConnectionFinish(x),
            x = rx_opens.recv() => SelectOutcome::IncomingTcpStart(x),
        };

        let buf = match ret {
            SelectOutcome::PacketFromWg(Some(x)) => x,
            SelectOutcome::ConnectionFinish(None)
            | SelectOutcome::PacketFromWg(None)
            | SelectOutcome::IncomingTcpStart(None) => break,
            SelectOutcome::ConnectionFinish(Some(k)) => {
                table.remove(&k);
                continue;
            }
            SelectOutcome::IncomingTcpStart(Some((k, sender))) => {
                if table.insert(k, sender).is_some() {
                    warn!("Incoming TCP connection's entry evicted another connection");
                }
                continue;
            }
        };

        let (src_addr, dst_addr, nextproto, payload): (IpAddress, IpAddress, IpProtocol, &[u8]) =
            match IpVersion::of_packet(&buf[..]) {
                Err(_e) => {
                    warn!("Malformed packet");
                    continue;
                }
                Ok(IpVersion::Ipv4) => {
                    let Ok(p) = Ipv4Packet::new_checked(&buf[..]) else {
                    error!("Dwarf packet");
                    continue;
                };
                    (
                        p.src_addr().into(),
                        p.dst_addr().into(),
                        p.next_header(),
                        p.payload(),
                    )
                }
                Ok(IpVersion::Ipv6) => {
                    let Ok(p) = Ipv6Packet::new_checked(&buf[..]) else {
                    error!("Dwarf packet");
                    continue;
                };
                    (
                        p.src_addr().into(),
                        p.dst_addr().into(),
                        p.next_header(),
                        p.payload(),
                    )
                }
            };

        if matches!(nextproto, IpProtocol::Udp | IpProtocol::Tcp)
            && is_forbidden_dst(IpAddr::from(dst_addr))
            && Some(IpAddr::from(dst_addr)) != opts.dns_addr.map(|d| d.ip())
        {
            debug!("Dropping packet to forbidden destination {dst_addr}");
            continue;
        }

        let key = match nextproto {
            IpProtocol::Udp => match UdpPacket::new_checked(payload) {
                Ok(u) => {
                    if let Some(ref dns) = opts.dns_addr {
                        if dns.port() == u.dst_port() && dns.ip() == IpAddr::from(dst_addr) {
                            let tx_to_wg2 = tx_to_wg.clone();
                            let policy = opts.dns_policy.clone();
                            tokio::spawn(async move {
                                if let Some(reply) = serve_dns::handle(buf, policy).await {
                                    let _ = tx_to_wg2.send(reply).await;
                                }
                            });

                            continue;
                        }
                    }
                    NatKey::Udp {
                        client_side: IpEndpoint {
                            addr: src_addr,
                            port: u.src_port(),
                        },
                    }
                }
                Err(_e) => {
                    warn!("Failed to parse UDP packet");
                    continue;
                }
            },
            IpProtocol::Tcp => match TcpPacket::new_checked(payload) {
                Ok(u) => NatKey::Tcp {
                    client_side: IpEndpoint {
                        addr: src_addr,
                        port: u.src_port(),
                    },
                    external_side: IpEndpoint {
                        addr: dst_addr,
                        port: u.dst_port(),
                    },
                },
                Err(_e) => {
                    warn!("Failed to parse TCP packet");
                    continue;
                }
            },
            IpProtocol::Icmp => {
                debug!("Icmp");
                if Some(IpAddr::from(dst_addr)) == opts.pingable {
                    NatKey::Pingable {
                        client_side: src_addr,
                        external_side: dst_addr,
                    }
                } else {
                    continue;
                }
            }
            IpProtocol::Icmpv6 => {
                debug!("Icmpv6");
                if Some(IpAddr::from(dst_addr)) == opts.pingable {
                    NatKey::Pingable {
                        client_side: src_addr,
                        external_side: dst_addr,
                    }
                } else {
                    continue;
                }
            }
            x => {
                warn!("Uknown protocol in IP packet: {}", x);
                continue;
            }
        };
        let per_socket_sender: &mut Sender<BytesMut> = match table.entry(key) {
            hashbrown::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            hashbrown::hash_map::Entry::Vacant(entry) => {
                info!("Serving {}", key);
                let tx_to_wg2 = tx_to_wg.clone();
                let (tx_persocket_fromwg, rx_persocket_fromwg) = channel(FLOW_QUEUE);
                let k = entry.key().clone();
                let tx_closes = tx_closes.clone();
                tokio::spawn(async move {
                    let ret = match k {
                        NatKey::Tcp {
                            external_side,
                            client_side: _,
                        } => {
                            serve_tcp::serve_tcp(
                                tx_to_wg2,
                                rx_persocket_fromwg,
                                external_side,
                                serve_tcp::ServeTcpMode::Outgoing,
                                mtu,
                                tcp_buffer_size,
                            )
                            .await
                        }
                        NatKey::Udp { client_side } => {
                            serve_udp::serve_udp(
                                tx_to_wg2,
                                rx_persocket_fromwg,
                                client_side,
                                None,
                                None,
                            )
                            .await
                        }
                        NatKey::Pingable {
                            client_side,
                            external_side,
                        } => {
                            serve_pingable::pingable(
                                tx_to_wg2,
                                rx_persocket_fromwg,
                                external_side,
                                client_side,
                                mtu,
                            )
                            .await
                        }
                    };
                    if let Err(e) = ret {
                        error!("  finished serving {k}: {e}");
                    } else {
                        info!("  Finished serving {k}");
                    }
                    let _ = tx_closes.send(k).await;
                });

                entry.insert(tx_persocket_fromwg)
            }
        };

        // Never wait for one flow. A flow that is stuck (for example its upstream connect hangs because the phone's
        // network is suspended) used to fill its small queue and then block this loop, freezing every device.
        // A full queue drops the packet, as a congested network would; TCP sends it again.
        let sent = per_socket_sender.try_send(buf);
        match sent {
            Ok(()) => {}
            Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => debug!("Queue of {key} is full, dropped a packet"),
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => {
                // The flow already ended; the next packet starts a new one.
                table.remove(&key);
            }
        }
    }
    warn!("Routed stopped: no more incoming packets possible");
    Ok(())
}


/// Destinations a tunnelled client must never reach through the host: the host itself, link-local,
/// multicast and broadcast, and the tunnel network.
fn is_forbidden_dst(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_unspecified()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_broadcast()
                || o[..3] == netspot_proto::WG_NET
        }
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() || (v6.segments()[0] & 0xffc0) == 0xfe80,
    }
}
