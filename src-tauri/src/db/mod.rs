//! SQLite persistence with versioned migrations. Credentials are never written here.

pub mod devices;
pub mod history;
pub mod monitors;
pub mod topology;

use crate::{
    error::{AppError, ErrorKind, Result},
    settings::Settings,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

/// Marks a file as a BakuNet database ("BKNT"), so restore can refuse anything else.
const APP_ID: i32 = 0x424b_4e54;

/// Append only: never edit a migration that has shipped.
const MIGRATIONS: &[&str] = &[include_str!("001_initial.sql")];

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
    path: Option<PathBuf>,
}

pub fn migrate(conn: &mut Connection) -> Result<()> {
    let version = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    if version > MIGRATIONS.len() {
        return Err(AppError::new(ErrorKind::Database, "This database was created by a newer version of BakuNet"));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    conn.pragma_update(None, "application_id", APP_ID)?;
    Ok(())
}

fn configure(conn: &Connection) -> Result<()> {
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(())
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let mut conn = Connection::open(path)?;
        #[cfg(unix)]
        {
            // The inventory of someone's network is private to their account.
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }
        configure(&conn)?;
        migrate(&mut conn)?;
        Ok(Self { conn: Arc::new(Mutex::new(conn)), path: Some(path.into()) })
    }

    pub fn memory() -> Result<Self> {
        let mut conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", true)?;
        migrate(&mut conn)?;
        Ok(Self { conn: Arc::new(Mutex::new(conn)), path: None })
    }

    pub fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Run in one transaction on a blocking thread, so disk stalls never reach the UI.
    pub async fn run<T: Send + 'static>(&self, f: impl FnOnce(&Connection) -> Result<T> + Send + 'static) -> Result<T> {
        let db = self.clone();
        tokio::task::spawn_blocking(move || db.with(f)).await.map_err(|e| AppError::internal(format!("Database task failed: {e}")))?
    }

    /// Blocking form of [`Db::run`].
    pub fn with<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    pub fn size_bytes(&self) -> u64 {
        let Some(p) = &self.path else { return 0 };
        ["", "-wal"].iter().filter_map(|s| std::fs::metadata(format!("{}{s}", p.display())).ok()).map(|m| m.len()).sum()
    }

    pub fn backup_to(&self, dest: &Path) -> Result<()> {
        // VACUUM INTO refuses to overwrite. The save dialog already asked, so write aside and move.
        let tmp = dest.with_extension("bakunet-tmp");
        let _ = std::fs::remove_file(&tmp);
        self.lock().execute("VACUUM INTO ?1", [tmp.to_string_lossy()])?;
        std::fs::rename(&tmp, dest)?;
        Ok(())
    }

    /// Replace the live contents with a backup after checking it is an intact BakuNet database.
    pub fn restore_from(&self, src: &Path) -> Result<()> {
        let bad = |m: &str| AppError::validation(m.to_string());
        let source = Connection::open_with_flags(src, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let app_id: i32 = source.query_row("PRAGMA application_id", [], |r| r.get(0)).map_err(|_| bad("That file is not a database"))?;
        if app_id != APP_ID {
            return Err(bad("That file is not a BakuNet backup"));
        }
        let version: i64 = source.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version as usize > MIGRATIONS.len() {
            return Err(bad("That backup was made by a newer version of BakuNet"));
        }
        let check: String = source.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if check != "ok" {
            return Err(bad("That backup is damaged"));
        }
        let mut conn = self.lock();
        rusqlite::backup::Backup::new(&source, &mut conn)?.run_to_completion(500, std::time::Duration::ZERO, None)?;
        migrate(&mut conn)
    }
}

pub fn load_settings(c: &Connection) -> Result<Settings> {
    let text: Option<String> = c.query_row("SELECT value FROM settings WHERE key='app'", [], |r| r.get(0)).optional()?;
    Ok(text.and_then(|t| serde_json::from_str::<Settings>(&t).ok()).unwrap_or_default().sanitized())
}

pub fn save_settings(c: &Connection, s: &Settings) -> Result<()> {
    set_value(c, "app", &serde_json::to_string(s)?)
}

pub fn get_value(c: &Connection, key: &str) -> Result<Option<String>> {
    Ok(c.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0)).optional()?)
}

pub fn set_value(c: &Connection, key: &str, value: &str) -> Result<()> {
    c.execute("INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, value])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_once_and_rejects_newer_files() {
        let mut c = Connection::open_in_memory().unwrap();
        migrate(&mut c).unwrap();
        migrate(&mut c).unwrap();
        c.pragma_update(None, "user_version", 999).unwrap();
        assert!(migrate(&mut c).unwrap_err().message.contains("newer version"));
    }

    #[test]
    fn failed_work_rolls_back() {
        let db = Db::memory().unwrap();
        let r: Result<()> = db.with(|c| {
            set_value(c, "k", "v")?;
            Err(AppError::internal("boom"))
        });
        assert!(r.is_err());
        assert_eq!(db.with(|c| get_value(c, "k")).unwrap(), None);
    }

    #[test]
    fn backup_and_restore_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("a.sqlite")).unwrap();
        db.with(|c| set_value(c, "k", "before")).unwrap();
        let backup = dir.path().join("b.sqlite");
        db.backup_to(&backup).unwrap();
        db.backup_to(&backup).unwrap();
        db.with(|c| set_value(c, "k", "after")).unwrap();
        db.restore_from(&backup).unwrap();
        assert_eq!(db.with(|c| get_value(c, "k")).unwrap().as_deref(), Some("before"));
        assert!(db.size_bytes() > 0);

        let other = dir.path().join("other.sqlite");
        Connection::open(&other).unwrap().execute_batch("CREATE TABLE t(x)").unwrap();
        assert!(db.restore_from(&other).unwrap_err().message.contains("not a BakuNet backup"));
        let junk = dir.path().join("junk");
        std::fs::write(&junk, "hello, this is not a database at all").unwrap();
        assert!(db.restore_from(&junk).is_err());
        assert_eq!(db.with(|c| get_value(c, "k")).unwrap().as_deref(), Some("before"));
    }

    #[test]
    fn settings_survive_corruption() {
        let db = Db::memory().unwrap();
        db.with(|c| set_value(c, "app", "{broken")).unwrap();
        assert_eq!(db.with(load_settings).unwrap(), Settings::default().sanitized());
    }
}
