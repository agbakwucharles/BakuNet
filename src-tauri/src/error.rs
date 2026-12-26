use bakunet_netcore::NetError;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Validation,
    NotFound,
    Conflict,
    Network,
    Timeout,
    Permission,
    Unsupported,
    Cancelled,
    Database,
    Credentials,
    Auth,
    Io,
    Internal,
}

/// The one error type that crosses the IPC boundary. Messages must never contain secrets.
#[derive(Debug, Clone, Serialize, thiserror::Error)]
#[error("{message}")]
pub struct AppError {
    pub kind: ErrorKind,
    pub message: String,
}

pub type Result<T, E = AppError> = std::result::Result<T, E>;

impl AppError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }
    pub fn validation(m: impl Into<String>) -> Self {
        Self::new(ErrorKind::Validation, m)
    }
    pub fn not_found(m: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotFound, m)
    }
    pub fn network(m: impl Into<String>) -> Self {
        Self::new(ErrorKind::Network, m)
    }
    pub fn internal(m: impl Into<String>) -> Self {
        Self::new(ErrorKind::Internal, m)
    }
    pub fn cancelled() -> Self {
        Self::new(ErrorKind::Cancelled, "Cancelled")
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        match &e {
            rusqlite::Error::QueryReturnedNoRows => Self::not_found("Record not found"),
            rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation => {
                Self::new(ErrorKind::Conflict, "That conflicts with an existing record")
            }
            _ => Self::new(ErrorKind::Database, format!("Database error: {e}")),
        }
    }
}

impl From<NetError> for AppError {
    fn from(e: NetError) -> Self {
        let kind = match &e {
            NetError::Invalid(_) => ErrorKind::Validation,
            NetError::Permission(_) => ErrorKind::Permission,
            NetError::Unsupported(_) => ErrorKind::Unsupported,
            NetError::Timeout => ErrorKind::Timeout,
            NetError::Cancelled => ErrorKind::Cancelled,
            _ => ErrorKind::Network,
        };
        Self::new(kind, e.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        Self::new(if e.kind() == std::io::ErrorKind::PermissionDenied { ErrorKind::Permission } else { ErrorKind::Io }, e.to_string())
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        Self::validation(format!("Invalid data: {e}"))
    }
}
