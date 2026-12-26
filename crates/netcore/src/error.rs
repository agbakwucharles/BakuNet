use std::io;

#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Permission(String),
    #[error("{0}")]
    Unsupported(String),
    #[error("{0}")]
    Unreachable(String),
    #[error("Timed out")]
    Timeout,
    #[error("Cancelled")]
    Cancelled,
    #[error("{0}")]
    Dns(String),
    #[error("{0}")]
    Io(#[from] io::Error),
}

pub type Result<T, E = NetError> = std::result::Result<T, E>;
