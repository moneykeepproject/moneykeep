//! SnapTrade brokerage connections with personal keys (connectivity-brokerage.md part
//! B): connect with the client id and consumer key, list accounts, and sync activities
//! (paged), positions and balances into investment batches. Never calls register-user
//! or the connection-refresh operation. Requests are signed per
//! `mc_import::snaptrade` (doc URLs there).

use std::collections::BTreeMap;

use mc_core::{Date, Decimal};
use mc_import::snaptrade::{self as st, Account, Activity, Holding};
use mc_import::{ClosingBalance, Position, Section, SectionKind, Statement};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::connect::{
    ConnDoc, Connector, FetchError, HttpMethod, HttpRequest, HttpResponse, backoff, note_error,
};
use crate::{CommandError, CommandResult, Ctx};

pub(crate) const PROVIDER: &str = "snaptrade";
pub(crate) const MODULE: &str = "investments";
/// Days re-read before the last synced trade date (data arrives a day late).
const OVERLAP_DAYS: i32 = 10;
/// Most waits on a 429 before giving up for this sync.
const MAX_RETRIES: usize = 3;
/// Longest wait honoured from `Retry-After` (seconds).
const MAX_WAIT: u64 = 30;
/// Activities re-sent with a new id: same content within this many days.
const SAME_WITHIN: i64 = 3;

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::InvalidArgs(m.into())
}

/// The personal key (never printed).
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Key {
    pub client_id: String,
    pub consumer_key: String,
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(hidden)")
    }
}

pub(crate) fn key_from_input(client_id: &str, consumer_key: &str) -> CommandResult<Key> {
    let id = client_id.trim();
    let key = consumer_key.trim();
    if id.is_empty() || key.is_empty() {
        return Err(invalid(
            "paste the personal client id and consumer key from the SnapTrade dashboard",
        ));
    }
    let ok = |s: &str| s.len() <= 200 && s.chars().all(|c| c.is_ascii_graphic());
    if !ok(id) || !ok(key) {
        return Err(invalid(
            "the client id or consumer key has characters a key never has",
        ));
    }
    Ok(Key {
        client_id: id.to_owned(),
        consumer_key: key.to_owned(),
    })
}

pub(crate) fn key_text(k: &Key) -> String {
    serde_json::to_string(k).unwrap_or_default()
}

pub(crate) fn key_parse(text: &str) -> Option<Key> {
    serde_json::from_str(text).ok()
}

/// A signed GET of `/api/v1{path}` with `extra` query parameters before `clientId`
/// and `timestamp`.
pub(crate) fn request(k: &Key, path: &str, extra: &str, now: i64) -> HttpRequest {
    let path = format!("{}{path}", st::BASE);
    let mut query = String::new();
    if !extra.is_empty() {
        query.push_str(extra);
        query.push('&');
    }
    query.push_str(&format!(
        "clientId={}&timestamp={now}",
        crate::connect::query_escape(&k.client_id)
    ));
    let sig = st::signature(&k.consumer_key, &path, &query, None);
    HttpRequest {
        method: HttpMethod::Get,
        url: format!("https://{}{path}?{query}", st::HOST),
        basic: None,
        authority: st::HOST.into(),
        max_bytes: st::MAX_RESPONSE_BYTES,
        headers: vec![
            ("Accept".into(), "application/json".into()),
            ("Signature".into(), sig),
        ],
        body: None,
        allow_http: false,
    }
}

/// The accounts request (connect check and every sync).
pub(crate) fn accounts_request(k: &Key, now: i64) -> HttpRequest {
    request(k, "/accounts/all", "", now)
}

/// A refusal in words: a timestamp complaint points at the computer's clock.
pub(crate) fn refusal(status: u16, body: &[u8]) -> (String, String) {
    let text =
        String::from_utf8_lossy(body.get(..body.len().min(2000)).unwrap_or(&[])).to_lowercase();
    if status == 401 && (text.contains("timestamp") || text.contains("clock")) {
        return (
            "clock".into(),
            "SnapTrade refused the request time. Check your computer's clock".into(),
        );
    }
    match status {
        401 | 403 => (
            "rejected".into(),
            "SnapTrade rejected the personal key — paste a new client id and consumer key".into(),
        ),
        429 => (
            "rate_limited".into(),
            "SnapTrade asked MoneyKeep to slow down; it will try again later.".into(),
        ),
        s => (
            "server".into(),
            format!("SnapTrade answered with HTTP {s}; MoneyKeep will try again later."),
        ),
    }
}

// ----- sync job -----------------------------------------------------------------------------

#[derive(Clone)]
pub struct SnapJob {
    pub(crate) key: Key,
    /// (link id, remote account id, first day).
    pub(crate) accounts: Vec<(String, String, Date)>,
    pub(crate) end: Date,
    pub(crate) base: String,
    pub(crate) now: i64,
}

impl std::fmt::Debug for SnapJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SnapJob")
            .field("accounts", &self.accounts.len())
            .finish_non_exhaustive()
    }
}

/// One account's data.
#[derive(Debug, Clone)]
pub struct AccountData {
    pub link: String,
    pub activities: Vec<Activity>,
    pub holdings: Vec<Holding>,
    pub cash: Option<Decimal>,
    pub pages: Vec<u64>,
}

#[derive(Debug, Clone)]
pub enum SnapResult {
    Ok {
        accounts: Vec<Account>,
        data: Vec<AccountData>,
    },
    Status(u16, Vec<u8>),
    Fetch(FetchError),
    Parse(String),
    Cancelled,
}

type Send<'a> = dyn FnMut(HttpRequest) -> Option<Result<HttpResponse, FetchError>> + 'a;

/// Send with `429` + `Retry-After` honoured (waiting with no transaction open).
fn call(send: &mut Send<'_>, req: &HttpRequest) -> Result<Vec<u8>, SnapResult> {
    for attempt in 0..=MAX_RETRIES {
        let r = match send(req.clone()) {
            None => return Err(SnapResult::Cancelled),
            Some(Err(e)) => return Err(SnapResult::Fetch(e)),
            Some(Ok(r)) => r,
        };
        if r.status == 200 {
            return Ok(r.body);
        }
        if r.status == 429 && attempt < MAX_RETRIES {
            let wait = r.retry_after.unwrap_or(2).min(MAX_WAIT);
            std::thread::sleep(std::time::Duration::from_secs(wait));
            continue;
        }
        return Err(SnapResult::Status(r.status, r.body));
    }
    Err(SnapResult::Status(429, Vec::new()))
}

/// Read accounts, then each linked account's activities (paged by `offset` until
/// `offset + returned ≥ total`), positions and balances.
pub(crate) fn run(job: &SnapJob, send: &mut Send<'_>) -> SnapResult {
    let parse = |e: mc_import::ImportError| SnapResult::Parse(e.to_string());
    let accounts = match call(send, &accounts_request(&job.key, job.now)) {
        Ok(b) => match st::accounts(&b) {
            Ok(a) => a,
            Err(e) => return parse(e),
        },
        Err(e) => return e,
    };
    let mut data = Vec::new();
    for (link, remote, start) in &job.accounts {
        let id = crate::connect::query_escape(remote);
        let mut acts = Vec::new();
        let mut pages = Vec::new();
        let mut offset: u64 = 0;
        loop {
            let extra = format!(
                "startDate={start}&endDate={}&offset={offset}&limit={}",
                job.end,
                st::PAGE
            );
            let body = match call(
                send,
                &request(
                    &job.key,
                    &format!("/accounts/{id}/activities"),
                    &extra,
                    job.now,
                ),
            ) {
                Ok(b) => b,
                Err(e) => return e,
            };
            let (page, total) = match st::activities(&body) {
                Ok(x) => x,
                Err(e) => return parse(e),
            };
            pages.push(offset);
            let n = page.len() as u64;
            acts.extend(page);
            offset = offset.saturating_add(n);
            if n == 0 || offset >= total || pages.len() >= 1000 {
                break;
            }
        }
        let holdings = match call(
            send,
            &request(&job.key, &format!("/accounts/{id}/positions"), "", job.now),
        ) {
            Ok(b) => match st::positions(&b) {
                Ok(h) => h,
                Err(e) => return parse(e),
            },
            Err(e) => return e,
        };
        let cash = match call(
            send,
            &request(&job.key, &format!("/accounts/{id}/balances"), "", job.now),
        ) {
            Ok(b) => match st::cash(&b, &job.base) {
                Ok(c) => c,
                Err(e) => return parse(e),
            },
            Err(e) => return e,
        };
        data.push(AccountData {
            link: link.clone(),
            activities: acts,
            holdings,
            cash,
            pages,
        });
    }
    SnapResult::Ok { accounts, data }
}

// ----- links -----------------------------------------------------------------------------------

fn sync_text(a: &Account) -> String {
    if a.disabled {
        return "Reconnect this brokerage in the SnapTrade dashboard".into();
    }
    if !a.initial_sync_completed {
        return "initial sync not completed".into();
    }
    match &a.last_successful_sync {
        Some(t) => format!("last synced {}", t.get(..10).unwrap_or(t)),
        None => "synced".into(),
    }
}

/// Create or refresh links for SnapTrade's accounts.
pub(crate) fn apply_accounts(ctx: &Ctx<'_>, conn: &ConnDoc, list: &[Account]) -> CommandResult<()> {
    let existing = crate::connect::links_of(ctx, &conn.id)?;
    for a in list {
        let id = crate::connect::link_id_of(&conn.id, &a.id);
        let mut l = existing
            .iter()
            .find(|l| l.id == id)
            .cloned()
            .unwrap_or_else(|| {
                crate::connect::new_link(
                    conn,
                    &id,
                    &a.id,
                    &format!("snaptrade:{}:{}", conn.id, a.id),
                )
            });
        l.name = if a.masked.is_empty() {
            a.name.clone()
        } else {
            format!("{} {}", a.name, a.masked)
        };
        l.currency = a.currency.clone();
        let mut r = l.remote.clone().unwrap_or_default();
        r.kind = a.kind.clone();
        r.masked = a.masked.clone();
        r.institution = a.institution.clone();
        r.status = sync_text(a);
        r.acct_id = a.id.clone();
        r.disabled = a.disabled;
        l.attention = a
            .disabled
            .then(|| "Reconnect this brokerage in the SnapTrade dashboard".to_owned());
        l.remote = Some(r);
        crate::connect::save_link_doc(ctx, &l)?;
    }
    Ok(())
}

// ----- plan and apply ------------------------------------------------------------------------

pub(crate) fn plan(
    ctx: &Ctx<'_>,
    c: &Connector,
    conn: &ConnDoc,
    secret: &str,
    by_user: bool,
) -> CommandResult<Result<SnapJob, String>> {
    let Some(key) = key_parse(secret) else {
        return Ok(Err("the stored credential is damaged; reconnect".into()));
    };
    let now = c.now();
    if !by_user {
        let hours = crate::module_settings::get_i64(ctx, "brokerage.sync_interval_hours")?.max(6);
        if conn
            .last_success
            .is_some_and(|t| now.saturating_sub(t) < hours * 3600)
        {
            return Ok(Err(format!("synced less than {hours} hours ago")));
        }
    }
    let today = mc_import::simplefin::epoch_date(now, c.utc_offset_secs)
        .map_err(|e| invalid(e.to_string()))?;
    let history = crate::module_settings::get_i64(ctx, "brokerage.history_days_first_sync")?;
    let history = i32::try_from(history).unwrap_or(365);
    let mut accounts = Vec::new();
    for l in crate::connect::links_of(ctx, &conn.id)? {
        let Some(r) = l.remote.clone() else { continue };
        if !l.active || l.account.is_none() || r.kind != "investment" {
            continue;
        }
        let start = match r.last_trade {
            Some(d) => d.add_days(-OVERLAP_DAYS).unwrap_or(d),
            None => l
                .sync_from
                .or_else(|| today.add_days(-history))
                .unwrap_or(today),
        };
        accounts.push((l.id.clone(), l.remote_account_id.clone(), start));
    }
    if accounts.is_empty() {
        return Ok(Err("no remote account is linked yet".into()));
    }
    Ok(Ok(SnapJob {
        key,
        accounts,
        end: today,
        base: ctx.tx.info()?.base_currency,
        now,
    }))
}

fn fail(conn: &mut ConnDoc, now: i64, code: &str, m: &str, attention: bool) -> Value {
    if attention {
        conn.status = "needs_attention".into();
    } else {
        backoff(conn, now);
    }
    note_error(conn, code, m);
    crate::connect::error_json(conn)
}

/// Apply a SnapTrade sync in the sync's write.
pub(crate) fn apply(
    ctx: &Ctx<'_>,
    c: &Connector,
    conn: &mut ConnDoc,
    now: i64,
    result: SnapResult,
) -> CommandResult<Value> {
    let (accounts, data) = match result {
        SnapResult::Ok { accounts, data } => (accounts, data),
        SnapResult::Status(s, body) => {
            let (code, m) = refusal(s, &body);
            return Ok(fail(conn, now, &code, &m, matches!(s, 401 | 403)));
        }
        SnapResult::Fetch(e) => return Ok(fail(conn, now, "network", &e.to_string(), false)),
        SnapResult::Parse(m) => {
            return Ok(fail(
                conn,
                now,
                "bad_response",
                &format!("The answer was refused: {m}"),
                false,
            ));
        }
        SnapResult::Cancelled => {
            return Err(CommandError::Coded {
                code: "cancelled",
                message: "Cancelled; nothing was recorded.".into(),
            });
        }
    };
    conn.status = "active".into();
    conn.last_error = None;
    conn.failures = 0;
    conn.next_retry_at = None;
    conn.last_success = Some(now);
    apply_accounts(ctx, conn, &accounts)?;
    let base = ctx.tx.info()?.base_currency;
    let today = mc_import::simplefin::epoch_date(now, c.utc_offset_secs)
        .map_err(|e| invalid(e.to_string()))?;
    let mut links = crate::connect::links_of(ctx, &conn.id)?;
    let mut statement = Statement::default();
    let mut digest = Vec::new();
    let mut pages = Vec::new();
    let mut line = 0usize;
    for d in &data {
        let Some(l) = links.iter_mut().find(|l| l.id == d.link) else {
            continue;
        };
        let Some(account) = l.account.clone().and_then(|a| a.parse().ok()) else {
            continue;
        };
        pages.push(json!({"account": l.name, "offsets": d.pages}));
        let mut r = l.remote.clone().unwrap_or_default();
        // Re-sent activities: a new id with the content of one seen in the last days
        // takes the earlier id (the pipeline then classes it a duplicate).
        let mut acts = d.activities.clone();
        let mut notes: BTreeMap<String, String> = BTreeMap::new();
        // Only activities of earlier syncs whose id is no longer listed count.
        let earlier = r.seen.clone();
        let listed: std::collections::HashSet<String> = acts.iter().map(|a| a.id.clone()).collect();
        for a in &mut acts {
            let hash = a.content_hash();
            if let Some((old_id, old_date)) = earlier.get(&hash).cloned() {
                if old_id != a.id
                    && !listed.contains(&old_id)
                    && a.date
                        .is_some_and(|dt| old_date.days_until(dt).abs() <= SAME_WITHIN)
                {
                    notes.insert(
                        old_id.clone(),
                        "Same as an earlier transaction (the provider changed its id)".into(),
                    );
                    a.id = old_id;
                    continue;
                }
            }
            if let Some(dt) = a.date {
                r.seen.insert(hash, (a.id.clone(), dt));
                if r.last_trade.is_none_or(|x| dt > x) {
                    r.last_trade = Some(dt);
                }
            }
        }
        // Keep the memory of seen activities bounded.
        if r.seen.len() > 5000 {
            let mut v: Vec<(String, (String, Date))> =
                std::mem::take(&mut r.seen).into_iter().collect();
            v.sort_by_key(|(_, (_, d))| std::cmp::Reverse(*d));
            v.truncate(5000);
            r.seen = v.into_iter().collect();
        }
        let held = |key: &str, date: Date| -> Option<Decimal> {
            crate::inv_import::book_quantity_before(ctx, account, key, date)
                .ok()
                .flatten()
        };
        let mut mapped = st::map(&acts, &base, &d.holdings, &held);
        for row in &mut mapped.inv_rows {
            line += 1;
            row.line = line;
            if let Some(n) = row.external_id.as_ref().and_then(|i| notes.get(i)) {
                row.notes.push(n.clone());
            }
        }
        for row in &mut mapped.cash_rows {
            line += 1;
            row.line = line;
        }
        statement.warnings.extend(mapped.warnings);
        let dates: Vec<Date> = mapped
            .inv_rows
            .iter()
            .map(|r| r.date)
            .chain(mapped.cash_rows.iter().map(|r| r.date))
            .collect();
        let positions = d
            .holdings
            .iter()
            .filter_map(|h| {
                Some(Position {
                    security: h.symbol.key()?,
                    quantity: h.units,
                    price: h.price,
                    market_value: None,
                    as_of: Some(today),
                })
            })
            .collect();
        statement.sections.push(Section {
            account_key: Some(l.account_key.clone()),
            account_name: Some(format!("{} — {}", conn.label, l.name)),
            account_hint: Some(r.masked.trim_start_matches('*').to_owned())
                .filter(|x| !x.is_empty()),
            currency: mc_core::CommodityCode::new(&base).ok(),
            period: match (dates.iter().min(), dates.iter().max()) {
                (Some(a), Some(b)) => Some((*a, *b)),
                _ => None,
            },
            kind: SectionKind::Investment,
            securities: mapped.securities,
            inv_rows: mapped.inv_rows,
            rows: mapped.cash_rows,
            positions,
            cash_balance: d.cash.map(|amount| ClosingBalance {
                date: today,
                amount,
            }),
            as_of: Some(today),
            ..Section::default()
        });
        digest.extend_from_slice(serde_json::to_string(&acts).unwrap_or_default().as_bytes());
        l.remote = Some(r);
        l.last_success = Some(now);
        l.last_seen = Some(today.to_string());
        crate::connect::save_link_doc(ctx, l)?;
    }
    crate::inv_import::store_feed_prices(ctx, &statement, "SnapTrade")?;
    let any = statement.sections.iter().any(|s| {
        !s.inv_rows.is_empty()
            || !s.rows.is_empty()
            || !s.positions.is_empty()
            || s.cash_balance.is_some()
    });
    if !any {
        return Ok(
            json!({"connection": conn.id, "label": conn.label, "status": conn.status,
            "batch": null, "new": 0, "pages": pages, "warnings": statement.warnings}),
        );
    }
    let staged = crate::connect::stage_feed(
        ctx,
        conn,
        statement,
        "snaptrade",
        format!("SnapTrade — {}", conn.label),
        &digest,
    )?;
    let batch = staged
        .get("batch")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let holdings = crate::inv_import::feed_holdings(ctx, conn, &batch, "SnapTrade")?;
    let mut out = staged;
    if let Some(o) = out.as_object_mut() {
        o.insert("holdings".into(), holdings);
        o.insert("pages".into(), json!(pages));
    }
    Ok(out)
}

/// The new connection's record after the accounts check.
pub(crate) fn new_conn(
    ctx: &Ctx<'_>,
    conn: &str,
    label: Option<String>,
    home: &str,
    sid: &str,
) -> CommandResult<ConnDoc> {
    let label = label
        .map(|l| mc_core::text::clean(&l, 100).text.trim().to_owned())
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| "SnapTrade".to_owned());
    crate::connect::blank_conn(ctx, conn, PROVIDER, &label, home, sid, st::HOST)
}

// ----- a scripted SnapTrade API for tests and reviews ---------------------------------------

/// A scripted SnapTrade API answering through the fetcher interface (tests and screen
/// reviews; no network). It checks every request's signature with its consumer key,
/// shaped after the vendor's documented responses.
#[derive(Debug, Clone, Default)]
pub struct FakeSnaptrade {
    pub state: std::sync::Arc<std::sync::Mutex<FakeSnapState>>,
}

#[derive(Debug, Default)]
pub struct FakeSnapState {
    pub client_id: String,
    pub consumer_key: String,
    /// `results` of list-all-accounts.
    pub accounts: Vec<Value>,
    /// Activities by account id.
    pub activities: BTreeMap<String, Vec<Value>>,
    pub positions: BTreeMap<String, Vec<Value>>,
    pub balances: BTreeMap<String, Vec<Value>>,
    /// Answer this many requests with 429 and `Retry-After` first.
    pub throttle: usize,
    pub retry_after: u64,
    /// Answer every request with this status (and body).
    pub status: Option<(u16, String)>,
    /// URLs seen and whether the signature was right.
    pub requests: Vec<(String, bool)>,
}

impl FakeSnaptrade {
    pub fn with<T>(&self, f: impl FnOnce(&mut FakeSnapState) -> T) -> Option<T> {
        self.state.lock().ok().map(|mut s| f(&mut s))
    }

    pub fn requests(&self) -> Vec<(String, bool)> {
        self.state
            .lock()
            .map(|s| s.requests.clone())
            .unwrap_or_default()
    }

    /// Two accounts (one investment, one deposit) with the test key.
    pub fn standard() -> Self {
        let f = FakeSnaptrade::default();
        f.with(|s| {
            s.client_id = "TESTCLIENT".into();
            s.consumer_key = "test-consumer-key".into();
            s.retry_after = 2;
            s.accounts = vec![
                json!({"kind": "investment", "id": "acct-1", "connection_id": "conn-1",
                    "display_name": "Schwab Individual", "masked_account_number": "****8443",
                    "institution_name": "Schwab",
                    "sync_status": {"transactions": {"initial_sync_completed": true,
                        "last_successful_sync": "2026-10-03T00:00:00.000Z",
                        "first_transaction_date": "2020-01-02T00:00:00.000Z"}},
                    "net_value": {"amount": 2311.7, "currency": "USD"}}),
                json!({"kind": "deposit", "id": "acct-2", "connection_id": "conn-1",
                    "display_name": "Schwab Checking", "masked_account_number": "****1290",
                    "sync_status": {"transactions": {"initial_sync_completed": false,
                        "last_successful_sync": null}},
                    "net_value": {"amount": 10.0, "currency": "USD"}}),
            ];
        });
        f
    }
}

fn query_of(url: &str) -> (&str, &str) {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let path_q = rest
        .find('/')
        .map_or("", |i| rest.get(i..).unwrap_or_default());
    path_q.split_once('?').unwrap_or((path_q, ""))
}

fn param<'a>(query: &'a str, k: &str) -> Option<&'a str> {
    query
        .split('&')
        .find_map(|kv| kv.split_once('=').filter(|(a, _)| *a == k).map(|(_, v)| v))
}

impl crate::connect::Fetcher for FakeSnaptrade {
    fn send(&self, req: &HttpRequest) -> Result<HttpResponse, FetchError> {
        let mut s = self
            .state
            .lock()
            .map_err(|_| FetchError::Network("fake server unavailable".into()))?;
        let (path, query) = query_of(&req.url);
        let sig = req
            .headers
            .iter()
            .find(|h| h.0 == "Signature")
            .map(|h| h.1.clone())
            .unwrap_or_default();
        let ok = param(query, "clientId") == Some(s.client_id.as_str())
            && param(query, "timestamp").is_some()
            && sig == st::signature(&s.consumer_key, path, query, None);
        s.requests.push((req.url.clone(), ok));
        let answer = |status: u16, v: Value| {
            Ok(HttpResponse {
                status,
                body: v.to_string().into_bytes(),
                retry_after: None,
            })
        };
        if !ok {
            return answer(
                401,
                json!({"detail": "Unable to verify signature sent", "status_code": 401, "code": "1076"}),
            );
        }
        if let Some((code, body)) = s.status.clone() {
            return Ok(HttpResponse {
                status: code,
                body: body.into_bytes(),
                retry_after: None,
            });
        }
        if s.throttle > 0 {
            s.throttle -= 1;
            return Ok(HttpResponse {
                status: 429,
                body: Vec::new(),
                retry_after: Some(s.retry_after),
            });
        }
        let Some(rest) = path.strip_prefix(st::BASE) else {
            return answer(404, json!({}));
        };
        if rest == "/accounts/all" {
            return answer(200, json!({"results": s.accounts}));
        }
        let parts: Vec<&str> = rest.trim_start_matches('/').split('/').collect();
        match parts.as_slice() {
            ["accounts", id, "activities"] => {
                let all = s.activities.get(*id).cloned().unwrap_or_default();
                let offset: usize = param(query, "offset")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let limit: usize = param(query, "limit")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1000);
                let page: Vec<Value> = all
                    .iter()
                    .skip(offset)
                    .take(limit.min(1000))
                    .cloned()
                    .collect();
                answer(
                    200,
                    json!({"data": page, "pagination": {"offset": offset, "limit": limit, "total": all.len()}}),
                )
            }
            ["accounts", id, "positions"] => answer(
                200,
                json!(s.positions.get(*id).cloned().unwrap_or_default()),
            ),
            ["accounts", id, "balances"] => {
                answer(200, json!(s.balances.get(*id).cloned().unwrap_or_default()))
            }
            _ => answer(404, json!({})),
        }
    }
}
