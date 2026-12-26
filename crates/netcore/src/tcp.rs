//! TCP reachability by completing a normal connection and closing it. No data is sent.

use serde::Serialize;
use std::{
    io::ErrorKind,
    net::SocketAddr,
    time::{Duration, Instant},
};
use tokio::net::TcpStream;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Connect {
    Open {
        ms: f64,
    },
    /// The host answered and refused the connection, so the host itself is reachable.
    Closed {
        ms: f64,
    },
    /// No conclusive answer: a firewall may be dropping packets, or the host may be off.
    Indeterminate {
        reason: String,
    },
}

impl Connect {
    /// Whether the exchange proves that a host exists at the address.
    pub fn host_answered(&self) -> bool {
        !matches!(self, Self::Indeterminate { .. })
    }
}

pub async fn connect(addr: SocketAddr, timeout: Duration) -> Connect {
    let started = Instant::now();
    let result = tokio::time::timeout(timeout, TcpStream::connect(addr)).await;
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    match result {
        Ok(Ok(_)) => Connect::Open { ms },
        Ok(Err(e)) if e.kind() == ErrorKind::ConnectionRefused => Connect::Closed { ms },
        Ok(Err(e)) => Connect::Indeterminate {
            reason: match e.kind() {
                ErrorKind::HostUnreachable => "No route to host".into(),
                ErrorKind::NetworkUnreachable => "Network unreachable".into(),
                ErrorKind::PermissionDenied => "Blocked by this computer's firewall or privacy settings".into(),
                ErrorKind::TimedOut => "No response".into(),
                _ => e.to_string(),
            },
        },
        Err(_) => Connect::Indeterminate { reason: format!("No response within {} ms", timeout.as_millis()) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn open_and_closed_ports() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        assert!(matches!(connect(addr, Duration::from_secs(2)).await, Connect::Open { .. }));
        drop(l);
        let c = connect(addr, Duration::from_secs(3)).await;
        assert!(matches!(c, Connect::Closed { .. }), "{c:?}");
        assert!(c.host_answered());
    }
}
