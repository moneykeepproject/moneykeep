//! MoneyKeep storage layer.
//!
//! A book is one SQLite file. All writes happen inside [`Store::write`], which wraps
//! one SQLite transaction, so a command and its audit-log entry commit together or
//! not at all.

mod migrations;

use std::path::Path;

use mc_core::{BookId, CommodityCode};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::Serialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use migrations::{MIGRATIONS, latest_version};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("{0}")]
    Core(#[from] mc_core::CoreError),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("time formatting error: {0}")]
    Time(#[from] time::error::Format),

    #[error("a file already exists at {0}")]
    AlreadyExists(String),

    #[error("book file schema v{found} is newer than this build supports (v{supported})")]
    TooNew { found: i64, supported: i64 },

    #[error("file is not a MoneyKeep book (no book record)")]
    NotABook,
}

pub type StoreResult<T> = Result<T, StoreError>;

/// Summary of the book held in a file.
#[derive(Debug, Clone, Serialize)]
pub struct BookInfo {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub created_at: String,
    pub closing_date: Option<String>,
    pub schema_version: i64,
}

/// One audit-log row.
#[derive(Debug, Clone, Serialize)]
pub struct AuditEntry {
    pub seq: i64,
    pub at: String,
    pub actor: String,
    pub command: String,
    pub args: serde_json::Value,
    pub result: serde_json::Value,
}

/// An open book file.
#[derive(Debug)]
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Create a new book file. Fails if the path already exists.
    pub fn create(path: &Path, name: &str, base_currency: &CommodityCode) -> StoreResult<Self> {
        if path.exists() {
            return Err(StoreError::AlreadyExists(path.display().to_string()));
        }
        let conn = Connection::open(path)?;
        let mut store = Self::configure(conn)?;
        store.migrate()?;
        let now = now_rfc3339()?;
        store.conn.execute(
            "INSERT INTO book (id, name, base_currency, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![BookId::new().to_string(), name, base_currency.as_str(), now],
        )?;
        Ok(store)
    }

    /// Open an existing book file, applying any pending migrations.
    pub fn open(path: &Path) -> StoreResult<Self> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let mut store = Self::configure(conn)?;
        store.migrate()?;
        store.info()?;
        Ok(store)
    }

    /// In-memory book, for tests and previews.
    pub fn in_memory(name: &str, base_currency: &CommodityCode) -> StoreResult<Self> {
        let mut store = Self::configure(Connection::open_in_memory()?)?;
        store.migrate()?;
        store.conn.execute(
            "INSERT INTO book (id, name, base_currency, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![
                BookId::new().to_string(),
                name,
                base_currency.as_str(),
                now_rfc3339()?
            ],
        )?;
        Ok(store)
    }

    fn configure(conn: Connection) -> StoreResult<Self> {
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Ok(Self { conn })
    }

    fn migrate(&mut self) -> StoreResult<()> {
        let current: i64 = self
            .conn
            .pragma_query_value(None, "user_version", |r| r.get(0))?;
        let supported = latest_version();
        if current > supported {
            return Err(StoreError::TooNew {
                found: current,
                supported,
            });
        }
        for m in MIGRATIONS.iter().filter(|m| m.version > current) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(m.sql)?;
            tx.execute(
                "INSERT INTO schema_migration (version, name, applied_at) VALUES (?1, ?2, ?3)",
                params![m.version, m.name, now_rfc3339()?],
            )?;
            tx.pragma_update(None, "user_version", m.version)?;
            tx.commit()?;
        }
        Ok(())
    }

    pub fn info(&self) -> StoreResult<BookInfo> {
        read_info(&self.conn)
    }

    pub fn get_setting(&self, module: &str, key: &str) -> StoreResult<Option<serde_json::Value>> {
        read_setting(&self.conn, module, key)
    }

    pub fn audit_entries(&self, limit: u32) -> StoreResult<Vec<AuditEntry>> {
        read_audit(&self.conn, limit)
    }

    /// Run `f` inside one SQLite transaction. Committed only if `f` returns `Ok`.
    pub fn write<T, E>(&mut self, f: impl FnOnce(&WriteTx<'_>) -> Result<T, E>) -> Result<T, E>
    where
        E: From<StoreError>,
    {
        let tx = self.conn.transaction().map_err(StoreError::from)?;
        let value = f(&WriteTx { tx: &tx })?;
        tx.commit().map_err(StoreError::from)?;
        Ok(value)
    }
}

/// Handle for writes inside [`Store::write`].
#[derive(Debug)]
pub struct WriteTx<'a> {
    tx: &'a rusqlite::Transaction<'a>,
}

impl WriteTx<'_> {
    pub fn info(&self) -> StoreResult<BookInfo> {
        read_info(self.tx)
    }

    pub fn get_setting(&self, module: &str, key: &str) -> StoreResult<Option<serde_json::Value>> {
        read_setting(self.tx, module, key)
    }

    pub fn audit_entries(&self, limit: u32) -> StoreResult<Vec<AuditEntry>> {
        read_audit(self.tx, limit)
    }

    pub fn set_setting(
        &self,
        module: &str,
        key: &str,
        value: &serde_json::Value,
        actor: &str,
    ) -> StoreResult<()> {
        self.tx.execute(
            "INSERT INTO book_setting (module, key, value_json, changed_by, changed_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (module, key) DO UPDATE SET
               value_json = excluded.value_json,
               changed_by = excluded.changed_by,
               changed_at = excluded.changed_at",
            params![
                module,
                key,
                serde_json::to_string(value)?,
                actor,
                now_rfc3339()?
            ],
        )?;
        Ok(())
    }

    pub fn append_audit(
        &self,
        actor: &str,
        command: &str,
        args: &serde_json::Value,
        result: &serde_json::Value,
    ) -> StoreResult<i64> {
        self.tx.execute(
            "INSERT INTO audit_log (at, actor, command, args_json, result_json)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                now_rfc3339()?,
                actor,
                command,
                serde_json::to_string(args)?,
                serde_json::to_string(result)?
            ],
        )?;
        Ok(self.tx.last_insert_rowid())
    }
}

fn read_info(conn: &Connection) -> StoreResult<BookInfo> {
    let schema_version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    conn.query_row(
        "SELECT id, name, base_currency, created_at, closing_date FROM book",
        [],
        |r| {
            Ok(BookInfo {
                id: r.get(0)?,
                name: r.get(1)?,
                base_currency: r.get(2)?,
                created_at: r.get(3)?,
                closing_date: r.get(4)?,
                schema_version,
            })
        },
    )
    .optional()?
    .ok_or(StoreError::NotABook)
}

fn read_setting(
    conn: &Connection,
    module: &str,
    key: &str,
) -> StoreResult<Option<serde_json::Value>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value_json FROM book_setting WHERE module = ?1 AND key = ?2",
            params![module, key],
            |r| r.get(0),
        )
        .optional()?;
    raw.map(|s| serde_json::from_str(&s).map_err(StoreError::from))
        .transpose()
}

fn read_audit(conn: &Connection, limit: u32) -> StoreResult<Vec<AuditEntry>> {
    let mut stmt = conn.prepare(
        "SELECT seq, at, actor, command, args_json, result_json
         FROM audit_log ORDER BY seq DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![limit], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (seq, at, actor, command, args, result) = row?;
        out.push(AuditEntry {
            seq,
            at,
            actor,
            command,
            args: serde_json::from_str(&args)?,
            result: serde_json::from_str(&result)?,
        });
    }
    Ok(out)
}

fn now_rfc3339() -> StoreResult<String> {
    Ok(OffsetDateTime::now_utc().format(&Rfc3339)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn usd() -> CommodityCode {
        CommodityCode::new("USD").unwrap()
    }

    #[test]
    fn create_then_open_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.moneykeep");
        Store::create(&path, "Household", &usd()).unwrap();
        let store = Store::open(&path).unwrap();
        let info = store.info().unwrap();
        assert_eq!(info.name, "Household");
        assert_eq!(info.base_currency, "USD");
        assert_eq!(info.schema_version, latest_version());
    }

    #[test]
    fn create_refuses_to_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.moneykeep");
        Store::create(&path, "A", &usd()).unwrap();
        assert!(matches!(
            Store::create(&path, "B", &usd()),
            Err(StoreError::AlreadyExists(_))
        ));
    }

    #[test]
    fn write_commits_setting_and_audit_together() {
        let mut store = Store::in_memory("T", &usd()).unwrap();
        store
            .write(|tx| -> StoreResult<()> {
                tx.set_setting("estimates", "enabled", &json!(true), "test")?;
                tx.append_audit("test", "setting.set", &json!({}), &json!(null))?;
                Ok(())
            })
            .unwrap();
        assert_eq!(
            store.get_setting("estimates", "enabled").unwrap(),
            Some(json!(true))
        );
        assert_eq!(store.audit_entries(10).unwrap().len(), 1);
    }

    #[test]
    fn failed_write_rolls_back_everything() {
        let mut store = Store::in_memory("T", &usd()).unwrap();
        let result = store.write(|tx| -> StoreResult<()> {
            tx.set_setting("estimates", "enabled", &json!(true), "test")?;
            tx.append_audit("test", "setting.set", &json!({}), &json!(null))?;
            Err(StoreError::NotABook)
        });
        assert!(result.is_err());
        assert_eq!(store.get_setting("estimates", "enabled").unwrap(), None);
        assert!(store.audit_entries(10).unwrap().is_empty());
    }

    #[test]
    fn audit_log_is_append_only() {
        let mut store = Store::in_memory("T", &usd()).unwrap();
        store
            .write(|tx| tx.append_audit("test", "x", &json!({}), &json!(null)))
            .unwrap();
        assert!(
            store
                .conn
                .execute("UPDATE audit_log SET actor = 'evil'", [])
                .is_err()
        );
        assert!(store.conn.execute("DELETE FROM audit_log", []).is_err());
    }

    #[test]
    fn rejects_newer_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.moneykeep");
        drop(Store::create(&path, "A", &usd()).unwrap());
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", 999).unwrap();
        drop(conn);
        assert!(matches!(Store::open(&path), Err(StoreError::TooNew { .. })));
    }
}
