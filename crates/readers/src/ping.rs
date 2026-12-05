//! Unprivileged ICMPv4/ICMPv6 echo (`SOCK_DGRAM` + `IPPROTO_ICMP`/`IPPROTO_ICMPV6`), relying on
//! Linux `net.ipv4.ping_group_range`. Blocking — run on `statsbar-worker`, never the main loop.

use std::io;
use std::net::{IpAddr, SocketAddrV4, SocketAddrV6, ToSocketAddrs};
use std::time::{Duration, Instant};

use rustix::net::sockopt::{Timeout, set_socket_timeout};
use rustix::net::{
    AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType, ipproto, recvfrom, sendto,
    socket_with,
};
use statsbar_core::network::{PingStats, ping_stats};

const ICMPV4_ECHO_REQUEST: u8 = 8;
const ICMPV4_ECHO_REPLY: u8 = 0;
const ICMPV6_ECHO_REQUEST: u8 = 128;
const ICMPV6_ECHO_REPLY: u8 = 129;

/// RFC 1071 16-bit one's complement checksum.
pub fn icmp_checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut chunks = data.chunks_exact(2);
    for chunk in &mut chunks {
        sum += u32::from(u16::from_be_bytes([chunk[0], chunk[1]]));
    }
    if let Some(&byte) = chunks.remainder().first() {
        sum += u32::from(u16::from_be_bytes([byte, 0]));
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

/// Sends `count` ICMP echo requests to `host` with per-echo `timeout`, returning mean latency and
/// jitter across replies received.
pub fn ping_host(host: &str, count: usize, timeout: Duration) -> io::Result<Option<PingStats>> {
    if host.trim().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "empty ping host",
        ));
    }
    if count == 0 {
        return Ok(None);
    }
    let addr = resolve(host)?;
    let (domain, proto, req_type, reply_type) = match addr {
        IpAddr::V4(_) => (
            AddressFamily::INET,
            ipproto::ICMP,
            ICMPV4_ECHO_REQUEST,
            ICMPV4_ECHO_REPLY,
        ),
        IpAddr::V6(_) => (
            AddressFamily::INET6,
            ipproto::ICMPV6,
            ICMPV6_ECHO_REQUEST,
            ICMPV6_ECHO_REPLY,
        ),
    };
    let sock = socket_with(domain, SocketType::DGRAM, SocketFlags::CLOEXEC, Some(proto))
        .map_err(io::Error::from)?;
    set_socket_timeout(&sock, Timeout::Send, Some(timeout)).map_err(io::Error::from)?;

    let mut samples = Vec::with_capacity(count);
    let mut buf = [0u8; 128];
    let limit = u16::try_from(count).unwrap_or(u16::MAX);
    for seq in 1..=limit {
        let mut packet = [0u8; 8];
        packet[0] = req_type;
        packet[6..8].copy_from_slice(&seq.to_be_bytes());
        if matches!(addr, IpAddr::V4(_)) {
            let sum = icmp_checksum(&packet);
            packet[2..4].copy_from_slice(&sum.to_be_bytes());
        }
        let sent_at = Instant::now();
        let send_res = match addr {
            IpAddr::V4(v4) => sendto(
                &sock,
                &packet,
                SendFlags::empty(),
                &SocketAddrV4::new(v4, 0),
            ),
            IpAddr::V6(v6) => sendto(
                &sock,
                &packet,
                SendFlags::empty(),
                &SocketAddrV6::new(v6, 0, 0, 0),
            ),
        };
        if send_res.is_err() {
            continue;
        }
        while let Some(remaining) = timeout.checked_sub(sent_at.elapsed()) {
            // `SO_RCVTIMEO` has microsecond resolution and treats `{0, 0}` as infinite timeout.
            if remaining < Duration::from_micros(1) {
                break;
            }
            set_socket_timeout(&sock, Timeout::Recv, Some(remaining)).map_err(io::Error::from)?;
            match recvfrom(&sock, &mut buf, RecvFlags::empty()) {
                Ok((len, _, _)) if len >= 8 => {
                    let init = &buf[..len.min(buf.len())];
                    let r_type = init[0];
                    let r_seq = u16::from_be_bytes([init[6], init[7]]);
                    if r_type == reply_type && r_seq == seq {
                        samples.push(sent_at.elapsed().as_secs_f64() * 1000.0);
                        break;
                    }
                }
                Ok(_) => continue,
                Err(_) => break,
            }
        }
    }
    Ok(ping_stats(&samples))
}

fn resolve(host: &str) -> io::Result<IpAddr> {
    if let Ok(ip) = host.trim().parse::<IpAddr>() {
        return Ok(ip);
    }
    (host.trim(), 0)
        .to_socket_addrs()?
        .next()
        .map(|addr| addr.ip())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no address for ping host"))
}
