use super::{
    Outcome, Probe,
    packet::{self, Key, Parsed},
};
use crate::error::{NetError, Result};
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    io,
    net::{IpAddr, Ipv6Addr, SocketAddr, SocketAddrV6},
    time::{Duration, Instant},
};
use tokio::net::UdpSocket;

fn open(v6: bool) -> Result<Socket> {
    let (domain, proto) = if v6 { (Domain::IPV6, Protocol::ICMPV6) } else { (Domain::IPV4, Protocol::ICMPV4) };
    let socket = Socket::new(domain, Type::DGRAM, Some(proto)).map_err(|e| match e.raw_os_error() {
        Some(libc::EPERM | libc::EACCES | libc::EPROTONOSUPPORT) => NetError::Permission(
            "This system does not allow unprivileged ICMP. On Linux an administrator can enable it with: sysctl -w net.ipv4.ping_group_range=\"0 2147483647\"".into(),
        ),
        _ => NetError::Io(e),
    })?;
    socket.set_nonblocking(true)?;
    Ok(socket)
}

fn address(target: IpAddr, scope_id: u32) -> SocketAddr {
    match target {
        IpAddr::V4(v4) => (v4, 0).into(),
        IpAddr::V6(v6) => SocketAddrV6::new(v6, 0, 0, scope_id).into(),
    }
}

/// Errors that describe the path to the target rather than a fault in this program.
fn unreachable_reason(e: &io::Error) -> Option<&'static str> {
    match e.raw_os_error()? {
        libc::EHOSTUNREACH => Some("No route to host"),
        libc::EHOSTDOWN => Some("Host is down"),
        libc::ENETUNREACH => Some("Network unreachable"),
        libc::ENETDOWN => Some("Network is down"),
        libc::EADDRNOTAVAIL => Some("No local address can reach this host"),
        libc::ECONNREFUSED => Some("Destination unreachable"),
        libc::EACCES | libc::EPERM => Some("Blocked by a local firewall"),
        _ => None,
    }
}

async fn send(socket: &UdpSocket, packet: &[u8], to: SocketAddr) -> Result<Option<Outcome>> {
    for attempt in 0..5u64 {
        match socket.send_to(packet, to).await {
            Ok(_) => return Ok(None),
            // The interface queue is full. Give it a moment instead of reporting a lost host.
            Err(e) if e.raw_os_error() == Some(libc::ENOBUFS) && attempt < 4 => {
                tokio::time::sleep(Duration::from_millis(10 << attempt)).await
            }
            Err(e) => {
                return match unreachable_reason(&e) {
                    Some(r) => Ok(Some(Outcome::Unreachable { from: None, reason: r.into() })),
                    None => Err(e.into()),
                };
            }
        }
    }
    Ok(Some(Outcome::Timeout))
}

pub async fn ping(p: Probe) -> Result<Outcome> {
    #[cfg(target_os = "linux")]
    if p.ttl.is_some() {
        // Linux only reports ICMP errors for datagram sockets through the socket error queue.
        return tokio::task::spawn_blocking(move || linux::probe(p)).await.map_err(|e| io::Error::other(e.to_string()))?;
    }
    let v6 = p.target.is_ipv6();
    let socket = open(v6)?;
    if let Some(ttl) = p.ttl {
        if v6 { socket.set_unicast_hops_v6(ttl.into())? } else { socket.set_ttl_v4(ttl.into())? }
    }
    let socket = UdpSocket::from_std(socket.into())?;
    let key = Key { id: rand::random(), seq: rand::random(), token: rand::random() };
    let packet = packet::echo_request(v6, key, p.payload);
    let started = Instant::now();
    if let Some(early) = send(&socket, &packet, address(p.target, p.scope_id)).await? {
        return Ok(early);
    }
    let mut buf = [0u8; 2048];
    let wait = async {
        loop {
            let (n, from) = match socket.recv_from(&mut buf).await {
                Ok(v) => v,
                Err(e) => match unreachable_reason(&e) {
                    Some(r) => return Ok(Outcome::Unreachable { from: None, reason: r.into() }),
                    None => return Err(NetError::Io(e)),
                },
            };
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            let from = from.ip();
            match packet::parse(v6, &buf[..n], key) {
                Some(Parsed::Echo { ttl }) => return Ok(Outcome::Reply { from, ms, ttl }),
                Some(Parsed::TtlExpired) => return Ok(Outcome::TtlExpired { from, ms }),
                Some(Parsed::Unreachable(reason)) => return Ok(Outcome::Unreachable { from: Some(from), reason }),
                None => {}
            }
        }
    };
    tokio::time::timeout(p.timeout, wait).await.unwrap_or(Ok(Outcome::Timeout))
}

pub async fn ping_all_nodes_v6(scope_id: u32, wait: Duration) -> Result<Vec<IpAddr>> {
    const ALL_NODES: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 1);
    let socket = open(true)?;
    socket.set_multicast_if_v6(scope_id)?;
    let socket = UdpSocket::from_std(socket.into())?;
    let key = Key { id: rand::random(), seq: 1, token: rand::random() };
    if let Some(Outcome::Unreachable { reason, .. }) =
        send(&socket, &packet::echo_request(true, key, 16), address(ALL_NODES.into(), scope_id)).await?
    {
        return Err(NetError::Unreachable(reason));
    }
    let mut found = std::collections::BTreeSet::new();
    let mut buf = [0u8; 2048];
    let _ = tokio::time::timeout(wait, async {
        while let Ok((n, from)) = socket.recv_from(&mut buf).await {
            if matches!(packet::parse(true, &buf[..n], key), Some(Parsed::Echo { .. })) {
                found.insert(from.ip());
            }
        }
    })
    .await;
    Ok(found.into_iter().collect())
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::{
        mem::{size_of, zeroed},
        net::Ipv4Addr,
        os::fd::AsRawFd,
    };

    fn set_opt(fd: i32, level: i32, name: i32) -> io::Result<()> {
        let on: libc::c_int = 1;
        // SAFETY: `on` outlives the call and the length matches its type.
        let rc = unsafe { libc::setsockopt(fd, level, name, (&raw const on).cast(), size_of::<libc::c_int>() as libc::socklen_t) };
        if rc == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    /// Blocking: one TTL-limited echo that also reads routers' "time exceeded" answers.
    pub fn probe(p: Probe) -> Result<Outcome> {
        let v6 = p.target.is_ipv6();
        let socket = open(v6)?;
        let fd = socket.as_raw_fd();
        if let Some(ttl) = p.ttl {
            if v6 { socket.set_unicast_hops_v6(ttl.into())? } else { socket.set_ttl_v4(ttl.into())? }
        }
        if v6 {
            set_opt(fd, libc::SOL_IPV6, libc::IPV6_RECVERR)?
        } else {
            set_opt(fd, libc::SOL_IP, libc::IP_RECVERR)?
        }
        let key = Key { id: rand::random(), seq: rand::random(), token: rand::random() };
        let started = Instant::now();
        if let Err(e) = socket.send_to(&packet::echo_request(v6, key, p.payload), &address(p.target, p.scope_id).into()) {
            return match unreachable_reason(&e) {
                Some(r) => Ok(Outcome::Unreachable { from: None, reason: r.into() }),
                None => Err(e.into()),
            };
        }
        loop {
            let Some(left) = p.timeout.checked_sub(started.elapsed()) else { return Ok(Outcome::Timeout) };
            let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            // SAFETY: one valid pollfd.
            let n = unsafe { libc::poll(&mut pfd, 1, left.as_millis().max(1).min(i32::MAX as u128) as i32) };
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            if n < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e.into());
            }
            if n == 0 {
                return Ok(Outcome::Timeout);
            }
            if pfd.revents & libc::POLLERR != 0
                && let Some(o) = read_error(fd, ms)
            {
                return Ok(o);
            }
            if pfd.revents & libc::POLLIN != 0 {
                let mut buf = [0u8; 2048];
                // SAFETY: the buffer is valid for its whole length.
                let n = unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), libc::MSG_DONTWAIT) };
                if n > 0 && matches!(packet::parse(v6, &buf[..n as usize], key), Some(Parsed::Echo { .. })) {
                    return Ok(Outcome::Reply { from: p.target, ms, ttl: None });
                }
            }
        }
    }

    /// Pop one entry from the error queue. The socket is private to one probe, so any entry is ours.
    fn read_error(fd: i32, ms: f64) -> Option<Outcome> {
        let mut data = [0u8; 512];
        // u64 storage keeps the control buffer aligned for cmsghdr.
        let mut control = [0u64; 64];
        let mut iov = libc::iovec { iov_base: data.as_mut_ptr().cast(), iov_len: data.len() };
        // SAFETY: every pointer in `msg` refers to a live local buffer with the stated length, and
        // the CMSG macros walk only what the kernel wrote. Payloads are read unaligned.
        unsafe {
            let mut msg: libc::msghdr = zeroed();
            msg.msg_iov = &mut iov;
            msg.msg_iovlen = 1;
            msg.msg_control = control.as_mut_ptr().cast();
            msg.msg_controllen = size_of::<[u64; 64]>() as _;
            if libc::recvmsg(fd, &mut msg, libc::MSG_ERRQUEUE | libc::MSG_DONTWAIT) < 0 {
                return None;
            }
            let mut c = libc::CMSG_FIRSTHDR(&msg);
            while !c.is_null() {
                let (level, kind) = ((*c).cmsg_level, (*c).cmsg_type);
                let v4 = level == libc::SOL_IP && kind == libc::IP_RECVERR;
                let v6 = level == libc::SOL_IPV6 && kind == libc::IPV6_RECVERR;
                if v4 || v6 {
                    let at = libc::CMSG_DATA(c);
                    let err: libc::sock_extended_err = std::ptr::read_unaligned(at.cast());
                    let offender = at.add(size_of::<libc::sock_extended_err>());
                    let family = std::ptr::read_unaligned(offender.cast::<libc::sa_family_t>());
                    let from: Option<IpAddr> = match i32::from(family) {
                        libc::AF_INET => {
                            let a: libc::sockaddr_in = std::ptr::read_unaligned(offender.cast());
                            Some(Ipv4Addr::from(u32::from_be(a.sin_addr.s_addr)).into())
                        }
                        libc::AF_INET6 => {
                            let a: libc::sockaddr_in6 = std::ptr::read_unaligned(offender.cast());
                            Some(Ipv6Addr::from(a.sin6_addr.s6_addr).into())
                        }
                        _ => None,
                    };
                    let expired = err.ee_type == if v4 { 11 } else { 3 };
                    return Some(match from {
                        Some(from) if expired => Outcome::TtlExpired { from, ms },
                        _ => Outcome::Unreachable {
                            from,
                            reason: if v4 { packet::v4_unreachable(err.ee_code) } else { packet::v6_unreachable(err.ee_code) }.into(),
                        },
                    });
                }
                c = libc::CMSG_NXTHDR(&msg, c);
            }
        }
        None
    }
}
