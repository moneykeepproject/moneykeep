//! Light readers of the audit log for the History page (history-page.md): the page
//! reads entries without their record copies, one unreadable entry never fails the
//! others, and the copies are looked through at most once for the names of records
//! that are gone.

use rusqlite::{OptionalExtension, Row, params};
use serde_json::Value;

use crate::{StoreResult, WriteTx};

/// An audit entry without its arguments, result and copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditHead {
    pub seq: i64,
    pub at: String,
    pub actor: String,
    pub command: String,
    pub undoes: Option<i64>,
    pub redoes: Option<i64>,
}

/// The JSON parts of an audit entry. A part that can't be read is null (arguments and
/// result) or `None` (copies).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AuditBody {
    pub args: Value,
    pub result: Value,
    pub before: Option<Value>,
    pub after: Option<Value>,
    /// A stored copy exists but can't be read.
    pub damaged: bool,
}

const HEAD: &str = "SELECT a.seq, a.at, a.actor, a.command, a.undoes, a.redoes FROM audit_log a";

fn head(r: &Row<'_>) -> rusqlite::Result<AuditHead> {
    Ok(AuditHead {
        seq: r.get(0)?,
        at: r.get(1)?,
        actor: r.get(2)?,
        command: r.get(3)?,
        undoes: r.get(4)?,
        redoes: r.get(5)?,
    })
}

/// A text column, or `None` when it is null or isn't text.
fn text(r: &Row<'_>, i: usize) -> Option<String> {
    r.get::<_, Option<String>>(i).ok().flatten()
}

impl WriteTx<'_> {
    /// Audit entries older than `before` (all when `None`), newest first, at most
    /// `limit`, optionally only those whose actor starts with `actor_prefix`.
    pub fn audit_heads(
        &self,
        before: Option<i64>,
        actor_prefix: Option<&str>,
        limit: u32,
    ) -> StoreResult<Vec<AuditHead>> {
        let mut stmt = self.tx.prepare(&format!(
            "{HEAD} WHERE a.seq < ?1 AND substr(a.actor, 1, length(?2)) = ?2
             ORDER BY a.seq DESC LIMIT ?3"
        ))?;
        let rows = stmt.query_map(
            params![
                before.unwrap_or(i64::MAX),
                actor_prefix.unwrap_or_default(),
                limit
            ],
            head,
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn audit_head(&self, seq: i64) -> StoreResult<Option<AuditHead>> {
        Ok(self
            .tx
            .query_row(&format!("{HEAD} WHERE a.seq = ?1"), params![seq], head)
            .optional()?)
    }

    /// When an entry was undone, when it is undone now. A redo puts it back, and an undo
    /// of that redo takes it away again.
    pub fn audit_undone_at(&self, seq: i64) -> StoreResult<Option<String>> {
        let mut seq = seq;
        loop {
            let undo: Option<(i64, String)> = self
                .tx
                .query_row(
                    "SELECT seq, at FROM audit_log WHERE undoes = ?1 ORDER BY seq DESC LIMIT 1",
                    params![seq],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((undo, at)) = undo else {
                return Ok(None);
            };
            // `redoes` has no index, but a redo is always written after its undo.
            let redo: Option<i64> = self
                .tx
                .query_row(
                    "SELECT max(seq) FROM audit_log WHERE seq > ?1 AND redoes = ?1",
                    params![undo],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            match redo {
                // Later than the entry it follows, so this ends.
                Some(redo) => seq = redo,
                None => return Ok(Some(at)),
            }
        }
    }

    /// The arguments and result of an entry, with its copies when `copies` is set.
    pub fn audit_body(&self, seq: i64, copies: bool) -> StoreResult<AuditBody> {
        let sql = if copies {
            "SELECT args_json, result_json, before_json, after_json FROM audit_log WHERE seq = ?1"
        } else {
            "SELECT args_json, result_json, NULL, NULL FROM audit_log WHERE seq = ?1"
        };
        let row = self
            .tx
            .query_row(sql, params![seq], |r| {
                Ok((text(r, 0), text(r, 1), text(r, 2), text(r, 3)))
            })
            .optional()?;
        let Some((args, result, before, after)) = row else {
            return Ok(AuditBody::default());
        };
        let read = |s: &Option<String>| s.as_ref().and_then(|s| serde_json::from_str(s).ok());
        let mut out = AuditBody {
            args: read(&args).unwrap_or_default(),
            result: read(&result).unwrap_or_default(),
            before: read(&before),
            after: read(&after),
            damaged: false,
        };
        out.damaged =
            (before.is_some() && out.before.is_none()) || (after.is_some() && out.after.is_none());
        Ok(out)
    }

    /// Walk the copies made before each change, newest first, as stored text, until
    /// `visit` returns false.
    pub fn audit_walk_before(&self, mut visit: impl FnMut(&str) -> bool) -> StoreResult<()> {
        let mut stmt = self.tx.prepare(
            "SELECT before_json FROM audit_log WHERE before_json IS NOT NULL ORDER BY seq DESC",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            if let Ok(s) = r.get_ref(0)?.as_str()
                && !visit(s)
            {
                break;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use mk_core::CommodityCode;

    use super::*;
    use crate::{Store, StoreError};

    fn store() -> Store {
        let mut s = Store::in_memory("Test", &CommodityCode::new("USD").unwrap()).unwrap();
        s.write(|tx| -> Result<(), StoreError> {
            let rows = [
                ("app", "a", "{}", Some("[1]"), None, None),
                ("mcp:x", "b", "{not json", Some("[broken"), None, None),
                // Undone, done again, and undone again.
                ("app", "history.undo", "{}", None, Some(1), None),
                ("app", "history.redo", "{}", None, None, Some(3)),
                ("app", "history.undo", "{}", None, Some(4), None),
            ];
            for (actor, command, args, before, undoes, redoes) in rows {
                tx.tx.execute(
                    "INSERT INTO audit_log (at, actor, command, args_json, result_json, before_json, undoes, redoes)
                     VALUES (strftime('%Y-%m-%d'), ?1, ?2, ?3, '{}', ?4, ?5, ?6)",
                    params![actor, command, args, before, undoes, redoes],
                )?;
            }
            Ok(())
        })
        .unwrap();
        s
    }

    #[test]
    fn one_damaged_entry_doesnt_fail_the_others() {
        store()
            .write(|tx| -> Result<(), StoreError> {
                let all = tx.audit_heads(None, None, 10)?;
                assert_eq!(all.len(), 5);
                assert_eq!(all[4].seq, 1);
                let bad = tx.audit_body(2, true)?;
                assert!(bad.damaged && bad.before.is_none() && bad.args.is_null());
                let good = tx.audit_body(1, true)?;
                assert!(!good.damaged && good.before.is_some());
                assert!(tx.audit_body(1, false)?.before.is_none());
                assert_eq!(tx.audit_heads(None, Some("mcp:"), 10)?.len(), 1);
                assert_eq!(tx.audit_heads(Some(3), None, 10)?.len(), 2);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn undone_follows_a_redo_and_its_undo() {
        store()
            .write(|tx| -> Result<(), StoreError> {
                assert!(tx.audit_undone_at(1)?.is_some());
                assert!(tx.audit_undone_at(4)?.is_some());
                assert!(tx.audit_undone_at(2)?.is_none());
                assert!(tx.audit_undone_at(5)?.is_none());
                Ok(())
            })
            .unwrap();
    }
}
