//! History that says what happened (spec: history-page.md): `history.page` lists the
//! changes in plain words, `history.detail` shows one of them in full. Both only read.

mod details;
mod entry;
pub(crate) mod fields;
mod names;
mod titles;
mod values;

use mk_store::AuditHead;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use self::entry::{Entry, Rec, What};
use self::names::Names;
use self::values::{Val, s};
use crate::changes::Kind;
use crate::{CommandError, CommandResult, Ctx, Registry};

const MAX_ROWS: u32 = 200;
/// Entries read from the log at a time; small steps are dropped after reading.
const CHUNK: u32 = 200;

pub(crate) fn register(r: &mut Registry) {
    r.add(
        "history.page",
        "List what was changed in plain words, newest first: title, details, who and whether it was undone",
        false,
        page,
    );
    r.add(
        "history.detail",
        "Show one change in full: every record it changed, before and after",
        false,
        detail,
    );
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PageArgs {
    /// Entries to return (default 100, 1 to 200).
    #[serde(default = "default_rows")]
    limit: u32,
    /// Only entries older than this sequence number (`next` of the page before).
    #[serde(default)]
    before: Option<i64>,
    /// Only entries whose actor starts with this (`mcp:` for AI assistants).
    #[serde(default)]
    actor_prefix: Option<String>,
    /// Also return small steps, such as ticks while reconciling and syncs that found
    /// nothing.
    #[serde(default)]
    small_steps: bool,
}

fn default_rows() -> u32 {
    100
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DetailArgs {
    /// Sequence number of the entry (`seq` of `history.page`).
    seq: i64,
    /// Records to skip.
    #[serde(default)]
    offset: usize,
    /// Records to return (default 50, at most 200).
    #[serde(default = "default_records")]
    limit: usize,
}

fn default_records() -> usize {
    50
}

/// An entry with the one it undid or did again.
struct Row {
    entry: Entry,
    of: Option<Entry>,
    undone_at: Option<String>,
}

impl Row {
    fn load(ctx: &Ctx<'_>, head: AuditHead) -> CommandResult<Row> {
        // An undo points at what it undid, which can be a redo, and a redo at its undo:
        // follow them back to the change itself. Each is older than the one before.
        let mut at = head.clone();
        let mut of = None;
        while let Some(seq) = at.undoes.or(at.redoes) {
            let Some(older) = ctx.tx.audit_head(seq)? else {
                of = None;
                break;
            };
            of = Some(older.clone());
            at = older;
        }
        Ok(Row {
            undone_at: ctx.tx.audit_undone_at(head.seq)?,
            entry: Self::read(ctx, head)?,
            of: of.map(|h| Self::read(ctx, h)).transpose()?,
        })
    }

    fn read(ctx: &Ctx<'_>, head: AuditHead) -> CommandResult<Entry> {
        let copies = details::needs_copies(&head.command);
        let body = ctx.tx.audit_body(head.seq, copies)?;
        Ok(Entry::new(head, body))
    }

    /// The entry whose details are shown: for an undo or a redo, the original.
    fn subject(&self) -> &Entry {
        self.of.as_ref().unwrap_or(&self.entry)
    }

    fn json(&self, names: &Names<'_, '_>) -> Value {
        let h = &self.entry.head;
        let parts: Vec<Value> = details::details(names.of(self.subject()))
            .iter()
            .map(values::Part::json)
            .collect();
        json!({
            "seq": h.seq,
            "at": h.at,
            "actor": mk_core::text::clean(&h.actor, 200).text,
            "title": titles::title(&self.entry, self.of.as_ref()),
            "details": parts,
            "undone": self.undone_at.is_some(),
            "undoes": h.undoes,
            "redoes": h.redoes,
        })
    }
}

fn page(ctx: &Ctx<'_>, a: PageArgs) -> CommandResult<Value> {
    if !(1..=MAX_ROWS).contains(&a.limit) {
        return Err(CommandError::InvalidArgs(format!(
            "limit must be between 1 and {MAX_ROWS}"
        )));
    }
    let limit = usize::try_from(a.limit).unwrap_or_default();
    let mut rows: Vec<Row> = Vec::new();
    let mut before = a.before;
    let mut more = false;
    'log: loop {
        let heads = ctx
            .tx
            .audit_heads(before, a.actor_prefix.as_deref(), CHUNK)?;
        let last = heads.len() < usize::try_from(CHUNK).unwrap_or_default();
        before = heads.last().map(|h| h.seq);
        for h in heads {
            if rows.len() == limit && a.small_steps {
                more = true;
                break 'log;
            }
            let row = Row::load(ctx, h)?;
            if !a.small_steps && details::small_step(row.subject()) {
                continue;
            }
            if rows.len() == limit {
                more = true;
                break 'log;
            }
            rows.push(row);
        }
        if last {
            break;
        }
    }
    let names = Names::load(ctx)?;
    let render = |rows: &[Row]| rows.iter().map(|r| r.json(&names)).collect::<Vec<_>>();
    let mut entries = render(&rows);
    if names.search_the_log()? {
        entries = render(&rows);
    }
    let next = rows.last().filter(|_| more).map(|r| r.entry.head.seq);
    Ok(json!({ "entries": entries, "next": next }))
}

fn detail(ctx: &Ctx<'_>, a: DetailArgs) -> CommandResult<Value> {
    let head = ctx
        .tx
        .audit_head(a.seq)?
        .ok_or_else(|| CommandError::NotFound(format!("history entry {}", a.seq)))?;
    let row = Row::load(ctx, head)?;
    let full = Entry::new(row.entry.head.clone(), ctx.tx.audit_body(a.seq, true)?);
    let names = Names::load(ctx)?;
    let mut out = window(&names, &row, &full, &a);
    if names.search_the_log()? {
        out = window(&names, &row, &full, &a);
    }
    if let Some(o) = out.as_object_mut() {
        o.insert("undone_at".into(), json!(row.undone_at));
        o.insert(
            "original_at".into(),
            json!(row.of.as_ref().map(|e| &e.head.at)),
        );
        let (file, sha256) = source_file(ctx, row.subject())?;
        o.insert("file".into(), json!(file));
        o.insert("sha256".into(), json!(sha256));
    }
    Ok(out)
}

/// The file an import or an installed definition came from, with its SHA-256.
fn source_file(ctx: &Ctx<'_>, e: &Entry) -> CommandResult<(Option<String>, Option<String>)> {
    if !matches!(
        e.head.command.as_str(),
        "import.stage" | "import.commit" | "definition.install"
    ) {
        return Ok((None, None));
    }
    let args = &e.body.args;
    let (name, sha) = (s(args, "name"), s(args, "sha256"));
    let whole = sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit());
    if name.is_empty() || !whole {
        return Ok((None, None));
    }
    // What a bank feed brought has a digest too, but it was never a file.
    let batch = s(args, "batch");
    if !batch.is_empty()
        && let Some(d) = ctx.tx.get_doc(mk_store::DocTable::ImportBatch, batch)?
        && !s(&d.json, "feed").is_empty()
    {
        return Ok((None, None));
    }
    Ok((
        Some(mk_core::text::clean(name, 500).text),
        Some(sha.to_owned()),
    ))
}

fn window(names: &Names<'_, '_>, row: &Row, full: &Entry, a: &DetailArgs) -> Value {
    let mut out = row.json(names);
    // The names line is about the records below it.
    names.used_now.set(false);
    let look = names.of(full);
    let mut shown: Vec<(&Rec, fields::Compared)> = Vec::new();
    let mut supporting = 0_usize;
    for r in details::in_order(full) {
        if fields::supporting(r.what, &r.id, &full.head.command) {
            supporting += 1;
            continue;
        }
        match fields::compare(look, r) {
            // A record that only got a new link or date of its own.
            Some(c) if r.change() == "changed" && c.nothing_shown() && !c.other => {
                supporting += 1;
            }
            Some(c) => shown.push((r, c)),
            None => supporting += 1,
        }
    }
    let total = shown.len();
    let other = shown.iter().any(|(_, c)| c.other) || full.body.damaged && total == 0;
    let limit = a.limit.clamp(1, 200);
    let records: Vec<Value> = shown
        .iter()
        .skip(a.offset)
        .take(limit)
        .map(|(r, c)| record(names, look, r, c))
        .collect();
    if let Some(o) = out.as_object_mut() {
        o.insert("records".into(), Value::Array(records));
        o.insert("total_records".into(), json!(total));
        o.insert("supporting".into(), json!(supporting));
        o.insert("other_changed".into(), json!(other));
        o.insert("names_now".into(), json!(names.used_now.get()));
    }
    out
}

fn record(
    names: &Names<'_, '_>,
    look: names::Look<'_, '_, '_>,
    r: &Rec,
    c: &fields::Compared,
) -> Value {
    let change = r.change();
    let all: Vec<&fields::Shown> = if change == "changed" {
        c.fields.iter().collect()
    } else {
        c.held().collect()
    };
    let fields: Vec<Value> = all
        .into_iter()
        .map(|f| {
            json!({
                "label": f.label,
                "before": f.before.json(),
                "after": f.after.json(),
                "changed": change == "changed" && f.changed(),
            })
        })
        .collect();
    let rows = |rows: &[Vec<Val>]| -> Vec<Vec<Value>> {
        rows.iter()
            .map(|r| r.iter().map(Val::json).collect())
            .collect()
    };
    let lines = (!c.lines_before.is_empty() || !c.lines_after.is_empty()).then(|| {
        json!({
            "columns": c.columns,
            "before": rows(&c.lines_before),
            "after": rows(&c.lines_after),
            "changed": change == "changed" && c.lines_changed(),
        })
    });
    let heading = fields::heading(look, r.what, &r.id, r.latest());
    json!({
        "kind": fields::kind_label(r.what, r.latest()),
        "heading": mk_core::text::clean(&heading, 500).text,
        "change": change,
        "fields": fields,
        "lines": lines,
        "other_changed": c.other,
        "open": open(names, r),
    })
}

/// The register that **Open in register** or **Open account** opens, for a record that
/// is still in the book.
fn open(names: &Names<'_, '_>, r: &Rec) -> Value {
    let txn = match r.what {
        What::Of(Kind::Account) if names.exists(Kind::Account, &r.id) => {
            return json!({ "account": r.id, "transaction": null });
        }
        What::Of(Kind::Transaction) => r.id.as_str(),
        What::Of(Kind::InvTxn) => s(r.latest(), "txn"),
        _ => return Value::Null,
    };
    match names.register_of(txn) {
        Some(account) => json!({ "account": account, "transaction": txn }),
        None => Value::Null,
    }
}
