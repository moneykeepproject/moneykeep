//! Bank feeds (connectivity.md): connections, account links and SimpleFIN syncs.
//!
//! The registry stays network-free: requests go through an injected [`Fetcher`] and
//! credentials through an injected [`SecretStore`] (the `mc-connect` crate supplies
//! the real ones; tests use recorded responses and an in-memory store). A feed never
//! writes to the ledger itself: it stages an import batch like a file import.

use std::collections::BTreeMap;

use mc_core::{AccountId, CommodityCode, Date};
use mc_import::simplefin::{self, AccessUrl, AccountSet, SfAccount};
use mc_import::{ClosingBalance, Section, Statement};
use mc_store::{Doc, DocTable, now_rfc3339};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::accounts::Chart;
use crate::{CommandError, CommandResult, Ctx, Registry};

pub(crate) const MODULE: &str = "bank-feeds";
/// `connect.*` serve bank feeds and payment processors.
const FEEDS_OR_PROCESSORS: &str = "bank-feeds|payment-processing";
const PROVIDER: &str = "simplefin";
/// Days re-fetched before the last successful sync (late-posting transactions).
const OVERLAP_DAYS: i32 = 10;
const HOUR: i64 = 3600;
const DAY: i64 = 86_400;
const MAX_PER_DAY: usize = 24;

// ----- injected IO ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HttpMethod {
    #[default]
    Get,
    Post,
}

/// One HTTPS request. The URL never carries credentials; Basic credentials travel in
/// `basic`. The fetcher must refuse any host other than `authority`.
#[derive(Clone, Default)]
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    pub basic: Option<(String, String)>,
    /// `host[:port]` the request (and any redirect) is restricted to.
    pub authority: String,
    /// Largest body accepted.
    pub max_bytes: usize,
    /// Extra headers (e.g. a bearer token, an API version). Values are never printed.
    pub headers: Vec<(String, String)>,
    /// A request body (POST), with its content type among `headers`.
    pub body: Option<Vec<u8>>,
}

impl std::fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("authority", &self.authority)
            .field("basic", &self.basic.as_ref().map(|_| "(hidden)"))
            .field(
                "headers",
                &self
                    .headers
                    .iter()
                    .map(|h| h.0.as_str())
                    .collect::<Vec<_>>(),
            )
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// The network failed (DNS, connection, TLS handshake, timeout).
    Network(String),
    /// The request or answer broke a rule (another host, too large, not https).
    Refused(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Network(m) | Self::Refused(m) => f.write_str(m),
        }
    }
}

/// Sends HTTPS requests (the only way commands reach the network).
pub trait Fetcher: Send + Sync {
    fn send(&self, req: &HttpRequest) -> Result<HttpResponse, FetchError>;
}

/// The operating system's credential store (or a test double).
pub trait SecretStore: Send + Sync {
    /// Whether a store is usable on this computer.
    fn available(&self) -> bool;
    fn put(&self, id: &str, secret: &str) -> Result<(), String>;
    fn get(&self, id: &str) -> Result<Option<String>, String>;
    fn delete(&self, id: &str) -> Result<(), String>;
}

/// Network, credential store and clock for bank feeds.
pub struct Connector {
    pub fetcher: std::sync::Arc<dyn Fetcher>,
    pub secrets: Box<dyn SecretStore>,
    /// The user's UTC offset in seconds (dates of epoch times).
    pub utc_offset_secs: i32,
    /// Fixed current time in epoch seconds (tests and reviews); `None` uses the clock.
    pub now: Option<i64>,
}

impl std::fmt::Debug for Connector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connector")
            .field("utc_offset_secs", &self.utc_offset_secs)
            .field("now", &self.now)
            .finish_non_exhaustive()
    }
}

impl Connector {
    pub(crate) fn now(&self) -> i64 {
        self.now.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        })
    }
}

// ----- records -------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SecretRef {
    /// `book` (encrypted book's secrets table) or `os` (credential store).
    pub store: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ErrorNote {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ServerConn {
    pub conn_id: String,
    pub name: String,
    #[serde(default)]
    pub org_id: Option<String>,
    #[serde(default)]
    pub org_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ConnDoc {
    pub id: String,
    pub provider: String,
    pub label: String,
    /// `active`, `needs_attention`, `revoked` or `disabled`.
    pub status: String,
    #[serde(default)]
    pub secret_ref: Option<SecretRef>,
    pub created_at: String,
    #[serde(default)]
    pub last_sync_at: Option<String>,
    /// Epoch seconds of the last successful fetch.
    #[serde(default)]
    pub last_success: Option<i64>,
    #[serde(default)]
    pub last_error: Option<ErrorNote>,
    pub host: String,
    pub version: u8,
    #[serde(default)]
    pub connections: Vec<ServerConn>,
    /// `errlist` of the last fetch (cleaned).
    #[serde(default)]
    pub errors: Vec<Value>,
    /// Epoch seconds of `/accounts` requests in the last 24 hours.
    #[serde(default)]
    pub requests: Vec<i64>,
    #[serde(default)]
    pub failures: u32,
    #[serde(default)]
    pub next_retry_at: Option<i64>,
    /// Payment processors: accounting settings (connectivity-processors.md).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub processor: Option<crate::processors::ProcSettings>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LinkDoc {
    pub id: String,
    pub connection: String,
    pub remote_account_id: String,
    pub name: String,
    pub conn_id: String,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub balance: Option<String>,
    #[serde(default)]
    pub available: Option<String>,
    /// Epoch seconds.
    #[serde(default)]
    pub balance_date: Option<i64>,
    /// The linked MoneyKeep account (none = ignored).
    #[serde(default)]
    pub account: Option<String>,
    #[serde(default)]
    pub sync_from: Option<Date>,
    #[serde(default)]
    pub include_pending: bool,
    #[serde(default)]
    pub auto_commit: bool,
    /// Date the account last appeared in a fetch.
    #[serde(default)]
    pub last_seen: Option<String>,
    /// Epoch seconds of the last successful fetch that included this account.
    #[serde(default)]
    pub last_success: Option<i64>,
    #[serde(default)]
    pub attention: Option<String>,
    #[serde(default = "yes")]
    pub active: bool,
    pub account_key: String,
}

fn yes() -> bool {
    true
}

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::InvalidArgs(m.into())
}

fn rejected(m: impl Into<String>) -> CommandError {
    CommandError::Rejected(m.into())
}

pub(crate) fn to_doc<T: Serialize>(id: &str, grp: Option<&str>, v: &T) -> CommandResult<Doc> {
    Ok(Doc {
        id: id.to_owned(),
        grp: grp.map(str::to_owned),
        ord: 0,
        json: serde_json::to_value(v)?,
    })
}

pub(crate) fn connections(ctx: &Ctx<'_>) -> CommandResult<Vec<ConnDoc>> {
    let mut v: Vec<ConnDoc> = ctx
        .tx
        .docs(DocTable::Connection, None)?
        .into_iter()
        .map(|d| serde_json::from_value(d.json))
        .collect::<Result<_, _>>()?;
    v.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    Ok(v)
}

pub(crate) fn find_conn(ctx: &Ctx<'_>, r: &str) -> CommandResult<ConnDoc> {
    let r = r.trim();
    connections(ctx)?
        .into_iter()
        .find(|c| c.id == r || c.label.eq_ignore_ascii_case(r))
        .ok_or_else(|| CommandError::NotFound(format!("connection {r:?}")))
}

pub(crate) fn save_conn(ctx: &Ctx<'_>, c: &ConnDoc) -> CommandResult<()> {
    ctx.save_doc(DocTable::Connection, &c.id, Some(&to_doc(&c.id, None, c)?))
}

fn links(ctx: &Ctx<'_>, conn: &str) -> CommandResult<Vec<LinkDoc>> {
    let mut v: Vec<LinkDoc> = ctx
        .tx
        .docs(DocTable::AccountLink, Some(conn))?
        .into_iter()
        .map(|d| serde_json::from_value(d.json))
        .collect::<Result<_, _>>()?;
    v.sort_by_key(|a| a.name.to_lowercase());
    Ok(v)
}

fn save_link(ctx: &Ctx<'_>, l: &LinkDoc) -> CommandResult<()> {
    ctx.save_doc(
        DocTable::AccountLink,
        &l.id,
        Some(&to_doc(&l.id, Some(&l.connection), l)?),
    )
}

fn link_id(conn: &str, remote: &str) -> String {
    let d = Sha256::digest(format!("{conn}:{remote}").as_bytes());
    let hex: String = d.iter().take(12).map(|b| format!("{b:02x}")).collect();
    format!("{conn}-{hex}")
}

fn status_label(s: &str) -> &'static str {
    match s {
        "active" => "Active",
        "needs_attention" => "Needs attention",
        "unfinished" => "Not finished",
        "revoked" => "Revoked",
        _ => "Disabled",
    }
}

fn link_json(chart: &Chart, l: &LinkDoc) -> Value {
    let account_name = l
        .account
        .as_deref()
        .and_then(|a| a.parse::<AccountId>().ok())
        .map(|a| chart.full_name(a));
    json!({
        "id": l.id, "remote_account_id": l.remote_account_id, "name": l.name,
        "conn_id": l.conn_id, "currency": l.currency, "balance": l.balance,
        "available": l.available, "balance_date": l.balance_date,
        "account": l.account, "account_name": account_name, "sync_from": l.sync_from,
        "include_pending": l.include_pending, "auto_commit": l.auto_commit,
        "last_seen": l.last_seen, "attention": l.attention, "active": l.active,
    })
}

/// A connection for display: never a credential, only the host.
pub(crate) fn conn_json(ctx: &Ctx<'_>, c: &ConnDoc) -> CommandResult<Value> {
    let chart = Chart::load(ctx)?;
    let accounts: Vec<Value> = links(ctx, &c.id)?
        .iter()
        .map(|l| link_json(&chart, l))
        .collect();
    Ok(json!({
        "id": c.id, "provider": c.provider, "label": c.label, "status": c.status,
        "status_label": status_label(&c.status), "host": c.host, "version": c.version,
        "credential_store": c.secret_ref.as_ref().map(|r| r.store.clone()),
        "created_at": c.created_at, "last_sync_at": c.last_sync_at,
        "last_error": c.last_error, "connections": c.connections, "errors": c.errors,
        "next_retry_at": c.next_retry_at, "accounts": accounts,
    }))
}

// ----- secrets -------------------------------------------------------------------------

const NO_SECURE_STORE: &str = "The connection can't be saved securely: this book has no password and this computer has no credential store. Protect the book with a password (Settings > Security) and try again.";

/// Where a new credential will be kept, or the refusal.
pub(crate) fn secret_home(ctx: &Ctx<'_>, c: &Connector) -> CommandResult<&'static str> {
    if ctx.encrypted {
        Ok("book")
    } else if c.secrets.available() {
        Ok("os")
    } else {
        Err(CommandError::Coded {
            code: "no_secure_storage",
            message: NO_SECURE_STORE.into(),
        })
    }
}

pub(crate) fn get_secret(
    ctx: &Ctx<'_>,
    c: &Connector,
    r: &SecretRef,
) -> CommandResult<Option<String>> {
    if r.store == "book" {
        Ok(ctx.tx.get_secret(&r.id)?)
    } else {
        c.secrets
            .get(&r.id)
            .map_err(|e| rejected(format!("the credential store could not be read: {e}")))
    }
}

fn delete_secret(ctx: &Ctx<'_>, c: Option<&Connector>, r: &SecretRef) -> CommandResult<()> {
    let book = ctx.tx.info()?.id;
    if r.store == "book" {
        ctx.tx.delete_secret(&r.id)?;
        book_index_change(ctx, &book, |idx| idx.retain(|e| e.id != r.id))?;
    } else if let Some(c) = c {
        c.secrets
            .delete(&r.id)
            .map_err(|e| rejected(format!("the credential store refused: {e}")))?;
        os_index_change(c, &book, |idx| idx.retain(|e| e.id != r.id));
    }
    Ok(())
}

// ----- requests ------------------------------------------------------------------------

fn get_req(access: &AccessUrl, path_query: &str, max: usize) -> HttpRequest {
    HttpRequest {
        method: HttpMethod::Get,
        url: format!("{}{path_query}", access.url.base()),
        basic: Some((access.user().to_owned(), access.password().to_owned())),
        authority: access.url.authority(),
        max_bytes: max,
        ..HttpRequest::default()
    }
}

// ----- commands ------------------------------------------------------------------------

pub(crate) fn register(r: &mut Registry) {
    r.add_in(
        FEEDS_OR_PROCESSORS,
        "connect.providers",
        "Bank-feed providers and whether credentials can be kept safely here",
        false,
        providers,
    );
    r.add_in(
        FEEDS_OR_PROCESSORS,
        "connect.add",
        "Connect a provider with a setup token (handles a credential; not offered over MCP)",
        true,
        add,
    );
    r.add_in(
        FEEDS_OR_PROCESSORS,
        "connect.list",
        "Bank-feed connections (host only, never credentials)",
        false,
        list,
    );
    r.add_in(
        FEEDS_OR_PROCESSORS,
        "connect.get",
        "One bank-feed connection with its remote accounts",
        false,
        get,
    );
    r.add_in(
        FEEDS_OR_PROCESSORS,
        "connect.link_account",
        "Link a remote account to a MoneyKeep account (or ignore it)",
        true,
        link_account,
    );
    r.add_in(
        FEEDS_OR_PROCESSORS,
        "connect.sync",
        "Fetch new transactions and stage them for review",
        true,
        sync,
    );
    r.add_in(
        FEEDS_OR_PROCESSORS,
        "connect.disconnect",
        "Delete a connection's credential (not offered over MCP)",
        true,
        disconnect,
    );
    r.add_in(
        FEEDS_OR_PROCESSORS,
        "connect.set_label",
        "Rename a connection",
        true,
        set_label,
    );
    r.add_in(
        FEEDS_OR_PROCESSORS,
        "connect.disable",
        "Stop syncing a connection",
        true,
        disable,
    );
    r.add_in(
        FEEDS_OR_PROCESSORS,
        "connect.enable",
        "Sync a disabled connection again",
        true,
        enable,
    );
    r.add_in(
        FEEDS_OR_PROCESSORS,
        "connect.resume",
        "Finish a connection whose setup was interrupted (no new token needed)",
        true,
        resume,
    );
    r.add_in(
        FEEDS_OR_PROCESSORS,
        "connect.unused",
        "Stored credentials without a connection for 24 hours",
        false,
        unused,
    );
    r.add_in(
        FEEDS_OR_PROCESSORS,
        "connect.delete_credential",
        "Delete an unused stored credential",
        true,
        delete_credential,
    );
    r.add_in(
        FEEDS_OR_PROCESSORS,
        "connect.attention",
        "Staged feed batches and connections needing attention",
        false,
        attention_cmd,
    );
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AttentionArgs {
    /// The current date (default: today).
    #[serde(default)]
    today: Option<Date>,
}

fn attention_cmd(ctx: &Ctx<'_>, a: AttentionArgs) -> CommandResult<Value> {
    let today = match a.today {
        Some(d) => d,
        None => mc_store::today_utc()?,
    };
    let mut items = match attention(ctx)? {
        Value::Array(v) => v,
        _ => Vec::new(),
    };
    items.extend(crate::processors::unmatched_notices(ctx, today)?);
    Ok(Value::Array(items))
}

fn providers(ctx: &Ctx<'_>, _: crate::builtin::NoArgs) -> CommandResult<Value> {
    let secure = ctx.encrypted || ctx.connector.is_some_and(|c| c.secrets.available());
    Ok(json!([{
        "name": PROVIDER, "title": "SimpleFIN Bridge",
        "network": ctx.connector.is_some(),
        "secure_storage": secure,
        "credential_store": if ctx.encrypted { "book" } else if secure { "os" } else { "none" },
    }]))
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddArgs {
    /// `simplefin`.
    #[serde(default)]
    provider: Option<String>,
    /// The setup token.
    setup_input: String,
    #[serde(default)]
    label: Option<String>,
    /// Without it, the claim host is returned for the user to confirm and nothing is
    /// sent.
    #[serde(default)]
    confirm: bool,
}

const TOKEN_USED: &str = "This setup token was already used or does not exist. If you did not use it, someone else may have — revoke access at your provider.";

/// Registered for the schema and listings; the work is done in network steps.
fn add(_: &Ctx<'_>, _: AddArgs) -> CommandResult<Value> {
    Err(CommandError::Integrity(
        "connect.add runs through the registry's network steps".into(),
    ))
}

fn resume(_: &Ctx<'_>, _: ConnRef) -> CommandResult<Value> {
    Err(CommandError::Integrity(
        "connect.resume runs through the registry's network steps".into(),
    ))
}

pub(crate) fn note_error(c: &mut ConnDoc, code: &str, message: &str) {
    c.last_error = Some(ErrorNote {
        code: code.into(),
        message: message.into(),
    });
}

/// Connection status for a non-200 answer.
pub(crate) fn apply_status(c: &mut ConnDoc, status: u16, now: i64) {
    match status {
        402 => {
            c.status = "needs_attention".into();
            note_error(
                c,
                "payment_required",
                "Your SimpleFIN subscription needs payment.",
            );
        }
        403 => {
            c.status = "revoked".into();
            note_error(
                c,
                "revoked",
                "Access was revoked or the credentials are wrong — reconnect with a new setup token.",
            );
        }
        s => {
            note_error(
                c,
                "server",
                &format!("The provider answered with HTTP {s}; MoneyKeep will try again later."),
            );
            backoff(c, now);
        }
    }
}

pub(crate) fn backoff(c: &mut ConnDoc, now: i64) {
    c.failures = c.failures.saturating_add(1);
    let hours = 1_i64 << c.failures.saturating_sub(1).min(5);
    c.next_retry_at = Some(now.saturating_add(hours.min(24) * HOUR));
}

/// Record the Account Set's connections, errors and remote accounts (links).
fn apply_set_meta(
    ctx: &Ctx<'_>,
    conn: &mut ConnDoc,
    set: &AccountSet,
    today: Option<&str>,
) -> CommandResult<()> {
    for sc in &set.connections {
        let s = ServerConn {
            conn_id: sc.conn_id.clone(),
            name: sc.name.clone(),
            org_id: sc.org_id.clone(),
            org_url: sc.org_url.clone(),
        };
        match conn.connections.iter_mut().find(|x| x.conn_id == s.conn_id) {
            Some(x) => *x = s,
            None => conn.connections.push(s),
        }
    }
    conn.errors = set
        .errors
        .iter()
        .map(|e| json!({"code": e.code, "msg": e.msg, "conn_id": e.conn_id, "account_id": e.account_id}))
        .collect();
    let general: Vec<&str> = set
        .errors
        .iter()
        .filter(|e| e.code.starts_with("gen.") || (e.conn_id.is_none() && e.account_id.is_none()))
        .map(|e| e.msg.as_str())
        .collect();
    if !general.is_empty() {
        conn.status = "needs_attention".into();
        note_error(conn, "provider", &general.join(" "));
    }
    let existing = links(ctx, &conn.id)?;
    for a in &set.accounts {
        let id = link_id(&conn.id, &a.id);
        let attention = set
            .errors
            .iter()
            .filter(|e| {
                (e.code.starts_with("con.") && e.conn_id.as_deref() == Some(a.conn_id.as_str()))
                    || (e.code.starts_with("act.")
                        && e.account_id.as_deref() == Some(a.id.as_str()))
            })
            .map(|e| e.msg.clone())
            .collect::<Vec<_>>();
        let mut l = existing
            .iter()
            .find(|l| l.id == id)
            .cloned()
            .unwrap_or_else(|| LinkDoc {
                id: id.clone(),
                connection: conn.id.clone(),
                remote_account_id: a.id.clone(),
                name: String::new(),
                conn_id: a.conn_id.clone(),
                currency: None,
                balance: None,
                available: None,
                balance_date: None,
                account: None,
                sync_from: None,
                include_pending: false,
                auto_commit: false,
                last_seen: None,
                last_success: None,
                attention: None,
                active: true,
                account_key: simplefin::account_key(&conn.id, &a.conn_id, &a.id),
            });
        l.name = a.name.clone();
        l.conn_id = a.conn_id.clone();
        l.currency = Some(
            a.currency
                .clone()
                .unwrap_or_else(|| a.currency_text.clone()),
        );
        l.balance = Some(a.balance.to_string());
        l.available = a.available.map(|x| x.to_string());
        l.balance_date = Some(a.balance_date).filter(|d| *d > 0);
        if let Some(t) = today {
            l.last_seen = Some(t.to_owned());
        }
        l.attention = (!attention.is_empty()).then(|| attention.join(" "));
        save_link(ctx, &l)?;
    }
    Ok(())
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ConnRef {
    /// Connection id or label.
    connection: String,
}

fn list(ctx: &Ctx<'_>, _: crate::builtin::NoArgs) -> CommandResult<Value> {
    Ok(Value::Array(
        connections(ctx)?
            .iter()
            .map(|c| conn_json(ctx, c))
            .collect::<CommandResult<_>>()?,
    ))
}

fn get(ctx: &Ctx<'_>, a: ConnRef) -> CommandResult<Value> {
    conn_json(ctx, &find_conn(ctx, &a.connection)?)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LinkArgs {
    connection: String,
    /// The remote account's id (or its name).
    remote_account: String,
    /// A MoneyKeep account (id, full name or code); null or "" ignores the remote
    /// account.
    #[serde(default)]
    account: Option<String>,
    /// First day to fetch (default: `bank-feeds.history_days_first_sync` days ago).
    #[serde(default)]
    sync_from: Option<Date>,
    #[serde(default)]
    include_pending: Option<bool>,
    #[serde(default)]
    auto_commit: Option<bool>,
}

fn link_account(ctx: &Ctx<'_>, a: LinkArgs) -> CommandResult<Value> {
    let conn = find_conn(ctx, &a.connection)?;
    let mut l = links(ctx, &conn.id)?
        .into_iter()
        .find(|l| {
            l.remote_account_id == a.remote_account
                || l.name.eq_ignore_ascii_case(&a.remote_account)
        })
        .ok_or_else(|| CommandError::NotFound(format!("remote account {:?}", a.remote_account)))?;
    let chart = Chart::load(ctx)?;
    match a.account.as_deref().map(str::trim) {
        None | Some("") => l.account = None,
        Some(r) => {
            let acc = chart.resolve(r)?;
            if acc.placeholder || acc.archived {
                return Err(rejected(format!(
                    "{} is a placeholder or archived account and cannot receive a feed",
                    chart.full_name(acc.id)
                )));
            }
            if let Some(cur) = l.currency.as_deref().filter(|c| c.len() == 3) {
                if acc.commodity.as_str() != cur {
                    return Err(rejected(format!(
                        "{} is in {cur}, but {} is in {}; pick an account in {cur}",
                        l.name,
                        chart.full_name(acc.id),
                        acc.commodity
                    )));
                }
            }
            l.account = Some(acc.id.to_string());
            // The import pipeline maps the feed's sections by this key.
            let doc = Doc {
                id: l.account_key.clone(),
                grp: None,
                ord: 0,
                json: json!({ "key": l.account_key, "account": acc.id }),
            };
            ctx.save_doc(DocTable::ImportAccountMap, &l.account_key, Some(&doc))?;
        }
    }
    if a.sync_from.is_some() {
        l.sync_from = a.sync_from;
    }
    if let Some(p) = a.include_pending {
        l.include_pending = p;
    }
    if let Some(x) = a.auto_commit {
        l.auto_commit = x;
    }
    save_link(ctx, &l)?;
    Ok(link_json(&chart, &l))
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SyncArgs {
    /// Connection id or label (default: every active connection).
    #[serde(default)]
    connection: Option<String>,
    /// The user pressed Sync now: the hourly limit and the retry wait do not apply
    /// (the daily limit does).
    #[serde(default)]
    now: bool,
    /// Only connections whose last sync is older than this many hours
    /// (`bank-feeds.sync_interval_hours` when `scheduled`).
    #[serde(default)]
    scheduled: bool,
}

/// Registered for the schema and listings; the work is done in network steps.
fn sync(_: &Ctx<'_>, _: SyncArgs) -> CommandResult<Value> {
    Err(CommandError::Integrity(
        "connect.sync runs through the registry's network steps".into(),
    ))
}

fn skip(conn: &ConnDoc, reason: &str) -> Value {
    json!({"connection": conn.id, "label": conn.label, "status": conn.status, "skipped": reason})
}

// ----- network steps (connectivity.md revision 2) ----------------------------------------
//
// A request never runs inside a book transaction: a short read plans it, the requests
// run with no transaction open (on any thread, cancellable), and a short write applies
// the answers. Cancelling before the write records nothing.

/// Commands that make requests.
pub(crate) fn is_network(name: &str) -> bool {
    matches!(name, "connect.add" | "connect.resume" | "connect.sync")
}

#[derive(Debug, Clone)]
enum NetOp {
    /// Claim a setup token for a new connection.
    Claim {
        conn: String,
        home: String,
        label: Option<String>,
        provider: Option<String>,
    },
    /// `GET /info` of a connection.
    Info { conn: String },
    /// `GET /accounts` (balances) of a connection, finishing it.
    Accounts { conn: String, version: u8 },
    /// Fetch transactions of connections.
    Sync { by_user: bool, plans: Vec<SyncPlan> },
    /// Check a new processor credential.
    ProcVerify {
        conn: String,
        home: String,
        label: Option<String>,
        provider: String,
        credential: crate::processors::Credential,
    },
}

#[derive(Debug, Clone)]
struct SyncPlan {
    conn: String,
    action: PlanAction,
}

#[derive(Debug, Clone)]
enum PlanAction {
    Skip(String),
    MissingCredential,
    /// Index of the request.
    Fetch(usize),
    /// Index of the processor job.
    Processor(usize),
}

/// Requests to send with no book transaction open.
pub struct NetJob {
    op: NetOp,
    requests: Vec<HttpRequest>,
    /// Payment-processor reads (several requests each, paged).
    processors: Vec<crate::processors::ProcJob>,
    fetcher: std::sync::Arc<dyn Fetcher>,
}

impl std::fmt::Debug for NetJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetJob")
            .field("op", &self.op)
            .field("requests", &self.requests)
            .finish_non_exhaustive()
    }
}

/// The answers of a [`NetJob`].
#[derive(Debug)]
pub struct Fetched {
    op: NetOp,
    responses: Vec<Result<HttpResponse, FetchError>>,
    processed: Vec<Result<mc_import::processors::ProcessorData, crate::processors::ProcError>>,
    cancelled: bool,
}

/// What a network command needs next.
#[derive(Debug)]
pub enum NetStep {
    /// Send these requests (no book access needed), then resume with the answers.
    Fetch(NetJob),
    Done(Value),
}

impl NetJob {
    /// Send the requests. Raising `cancel` stops waiting at once; the answers are
    /// discarded.
    pub fn fetch(self, cancel: &std::sync::atomic::AtomicBool) -> Fetched {
        let mut responses = Vec::new();
        for req in &self.requests {
            match fetch_one(&self.fetcher, req, cancel) {
                Some(r) => responses.push(r),
                None => {
                    return Fetched {
                        op: self.op,
                        responses,
                        processed: Vec::new(),
                        cancelled: true,
                    };
                }
            }
        }
        let mut processed = Vec::new();
        for job in &self.processors {
            let fetcher = self.fetcher.clone();
            let mut send = |r: HttpRequest| fetch_one(&fetcher, &r, cancel);
            let out = crate::processors::run(job, &mut send);
            if matches!(out, Err(crate::processors::ProcError::Cancelled)) {
                return Fetched {
                    op: self.op,
                    responses,
                    processed,
                    cancelled: true,
                };
            }
            processed.push(out);
        }
        Fetched {
            op: self.op,
            responses,
            processed,
            cancelled: false,
        }
    }
}

/// Send one request on its own thread; `None` when `cancel` was raised first.
fn fetch_one(
    fetcher: &std::sync::Arc<dyn Fetcher>,
    req: &HttpRequest,
    cancel: &std::sync::atomic::AtomicBool,
) -> Option<Result<HttpResponse, FetchError>> {
    use std::sync::atomic::Ordering;
    if cancel.load(Ordering::SeqCst) {
        return None;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let f = fetcher.clone();
    let r = req.clone();
    let spawned = std::thread::Builder::new()
        .name("mc-fetch".into())
        .spawn(move || {
            let _ = tx.send(f.send(&r));
        });
    if spawned.is_err() {
        return Some(fetcher.send(req));
    }
    loop {
        match rx.recv_timeout(std::time::Duration::from_millis(50)) {
            Ok(r) => return Some(r),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if cancel.load(Ordering::SeqCst) {
                    return None;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Some(Err(FetchError::Network("the request stopped".into())));
            }
        }
    }
}

fn no_network() -> CommandError {
    rejected("this MoneyKeep front end cannot reach the network; use the app or `moneykeep sync`")
}

fn claim_request(claim: &simplefin::ClaimUrl) -> HttpRequest {
    HttpRequest {
        method: HttpMethod::Post,
        url: claim.url.base(),
        basic: None,
        authority: claim.url.authority(),
        max_bytes: 8 * 1024,
        ..HttpRequest::default()
    }
}

fn info_job(c: &Connector, conn: &str, access: &AccessUrl) -> NetJob {
    NetJob {
        op: NetOp::Info {
            conn: conn.to_owned(),
        },
        requests: vec![get_req(access, "/info", 64 * 1024)],
        processors: Vec::new(),
        fetcher: c.fetcher.clone(),
    }
}

fn access_of(ctx: &Ctx<'_>, c: &Connector, conn: &ConnDoc) -> CommandResult<AccessUrl> {
    let r = conn
        .secret_ref
        .as_ref()
        .ok_or_else(|| rejected("the connection has no credential; reconnect"))?;
    let cred = get_secret(ctx, c, r)?
        .ok_or_else(|| rejected("credential not found on this computer — reconnect"))?;
    simplefin::parse_access_url(cred.as_bytes())
        .map_err(|_| rejected("the stored credential is damaged; reconnect"))
}

impl Registry {
    fn connect_spec(&self, name: &str) -> CommandResult<&crate::CommandSpec> {
        self.spec(name)
            .ok_or_else(|| CommandError::UnknownCommand(name.to_owned()))
    }

    /// A short read transaction for planning requests.
    fn read_phase<T>(
        &self,
        store: &mut mc_store::Store,
        actor: &crate::Actor,
        f: impl FnOnce(&Ctx<'_>) -> CommandResult<T>,
    ) -> CommandResult<T> {
        let encrypted = store.is_encrypted();
        let connector = self.connector.as_ref();
        store.read(|tx| {
            if !crate::is_module_enabled(tx, MODULE)?
                && !crate::is_module_enabled(tx, crate::processors::MODULE)?
            {
                return Err(CommandError::ModuleDisabled {
                    command: "connect".into(),
                    module: MODULE.into(),
                });
            }
            let mut ctx = Ctx::new(tx, actor);
            ctx.connector = connector;
            ctx.encrypted = encrypted;
            f(&ctx)
        })
    }

    /// Start a network command (`connect.add`, `connect.resume`, `connect.sync`).
    pub fn net_start(
        &self,
        store: &mut mc_store::Store,
        actor: &crate::Actor,
        name: &str,
        args: Value,
    ) -> CommandResult<NetStep> {
        match name {
            "connect.add" => {
                let a: AddArgs = crate::parse_args(args)?;
                let provider = a.provider.clone().unwrap_or_else(|| PROVIDER.into());
                let module = if provider == PROVIDER {
                    MODULE
                } else {
                    crate::processors::MODULE
                };
                self.read_phase(store, actor, |ctx| {
                    if crate::is_module_enabled(ctx.tx, module)? {
                        Ok(())
                    } else {
                        Err(CommandError::ModuleDisabled {
                            command: "connect.add".into(),
                            module: module.into(),
                        })
                    }
                })?;
                if let Some(p) = crate::processors::Provider::parse(&provider) {
                    // Checked before any request (a secret Stripe key is refused).
                    let credential = crate::processors::credential_from_input(p, &a.setup_input)?;
                    if !a.confirm {
                        return Ok(NetStep::Done(json!({
                            "confirm": {"host": p.host()},
                            "message": format!("MoneyKeep will contact {} to check this credential. Continue?", p.host()),
                        })));
                    }
                    let c = self.connector.as_ref().ok_or_else(no_network)?;
                    let home = self.read_phase(store, actor, |ctx| secret_home(ctx, c))?;
                    let req = crate::processors::verify_request(p, &credential);
                    return Ok(NetStep::Fetch(NetJob {
                        op: NetOp::ProcVerify {
                            conn: mc_core::Id::<()>::new().to_string(),
                            home: home.into(),
                            label: a.label,
                            provider: p.key().into(),
                            credential,
                        },
                        requests: vec![req],
                        processors: Vec::new(),
                        fetcher: c.fetcher.clone(),
                    }));
                }
                if provider != PROVIDER {
                    return Err(invalid("provider is simplefin, stripe, square or paypal"));
                }
                let claim = simplefin::decode_setup_token(&a.setup_input)
                    .map_err(|e| invalid(e.to_string()))?;
                if !a.confirm {
                    let host = claim.url.host.clone();
                    return Ok(NetStep::Done(json!({
                        "confirm": {"host": host},
                        "message": format!("MoneyKeep will contact {host} to claim this token. Continue?"),
                    })));
                }
                let c = self.connector.as_ref().ok_or_else(no_network)?;
                let home = self.read_phase(store, actor, |ctx| secret_home(ctx, c))?;
                Ok(NetStep::Fetch(NetJob {
                    op: NetOp::Claim {
                        conn: mc_core::Id::<()>::new().to_string(),
                        home: home.into(),
                        label: a.label,
                        provider: a.provider,
                    },
                    requests: vec![claim_request(&claim)],
                    processors: Vec::new(),
                    fetcher: c.fetcher.clone(),
                }))
            }
            "connect.resume" => {
                let a: ConnRef = crate::parse_args(args)?;
                let c = self.connector.as_ref().ok_or_else(no_network)?;
                self.read_phase(store, actor, |ctx| {
                    let conn = find_conn(ctx, &a.connection)?;
                    if conn.status == "revoked" {
                        return Err(rejected(
                            "access was revoked; reconnect with a new setup token",
                        ));
                    }
                    let access = access_of(ctx, c, &conn)?;
                    Ok(NetStep::Fetch(info_job(c, &conn.id, &access)))
                })
            }
            "connect.sync" => {
                let a: SyncArgs = crate::parse_args(args)?;
                let c = self.connector.as_ref().ok_or_else(no_network)?;
                let (plans, requests, processors) =
                    self.read_phase(store, actor, |ctx| plan_sync(ctx, c, &a))?;
                Ok(NetStep::Fetch(NetJob {
                    op: NetOp::Sync {
                        by_user: a.now,
                        plans,
                    },
                    requests,
                    processors,
                    fetcher: c.fetcher.clone(),
                }))
            }
            other => Err(CommandError::UnknownCommand(other.to_owned())),
        }
    }

    /// Continue a network command with the answers of its requests.
    pub fn net_resume(
        &self,
        store: &mut mc_store::Store,
        actor: &crate::Actor,
        f: Fetched,
    ) -> CommandResult<NetStep> {
        if f.cancelled {
            return Err(CommandError::Coded {
                code: "cancelled",
                message: "Cancelled; nothing was recorded.".into(),
            });
        }
        let c = self.connector.as_ref().ok_or_else(no_network)?;
        let first = f
            .responses
            .first()
            .cloned()
            .unwrap_or_else(|| Err(FetchError::Network("no answer".into())));
        match f.op {
            NetOp::Claim {
                conn,
                home,
                label,
                provider,
            } => {
                let resp = first.map_err(|e| rejected(format!("the claim failed: {e}")))?;
                match resp.status {
                    200 => {}
                    403 => {
                        return Err(CommandError::Coded {
                            code: "token_used",
                            message: TOKEN_USED.into(),
                        });
                    }
                    s => return Err(rejected(format!("the claim failed (HTTP {s})"))),
                }
                let access =
                    simplefin::parse_access_url(&resp.body).map_err(|e| rejected(e.to_string()))?;
                let credential = String::from_utf8_lossy(&resp.body).trim().to_owned();
                // The credential is stored at once: a later failure leaves a connection
                // that can be resumed without a new token.
                let book = store.info()?.id;
                let sid = format!("{book}:{conn}");
                let now = c.now();
                if home == "book" {
                    store.write(|tx| -> CommandResult<()> {
                        tx.put_secret(&sid, &credential)?;
                        let mut idx = index_parse(tx.get_secret(&index_key(&book))?);
                        idx.push(IndexEntry {
                            id: sid.clone(),
                            at: now,
                        });
                        tx.put_secret(&index_key(&book), &index_text(&idx))?;
                        Ok(())
                    })?;
                } else {
                    c.secrets.put(&sid, &credential).map_err(|e| {
                        rejected(format!("the credential store refused the credential: {e}"))
                    })?;
                    os_index_change(c, &book, |idx| {
                        idx.push(IndexEntry {
                            id: sid.clone(),
                            at: now,
                        })
                    });
                }
                let spec = self.connect_spec("connect.add")?;
                let audit = json!({"provider": provider, "label": label});
                let host = access.url.host.clone();
                self.execute(store, actor, spec, audit, None, &|ctx, _| {
                    let label = label
                        .clone()
                        .map(|l| mc_core::text::clean(&l, 100).text.trim().to_owned())
                        .filter(|l| !l.is_empty())
                        .unwrap_or_else(|| host.clone());
                    let doc = ConnDoc {
                        id: conn.clone(),
                        provider: PROVIDER.into(),
                        label,
                        status: "unfinished".into(),
                        secret_ref: Some(SecretRef {
                            store: home.clone(),
                            id: sid.clone(),
                        }),
                        created_at: now_rfc3339()?,
                        last_sync_at: None,
                        last_success: None,
                        last_error: None,
                        host: host.clone(),
                        version: 1,
                        connections: Vec::new(),
                        errors: Vec::new(),
                        requests: Vec::new(),
                        failures: 0,
                        next_retry_at: None,
                        processor: None,
                    };
                    save_conn(ctx, &doc)?;
                    conn_json(ctx, &doc)
                })?;
                Ok(NetStep::Fetch(info_job(c, &conn, &access)))
            }
            NetOp::Info { conn } => {
                let version = match &first {
                    Ok(r) if r.status == 200 => simplefin::parse_info(&r.body)
                        .map(|v| simplefin::choose_version(&v))
                        .unwrap_or(1),
                    _ => 1,
                };
                self.read_phase(store, actor, |ctx| {
                    let doc = find_conn(ctx, &conn)?;
                    let access = access_of(ctx, c, &doc)?;
                    Ok(NetStep::Fetch(NetJob {
                        op: NetOp::Accounts {
                            conn: conn.clone(),
                            version,
                        },
                        requests: vec![get_req(
                            &access,
                            &format!("/accounts?version={version}&balances-only=1"),
                            simplefin::MAX_RESPONSE_BYTES,
                        )],
                        processors: Vec::new(),
                        fetcher: c.fetcher.clone(),
                    }))
                })
            }
            NetOp::Accounts { conn, version } => {
                let spec = self.connect_spec("connect.resume")?;
                let v = self.execute(
                    store,
                    actor,
                    spec,
                    json!({"connection": conn}),
                    None,
                    &|ctx, _| apply_accounts(ctx, c, &conn, version, &first),
                )?;
                Ok(NetStep::Done(v))
            }
            NetOp::Sync { by_user, plans } => {
                let spec = self.connect_spec("connect.sync")?;
                let v = self.execute(
                    store,
                    actor,
                    spec,
                    json!({"now": by_user}),
                    None,
                    &|ctx, _| apply_sync(ctx, c, &plans, &f.responses, &f.processed),
                )?;
                Ok(NetStep::Done(v))
            }
            NetOp::ProcVerify {
                conn,
                home,
                label,
                provider,
                credential,
            } => {
                let p = crate::processors::Provider::parse(&provider)
                    .ok_or_else(|| invalid("unknown provider"))?;
                let resp = first
                    .map_err(|e| rejected(format!("{} could not be reached: {e}", p.title())))?;
                match resp.status {
                    200 => {}
                    401 | 403 => {
                        let message = if p == crate::processors::Provider::Square {
                            "Square refused this token: it needs the MERCHANT_PROFILE_READ and PAYOUTS_READ permissions.".to_owned()
                        } else {
                            format!(
                                "{} rejected this credential; check it has read access and try again.",
                                p.title()
                            )
                        };
                        return Err(CommandError::Coded {
                            code: "credential_rejected",
                            message,
                        });
                    }
                    s => return Err(rejected(format!("{} answered with HTTP {s}", p.title()))),
                }
                let text = crate::processors::credential_text(&credential);
                let book = store.info()?.id;
                let sid = format!("{book}:{conn}");
                let now = c.now();
                if home == "book" {
                    store.write(|tx| -> CommandResult<()> {
                        tx.put_secret(&sid, &text)?;
                        let mut idx = index_parse(tx.get_secret(&index_key(&book))?);
                        idx.push(IndexEntry {
                            id: sid.clone(),
                            at: now,
                        });
                        tx.put_secret(&index_key(&book), &index_text(&idx))?;
                        Ok(())
                    })?;
                } else {
                    c.secrets.put(&sid, &text).map_err(|e| {
                        rejected(format!("the credential store refused the credential: {e}"))
                    })?;
                    os_index_change(c, &book, |idx| {
                        idx.push(IndexEntry {
                            id: sid.clone(),
                            at: now,
                        })
                    });
                }
                let spec = self.connect_spec("connect.add")?;
                let audit = json!({"provider": provider, "label": label});
                let v = self.execute(store, actor, spec, audit, None, &|ctx, _| {
                    let label = label
                        .clone()
                        .map(|l| mc_core::text::clean(&l, 100).text.trim().to_owned())
                        .filter(|l| !l.is_empty())
                        .unwrap_or_else(|| p.title().to_owned());
                    let doc = ConnDoc {
                        id: conn.clone(),
                        provider: p.key().into(),
                        label,
                        status: "active".into(),
                        secret_ref: Some(SecretRef {
                            store: home.clone(),
                            id: sid.clone(),
                        }),
                        created_at: now_rfc3339()?,
                        last_sync_at: None,
                        last_success: None,
                        last_error: None,
                        host: p.host().into(),
                        version: 0,
                        connections: Vec::new(),
                        errors: Vec::new(),
                        requests: Vec::new(),
                        failures: 0,
                        next_retry_at: None,
                        processor: Some(crate::processors::new_settings(ctx, p)?),
                    };
                    save_conn(ctx, &doc)?;
                    let mut v = conn_json(ctx, &doc)?;
                    if let Some(o) = v.as_object_mut() {
                        o.insert(
                            "processor".into(),
                            crate::processors::settings_json(ctx, &doc)?,
                        );
                    }
                    Ok(v)
                })?;
                Ok(NetStep::Done(v))
            }
        }
    }

    /// Run a network command to the end on this thread (CLI, MCP, tests).
    pub(crate) fn run_network(
        &self,
        store: &mut mc_store::Store,
        actor: &crate::Actor,
        name: &str,
        args: Value,
    ) -> CommandResult<Value> {
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut step = self.net_start(store, actor, name, args)?;
        loop {
            match step {
                NetStep::Done(v) => return Ok(v),
                NetStep::Fetch(job) => {
                    let fetched = job.fetch(&cancel);
                    step = self.net_resume(store, actor, fetched)?;
                }
            }
        }
    }
}

/// The remote accounts answer of a new or resumed connection.
fn apply_accounts(
    ctx: &Ctx<'_>,
    c: &Connector,
    conn_id: &str,
    version: u8,
    resp: &Result<HttpResponse, FetchError>,
) -> CommandResult<Value> {
    let mut conn = find_conn(ctx, conn_id)?;
    conn.version = version;
    match resp {
        Ok(r) if r.status == 200 => match simplefin::parse_account_set(&r.body) {
            Ok(set) => {
                conn.status = "active".into();
                conn.last_error = None;
                apply_set_meta(ctx, &mut conn, &set, None)?;
            }
            Err(e) => note_error(
                &mut conn,
                "bad_response",
                &format!("The provider's answer was refused: {e}"),
            ),
        },
        Ok(r) => {
            if matches!(r.status, 402 | 403) {
                apply_status(&mut conn, r.status, c.now());
            } else {
                note_error(
                    &mut conn,
                    "server",
                    &format!(
                        "The provider answered with HTTP {}; resume to try again.",
                        r.status
                    ),
                );
            }
        }
        Err(e) => note_error(&mut conn, "network", &e.to_string()),
    }
    save_conn(ctx, &conn)?;
    let mut v = conn_json(ctx, &conn)?;
    if let Some(o) = v.as_object_mut() {
        o.insert("resumable".into(), json!(conn.status == "unfinished"));
    }
    Ok(v)
}

/// The requests of a sync, decided in a read transaction.
fn plan_sync(
    ctx: &Ctx<'_>,
    c: &Connector,
    a: &SyncArgs,
) -> CommandResult<(
    Vec<SyncPlan>,
    Vec<HttpRequest>,
    Vec<crate::processors::ProcJob>,
)> {
    let now = c.now();
    let targets: Vec<ConnDoc> = match &a.connection {
        Some(r) => vec![find_conn(ctx, r)?],
        None => connections(ctx)?
            .into_iter()
            .filter(|x| matches!(x.status.as_str(), "active" | "needs_attention"))
            .collect(),
    };
    let interval = crate::module_settings::get_i64(ctx, "bank-feeds.sync_interval_hours")?.max(1);
    let mut plans = Vec::new();
    let mut requests = Vec::new();
    let mut processors = Vec::new();
    for conn in targets {
        if a.scheduled
            && conn
                .last_success
                .is_some_and(|t| now.saturating_sub(t) < interval * HOUR)
        {
            continue;
        }
        let action = match plan_one(ctx, c, &conn, now, a.now)? {
            Ok(Planned::Http(req)) => {
                requests.push(req);
                PlanAction::Fetch(requests.len() - 1)
            }
            Ok(Planned::Proc(job)) => {
                processors.push(job);
                PlanAction::Processor(processors.len() - 1)
            }
            Err(a) => a,
        };
        plans.push(SyncPlan {
            conn: conn.id.clone(),
            action,
        });
    }
    Ok((plans, requests, processors))
}

/// The work of one connection's sync.
enum Planned {
    Http(HttpRequest),
    Proc(crate::processors::ProcJob),
}

/// One connection's request, or why it is not fetched.
fn plan_one(
    ctx: &Ctx<'_>,
    c: &Connector,
    conn: &ConnDoc,
    now: i64,
    by_user: bool,
) -> CommandResult<Result<Planned, PlanAction>> {
    let skip = |m: &str| Ok(Err(PlanAction::Skip(m.to_owned())));
    match conn.status.as_str() {
        "disabled" => return skip("the connection is disabled"),
        "revoked" => return skip("access was revoked; reconnect with a new setup token"),
        "unfinished" => return skip("the connection is not finished; resume it"),
        _ => {}
    }
    let recent: Vec<i64> = conn
        .requests
        .iter()
        .copied()
        .filter(|t| now.saturating_sub(*t) < DAY)
        .collect();
    if recent.len() >= MAX_PER_DAY {
        return skip("24 syncs today already; try again tomorrow");
    }
    if !by_user {
        if recent.iter().any(|t| now.saturating_sub(*t) < HOUR) {
            return skip("synced less than an hour ago");
        }
        if conn.next_retry_at.is_some_and(|t| now < t) {
            return skip("waiting before the next try");
        }
    }
    let Some(sref) = conn.secret_ref.clone() else {
        return skip("the connection has no credential; reconnect");
    };
    let Some(credential) = get_secret(ctx, c, &sref)? else {
        return Ok(Err(PlanAction::MissingCredential));
    };
    if let Some(p) = crate::processors::Provider::parse(&conn.provider) {
        let Ok(cred) = crate::processors::credential_parse(p, &credential) else {
            return skip("the stored credential is damaged; reconnect");
        };
        return Ok(Ok(Planned::Proc(crate::processors::plan(
            ctx, conn, p, cred, now,
        )?)));
    }
    let Ok(access) = simplefin::parse_access_url(credential.as_bytes()) else {
        return skip("the stored credential is damaged; reconnect");
    };
    let all_links = links(ctx, &conn.id)?;
    let linked: Vec<&LinkDoc> = all_links
        .iter()
        .filter(|l| l.active && l.account.is_some())
        .collect();
    if linked.is_empty() {
        return skip("no remote account is linked yet");
    }
    let today =
        simplefin::epoch_date(now, c.utc_offset_secs).map_err(|e| invalid(e.to_string()))?;
    let history = crate::module_settings::get_i64(ctx, "bank-feeds.history_days_first_sync")?;
    let history = i32::try_from(history).unwrap_or(90);
    let mut start = today;
    for l in &linked {
        let s = match l.last_success {
            Some(t) => simplefin::epoch_date(t, c.utc_offset_secs)
                .map_err(|e| invalid(e.to_string()))?
                .add_days(-OVERLAP_DAYS)
                .unwrap_or(today),
            None => l
                .sync_from
                .or_else(|| today.add_days(-history))
                .unwrap_or(today),
        };
        if s < start {
            start = s;
        }
    }
    let mut q = format!(
        "/accounts?version={}&start-date={}",
        conn.version,
        simplefin::date_epoch(start)
    );
    if linked.iter().any(|l| l.include_pending) {
        q.push_str("&pending=1");
    }
    for l in &linked {
        q.push_str("&account=");
        q.push_str(&query_escape(&l.remote_account_id));
    }
    Ok(Ok(Planned::Http(get_req(
        &access,
        &q,
        simplefin::MAX_RESPONSE_BYTES,
    ))))
}

/// Apply a sync's answers in one write.
fn apply_sync(
    ctx: &Ctx<'_>,
    c: &Connector,
    plans: &[SyncPlan],
    responses: &[Result<HttpResponse, FetchError>],
    processed: &[Result<mc_import::processors::ProcessorData, crate::processors::ProcError>],
) -> CommandResult<Value> {
    ctx.quiet_noop.set(true);
    let now = c.now();
    let mut out = Vec::new();
    for plan in plans {
        let mut conn = find_conn(ctx, &plan.conn)?;
        match &plan.action {
            PlanAction::Skip(r) => out.push(skip(&conn, r)),
            PlanAction::MissingCredential => {
                let m = "credential not found on this computer — reconnect";
                conn.status = "needs_attention".into();
                note_error(&mut conn, "credential_missing", m);
                save_conn(ctx, &conn)?;
                out.push(skip(&conn, m));
            }
            PlanAction::Fetch(i) => {
                conn.requests.retain(|t| now.saturating_sub(*t) < DAY);
                conn.requests.push(now);
                conn.last_sync_at = Some(now_rfc3339()?);
                let resp = responses
                    .get(*i)
                    .cloned()
                    .unwrap_or_else(|| Err(FetchError::Network("no answer".into())));
                let v = apply_fetch(ctx, c, &mut conn, now, resp)?;
                save_conn(ctx, &conn)?;
                out.push(v);
            }
            PlanAction::Processor(i) => {
                conn.requests.retain(|t| now.saturating_sub(*t) < DAY);
                conn.requests.push(now);
                conn.last_sync_at = Some(now_rfc3339()?);
                let result = processed.get(*i).cloned().unwrap_or_else(|| {
                    Err(crate::processors::ProcError::Fetch(FetchError::Network(
                        "no answer".into(),
                    )))
                });
                let v = crate::processors::apply(ctx, c, &mut conn, now, result)?;
                save_conn(ctx, &conn)?;
                out.push(v);
            }
        }
    }
    Ok(json!({ "connections": out }))
}

pub(crate) fn error_json(conn: &ConnDoc) -> Value {
    json!({"connection": conn.id, "label": conn.label, "status": conn.status,
        "error": conn.last_error})
}

/// One connection's `/accounts` answer: statuses, links and the staged batch.
fn apply_fetch(
    ctx: &Ctx<'_>,
    c: &Connector,
    conn: &mut ConnDoc,
    now: i64,
    resp: Result<HttpResponse, FetchError>,
) -> CommandResult<Value> {
    let resp = match resp {
        Ok(r) => r,
        Err(e) => {
            let code = match e {
                FetchError::Refused(_) => "refused",
                FetchError::Network(_) => "network",
            };
            note_error(conn, code, &e.to_string());
            backoff(conn, now);
            return Ok(error_json(conn));
        }
    };
    if resp.status != 200 {
        apply_status(conn, resp.status, now);
        return Ok(error_json(conn));
    }
    let set = match simplefin::parse_account_set(&resp.body) {
        Ok(s) => s,
        Err(e) => {
            note_error(
                conn,
                "bad_response",
                &format!("The provider's answer was refused: {e}"),
            );
            backoff(conn, now);
            return Ok(error_json(conn));
        }
    };
    let today =
        simplefin::epoch_date(now, c.utc_offset_secs).map_err(|e| invalid(e.to_string()))?;
    conn.status = "active".into();
    conn.last_error = None;
    conn.failures = 0;
    conn.next_retry_at = None;
    apply_set_meta(ctx, conn, &set, Some(&today.to_string()))?;
    let mut all_links = links(ctx, &conn.id)?;
    let (statement, auto, staged_links) = build_statement(ctx, c, conn, &set, &all_links)?;
    for l in all_links
        .iter_mut()
        .filter(|l| staged_links.contains(&l.id))
    {
        l.last_success = Some(now);
        save_link(ctx, l)?;
    }
    conn.last_success = Some(now);
    retire_pending(ctx, conn)?;
    if statement.row_count() == 0 {
        return Ok(
            json!({"connection": conn.id, "label": conn.label, "status": conn.status,
            "batch": null, "new": 0, "warnings": statement.warnings}),
        );
    }
    let digest: String = Sha256::digest(&resp.body)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let source = format!("SimpleFIN — {}", conn.label);
    let staged = crate::import::stage_statement_with(
        ctx,
        statement,
        "simplefin",
        Some(source),
        digest,
        None,
        None,
        None,
    )?;
    let batch_id = staged
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let mut b = crate::import::load_batch(ctx, &batch_id)?;
    b.feed = Some(conn.id.clone());
    crate::import::save_batch(ctx, &b)?;
    let staged = crate::import::sealed_json(ctx, &batch_id)?;
    let counts = staged.get("counts").cloned().unwrap_or(Value::Null);
    let new = counts.get("new").and_then(Value::as_u64).unwrap_or(0);
    let mut committed = Value::Null;
    if auto && crate::import::auto_committable(&staged) {
        committed = crate::import::commit_batch(ctx, &batch_id)?;
    }
    // The audit entry keeps the sync's own arguments.
    *ctx.audit_args.borrow_mut() = None;
    Ok(json!({
        "connection": conn.id, "label": conn.label, "status": conn.status,
        "batch": batch_id, "counts": counts, "new": new, "committed": committed,
        "errors": conn.errors,
    }))
}

// ----- credential index (unused credentials) -------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
struct IndexEntry {
    id: String,
    /// Epoch seconds the credential was stored.
    at: i64,
}

fn index_key(book: &str) -> String {
    format!("{book}:index")
}

fn index_parse(raw: Option<String>) -> Vec<IndexEntry> {
    raw.and_then(|r| serde_json::from_str(&r).ok())
        .unwrap_or_default()
}

fn index_text(idx: &[IndexEntry]) -> String {
    serde_json::to_string(idx).unwrap_or_else(|_| "[]".into())
}

/// Change the OS store's credential index (best effort: the index only feeds the
/// "Unused credential" list).
fn os_index_change(c: &Connector, book: &str, f: impl FnOnce(&mut Vec<IndexEntry>)) {
    let key = index_key(book);
    let mut idx = index_parse(c.secrets.get(&key).ok().flatten());
    f(&mut idx);
    let _ = c.secrets.put(&key, &index_text(&idx));
}

fn book_index_change(
    ctx: &Ctx<'_>,
    book: &str,
    f: impl FnOnce(&mut Vec<IndexEntry>),
) -> CommandResult<()> {
    let key = index_key(book);
    let mut idx = index_parse(ctx.tx.get_secret(&key)?);
    f(&mut idx);
    ctx.tx.put_secret(&key, &index_text(&idx))?;
    Ok(())
}

fn unused(ctx: &Ctx<'_>, _: crate::builtin::NoArgs) -> CommandResult<Value> {
    let book = ctx.tx.info()?.id;
    let now = ctx.connector.map(Connector::now).unwrap_or(i64::MAX);
    let known: Vec<String> = connections(ctx)?
        .into_iter()
        .filter_map(|c| c.secret_ref.map(|r| r.id))
        .collect();
    let mut entries: Vec<(IndexEntry, &str)> = index_parse(ctx.tx.get_secret(&index_key(&book))?)
        .into_iter()
        .map(|e| (e, "book"))
        .collect();
    if let Some(c) = ctx.connector.filter(|c| c.secrets.available()) {
        entries.extend(
            index_parse(c.secrets.get(&index_key(&book)).ok().flatten())
                .into_iter()
                .map(|e| (e, "os")),
        );
    }
    Ok(Value::Array(
        entries
            .into_iter()
            .filter(|(e, _)| !known.contains(&e.id) && now.saturating_sub(e.at) >= DAY)
            .map(|(e, store)| json!({"credential": e.id, "store": store, "stored_at": e.at}))
            .collect(),
    ))
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CredentialRef {
    /// The credential's id (from `connect.unused`).
    credential: String,
}

fn delete_credential(ctx: &Ctx<'_>, a: CredentialRef) -> CommandResult<Value> {
    let book = ctx.tx.info()?.id;
    if !a.credential.starts_with(&format!("{book}:")) || a.credential == index_key(&book) {
        return Err(invalid("not a credential of this book"));
    }
    if connections(ctx)?
        .iter()
        .any(|c| c.secret_ref.as_ref().is_some_and(|r| r.id == a.credential))
    {
        return Err(rejected(
            "this credential belongs to a connection; disconnect it instead",
        ));
    }
    ctx.tx.delete_secret(&a.credential)?;
    book_index_change(ctx, &book, |idx| idx.retain(|e| e.id != a.credential))?;
    if let Some(c) = ctx.connector {
        let _ = c.secrets.delete(&a.credential);
        os_index_change(c, &book, |idx| idx.retain(|e| e.id != a.credential));
    }
    Ok(json!({"deleted": a.credential}))
}

pub(crate) fn query_escape(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// The statement of a fetch: one section per linked account that came back. Returns
/// the statement, whether every staged section commits automatically, and the links
/// staged.
fn build_statement(
    ctx: &Ctx<'_>,
    c: &Connector,
    conn: &ConnDoc,
    set: &AccountSet,
    all_links: &[LinkDoc],
) -> CommandResult<(Statement, bool, Vec<String>)> {
    let chart = Chart::load(ctx)?;
    let transacted =
        crate::module_settings::get_str(ctx, "bank-feeds.date_source")? == "transacted";
    let mut st = Statement::default();
    let mut auto = true;
    let mut staged = Vec::new();
    let names: BTreeMap<&str, &str> = conn
        .connections
        .iter()
        .map(|s| (s.conn_id.as_str(), s.name.as_str()))
        .collect();
    let mut line = 0_usize;
    for a in &set.accounts {
        let Some(l) = all_links
            .iter()
            .find(|l| l.remote_account_id == a.id && l.active)
        else {
            continue;
        };
        let Some(acc) = l
            .account
            .as_deref()
            .and_then(|x| x.parse::<AccountId>().ok())
            .and_then(|x| chart.get(x))
        else {
            continue;
        };
        let display = format!(
            "{} — {}",
            names
                .get(a.conn_id.as_str())
                .copied()
                .unwrap_or(&conn.label),
            a.name
        );
        let Some(code) = a.currency.as_deref() else {
            st.warnings.push(format!(
                "{display}: left out — its currency is not a standard currency code"
            ));
            continue;
        };
        if acc.commodity.as_str() != code {
            st.warnings.push(format!(
                "{display}: left out — it is in {code}, but {} is in {}",
                chart.full_name(acc.id),
                acc.commodity
            ));
            continue;
        }
        let section = section_of(c, l, a, display, code, transacted, &mut line)?;
        st.sections.push(section);
        staged.push(l.id.clone());
        auto &= l.auto_commit;
    }
    Ok((st, auto && !staged.is_empty(), staged))
}

fn section_of(
    c: &Connector,
    l: &LinkDoc,
    a: &SfAccount,
    display: String,
    code: &str,
    transacted: bool,
    line: &mut usize,
) -> CommandResult<Section> {
    let off = c.utc_offset_secs;
    let date = |t: i64| simplefin::epoch_date(t, off).map_err(|e| invalid(e.to_string()));
    let mut rows = Vec::new();
    for t in &a.transactions {
        if t.pending && !l.include_pending {
            continue;
        }
        *line += 1;
        rows.push(
            simplefin::row_of(t, transacted, off, *line).map_err(|e| invalid(e.to_string()))?,
        );
    }
    let closing = if a.balance_date > 0 {
        Some(ClosingBalance {
            date: date(a.balance_date)?,
            amount: a.balance,
        })
    } else {
        None
    };
    let available = match (a.available, &closing) {
        (Some(v), Some(cl)) => Some(ClosingBalance {
            date: cl.date,
            amount: v,
        }),
        _ => None,
    };
    let period = match (
        rows.iter().map(|r| r.date).min(),
        rows.iter().map(|r| r.date).max(),
    ) {
        (Some(x), Some(y)) => Some((x, y)),
        _ => None,
    };
    Ok(Section {
        account_key: Some(l.account_key.clone()),
        account_name: Some(display),
        account_hint: None,
        currency: CommodityCode::new(code).ok(),
        period,
        closing,
        available,
        rows,
        ..Section::default()
    })
}

/// Pending rows of this connection's earlier staged batches are skipped: the new
/// fetch stages their posted (or still pending) version, and a pending transaction
/// that disappeared at the bank is dropped.
fn retire_pending(ctx: &Ctx<'_>, conn: &ConnDoc) -> CommandResult<()> {
    for d in ctx.tx.docs(DocTable::ImportBatch, None)? {
        let Ok(b) = serde_json::from_value::<crate::import::BatchDoc>(d.json) else {
            continue;
        };
        if b.status != "staged" || b.feed.as_deref() != Some(conn.id.as_str()) {
            continue;
        }
        let mut changed = false;
        for mut r in crate::import::load_rows(ctx, &b.id)? {
            if r.raw.pending && r.overrides.action != Some(crate::import::RowAction::Skip) {
                r.overrides.action = Some(crate::import::RowAction::Skip);
                r.action = crate::import::RowAction::Skip;
                crate::import::save_row(ctx, &r)?;
                changed = true;
            }
        }
        if changed {
            crate::import::sealed_json(ctx, &b.id)?;
        }
    }
    Ok(())
}

fn disconnect(ctx: &Ctx<'_>, a: ConnRef) -> CommandResult<Value> {
    let mut conn = find_conn(ctx, &a.connection)?;
    if let Some(r) = conn.secret_ref.take() {
        delete_secret(ctx, ctx.connector, &r)?;
    }
    conn.status = "revoked".into();
    note_error(
        &mut conn,
        "disconnected",
        "Disconnected: the credential was deleted. Reconnect with a new setup token to sync again.",
    );
    save_conn(ctx, &conn)?;
    for mut l in links(ctx, &conn.id)? {
        l.active = false;
        save_link(ctx, &l)?;
    }
    let mut v = conn_json(ctx, &conn)?;
    if let Some(o) = v.as_object_mut() {
        o.insert(
            "message".into(),
            json!("SimpleFIN cannot be told to revoke access from here: also revoke MoneyKeep's access on your provider's site."),
        );
    }
    Ok(v)
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LabelArgs {
    connection: String,
    label: String,
}

fn set_label(ctx: &Ctx<'_>, a: LabelArgs) -> CommandResult<Value> {
    let mut conn = find_conn(ctx, &a.connection)?;
    let label = mc_core::text::clean(&a.label, 100).text.trim().to_owned();
    if label.is_empty() {
        return Err(invalid("give the label"));
    }
    conn.label = label;
    save_conn(ctx, &conn)?;
    conn_json(ctx, &conn)
}

fn disable(ctx: &Ctx<'_>, a: ConnRef) -> CommandResult<Value> {
    let mut conn = find_conn(ctx, &a.connection)?;
    if conn.status == "revoked" {
        return Err(rejected("the connection is revoked; reconnect instead"));
    }
    conn.status = "disabled".into();
    save_conn(ctx, &conn)?;
    conn_json(ctx, &conn)
}

fn enable(ctx: &Ctx<'_>, a: ConnRef) -> CommandResult<Value> {
    let mut conn = find_conn(ctx, &a.connection)?;
    if conn.status != "disabled" {
        return Err(rejected("the connection is not disabled"));
    }
    conn.status = "active".into();
    save_conn(ctx, &conn)?;
    conn_json(ctx, &conn)
}

/// Home's attention items for feeds: staged feed batches and connections needing
/// attention (used by `connect.attention`).
pub(crate) fn attention(ctx: &Ctx<'_>) -> CommandResult<Value> {
    let mut items = Vec::new();
    let conns = connections(ctx)?;
    for d in ctx.tx.docs(DocTable::ImportBatch, None)? {
        let Ok(b) = serde_json::from_value::<crate::import::BatchDoc>(d.json) else {
            continue;
        };
        if b.status != "staged" {
            continue;
        }
        let Some(feed) = b.feed.as_deref() else {
            continue;
        };
        let n = crate::import::load_rows(ctx, &b.id)?
            .iter()
            .filter(|r| {
                r.class == crate::import::Class::New && r.action != crate::import::RowAction::Skip
            })
            .count();
        if n == 0 {
            continue;
        }
        let provider = match conns.iter().find(|c| c.id == feed) {
            Some(c) => crate::processors::Provider::parse(&c.provider)
                .map_or("SimpleFIN", crate::processors::Provider::title),
            None => "Bank feed",
        };
        let what = match (n == 1, b.format == "processor") {
            (true, true) => "row",
            (false, true) => "rows",
            (true, false) => "transaction",
            (false, false) => "transactions",
        };
        items.push(json!({"kind": "batch", "batch": b.id, "connection": feed,
            "message": format!("{provider}: {n} new {what} to review")}));
    }
    for c in &conns {
        if matches!(c.status.as_str(), "needs_attention" | "revoked")
            && c.last_error
                .as_ref()
                .is_none_or(|e| e.code != "disconnected")
        {
            let why = c
                .last_error
                .as_ref()
                .map_or_else(|| status_label(&c.status).to_owned(), |e| e.message.clone());
            items.push(json!({"kind": "connection", "connection": c.id,
                "message": format!("{}: {why}", c.label)}));
        }
        for l in links(ctx, &c.id)?
            .iter()
            .filter(|l| l.active && l.account.is_some())
        {
            if let Some(a) = &l.attention {
                items.push(json!({"kind": "connection", "connection": c.id,
                    "message": format!("{} — {}: {a}", c.label, l.name)}));
            }
        }
    }
    Ok(Value::Array(items))
}

// ----- a scripted provider for tests and reviews ------------------------------------------

/// A scripted SimpleFIN server answering through the [`Fetcher`] interface (tests and
/// screen reviews; no network). Clone it to keep a handle for changing its answers.
#[derive(Debug, Clone, Default)]
pub struct FakeSimplefin {
    pub state: std::sync::Arc<std::sync::Mutex<FakeState>>,
}

#[derive(Debug, Default)]
pub struct FakeState {
    /// Claim tokens already used (their last path segment).
    pub used: Vec<String>,
    /// `/info` versions.
    pub versions: Vec<String>,
    /// The `/accounts` body.
    pub accounts: String,
    /// Answer `/accounts` with this status instead.
    pub status: Option<u16>,
    /// Requests seen: (method, url, had Basic credentials).
    pub requests: Vec<(HttpMethod, String, bool)>,
    /// The Access URL handed out by claims.
    pub access_url: String,
    /// Delay transaction fetches (`/accounts` with a start date) by this long.
    pub delay_ms: u64,
    /// Answer `/accounts` of balances (the account listing) with this status instead.
    pub list_status: Option<u16>,
}

impl FakeSimplefin {
    pub fn new(accounts: &str) -> Self {
        let f = Self::default();
        if let Ok(mut s) = f.state.lock() {
            s.versions = vec!["1".into(), "2".into()];
            s.accounts = accounts.to_owned();
            s.access_url = "https://demo:s3cret-pass@bridge.test/simplefin".into();
        }
        f
    }

    pub fn set_accounts(&self, body: &str) {
        if let Ok(mut s) = self.state.lock() {
            s.accounts = body.to_owned();
        }
    }

    pub fn set_status(&self, status: Option<u16>) {
        if let Ok(mut s) = self.state.lock() {
            s.status = status;
        }
    }

    pub fn requests(&self) -> Vec<(HttpMethod, String, bool)> {
        self.state
            .lock()
            .map(|s| s.requests.clone())
            .unwrap_or_default()
    }

    /// A setup token for `https://bridge.test/simplefin/claim/<id>`.
    pub fn token(id: &str) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD
            .encode(format!("https://bridge.test/simplefin/claim/{id}"))
    }
}

impl Fetcher for FakeSimplefin {
    fn send(&self, req: &HttpRequest) -> Result<HttpResponse, FetchError> {
        let delay = self.state.lock().map(|s| s.delay_ms).unwrap_or_default();
        if delay > 0 && req.url.contains("start-date=") {
            std::thread::sleep(std::time::Duration::from_millis(delay));
        }
        let mut s = self
            .state
            .lock()
            .map_err(|_| FetchError::Network("fake server unavailable".into()))?;
        s.requests
            .push((req.method, req.url.clone(), req.basic.is_some()));
        let path = req.url.split('?').next().unwrap_or_default().to_owned();
        let ok = |body: &str| {
            Ok(HttpResponse {
                status: 200,
                body: body.as_bytes().to_vec(),
            })
        };
        if req.method == HttpMethod::Post && path.contains("/claim/") {
            let id = path.rsplit('/').next().unwrap_or_default().to_owned();
            if s.used.contains(&id) {
                return Ok(HttpResponse {
                    status: 403,
                    body: Vec::new(),
                });
            }
            s.used.push(id);
            let url = s.access_url.clone();
            return ok(&url);
        }
        if path.ends_with("/info") {
            let v = json!({"versions": s.versions}).to_string();
            return ok(&v);
        }
        if path.ends_with("/accounts") {
            if req.basic.is_none() {
                return Ok(HttpResponse {
                    status: 403,
                    body: Vec::new(),
                });
            }
            let listing = req.url.contains("balances-only=1");
            if let (true, Some(st)) = (listing, s.list_status) {
                return Ok(HttpResponse {
                    status: st,
                    body: Vec::new(),
                });
            }
            if let Some(st) = s.status {
                return Ok(HttpResponse {
                    status: st,
                    body: Vec::new(),
                });
            }
            if s.accounts.len() > req.max_bytes {
                return Err(FetchError::Refused("the answer is too large".into()));
            }
            let body = s.accounts.clone();
            return ok(&body);
        }
        Ok(HttpResponse {
            status: 404,
            body: Vec::new(),
        })
    }
}

/// An in-memory credential store (tests; `available: false` plays a computer without
/// one).
#[derive(Debug, Clone, Default)]
pub struct MemorySecrets {
    pub available: bool,
    pub values: std::sync::Arc<std::sync::Mutex<BTreeMap<String, String>>>,
}

impl MemorySecrets {
    pub fn new(available: bool) -> Self {
        Self {
            available,
            values: std::sync::Arc::default(),
        }
    }

    /// The stored credentials (the "Unused credential" index left out).
    pub fn all(&self) -> BTreeMap<String, String> {
        self.values
            .lock()
            .map(|v| {
                v.iter()
                    .filter(|(k, _)| !k.ends_with(":index"))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl SecretStore for MemorySecrets {
    fn available(&self) -> bool {
        self.available
    }
    fn put(&self, id: &str, secret: &str) -> Result<(), String> {
        if !self.available {
            return Err("no credential store".into());
        }
        self.values
            .lock()
            .map_err(|_| "locked".to_owned())?
            .insert(id.to_owned(), secret.to_owned());
        Ok(())
    }
    fn get(&self, id: &str) -> Result<Option<String>, String> {
        Ok(self
            .values
            .lock()
            .map_err(|_| "locked".to_owned())?
            .get(id)
            .cloned())
    }
    fn delete(&self, id: &str) -> Result<(), String> {
        self.values
            .lock()
            .map_err(|_| "locked".to_owned())?
            .remove(id);
        Ok(())
    }
}

// ----- background runs ------------------------------------------------------------------

/// Runs network commands in the background for a front end that owns a [`Session`]:
/// requests go out on their own threads with no book transaction open, while the
/// session keeps serving other commands; [`NetRunner::poll`] applies finished answers
/// in short writes.
#[derive(Default)]
pub struct NetRunner {
    next: u64,
    jobs: Vec<(u64, std::sync::Arc<std::sync::atomic::AtomicBool>)>,
    done: std::sync::Arc<std::sync::Mutex<Vec<(u64, Fetched)>>>,
    finished: Vec<(u64, CommandResult<Value>)>,
}

impl std::fmt::Debug for NetRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetRunner")
            .field("running", &self.running())
            .finish_non_exhaustive()
    }
}

impl NetRunner {
    /// Start a network command; returns its job id.
    pub fn start(&mut self, s: &mut crate::Session, command: &str, args: Value) -> u64 {
        self.next += 1;
        let id = self.next;
        match s.net_start(command, args) {
            Ok(NetStep::Fetch(job)) => self.spawn(id, job),
            Ok(NetStep::Done(v)) => self.finished.push((id, Ok(v))),
            Err(e) => self.finished.push((id, Err(e))),
        }
        id
    }

    fn spawn(&mut self, id: u64, job: NetJob) {
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.jobs.push((id, cancel.clone()));
        let done = self.done.clone();
        let spawned = std::thread::Builder::new()
            .name("mc-net".into())
            .spawn(move || {
                let f = job.fetch(&cancel);
                if let Ok(mut d) = done.lock() {
                    d.push((id, f));
                }
            });
        if spawned.is_err() {
            self.jobs.retain(|j| j.0 != id);
            self.finished.push((
                id,
                Err(CommandError::Rejected("could not start the request".into())),
            ));
        }
    }

    /// Stop waiting for a job: its answers are discarded and nothing is recorded.
    pub fn cancel(&mut self, id: u64) {
        if let Some((_, c)) = self.jobs.iter().find(|j| j.0 == id) {
            c.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// Jobs still waiting for answers.
    pub fn running(&self) -> Vec<u64> {
        self.jobs.iter().map(|j| j.0).collect()
    }

    /// Apply finished answers; returns the jobs that ended.
    pub fn poll(&mut self, s: &mut crate::Session) -> Vec<(u64, CommandResult<Value>)> {
        let ready: Vec<(u64, Fetched)> = self
            .done
            .lock()
            .map(|mut d| std::mem::take(&mut *d))
            .unwrap_or_default();
        for (id, f) in ready {
            self.jobs.retain(|j| j.0 != id);
            match s.net_resume(f) {
                Ok(NetStep::Fetch(job)) => self.spawn(id, job),
                Ok(NetStep::Done(v)) => self.finished.push((id, Ok(v))),
                Err(e) => self.finished.push((id, Err(e))),
            }
        }
        std::mem::take(&mut self.finished)
    }
}
