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
const PROVIDER: &str = "simplefin";
/// Days re-fetched before the last successful sync (late-posting transactions).
const OVERLAP_DAYS: i32 = 10;
const HOUR: i64 = 3600;
const DAY: i64 = 86_400;
const MAX_PER_DAY: usize = 24;

// ----- injected IO ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
}

/// One HTTPS request. The URL never carries credentials; Basic credentials travel in
/// `basic`. The fetcher must refuse any host other than `authority`.
#[derive(Clone)]
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    pub basic: Option<(String, String)>,
    /// `host[:port]` the request (and any redirect) is restricted to.
    pub authority: String,
    /// Largest body accepted.
    pub max_bytes: usize,
}

impl std::fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("authority", &self.authority)
            .field("basic", &self.basic.as_ref().map(|_| "(hidden)"))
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
    pub fetcher: Box<dyn Fetcher>,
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
    fn now(&self) -> i64 {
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

fn connector<'a>(ctx: &Ctx<'a>) -> CommandResult<&'a Connector> {
    ctx.connector.ok_or_else(|| {
        rejected(
            "this MoneyKeep front end cannot reach the network; use the app or `moneykeep sync`",
        )
    })
}

fn to_doc<T: Serialize>(id: &str, grp: Option<&str>, v: &T) -> CommandResult<Doc> {
    Ok(Doc {
        id: id.to_owned(),
        grp: grp.map(str::to_owned),
        ord: 0,
        json: serde_json::to_value(v)?,
    })
}

fn connections(ctx: &Ctx<'_>) -> CommandResult<Vec<ConnDoc>> {
    let mut v: Vec<ConnDoc> = ctx
        .tx
        .docs(DocTable::Connection, None)?
        .into_iter()
        .map(|d| serde_json::from_value(d.json))
        .collect::<Result<_, _>>()?;
    v.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    Ok(v)
}

fn find_conn(ctx: &Ctx<'_>, r: &str) -> CommandResult<ConnDoc> {
    let r = r.trim();
    connections(ctx)?
        .into_iter()
        .find(|c| c.id == r || c.label.eq_ignore_ascii_case(r))
        .ok_or_else(|| CommandError::NotFound(format!("connection {r:?}")))
}

fn save_conn(ctx: &Ctx<'_>, c: &ConnDoc) -> CommandResult<()> {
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
fn conn_json(ctx: &Ctx<'_>, c: &ConnDoc) -> CommandResult<Value> {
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

fn secret_id(ctx: &Ctx<'_>, conn: &str) -> CommandResult<String> {
    Ok(format!("{}:{conn}", ctx.tx.info()?.id))
}

const NO_SECURE_STORE: &str = "The connection can't be saved securely: this book has no password and this computer has no credential store. Protect the book with a password (Settings > Security) and try again.";

/// Where a new credential will be kept, or the refusal.
fn secret_home(ctx: &Ctx<'_>, c: &Connector) -> CommandResult<&'static str> {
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

fn put_secret(
    ctx: &Ctx<'_>,
    c: &Connector,
    home: &str,
    id: &str,
    value: &str,
) -> CommandResult<()> {
    if home == "book" {
        ctx.tx.put_secret(id, value)?;
        Ok(())
    } else {
        c.secrets
            .put(id, value)
            .map_err(|e| rejected(format!("the credential store refused the credential: {e}")))
    }
}

fn get_secret(ctx: &Ctx<'_>, c: &Connector, r: &SecretRef) -> CommandResult<Option<String>> {
    if r.store == "book" {
        Ok(ctx.tx.get_secret(&r.id)?)
    } else {
        c.secrets
            .get(&r.id)
            .map_err(|e| rejected(format!("the credential store could not be read: {e}")))
    }
}

fn delete_secret(ctx: &Ctx<'_>, c: Option<&Connector>, r: &SecretRef) -> CommandResult<()> {
    if r.store == "book" {
        ctx.tx.delete_secret(&r.id)?;
    } else if let Some(c) = c {
        c.secrets
            .delete(&r.id)
            .map_err(|e| rejected(format!("the credential store refused: {e}")))?;
    }
    Ok(())
}

// ----- requests ------------------------------------------------------------------------

fn send(c: &Connector, req: &HttpRequest) -> Result<HttpResponse, FetchError> {
    c.fetcher.send(req)
}

fn get_req(access: &AccessUrl, path_query: &str, max: usize) -> HttpRequest {
    HttpRequest {
        method: HttpMethod::Get,
        url: format!("{}{path_query}", access.url.base()),
        basic: Some((access.user().to_owned(), access.password().to_owned())),
        authority: access.url.authority(),
        max_bytes: max,
    }
}

/// Choose the protocol version (`GET /info`).
fn version_of(c: &Connector, access: &AccessUrl) -> u8 {
    match send(c, &get_req(access, "/info", 64 * 1024)) {
        Ok(r) if r.status == 200 => simplefin::parse_info(&r.body)
            .map(|v| simplefin::choose_version(&v))
            .unwrap_or(1),
        _ => 1,
    }
}

// ----- commands ------------------------------------------------------------------------

pub(crate) fn register(r: &mut Registry) {
    r.add_in(
        MODULE,
        "connect.providers",
        "Bank-feed providers and whether credentials can be kept safely here",
        false,
        providers,
    );
    r.add_in(
        MODULE,
        "connect.add",
        "Connect a provider with a setup token (handles a credential; not offered over MCP)",
        true,
        add,
    );
    r.add_in(
        MODULE,
        "connect.list",
        "Bank-feed connections (host only, never credentials)",
        false,
        list,
    );
    r.add_in(
        MODULE,
        "connect.get",
        "One bank-feed connection with its remote accounts",
        false,
        get,
    );
    r.add_in(
        MODULE,
        "connect.link_account",
        "Link a remote account to a MoneyKeep account (or ignore it)",
        true,
        link_account,
    );
    r.add_in(
        MODULE,
        "connect.sync",
        "Fetch new transactions and stage them for review",
        true,
        sync,
    );
    r.add_in(
        MODULE,
        "connect.disconnect",
        "Delete a connection's credential (not offered over MCP)",
        true,
        disconnect,
    );
    r.add_in(
        MODULE,
        "connect.set_label",
        "Rename a connection",
        true,
        set_label,
    );
    r.add_in(
        MODULE,
        "connect.disable",
        "Stop syncing a connection",
        true,
        disable,
    );
    r.add_in(
        MODULE,
        "connect.enable",
        "Sync a disabled connection again",
        true,
        enable,
    );
    r.add_in(
        MODULE,
        "connect.attention",
        "Staged feed batches and connections needing attention",
        false,
        attention_cmd,
    );
}

fn attention_cmd(ctx: &Ctx<'_>, _: crate::builtin::NoArgs) -> CommandResult<Value> {
    attention(ctx)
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

fn add(ctx: &Ctx<'_>, a: AddArgs) -> CommandResult<Value> {
    // Neither the token nor anything derived from it reaches the audit log.
    *ctx.audit_args.borrow_mut() = Some(json!({
        "provider": a.provider, "label": a.label, "confirm": a.confirm,
    }));
    ctx.quiet_noop.set(true);
    if a.provider.as_deref().is_some_and(|p| p != PROVIDER) {
        return Err(invalid("provider is simplefin"));
    }
    let claim =
        simplefin::decode_setup_token(&a.setup_input).map_err(|e| invalid(e.to_string()))?;
    let host = claim.url.host.clone();
    if !a.confirm {
        return Ok(json!({
            "confirm": {"host": host},
            "message": format!("MoneyKeep will contact {host} to claim this token. Continue?"),
        }));
    }
    let c = connector(ctx)?;
    let home = secret_home(ctx, c)?;
    let resp = send(
        c,
        &HttpRequest {
            method: HttpMethod::Post,
            url: claim.url.base(),
            basic: None,
            authority: claim.url.authority(),
            max_bytes: 8 * 1024,
        },
    )
    .map_err(|e| rejected(format!("the claim failed: {e}")))?;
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
    let access = simplefin::parse_access_url(&resp.body).map_err(|e| rejected(e.to_string()))?;
    let credential = String::from_utf8_lossy(&resp.body).trim().to_owned();
    let id = mc_core::Id::<()>::new().to_string();
    let sid = secret_id(ctx, &id)?;
    put_secret(ctx, c, home, &sid, &credential)?;
    let version = version_of(c, &access);
    let label = a
        .label
        .map(|l| mc_core::text::clean(&l, 100).text.trim().to_owned())
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| access.url.host.clone());
    let mut conn = ConnDoc {
        id: id.clone(),
        provider: PROVIDER.into(),
        label,
        status: "active".into(),
        secret_ref: Some(SecretRef {
            store: home.into(),
            id: sid,
        }),
        created_at: now_rfc3339()?,
        last_sync_at: None,
        last_success: None,
        last_error: None,
        host: access.url.host.clone(),
        version,
        connections: Vec::new(),
        errors: Vec::new(),
        requests: Vec::new(),
        failures: 0,
        next_retry_at: None,
    };
    // The remote accounts (balances only).
    let q = format!("/accounts?version={version}&balances-only=1");
    match send(c, &get_req(&access, &q, simplefin::MAX_RESPONSE_BYTES)) {
        Ok(r) if r.status == 200 => match simplefin::parse_account_set(&r.body) {
            Ok(set) => {
                apply_set_meta(ctx, &mut conn, &set, None)?;
            }
            Err(e) => note_error(&mut conn, "bad_response", &e.to_string()),
        },
        Ok(r) => apply_status(&mut conn, r.status, c.now()),
        Err(e) => note_error(&mut conn, "network", &e.to_string()),
    }
    save_conn(ctx, &conn)?;
    conn_json(ctx, &conn)
}

fn note_error(c: &mut ConnDoc, code: &str, message: &str) {
    c.last_error = Some(ErrorNote {
        code: code.into(),
        message: message.into(),
    });
}

/// Connection status for a non-200 answer.
fn apply_status(c: &mut ConnDoc, status: u16, now: i64) {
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

fn backoff(c: &mut ConnDoc, now: i64) {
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

fn sync(ctx: &Ctx<'_>, a: SyncArgs) -> CommandResult<Value> {
    ctx.quiet_noop.set(true);
    let c = connector(ctx)?;
    let now = c.now();
    let targets: Vec<ConnDoc> = match &a.connection {
        Some(r) => vec![find_conn(ctx, r)?],
        None => connections(ctx)?
            .into_iter()
            .filter(|x| matches!(x.status.as_str(), "active" | "needs_attention"))
            .collect(),
    };
    let interval = crate::module_settings::get_i64(ctx, "bank-feeds.sync_interval_hours")?.max(1);
    let mut out = Vec::new();
    for mut conn in targets {
        if a.scheduled
            && conn
                .last_success
                .is_some_and(|t| now.saturating_sub(t) < interval * HOUR)
        {
            continue;
        }
        let result = sync_one(ctx, c, &mut conn, now, a.now)?;
        save_conn(ctx, &conn)?;
        out.push(result);
    }
    Ok(json!({ "connections": out }))
}

fn skip(conn: &ConnDoc, reason: &str) -> Value {
    json!({"connection": conn.id, "label": conn.label, "status": conn.status, "skipped": reason})
}

fn sync_one(
    ctx: &Ctx<'_>,
    c: &Connector,
    conn: &mut ConnDoc,
    now: i64,
    by_user: bool,
) -> CommandResult<Value> {
    match conn.status.as_str() {
        "disabled" => return Ok(skip(conn, "the connection is disabled")),
        "revoked" => {
            return Ok(skip(
                conn,
                "access was revoked; reconnect with a new setup token",
            ));
        }
        _ => {}
    }
    conn.requests.retain(|t| now.saturating_sub(*t) < DAY);
    if conn.requests.len() >= MAX_PER_DAY {
        return Ok(skip(conn, "24 syncs today already; try again tomorrow"));
    }
    if !by_user {
        if conn.requests.iter().any(|t| now.saturating_sub(*t) < HOUR) {
            return Ok(skip(conn, "synced less than an hour ago"));
        }
        if conn.next_retry_at.is_some_and(|t| now < t) {
            return Ok(skip(conn, "waiting before the next try"));
        }
    }
    let Some(sref) = conn.secret_ref.clone() else {
        return Ok(skip(conn, "the connection has no credential; reconnect"));
    };
    let Some(credential) = get_secret(ctx, c, &sref)? else {
        conn.status = "needs_attention".into();
        note_error(
            conn,
            "credential_missing",
            "credential not found on this computer — reconnect",
        );
        return Ok(skip(
            conn,
            "credential not found on this computer — reconnect",
        ));
    };
    let access = simplefin::parse_access_url(credential.as_bytes())
        .map_err(|_| rejected("the stored credential is damaged; reconnect"))?;
    let mut all_links = links(ctx, &conn.id)?;
    let linked: Vec<usize> = all_links
        .iter()
        .enumerate()
        .filter(|(_, l)| l.active && l.account.is_some())
        .map(|(i, _)| i)
        .collect();
    if linked.is_empty() {
        return Ok(skip(conn, "no remote account is linked yet"));
    }
    let today =
        simplefin::epoch_date(now, c.utc_offset_secs).map_err(|e| invalid(e.to_string()))?;
    let history = crate::module_settings::get_i64(ctx, "bank-feeds.history_days_first_sync")?;
    let history = i32::try_from(history).unwrap_or(90);
    let mut start = today;
    for i in &linked {
        let Some(l) = all_links.get(*i) else { continue };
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
    let pending = linked
        .iter()
        .filter_map(|i| all_links.get(*i))
        .any(|l| l.include_pending);
    let mut q = format!(
        "/accounts?version={}&start-date={}",
        conn.version,
        simplefin::date_epoch(start)
    );
    if pending {
        q.push_str("&pending=1");
    }
    for i in &linked {
        if let Some(l) = all_links.get(*i) {
            q.push_str("&account=");
            q.push_str(&query_escape(&l.remote_account_id));
        }
    }
    conn.requests.push(now);
    conn.last_sync_at = Some(now_rfc3339()?);
    let resp = match send(c, &get_req(&access, &q, simplefin::MAX_RESPONSE_BYTES)) {
        Ok(r) => r,
        Err(e) => {
            let code = match e {
                FetchError::Refused(_) => "refused",
                FetchError::Network(_) => "network",
            };
            note_error(conn, code, &e.to_string());
            backoff(conn, now);
            return Ok(
                json!({"connection": conn.id, "label": conn.label, "status": conn.status,
                "error": conn.last_error}),
            );
        }
    };
    if resp.status != 200 {
        apply_status(conn, resp.status, now);
        return Ok(
            json!({"connection": conn.id, "label": conn.label, "status": conn.status,
            "error": conn.last_error}),
        );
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
            return Ok(
                json!({"connection": conn.id, "label": conn.label, "status": conn.status,
                "error": conn.last_error}),
            );
        }
    };
    conn.status = "active".into();
    conn.last_error = None;
    conn.failures = 0;
    conn.next_retry_at = None;
    apply_set_meta(ctx, conn, &set, Some(&today.to_string()))?;
    all_links = links(ctx, &conn.id)?;
    let (statement, auto, staged_links) = build_statement(ctx, c, conn, &set, &all_links)?;
    // Seen accounts were fetched successfully.
    for l in all_links
        .iter_mut()
        .filter(|l| staged_links.contains(&l.id))
    {
        l.last_success = Some(now);
        save_link(ctx, l)?;
    }
    conn.last_success = Some(now);
    let fetched: Vec<String> = statement
        .sections
        .iter()
        .flat_map(|s| s.rows.iter().filter_map(|r| r.external_id.clone()))
        .collect();
    retire_pending(ctx, conn, &fetched)?;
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

fn query_escape(s: &str) -> String {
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
fn retire_pending(ctx: &Ctx<'_>, conn: &ConnDoc, _fetched: &[String]) -> CommandResult<()> {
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
        let provider = if conns.iter().any(|c| c.id == feed) {
            "SimpleFIN"
        } else {
            "Bank feed"
        };
        let s = if n == 1 { "" } else { "s" };
        items.push(json!({"kind": "batch", "batch": b.id, "connection": feed,
            "message": format!("{provider}: {n} new transaction{s} to review")}));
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

    pub fn all(&self) -> BTreeMap<String, String> {
        self.values.lock().map(|v| v.clone()).unwrap_or_default()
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
