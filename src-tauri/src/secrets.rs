//! Credential storage. Secrets live only in the operating system credential manager (macOS
//! Keychain, Windows Credential Manager, Linux Secret Service), never in SQLite, exports or logs.

use crate::error::{AppError, ErrorKind, Result};
use std::{collections::HashMap, sync::Mutex};
use zeroize::Zeroizing;

pub type Secret = Zeroizing<String>;

const SERVICE: &str = "app.techwithbaku.bakunet";

/// Calls may block on the OS, so async code goes through `spawn_blocking`.
pub trait SecretStore: Send + Sync {
    fn get(&self, id: &str) -> Result<Option<Secret>>;
    fn set(&self, id: &str, value: &str) -> Result<()>;
    fn delete(&self, id: &str) -> Result<()>;
}

pub struct KeyringStore;

fn keyring_err(e: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorKind::Credentials, format!("The system credential store is unavailable: {e}"))
}

fn entry(id: &str) -> Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, id).map_err(keyring_err)
}

impl SecretStore for KeyringStore {
    fn get(&self, id: &str) -> Result<Option<Secret>> {
        match entry(id)?.get_password() {
            Ok(p) => Ok(Some(Zeroizing::new(p))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(keyring_err(e)),
        }
    }
    fn set(&self, id: &str, value: &str) -> Result<()> {
        entry(id)?.set_password(value).map_err(keyring_err)
    }
    fn delete(&self, id: &str) -> Result<()> {
        match entry(id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(keyring_err(e)),
        }
    }
}

/// In-memory store for tests.
#[derive(Default)]
pub struct MemoryStore(Mutex<HashMap<String, Secret>>);

impl SecretStore for MemoryStore {
    fn get(&self, id: &str) -> Result<Option<Secret>> {
        Ok(self.0.lock().unwrap().get(id).cloned())
    }
    fn set(&self, id: &str, value: &str) -> Result<()> {
        self.0.lock().unwrap().insert(id.into(), Zeroizing::new(value.into()));
        Ok(())
    }
    fn delete(&self, id: &str) -> Result<()> {
        self.0.lock().unwrap().remove(id);
        Ok(())
    }
}
