//! DNS inside the WireGuard network: sinkhole for blocked names, upstream (plain or DoT) or host resolver otherwise.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use bytes::BytesMut;
use simple_dns::{rdata::RData, ResourceRecord, CLASS, QTYPE, TYPE};
use smoltcp::{
    phy::{Checksum, ChecksumCapabilities},
    wire::{IpAddress, IpProtocol, IpRepr, IpVersion, Ipv4Packet, Ipv6Packet, UdpPacket},
};
use tokio::net::UdpSocket;

pub enum DnsAction {
    Sinkhole,
    /// `upstream = None` uses the host's system resolver. `tls_host = Some(name)` forces DNS over TLS
    /// (empty name: verify the IP) and answers SERVFAIL when that fails, it never falls back to plain DNS.
    Resolve { upstream: Option<SocketAddr>, tls_host: Option<String> },
}

pub trait DnsPolicy: Send + Sync {
    fn action(&self, src: IpAddr, name: &str) -> DnsAction;
}

pub type SharedPolicy = Arc<dyn DnsPolicy>;

struct Parsed {
    src: IpAddress,
    dst: IpAddress,
    src_port: u16,
    dst_port: u16,
    payload: Vec<u8>,
}

fn parse(buf: &[u8]) -> Option<Parsed> {
    let (src, dst, l4): (IpAddress, IpAddress, &[u8]) = match IpVersion::of_packet(buf).ok()? {
        IpVersion::Ipv4 => {
            let p = Ipv4Packet::new_checked(buf).ok()?;
            (p.src_addr().into(), p.dst_addr().into(), p.payload())
        }
        IpVersion::Ipv6 => {
            let p = Ipv6Packet::new_checked(buf).ok()?;
            (p.src_addr().into(), p.dst_addr().into(), p.payload())
        }
    };
    let u = UdpPacket::new_checked(l4).ok()?;
    Some(Parsed { src, dst, src_port: u.src_port(), dst_port: u.dst_port(), payload: u.payload().to_vec() })
}

fn udp_reply(req: &Parsed, data: &[u8]) -> Option<BytesMut> {
    let mut sum = ChecksumCapabilities::ignored();
    sum.udp = Checksum::Tx;
    sum.ipv4 = Checksum::Tx;
    let repr = IpRepr::new(req.dst, req.src, IpProtocol::Udp, data.len() + 8, 64);
    let len = repr.buffer_len();
    let udp = smoltcp::wire::UdpRepr { src_port: req.dst_port, dst_port: req.src_port };
    let mut buf = BytesMut::new();
    buf.resize(len + 64, 0);
    match repr {
        IpRepr::Ipv4(r) => {
            let mut ip = Ipv4Packet::new_unchecked(buf);
            r.emit(&mut ip, &sum);
            let mut u = UdpPacket::new_unchecked(ip.payload_mut());
            udp.emit(&mut u, &req.dst, &req.src, data.len(), |p| p.copy_from_slice(data), &sum);
            buf = ip.into_inner();
        }
        IpRepr::Ipv6(r) => {
            let mut ip = Ipv6Packet::new_unchecked(buf);
            r.emit(&mut ip);
            let mut u = UdpPacket::new_unchecked(ip.payload_mut());
            udp.emit(&mut u, &req.dst, &req.src, data.len(), |p| p.copy_from_slice(data), &sum);
            buf = ip.into_inner();
        }
    }
    buf.resize(len, 0);
    Some(buf)
}

/// Answers one DNS query packet (a full IP packet) and returns the reply packet.
pub async fn handle(buf: BytesMut, policy: Option<SharedPolicy>) -> Option<BytesMut> {
    let req = parse(&buf)?;
    let query = simple_dns::Packet::parse(&req.payload).ok()?;
    let q = query.questions.first()?.clone();
    let name = q.qname.to_string();
    let src: IpAddr = req.src.into();
    let action = match &policy {
        Some(p) => p.action(src, &name),
        None => DnsAction::Resolve { upstream: None, tls_host: None },
    };
    match action {
        DnsAction::Sinkhole => {
            let mut reply = query.clone().into_reply();
            match q.qtype {
                QTYPE::TYPE(TYPE::A) => reply.answers.push(ResourceRecord::new(
                    q.qname.clone(), CLASS::IN, 300, RData::A(std::net::Ipv4Addr::UNSPECIFIED.into()))),
                QTYPE::TYPE(TYPE::AAAA) => reply.answers.push(ResourceRecord::new(
                    q.qname.clone(), CLASS::IN, 300, RData::AAAA(std::net::Ipv6Addr::UNSPECIFIED.into()))),
                _ => {}
            }
            udp_reply(&req, &reply.build_bytes_vec_compressed().ok()?)
        }
        DnsAction::Resolve { upstream: Some(up), tls_host } => {
            let data = match tls_host {
                Some(host) => crate::dot::query(up.ip(), &host, &req.payload).await,
                None => plain_query(up, &req.payload).await,
            };
            match data {
                Some(d) => udp_reply(&req, &d),
                None => {
                    let mut reply = query.clone().into_reply();
                    *reply.rcode_mut() = simple_dns::RCODE::ServerFailure;
                    udp_reply(&req, &reply.build_bytes_vec_compressed().ok()?)
                }
            }
        }
        DnsAction::Resolve { upstream: None, .. } => {
            let mut reply = query.clone().into_reply();
            match tokio::time::timeout(std::time::Duration::from_secs(5), tokio::net::lookup_host(format!("{name}:0"))).await.unwrap_or_else(|_| Err(std::io::Error::other("lookup timed out"))) {
                Ok(addrs) => {
                    for a in addrs {
                        match (a, q.qtype) {
                            (SocketAddr::V4(v4), QTYPE::TYPE(TYPE::A)) => reply.answers.push(ResourceRecord::new(
                                q.qname.clone(), CLASS::IN, 60, RData::A((*v4.ip()).into()))),
                            (SocketAddr::V6(v6), QTYPE::TYPE(TYPE::AAAA)) => reply.answers.push(ResourceRecord::new(
                                q.qname.clone(), CLASS::IN, 60, RData::AAAA((*v6.ip()).into()))),
                            _ => {}
                        }
                    }
                }
                Err(_) => *reply.rcode_mut() = simple_dns::RCODE::ServerFailure,
            }
            udp_reply(&req, &reply.build_bytes_vec_compressed().ok()?)
        }
    }
}

async fn plain_query(up: SocketAddr, payload: &[u8]) -> Option<Vec<u8>> {
    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    sock.send_to(payload, up).await.ok()?;
    let mut rbuf = [0u8; 2048];
    let (n, _) = tokio::time::timeout(std::time::Duration::from_secs(4), sock.recv_from(&mut rbuf)).await.ok()?.ok()?;
    Some(rbuf[..n].to_vec())
}

/// Name of the first question in a DNS query packet (a full IP packet) addressed to `dns_ip:53`.
pub fn query_name_for(buf: &[u8], dns_ip: IpAddr) -> Option<String> {
    let p = parse(buf)?;
    if p.dst_port != 53 || IpAddr::from(p.dst) != dns_ip {
        return None;
    }
    let q = simple_dns::Packet::parse(&p.payload).ok()?;
    if q.has_flags(simple_dns::PacketFlag::RESPONSE) {
        return None;
    }
    q.questions.first().map(|q| q.qname.to_string())
}

/// Builds the sinkhole reply (A 0.0.0.0 / AAAA ::) for a DNS query packet.
pub async fn sinkhole(buf: BytesMut) -> Option<BytesMut> {
    struct Always;
    impl DnsPolicy for Always {
        fn action(&self, _: IpAddr, _: &str) -> DnsAction {
            DnsAction::Sinkhole
        }
    }
    handle(buf, Some(Arc::new(Always))).await
}
