//! Names of the records an entry points at (history-page.md, "Names"): the entry's own
//! copy first, then the book as it is now, then the log for a record that is gone.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use mk_core::text::clean;
use serde_json::Value;

use super::entry::{Entry, What, record};
use super::values::{list, mask_numbers, s};
use crate::accounts::Chart;
use crate::changes::Kind;
use crate::{CommandResult, Ctx};

/// Shown when a record's name is nowhere to be found.
pub(crate) const GONE: &str = "(no longer in the book)";

type Id = (Kind, String);

pub(crate) struct Names<'a, 'b> {
    ctx: &'a Ctx<'b>,
    /// The book's currency.
    pub currency: String,
    book: String,
    chart: Chart,
    /// How many accounts have each own name.
    own_names: HashMap<String, usize>,
    /// Records of the book, as read (`None`: not in the book now).
    now: RefCell<BTreeMap<Id, Option<Rc<Value>>>>,
    /// Records that are gone, as they were when they were deleted.
    gone: RefCell<BTreeMap<Id, Rc<Value>>>,
    missing: RefCell<BTreeSet<Id>>,
    searched: Cell<bool>,
    /// A name came from the book as it is now, or from the log.
    pub used_now: Cell<bool>,
}

impl<'a, 'b> Names<'a, 'b> {
    pub fn load(ctx: &'a Ctx<'b>) -> CommandResult<Self> {
        let chart = Chart::load(ctx)?;
        let mut own_names: HashMap<String, usize> = HashMap::new();
        for a in &chart.accounts {
            *own_names.entry(a.name.to_lowercase()).or_default() += 1;
        }
        let info = ctx.tx.info()?;
        Ok(Names {
            ctx,
            currency: info.base_currency,
            book: info.name,
            chart,
            own_names,
            now: RefCell::default(),
            gone: RefCell::default(),
            missing: RefCell::default(),
            searched: Cell::new(false),
            used_now: Cell::new(false),
        })
    }

    pub fn book_name(&self) -> &str {
        &self.book
    }

    pub fn of<'e>(&'e self, entry: &'e Entry) -> Look<'e, 'a, 'b> {
        Look { names: self, entry }
    }

    /// Whether a name was missing and the log hasn't been looked through yet; looks
    /// through it once. After `true`, what was rendered should be rendered again.
    pub fn search_the_log(&self) -> CommandResult<bool> {
        if self.missing.borrow().is_empty() || self.searched.replace(true) {
            return Ok(false);
        }
        let mut wanted = self.missing.take();
        let mut gone = self.gone.borrow_mut();
        let any_account = wanted.iter().any(|(k, _)| *k == Kind::Account);
        self.ctx.tx.audit_walk_before(|text| {
            // An account's full name needs its parents too, and those were deleted after
            // it, so accounts are kept as they come.
            let accounts = any_account && text.contains("\"kind\":\"account\"");
            if !accounts && !wanted.iter().any(|(_, id)| text.contains(id.as_str())) {
                return true;
            }
            let Ok(Value::Array(copies)) = serde_json::from_str::<Value>(text) else {
                return true;
            };
            for (what, id, data) in copies.into_iter().filter_map(record) {
                let What::Of(kind) = what else { continue };
                let key = (kind, id);
                if (kind == Kind::Account && any_account) || wanted.contains(&key) {
                    wanted.remove(&key);
                    gone.entry(key).or_insert_with(|| Rc::new(data));
                }
            }
            !wanted.is_empty()
        })?;
        Ok(true)
    }

    fn in_book(&self, kind: Kind, id: &str) -> Option<Rc<Value>> {
        let key = (kind, id.to_owned());
        if let Some(v) = self.now.borrow().get(&key) {
            return v.clone();
        }
        let v = self.read(kind, id).map(Rc::new);
        self.now.borrow_mut().insert(key, v.clone());
        v
    }

    fn read(&self, kind: Kind, id: &str) -> Option<Value> {
        match kind {
            Kind::Account => {
                let a = self.chart.get(id.parse().ok()?)?;
                serde_json::to_value(a).ok()
            }
            Kind::Transaction => {
                let t = self.ctx.tx.transaction(id.parse().ok()?).ok()??;
                serde_json::to_value(t).ok()
            }
            k => Some(self.ctx.tx.get_doc(k.doc_table()?, id).ok()??.json),
        }
    }

    /// Whether the record is in the book now.
    pub fn exists(&self, kind: Kind, id: &str) -> bool {
        self.in_book(kind, id).is_some()
    }

    /// The account whose register shows a transaction that is in the book now: its
    /// first bank, cash or card account, else its first account.
    pub fn register_of(&self, txn: &str) -> Option<String> {
        let t = self.in_book(Kind::Transaction, txn)?;
        let ids: Vec<&str> = list(&t, "splits").iter().map(|x| s(x, "account")).collect();
        let money = |id: &&&str| {
            self.in_book(Kind::Account, id)
                .is_some_and(|a| matches!(s(&a, "subtype"), "bank" | "cash" | "credit-card"))
        };
        let id = ids.iter().find(money).or_else(|| ids.first())?;
        Some((*id).to_owned())
    }
}

/// The names as one entry sees them.
#[derive(Clone, Copy)]
pub(crate) struct Look<'e, 'a, 'b> {
    pub names: &'e Names<'a, 'b>,
    pub entry: &'e Entry,
}

impl Look<'_, '_, '_> {
    pub fn currency(&self) -> &str {
        &self.names.currency
    }

    /// A record's data; the flag says that it is not the entry's own copy.
    fn find(&self, kind: Kind, id: &str) -> Option<(Rc<Value>, bool)> {
        if let Some(v) = self.entry.find(kind, id) {
            return Some((Rc::new(v.clone()), false));
        }
        if let Some(v) = self.names.in_book(kind, id) {
            return Some((v, true));
        }
        let key = (kind, id.to_owned());
        if let Some(v) = self.names.gone.borrow().get(&key) {
            return Some((v.clone(), true));
        }
        if !self.names.searched.get() {
            self.names.missing.borrow_mut().insert(key);
        }
        None
    }

    /// The record as the entry sees it (its own copy, the book's, or the log's).
    pub fn data(&self, kind: Kind, id: &str) -> Option<Rc<Value>> {
        self.find(kind, id).map(|(v, _)| v)
    }

    /// The record's name.
    pub fn name(&self, kind: Kind, id: &str) -> String {
        if id.is_empty() {
            return String::new();
        }
        if kind == Kind::Account {
            return self.account_full(id);
        }
        self.found(kind, id, |v| name_in(kind, v))
    }

    fn found(&self, kind: Kind, id: &str, name: impl Fn(&Value) -> String) -> String {
        match self.find(kind, id) {
            Some((v, now)) => {
                if now {
                    self.names.used_now.set(true);
                }
                name(&v)
            }
            None => GONE.to_owned(),
        }
    }

    /// An account's own name, or its full name when another account has the same own
    /// name.
    pub fn account(&self, id: &str) -> String {
        if id.is_empty() {
            return String::new();
        }
        let own = self.found(Kind::Account, id, |v| s(v, "name").to_owned());
        let others = self
            .names
            .own_names
            .get(&own.to_lowercase())
            .copied()
            .unwrap_or_default();
        let itself = usize::from(
            self.names
                .in_book(Kind::Account, id)
                .is_some_and(|v| s(&v, "name").eq_ignore_ascii_case(&own)),
        );
        if others > itself {
            self.account_full(id)
        } else {
            clean(&own, 200).text
        }
    }

    pub fn account_full(&self, id: &str) -> String {
        let mut parts: Vec<String> = Vec::new();
        let mut next = id.to_owned();
        // A chart is a few levels deep; the limit only guards against a loop.
        while !next.is_empty() && parts.len() < 64 {
            match self.find(Kind::Account, &next) {
                Some((v, now)) => {
                    if now {
                        self.names.used_now.set(true);
                    }
                    parts.push(s(&v, "name").to_owned());
                    s(&v, "parent").clone_into(&mut next);
                }
                None if parts.is_empty() => return GONE.to_owned(),
                None => break,
            }
        }
        parts.reverse();
        clean(&parts.join(":"), 500).text
    }
}

/// The name a record of this kind goes by.
pub(crate) fn name_in(kind: Kind, v: &Value) -> String {
    let first = |keys: &[&str]| {
        keys.iter()
            .map(|k| s(v, k))
            .find(|t| !t.trim().is_empty())
            .unwrap_or_default()
            .to_owned()
    };
    let name = match kind {
        Kind::Transaction => {
            let t = first(&["payee", "memo"]);
            if t.is_empty() { "No payee".into() } else { t }
        }
        Kind::Security => first(&["symbol", "name"]),
        Kind::SalesDoc | Kind::BillDoc => {
            let t = first(&["number"]);
            if t.is_empty() { "No number".into() } else { t }
        }
        Kind::Expense => {
            let t = first(&["merchant", "purpose"]);
            if t.is_empty() {
                "No merchant".into()
            } else {
                t
            }
        }
        Kind::Receipt => first(&["file_name"]),
        Kind::Connection => mask_numbers(&first(&["label"])),
        Kind::AccountLink => mask_numbers(&first(&["name"])),
        Kind::ImportBatch => first(&["source"]),
        Kind::Definition => first(&["name", "file_name"]),
        Kind::MileageRate => crate::mileage::kind_label(s(v, "kind")).to_owned(),
        Kind::Trip => {
            let round = v.get("round_trip").and_then(Value::as_bool) == Some(true);
            let route =
                crate::mileage::route_of(Some(s(v, "from_place")), Some(s(v, "to_place")), round);
            if route.is_empty() {
                first(&["purpose"])
            } else {
                route
            }
        }
        _ => first(&["name", "display"]),
    };
    clean(&name, 500).text
}
