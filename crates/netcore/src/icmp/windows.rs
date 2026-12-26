use super::{Outcome, Probe, packet};
use crate::error::{NetError, Result};
use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE},
    NetworkManagement::IpHelper::{
        ICMP_ECHO_REPLY, ICMPV6_ECHO_REPLY_LH, IP_OPTION_INFORMATION, Icmp6CreateFile, Icmp6SendEcho2, IcmpCloseHandle, IcmpCreateFile,
        IcmpSendEcho,
    },
    Networking::WinSock::{AF_INET6, SOCKADDR_IN6},
};

// Status codes from ipexport.h. IPv6 shares the same numbering.
const IP_SUCCESS: u32 = 0;
const IP_DEST_NET_UNREACHABLE: u32 = 11002;
const IP_DEST_PORT_UNREACHABLE: u32 = 11005;
const IP_REQ_TIMED_OUT: u32 = 11010;
const IP_TTL_EXPIRED_TRANSIT: u32 = 11013;

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from Icmp*CreateFile and is closed once.
        unsafe { IcmpCloseHandle(self.0) };
    }
}

pub async fn ping(p: Probe) -> Result<Outcome> {
    tokio::task::spawn_blocking(move || send(p)).await.map_err(|e| io::Error::other(e.to_string()))?
}

fn send(p: Probe) -> Result<Outcome> {
    let data = vec![0x42u8; p.payload.clamp(8, 1400)];
    // u64 storage keeps the reply structures aligned.
    let mut reply = vec![0u64; (data.len() + 256) / 8 + 1];
    let reply_len = (reply.len() * 8) as u32;
    let timeout = p.timeout.as_millis().clamp(1, u32::MAX as u128) as u32;
    let options = IP_OPTION_INFORMATION { Ttl: p.ttl.unwrap_or(128), Tos: 0, Flags: 0, OptionsSize: 0, OptionsData: null_mut() };
    let started = std::time::Instant::now();
    // SAFETY: all buffers outlive these synchronous calls and lengths match. Replies are only read
    // when the API reports at least one.
    let (status, from, ms, ttl) = unsafe {
        match p.target {
            IpAddr::V4(v4) => {
                let h = open(IcmpCreateFile())?;
                let dest = u32::from(v4).to_be();
                let n = IcmpSendEcho(
                    h.0,
                    dest,
                    data.as_ptr().cast(),
                    data.len() as u16,
                    &options,
                    reply.as_mut_ptr().cast(),
                    reply_len,
                    timeout,
                );
                if n == 0 {
                    return failure();
                }
                let r = &*reply.as_ptr().cast::<ICMP_ECHO_REPLY>();
                (r.Status, IpAddr::V4(Ipv4Addr::from(u32::from_be(r.Address))), r.RoundTripTime, Some(r.Options.Ttl))
            }
            IpAddr::V6(v6) => {
                let h = open(Icmp6CreateFile())?;
                let mut src: SOCKADDR_IN6 = std::mem::zeroed();
                src.sin6_family = AF_INET6;
                let mut dst = src;
                dst.sin6_addr.u.Byte = v6.octets();
                dst.Anonymous.sin6_scope_id = p.scope_id;
                let n = Icmp6SendEcho2(
                    h.0,
                    null_mut(),
                    None,
                    null(),
                    &src,
                    &dst,
                    data.as_ptr().cast(),
                    data.len() as u16,
                    &options,
                    reply.as_mut_ptr().cast(),
                    reply_len,
                    timeout,
                );
                if n == 0 {
                    return failure();
                }
                let r = std::ptr::read_unaligned(reply.as_ptr().cast::<ICMPV6_ECHO_REPLY_LH>());
                let words = r.Address.sin6_addr;
                let mut octets = [0u8; 16];
                for (i, w) in words.iter().enumerate() {
                    octets[i * 2..i * 2 + 2].copy_from_slice(&w.to_ne_bytes());
                }
                (r.Status, IpAddr::V6(Ipv6Addr::from(octets)), r.RoundTripTime, None)
            }
        }
    };
    // The API reports whole milliseconds. Sub-millisecond replies use the measured call time.
    let ms = if ms == 0 { (started.elapsed().as_secs_f64() * 1000.0).min(1.0) } else { f64::from(ms) };
    Ok(match status {
        IP_SUCCESS => Outcome::Reply { from, ms, ttl },
        IP_TTL_EXPIRED_TRANSIT => Outcome::TtlExpired { from, ms },
        other => describe(other, Some(from)),
    })
}

fn open(h: HANDLE) -> Result<Handle> {
    if h == INVALID_HANDLE_VALUE { Err(NetError::Io(io::Error::last_os_error())) } else { Ok(Handle(h)) }
}

fn failure() -> Result<Outcome> {
    let e = io::Error::last_os_error();
    match e.raw_os_error().map(|c| c as u32) {
        Some(c @ 11000..=11050) => Ok(describe(c, None)),
        Some(1231 | 1232) => Ok(Outcome::Unreachable { from: None, reason: "Network unreachable".into() }),
        _ => Err(e.into()),
    }
}

fn describe(status: u32, from: Option<IpAddr>) -> Outcome {
    match status {
        IP_REQ_TIMED_OUT => Outcome::Timeout,
        IP_DEST_NET_UNREACHABLE..=IP_DEST_PORT_UNREACHABLE => {
            Outcome::Unreachable { from, reason: packet::v4_unreachable((status - IP_DEST_NET_UNREACHABLE) as u8).into() }
        }
        _ => Outcome::Unreachable { from, reason: format!("Destination unreachable (code {status})") },
    }
}
