//! One audit entry, with its copies sorted into the records they belong to.

use std::collections::BTreeMap;

use mk_store::{AuditBody, AuditHead};
use serde_json::{Map, Value};

use super::values::{list, s};
use crate::changes::Kind;

/// What a record is on the History page. The book's own properties are kept in several
/// places (a table row and settings) and are shown as one record; a dashboard is stored
/// as a setting and is shown as a dashboard, and so is a saved transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum What {
    Of(Kind),
    Book,
    Dashboard,
    SavedTxn,
}

/// A record the entry changed: what it held before and after.
#[derive(Debug, Clone)]
pub(crate) struct Rec {
    pub what: What,
    pub id: String,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

impl Rec {
    /// The record as it was left, or as it was when it was deleted.
    pub fn latest(&self) -> &Value {
        self.after
            .as_ref()
            .or(self.before.as_ref())
            .unwrap_or(&Value::Null)
    }

    pub fn change(&self) -> &'static str {
        match (&self.before, &self.after) {
            (None, _) => "added",
            (_, None) => "deleted",
            _ => "changed",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub head: AuditHead,
    pub body: AuditBody,
    pub recs: Vec<Rec>,
}

impl Entry {
    pub fn new(head: AuditHead, mut body: AuditBody) -> Entry {
        let mut recs: Vec<Rec> = Vec::new();
        let mut at: BTreeMap<(What, String), usize> = BTreeMap::new();
        for (side, copies) in [(true, body.after.take()), (false, body.before.take())] {
            let had = copies.is_some();
            for c in copies.into_iter().flat_map(into_list) {
                let Some((what, id, data)) = record(c) else {
                    body.damaged = true;
                    continue;
                };
                let i = *at.entry((what, id.clone())).or_insert_with(|| {
                    recs.push(Rec {
                        what,
                        id,
                        before: None,
                        after: None,
                    });
                    recs.len() - 1
                });
                let Some(rec) = recs.get_mut(i) else { continue };
                let slot = if side {
                    &mut rec.after
                } else {
                    &mut rec.before
                };
                match (slot.as_mut(), data) {
                    // The parts of the book come one by one.
                    (Some(Value::Object(old)), Value::Object(new)) => old.extend(new),
                    (_, data) => *slot = Some(data),
                }
            }
            // Keep a marker of what was there: `Some([])` means "changed nothing".
            if had {
                let empty = Some(Value::Array(Vec::new()));
                if side {
                    body.after = empty;
                } else {
                    body.before = empty;
                }
            }
        }
        for r in recs.iter_mut().filter(|r| r.what == What::Book) {
            // The book itself is never added or deleted, only its properties.
            r.before.get_or_insert_with(|| Value::Object(Map::new()));
            r.after.get_or_insert_with(|| Value::Object(Map::new()));
        }
        Entry { head, body, recs }
    }

    /// Copies were kept and say that nothing changed.
    pub fn changed_nothing(&self) -> bool {
        self.recs.is_empty()
            && !self.body.damaged
            && (self.body.after.is_some() || self.body.before.is_some())
    }

    pub fn of(&self, kind: Kind) -> impl Iterator<Item = &Rec> {
        self.recs.iter().filter(move |r| r.what == What::Of(kind))
    }

    pub fn find(&self, kind: Kind, id: &str) -> Option<&Value> {
        self.of(kind).find(|r| r.id == id).map(Rec::latest)
    }

    /// The person or company of the entry is a vendor and nothing else.
    pub fn only_vendor(&self) -> bool {
        let party = self.of(Kind::Party).next().map(Rec::latest);
        let roles = match party {
            Some(p) => list(p, "roles"),
            None => list(&self.body.args, "roles"),
        };
        !roles.is_empty() && roles.iter().all(|r| r.as_str() == Some("vendor"))
    }

    /// The schedule of the entry is a recurring invoice.
    pub fn recurring_invoice(&self) -> bool {
        let creates = self
            .of(Kind::Schedule)
            .next()
            .map(|r| s(r.latest(), "creates"));
        creates.unwrap_or_else(|| s(&self.body.args, "creates")) == "invoice"
    }

    pub fn recurring_bill(&self) -> bool {
        let kind = self
            .of(Kind::Subscription)
            .next()
            .map(|r| s(r.latest(), "kind"));
        kind.unwrap_or_else(|| s(&self.body.args, "kind")) == "bill"
    }
}

fn into_list(v: Value) -> Vec<Value> {
    match v {
        Value::Array(v) => v,
        Value::Null => Vec::new(),
        // Not a list of copies: reported as damaged by `record`.
        other => vec![other],
    }
}

/// Read one copy: what it is, its id, and its own data (without the store's wrapping).
pub(crate) fn record(copy: Value) -> Option<(What, String, Value)> {
    let Value::Object(mut o) = copy else {
        return None;
    };
    let kind: Kind = serde_json::from_value(o.remove("kind")?).ok()?;
    let id = o.remove("id")?.as_str()?.to_owned();
    let mut data = o.remove("data")?;
    if kind.doc_table().is_some() {
        data = data.get_mut("json").map(Value::take)?;
    }
    if !data.is_object() {
        return None;
    }
    let one = |key: &str, value: Value| {
        let mut m = Map::new();
        m.insert(key.to_owned(), value);
        Value::Object(m)
    };
    Some(match kind {
        Kind::Book | Kind::BookName => (What::Book, "book".into(), data),
        Kind::Setting => {
            let value = data.get_mut("value").map(Value::take)?;
            let key = id.split_once('/').map_or(id.as_str(), |(_, k)| k);
            if let Some(name) = key.strip_prefix("book.")
                && crate::module_settings::def(key).is_none()
            {
                (What::Book, "book".into(), one(name, value))
            } else if key.starts_with("dashboard.") && value.is_object() {
                (What::Dashboard, id, value)
            } else if key.starts_with(crate::saved_txns::PREFIX) && value.is_object() {
                (What::SavedTxn, id, value)
            } else {
                (What::Of(Kind::Setting), id, one("value", value))
            }
        }
        k => (What::Of(k), id, data),
    })
}
