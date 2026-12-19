//! What waits for review (connectivity.md revision 6): staged batches as classifying
//! them now gives them, counted once per transaction from the books as they are.

use std::collections::HashSet;

use mk_core::{AccountId, Date};
use mk_store::DocTable;
use serde_json::{Value, json};

use crate::accounts::Chart;
use crate::connect::ConnDoc;
use crate::import::{BatchDoc, Class, Link, RowAction, RowDoc, Shared};
use crate::inv_import::InvRowDoc;
use crate::{CommandError, CommandResult, Ctx};

/// A batch with its rows.
pub(crate) struct Live {
    pub batch: BatchDoc,
    pub rows: Vec<RowDoc>,
    pub inv: Vec<InvRowDoc>,
    /// Bank and investment rows the batch holds.
    pub total: (usize, usize),
}

/// A row that waits for review.
pub(crate) struct Waiting {
    pub account: AccountId,
    pub date: Date,
    pub fingerprint: String,
}

/// A batch as its rows are stored.
pub(crate) fn stored(ctx: &Ctx<'_>, batch: &BatchDoc) -> CommandResult<Live> {
    let rows = crate::import::load_rows(ctx, &batch.id)?;
    let inv = crate::inv_import::load_rows(ctx, &batch.id)?;
    Ok(Live {
        batch: batch.clone(),
        total: (rows.len(), inv.len()),
        rows,
        inv,
    })
}

/// A staged batch as classifying it now would give it; nothing is saved.
pub(crate) fn live(ctx: &Ctx<'_>, batch: &BatchDoc, shared: &Shared) -> CommandResult<Live> {
    let mut batch = batch.clone();
    let rows = crate::import::classified(ctx, &batch, shared)?;
    let inv = crate::inv_import::classified(ctx, &mut batch, shared)?;
    Ok(Live {
        batch,
        total: (rows.len(), inv.len()),
        rows,
        inv,
    })
}

impl Live {
    fn account(&self, section: usize) -> Option<AccountId> {
        self.batch.sections.get(section).and_then(|s| s.account)
    }

    /// New rows the user has not skipped, each fingerprint once.
    pub(crate) fn waiting(&self) -> Vec<Waiting> {
        let bank = self
            .rows
            .iter()
            .filter(|r| r.class == Class::New && r.action != RowAction::Skip)
            .map(|r| (r.section, r.raw.date, &r.fingerprint));
        let inv = self
            .inv
            .iter()
            .filter(|r| r.class == "new" && r.action != "skip")
            .map(|r| (r.section, r.row.date, &r.fingerprint));
        bank.chain(inv)
            .filter_map(|(section, date, fp)| {
                Some(Waiting {
                    account: self.account(section)?,
                    date,
                    fingerprint: fp.clone()?,
                })
            })
            .collect()
    }

    /// Leave out new and matching rows whose fingerprint is already in the books.
    pub(crate) fn drop_recorded(&mut self, ctx: &Ctx<'_>) -> CommandResult<()> {
        let chart = Chart::load(ctx)?;
        let mut rows = Vec::new();
        for r in std::mem::take(&mut self.rows) {
            let recorded = match (self.account(r.section), &r.fingerprint) {
                (Some(a), Some(fp)) if matches!(r.class, Class::New | Class::Match) => {
                    ctx.tx.fingerprint_exists(a, fp)?
                }
                _ => false,
            };
            if !recorded {
                rows.push(r);
            }
        }
        self.rows = rows;
        let mut inv = Vec::new();
        for r in std::mem::take(&mut self.inv) {
            let recorded = match (self.account(r.section), &r.fingerprint) {
                (Some(a), Some(fp)) if matches!(r.class.as_str(), "new" | "match") => {
                    crate::inv_import::fingerprint_txn(ctx, &chart, a, fp)?.is_some()
                }
                _ => false,
            };
            if !recorded {
                inv.push(r);
            }
        }
        self.inv = inv;
        Ok(())
    }

    /// Whether nothing in the batch is left for the user: no row waits, needs review,
    /// needs an account, matches a transaction or corrects one.
    fn finished(&self) -> bool {
        self.waiting().is_empty()
            && self.rows.iter().all(|r| {
                !r.needs_review
                    && r.class != Class::Pending
                    && (r.class == Class::Duplicate || r.action == RowAction::Skip)
            })
            && self
                .inv
                .iter()
                .all(|r| !r.needs_review && r.class != "pending" && r.action == "skip")
    }
}

/// Staged batches, oldest first.
fn staged(ctx: &Ctx<'_>) -> CommandResult<Vec<BatchDoc>> {
    Ok(ctx
        .tx
        .docs(DocTable::ImportBatch, None)?
        .into_iter()
        .filter_map(|d| serde_json::from_value::<BatchDoc>(d.json).ok())
        .filter(|b| b.status == "staged")
        .collect())
}

/// Whether classifying a staged batch now would change a row's class, action or link.
pub(crate) fn stale(ctx: &Ctx<'_>, batch: &BatchDoc) -> CommandResult<bool> {
    let now = live(ctx, batch, &Shared::default())?;
    let was = stored(ctx, batch)?;
    let bank = |rows: &[RowDoc]| -> HashSet<(String, String)> {
        rows.iter()
            .map(|r| {
                let link: &Option<Link> = &r.link;
                (r.id.clone(), format!("{:?}{:?}{link:?}", r.class, r.action))
            })
            .collect()
    };
    let inv = |rows: &[InvRowDoc]| -> HashSet<(String, String)> {
        rows.iter()
            .map(|r| {
                (
                    r.id.clone(),
                    format!("{} {} {:?} {:?}", r.class, r.action, r.link, r.plan),
                )
            })
            .collect()
    };
    Ok(bank(&now.rows) != bank(&was.rows) || inv(&now.inv) != inv(&was.inv))
}

/// Rows for `account` dated on or before `through` in any staged batch: how many, and
/// the oldest batch holding one.
pub(crate) fn for_account(
    ctx: &Ctx<'_>,
    account: AccountId,
    through: Date,
) -> CommandResult<Option<(usize, String)>> {
    let shared = Shared::default();
    let mut seen = HashSet::new();
    let mut first = None;
    for b in staged(ctx)? {
        if !b.sections.iter().any(|s| s.account == Some(account)) {
            continue;
        }
        for w in live(ctx, &b, &shared)?.waiting() {
            if w.account == account && w.date <= through && seen.insert(w.fingerprint) {
                first.get_or_insert_with(|| b.id.clone());
            }
        }
    }
    Ok(first.map(|b| (seen.len(), b)))
}

/// What waits in one connection's staged batches.
struct Feed {
    id: String,
    format: String,
    batches: Vec<String>,
    seen: HashSet<(AccountId, String)>,
    per: Vec<(AccountId, usize)>,
}

/// `connect.attention`'s `batch` items: one per connection with rows waiting.
pub(crate) fn feed_items(ctx: &Ctx<'_>, conns: &[ConnDoc]) -> CommandResult<Vec<Value>> {
    let shared = Shared::default();
    let mut feeds: Vec<Feed> = Vec::new();
    for b in staged(ctx)? {
        let Some(id) = b.feed.clone() else { continue };
        let waiting = live(ctx, &b, &shared)?.waiting();
        if waiting.is_empty() {
            continue;
        }
        let i = match feeds.iter().position(|f| f.id == id) {
            Some(i) => i,
            None => {
                feeds.push(Feed {
                    id,
                    format: b.format.clone(),
                    batches: Vec::new(),
                    seen: HashSet::new(),
                    per: Vec::new(),
                });
                feeds.len() - 1
            }
        };
        let Some(f) = feeds.get_mut(i) else { continue };
        f.batches.push(b.id);
        for w in waiting {
            if !f.seen.insert((w.account, w.fingerprint)) {
                continue;
            }
            match f.per.iter_mut().find(|(a, _)| *a == w.account) {
                Some((_, n)) => *n += 1,
                None => f.per.push((w.account, 1)),
            }
        }
    }
    Ok(feeds.iter().map(|f| item(f, conns)).collect())
}

fn item(f: &Feed, conns: &[ConnDoc]) -> Value {
    let n = f.seen.len();
    let per: Vec<Value> = f
        .per
        .iter()
        .map(|(a, k)| json!({"account": a, "count": k}))
        .collect();
    let provider = match conns.iter().find(|c| c.id == f.id) {
        Some(c) if c.provider == crate::ofx_conn::PROVIDER => "OFX",
        Some(c) if c.provider == crate::snap_conn::PROVIDER => "SnapTrade",
        Some(c) => crate::processors::Provider::parse(&c.provider)
            .map_or("SimpleFIN", crate::processors::Provider::title),
        None => "Bank feed",
    };
    let what = match (n == 1, f.format == "processor") {
        (true, true) => "row",
        (false, true) => "rows",
        (true, false) => "transaction",
        (false, false) => "transactions",
    };
    json!({"kind": "batch", "batch": f.batches.first(), "batches": f.batches,
        "connection": f.id, "provider": provider, "count": n, "accounts": per,
        "message": format!("{provider}: {n} new {what} to review")})
}

/// After a sync: discard the connection's staged batches that have rows but nothing
/// left for the user, except one behind a holdings check that does not agree, and
/// except the last batch holding a brokerage activity that is still not recorded
/// (connectivity-brokerage.md revision 4 lists those from staged and committed
/// batches). Returns the discarded batches' ids.
pub(crate) fn discard_finished(ctx: &Ctx<'_>, conn: &str) -> CommandResult<Vec<String>> {
    let shared = Shared::default();
    let mut gone = Vec::new();
    for mut b in staged(ctx)? {
        if b.feed.as_deref() != Some(conn) {
            continue;
        }
        let now = live(ctx, &b, &shared)?;
        if now.total == (0, 0)
            || !now.finished()
            || crate::connect::holdings_differ(ctx, &b.id)?
            || crate::unrecorded::only_in(ctx, &b)?
        {
            continue;
        }
        b.status = "discarded".into();
        crate::import::save_batch(ctx, &b)?;
        gone.push(b.id);
    }
    Ok(gone)
}

/// A batch by id for a row command.
pub(crate) fn batch_of(ctx: &Ctx<'_>, id: &str) -> CommandResult<BatchDoc> {
    crate::import::load_batch(ctx, id)
        .map_err(|_| CommandError::Integrity(format!("import batch {id} is missing")))
}
