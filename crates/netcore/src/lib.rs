//! Network primitives for BakuNet.
//!
//! Everything here runs with standard user privileges. Nothing in this crate stores data, talks to
//! the UI or decides *what* may be scanned beyond the limits in [`scope`].

pub mod dns;
pub mod error;
pub mod icmp;
pub mod iface;
pub mod mdns;
pub mod neighbors;
pub mod oui;
pub mod ports;
pub mod rate;
pub mod scope;
pub mod ssdp;
pub mod tcp;
pub mod trace;

use critical_section as _;

pub use error::{NetError, Result};
pub use tokio_util::sync::CancellationToken;
