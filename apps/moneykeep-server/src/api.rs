//! Routing, authentication and the phone and desktop endpoints.

use std::io::Read;
use std::sync::atomic::Ordering;
use std::time::Instant;

use mk_capture_api::{
    self as api, ApiError, ExpenseList, ExpensePatch, FieldError, Inbox, Lists, NewExpense,
    PAIRING_CODE_LEN, PAIRING_MAX_WRONG, PAIRING_TTL_SECS, PairRequest, PairResponse, PairingCode,
    ReceiptCreated, SubmissionStatus, msg,
};
use serde::Serialize;

use crate::State;
use crate::jwt::Identity;
use crate::limits::Verdict;
use crate::store::{self, PairOutcome};

/// The answer to send.
struct Reply {
    status: u16,
    body: Vec<u8>,
    content_type: &'static str,
}

fn json<T: Serialize>(status: u16, v: &T) -> Reply {
    Reply {
        status,
        body: serde_json::to_vec(v).unwrap_or_else(|_| b"{}".to_vec()),
        content_type: "application/json",
    }
}

fn error(status: u16, code: &str, message: &str) -> Reply {
    json(status, &ApiError::new(code, message))
}

fn field_errors(errors: Vec<FieldError>) -> Reply {
    let message = errors
        .iter()
        .map(|e| e.message.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let mut e = ApiError::new("invalid", &message);
    e.error.fields = errors;
    json(422, &e)
}

fn internal(state: &State, what: &str) -> Reply {
    (state.log)(&format!("internal error: {what}"));
    error(
        500,
        "internal",
        "Something went wrong on the capture server.",
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Route {
    Pair,
    Lists,
    PostReceipt,
    PostExpense,
    GetExpenses,
    PatchExpense(String),
    DeleteExpense(String),
    DeleteReceipt(String),
    DesktopPutLists,
    DesktopInbox,
    DesktopReceipt(String),
    DesktopAck(String),
    DesktopPairingCode,
    DesktopDevices,
    DesktopRevoke(String),
    DesktopStatus,
    Health,
    /// A file of the phone app (any path outside `/api/`).
    Page(String),
    NotFound,
}

impl Route {
    fn template(&self) -> &'static str {
        match self {
            Route::Pair => "/api/v1/pair",
            Route::Lists => "/api/v1/lists",
            Route::PostReceipt => "/api/v1/receipts",
            Route::PostExpense | Route::GetExpenses => "/api/v1/expenses",
            Route::PatchExpense(_) | Route::DeleteExpense(_) => "/api/v1/expenses/{id}",
            Route::DeleteReceipt(_) => "/api/v1/receipts/{id}",
            Route::DesktopPutLists => "/api/v1/desktop/lists",
            Route::DesktopInbox => "/api/v1/desktop/inbox",
            Route::DesktopReceipt(_) => "/api/v1/desktop/receipts/{id}",
            Route::DesktopAck(_) => "/api/v1/desktop/inbox/{id}/ack",
            Route::DesktopPairingCode => "/api/v1/desktop/pairing-codes",
            Route::DesktopDevices => "/api/v1/desktop/devices",
            Route::DesktopRevoke(_) => "/api/v1/desktop/devices/{id}",
            Route::DesktopStatus => "/api/v1/desktop/status",
            Route::Health => "/api/v1/health",
            Route::Page(_) => "(page)",
            Route::NotFound => "(other)",
        }
    }

    fn desktop(&self) -> bool {
        matches!(
            self,
            Route::DesktopPutLists
                | Route::DesktopInbox
                | Route::DesktopReceipt(_)
                | Route::DesktopAck(_)
                | Route::DesktopPairingCode
                | Route::DesktopDevices
                | Route::DesktopRevoke(_)
                | Route::DesktopStatus
        )
    }

    /// Routes a service-token identity may use (revision 2: the status check and the
    /// desktop API, which still needs the desktop token).
    fn service_allowed(&self) -> bool {
        self.desktop() || *self == Route::Health
    }
}

fn id_ok(s: &str) -> Option<String> {
    api::is_receipt_id(s).then(|| s.to_owned())
}

fn route(method: &str, path: &str) -> Route {
    if method == "GET" && !path.starts_with("/api/") && path != "/api" {
        return Route::Page(path.to_owned());
    }
    let segs: Vec<&str> = path
        .strip_prefix(api::API_PREFIX)
        .unwrap_or("\u{0}")
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    let r = match (method, segs.as_slice()) {
        ("POST", ["pair"]) => Some(Route::Pair),
        ("GET", ["lists"]) => Some(Route::Lists),
        ("POST", ["receipts"]) => Some(Route::PostReceipt),
        ("DELETE", ["receipts", id]) => id_ok(id).map(Route::DeleteReceipt),
        ("POST", ["expenses"]) => Some(Route::PostExpense),
        ("GET", ["expenses"]) => Some(Route::GetExpenses),
        ("PATCH", ["expenses", id]) => id_ok(id).map(Route::PatchExpense),
        ("DELETE", ["expenses", id]) => id_ok(id).map(Route::DeleteExpense),
        ("PUT", ["desktop", "lists"]) => Some(Route::DesktopPutLists),
        ("GET", ["desktop", "inbox"]) => Some(Route::DesktopInbox),
        ("GET", ["desktop", "receipts", id]) => id_ok(id).map(Route::DesktopReceipt),
        ("POST", ["desktop", "inbox", id, "ack"]) => id_ok(id).map(Route::DesktopAck),
        ("POST", ["desktop", "pairing-codes"]) => Some(Route::DesktopPairingCode),
        ("GET", ["desktop", "devices"]) => Some(Route::DesktopDevices),
        ("DELETE", ["desktop", "devices", id]) => id_ok(id).map(Route::DesktopRevoke),
        ("GET", ["desktop", "status"]) => Some(Route::DesktopStatus),
        ("GET", ["health"]) => Some(Route::Health),
        _ => None,
    };
    r.unwrap_or(Route::NotFound)
}

fn header(req: &tiny_http::Request, name: &'static str) -> Option<String> {
    req.headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str().trim().to_owned())
}

/// Largest body a route accepts.
fn body_limit(state: &State, r: &Route) -> usize {
    match r {
        Route::PostReceipt => state.config.max_receipt_bytes(),
        Route::DesktopPutLists => api::MAX_LISTS_BYTES,
        _ => api::MAX_JSON_BYTES,
    }
}

/// Read the body within `limit`; `Err` with the 413 reply when it is larger.
fn read_body(req: &mut tiny_http::Request, limit: usize) -> Result<Vec<u8>, Reply> {
    let too_big = || error(413, "too_large", "This upload is too large.");
    let declared = req.body_length();
    // Read (and discard) an oversized body up to twice the limit so the client sees
    // the answer; beyond that the connection is simply answered and closed.
    let cap = u64::try_from(limit.saturating_mul(2)).unwrap_or(u64::MAX);
    if declared.is_some_and(|n| n > limit) {
        let _ = std::io::copy(&mut req.as_reader().take(cap), &mut std::io::sink());
        return Err(too_big());
    }
    let mut body = Vec::with_capacity(declared.unwrap_or(0).min(limit));
    let take = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
    if req.as_reader().take(take).read_to_end(&mut body).is_err() {
        return Err(error(
            400,
            "bad_request",
            "The request body could not be read.",
        ));
    }
    if body.len() > limit {
        let _ = std::io::copy(&mut req.as_reader().take(cap), &mut std::io::sink());
        return Err(too_big());
    }
    Ok(body)
}

/// A sent Access token failed the check (mobile-capture.md revision 8).
fn access_refused() -> Reply {
    error(401, "access_refused", msg::ACCESS_REFUSED)
}

/// Log why Access refused a request and keep it for `desktop/status`.
fn refuse(state: &State, reason: &str, now: i64) {
    (state.log)(reason);
    if let Ok(mut p) = state.access_problem.lock() {
        *p = Some(api::AccessProblem {
            reason: reason.to_owned(),
            at: now,
        });
    }
}

/// Answer one request.
pub(crate) fn handle(state: &State, mut req: tiny_http::Request) {
    let started = Instant::now();
    let method = req.method().as_str().to_ascii_uppercase();
    let path = req.url().split('?').next().unwrap_or("").to_owned();
    let r = route(&method, &path);
    let reply = process(state, &mut req, &r);
    let ms = started.elapsed().as_millis();
    (state.log)(&format!(
        "{method} {} {} {ms}ms",
        r.template(),
        reply.status
    ));
    let mut resp = tiny_http::Response::from_data(reply.body)
        .with_status_code(tiny_http::StatusCode(reply.status));
    let cache = if matches!(r, Route::Page(_)) {
        "no-cache"
    } else {
        "no-store"
    };
    // The security headers go with every answer (pages and API alike).
    for (k, v) in [
        ("Content-Type", reply.content_type),
        ("Cache-Control", cache),
    ]
    .into_iter()
    .chain(api::SECURITY_HEADERS)
    {
        if let Ok(h) = tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()) {
            resp.add_header(h);
        }
    }
    let _ = req.respond(resp);
}

/// The caller's address for failure counting: Cloudflare's `CF-Connecting-IP` when
/// present (requests arrive from cloudflared on loopback), else the peer.
fn source(req: &tiny_http::Request) -> String {
    header(req, "CF-Connecting-IP")
        .filter(|s| s.len() <= 64)
        .or_else(|| req.remote_addr().map(|a| a.ip().to_string()))
        .unwrap_or_else(|| "unknown".into())
}

/// A file of the phone app, or the page saying it was not built in. The files are
/// the same for everyone (no data), so no token is needed; Cloudflare Access still
/// stands in front of the public address.
fn page(state: &State, path: &str) -> Reply {
    match &state.phone_app {
        Some(app) => match app.get(path) {
            Some((ct, bytes)) => Reply {
                status: 200,
                body: bytes.to_vec(),
                content_type: ct,
            },
            None => Reply {
                status: 404,
                body: b"Not found".to_vec(),
                content_type: "text/plain; charset=utf-8",
            },
        },
        None => Reply {
            status: 200,
            body: crate::phone_app::NOT_BUILT.as_bytes().to_vec(),
            content_type: "text/html; charset=utf-8",
        },
    }
}

fn process(state: &State, req: &mut tiny_http::Request, r: &Route) -> Reply {
    if let Route::Page(path) = r {
        return page(state, path);
    }
    let now = state.clock.now();
    if now - state.last_purge.load(Ordering::SeqCst) >= 60 {
        state.last_purge.store(now, Ordering::SeqCst);
        if let Ok(s) = state.store.lock()
            && let Err(e) = s.purge(now)
        {
            (state.log)(&format!("housekeeping failed: {e}"));
        }
        if let Ok(mut l) = state.limits.lock() {
            l.tidy(now);
        }
    }
    let src = source(req);
    let fail = |state: &State| {
        if let Ok(mut l) = state.limits.lock() {
            l.failure(&src, now);
        }
    };
    if state.limits.lock().is_ok_and(|l| l.blocked(&src, now)) {
        return error(429, "too_many_requests", msg::TOO_MANY_REQUESTS);
    }

    // 1. Cloudflare Access. The desktop usually connects on the loopback address or
    //    the LAN without Access; a token it does send is still checked. A service
    //    token's identity (the desktop's status check through the public address) may
    //    use only the health route and the desktop API.
    if let Some(v) = &state.verifier {
        let identity = match header(req, "Cf-Access-Jwt-Assertion") {
            Some(t) => match v.verify(&t, now) {
                Ok(id) => Some(id),
                Err(e) => {
                    refuse(state, &e.describe(), now);
                    fail(state);
                    return access_refused();
                }
            },
            None if r.service_allowed() => None,
            None => {
                refuse(
                    state,
                    &format!(
                        "request without a Cloudflare Access token on {} \u{2014} is this address behind Access?",
                        r.template()
                    ),
                    now,
                );
                fail(state);
                return error(401, "access_missing", msg::ACCESS_REFUSED);
            }
        };
        if let Some(Identity::Service(client_id)) = &identity {
            let expected = state.config.access_service_client_id.trim();
            let known = expected.is_empty() || expected == client_id;
            if !r.service_allowed() || !known {
                refuse(
                    state,
                    "a service token identity was refused for this address",
                    now,
                );
                fail(state);
                return access_refused();
            }
        }
        // A token passed the check: the settings work again (revision 8).
        if identity.is_some()
            && let Ok(mut p) = state.access_problem.lock()
        {
            *p = None;
        }
    }
    if *r == Route::Health {
        return json(
            200,
            &api::Health {
                ok: true,
                version: crate::VERSION.to_owned(),
            },
        );
    }

    // 2. Bearer token.
    let token = if *r == Route::Pair {
        None
    } else {
        let bearer = header(req, "Authorization")
            .and_then(|h| {
                h.strip_prefix("Bearer ")
                    .or_else(|| h.strip_prefix("bearer "))
                    .map(|t| t.trim().to_owned())
            })
            .filter(|t| api::is_token_shape(t));
        let found = match &bearer {
            Some(t) => match state.store.lock() {
                Ok(s) => s.find_token(&store::token_hash(t)).ok().flatten(),
                Err(_) => None,
            },
            None => None,
        };
        let want = if r.desktop() { "desktop" } else { "device" };
        match found {
            Some(t) if !t.revoked && (t.kind == want || *r == Route::NotFound) => Some(t),
            _ => {
                fail(state);
                return if r.desktop() {
                    error(401, "bad_token", "The desktop token is not valid.")
                } else {
                    error(401, "not_paired", msg::DISCONNECTED)
                };
            }
        }
    };
    if let Some(t) = &token {
        if state
            .limits
            .lock()
            .map(|mut l| l.request(&t.id, now))
            .unwrap_or(Verdict::Ok)
            == Verdict::Limited
        {
            return error(429, "too_many_requests", msg::TOO_MANY_REQUESTS);
        }
        if t.kind == "device"
            && let Ok(s) = state.store.lock()
        {
            let _ = s.touch(&t.id, now);
        }
    }
    if *r == Route::NotFound {
        return error(404, "not_found", "No such address.");
    }

    // 3. Body.
    let body = match read_body(req, body_limit(state, r)) {
        Ok(b) => b,
        Err(reply) => return reply,
    };
    let device = token.as_ref().map(|t| t.id.clone()).unwrap_or_default();
    let content_type = header(req, "Content-Type").unwrap_or_default();
    match r {
        Route::Pair => pair(state, &body, now, || fail(state)),
        Route::Lists => get_lists(state),
        Route::PostReceipt => post_receipt(state, &device, &content_type, &body, now),
        Route::PostExpense => post_expense(state, &device, &body, now),
        Route::GetExpenses => get_expenses(state, &device),
        Route::PatchExpense(id) => patch_expense(state, &device, id, &body, now),
        Route::DeleteExpense(id) => delete_expense(state, &device, id),
        Route::DeleteReceipt(id) => delete_receipt(state, &device, id),
        Route::DesktopPutLists => put_lists(state, &body, now),
        Route::DesktopInbox => inbox(state),
        Route::DesktopReceipt(id) => desktop_receipt(state, id),
        Route::DesktopAck(id) => ack(state, id, now),
        Route::DesktopPairingCode => pairing_code(state, now),
        Route::DesktopDevices => devices(state),
        Route::DesktopRevoke(id) => revoke(state, id),
        Route::DesktopStatus => desktop_status(state),
        Route::Health | Route::Page(_) | Route::NotFound => {
            error(404, "not_found", "No such address.")
        }
    }
}

fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Reply> {
    serde_json::from_slice(body).map_err(|_| {
        error(
            400,
            "bad_request",
            "The request is not valid JSON for this address.",
        )
    })
}

macro_rules! store {
    ($state:expr) => {
        match $state.store.lock() {
            Ok(s) => s,
            Err(_) => return internal($state, "store lock"),
        }
    };
}

macro_rules! tryr {
    ($state:expr, $e:expr) => {
        match $e {
            Ok(v) => v,
            Err(e) => return internal($state, &e),
        }
    };
}

// ----- phone API -----------------------------------------------------------------------

fn pair(state: &State, body: &[u8], now: i64, fail: impl Fn()) -> Reply {
    let p: PairRequest = match parse(body) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let code = api::normalize_code(&p.code);
    let name = match api::validate_device_name(&p.device_name) {
        Ok(n) => n,
        Err(m) => {
            return field_errors(vec![FieldError {
                field: "device_name".into(),
                message: m,
            }]);
        }
    };
    let s = store!(state);
    let outcome = if code.len() == PAIRING_CODE_LEN {
        tryr!(
            state,
            s.try_pair(&store::token_hash(&code), now, PAIRING_MAX_WRONG)
        )
    } else {
        tryr!(state, s.try_pair(b"-", now, PAIRING_MAX_WRONG))
    };
    match outcome {
        PairOutcome::Paired => {
            let token = tryr!(state, store::new_token());
            let id = tryr!(state, s.add_device(&name, &store::token_hash(&token), now));
            json(
                201,
                &PairResponse {
                    device_id: id,
                    device_token: token.to_string(),
                },
            )
        }
        PairOutcome::Wrong => {
            fail();
            error(401, "pair_failed", msg::PAIR_FAILED)
        }
    }
}

fn get_lists(state: &State) -> Reply {
    let s = store!(state);
    match tryr!(state, s.lists()) {
        Some((_, bytes, at)) => match serde_json::from_slice::<Lists>(&bytes) {
            Ok(mut l) => {
                l.published_at = Some(at);
                json(200, &l)
            }
            Err(e) => internal(state, &e.to_string()),
        },
        None => json(200, &Lists::default()),
    }
}

fn post_receipt(state: &State, device: &str, content_type: &str, body: &[u8], now: i64) -> Reply {
    let ct = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let png = match ct.as_str() {
        "image/jpeg" | "image/jpg" => false,
        "image/png" => true,
        "image/heic" | "image/heif" => return error(415, "unsupported_type", msg::PHOTO_TYPE),
        _ => {
            return error(
                415,
                "unsupported_type",
                "Receipts are uploaded as JPEG or PNG pictures.",
            );
        }
    };
    let magic_ok = if png {
        body.starts_with(&[0x89, b'P', b'N', b'G'])
    } else {
        body.starts_with(&[0xFF, 0xD8, 0xFF])
    };
    if !magic_ok {
        let heic = body.get(4..8) == Some(b"ftyp");
        return if heic {
            error(415, "unsupported_type", msg::PHOTO_TYPE)
        } else {
            error(422, "unreadable", msg::PICTURE)
        };
    }
    {
        let s = store!(state);
        let held = tryr!(state, s.inbox_bytes());
        let len = u64::try_from(body.len()).unwrap_or(u64::MAX);
        if held.saturating_add(len) > state.config.inbox_limit_bytes() {
            return error(507, "storage_full", msg::STORAGE_FULL);
        }
    }
    if state
        .limits
        .lock()
        .map(|mut l| l.upload(device, u64::try_from(body.len()).unwrap_or(u64::MAX), now))
        .unwrap_or(Verdict::Ok)
        == Verdict::Limited
    {
        return error(
            429,
            "too_many_requests",
            "Today's upload allowance is used up — try again tomorrow",
        );
    }
    // Decode, turn upright, strip all metadata (including GPS), scale and re-encode
    // (the same code as the desktop's receipts, expenses.md).
    let name = if png { "receipt.png" } else { "receipt.jpg" };
    let processed = match mk_import::receipt::process(body, name) {
        Ok(p) => p,
        Err(e) => {
            let t = e.to_string();
            return if t.contains(mk_import::receipt::MSG_HEIC) {
                error(415, "unsupported_type", msg::PHOTO_TYPE)
            } else if t.contains(mk_import::receipt::MSG_TOO_BIG) {
                error(413, "too_large", "This upload is too large.")
            } else {
                error(422, "unreadable", msg::PICTURE)
            };
        }
    };
    let (Some(w), Some(h)) = (processed.width, processed.height) else {
        return error(422, "unreadable", msg::PICTURE);
    };
    let s = store!(state);
    let meta = tryr!(
        state,
        s.add_receipt(
            device,
            processed.kind.as_str(),
            &processed.content,
            w,
            h,
            now
        )
    );
    json(
        201,
        &ReceiptCreated {
            receipt_id: meta.id,
            kind: meta.kind,
            bytes: meta.bytes,
            width: w,
            height: h,
        },
    )
}

/// Every receipt must be this phone's, not collected, and free or already in `sub`.
fn receipts_available(
    s: &store::Store,
    device: &str,
    ids: &[String],
    sub: Option<&str>,
) -> Result<bool, String> {
    for id in ids {
        match s.receipt(id)? {
            Some(r)
                if r.device_id == device
                    && !r.collected
                    && (r.submission_id.is_none() || r.submission_id.as_deref() == sub) => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

fn receipt_unavailable() -> Reply {
    field_errors(vec![FieldError {
        field: "receipt_ids".into(),
        message: "A photo is not available on the server any more; add it again.".into(),
    }])
}

fn today(now: i64) -> i64 {
    api::today_from_unix(now, 0)
}

fn post_expense(state: &State, device: &str, body: &[u8], now: i64) -> Reply {
    let e: NewExpense = match parse(body) {
        Ok(e) => e,
        Err(r) => return r,
    };
    if !api::is_uuid(&e.client_id) {
        return field_errors(vec![FieldError {
            field: "client_id".into(),
            message: "client_id must be a UUID.".into(),
        }]);
    }
    let s = store!(state);
    if let Some(existing) = tryr!(state, s.by_client_id(device, &e.client_id)) {
        return json(200, &existing);
    }
    let valid = match api::validate_expense(
        &e.fields,
        &e.receipt_ids,
        today(now),
        state.config.max_receipts_per_expense,
    ) {
        Ok(v) => v,
        Err(errors) => return field_errors(errors),
    };
    if !tryr!(
        state,
        receipts_available(&s, device, &valid.receipt_ids, None)
    ) {
        return receipt_unavailable();
    }
    let sub = tryr!(
        state,
        s.add_submission(device, &e.client_id, &valid.fields, &valid.receipt_ids, now)
    );
    json(201, &sub)
}

fn get_expenses(state: &State, device: &str) -> Reply {
    let s = store!(state);
    let (waiting, collected) = tryr!(state, s.for_device(device));
    json(200, &ExpenseList { waiting, collected })
}

fn collected_reply() -> Reply {
    error(
        409,
        "collected",
        "Your computer already collected this expense; change it there.",
    )
}

fn patch_expense(state: &State, device: &str, id: &str, body: &[u8], now: i64) -> Reply {
    let p: ExpensePatch = match parse(body) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let s = store!(state);
    let Some(sub) = tryr!(state, s.submission(device, id)) else {
        return error(404, "not_found", "No such expense.");
    };
    if sub.status == SubmissionStatus::Collected {
        return collected_reply();
    }
    let valid = match api::validate_expense(
        &p.fields,
        &p.receipt_ids,
        today(now),
        state.config.max_receipts_per_expense,
    ) {
        Ok(v) => v,
        Err(errors) => return field_errors(errors),
    };
    if !tryr!(
        state,
        receipts_available(&s, device, &valid.receipt_ids, Some(id))
    ) {
        return receipt_unavailable();
    }
    tryr!(
        state,
        s.update_submission(id, &valid.fields, &valid.receipt_ids)
    );
    match tryr!(state, s.submission(device, id)) {
        Some(updated) => json(200, &updated),
        None => error(404, "not_found", "No such expense."),
    }
}

fn delete_expense(state: &State, device: &str, id: &str) -> Reply {
    let s = store!(state);
    let Some(sub) = tryr!(state, s.submission(device, id)) else {
        return error(404, "not_found", "No such expense.");
    };
    if sub.status == SubmissionStatus::Collected {
        return collected_reply();
    }
    tryr!(state, s.delete_submission(id));
    json(200, &serde_json::json!({"deleted": true}))
}

fn delete_receipt(state: &State, device: &str, id: &str) -> Reply {
    let s = store!(state);
    let Some(r) = tryr!(state, s.receipt(id)).filter(|r| r.device_id == device) else {
        return error(404, "not_found", "No such photo.");
    };
    if r.collected {
        return collected_reply();
    }
    if let Some(sub) = &r.submission_id {
        tryr!(state, s.detach_receipt(sub, id));
    }
    tryr!(state, s.delete_receipt(id));
    json(200, &serde_json::json!({"deleted": true}))
}

// ----- desktop API ---------------------------------------------------------------------

fn put_lists(state: &State, body: &[u8], now: i64) -> Reply {
    let l: Lists = match parse(body) {
        Ok(l) => l,
        Err(r) => return r,
    };
    let clean = match api::validate_lists(&l) {
        Ok(c) => c,
        Err(m) => return error(422, "invalid", &m),
    };
    let bytes = tryr!(state, serde_json::to_vec(&clean).map_err(|e| e.to_string()));
    let s = store!(state);
    tryr!(state, s.put_lists(&clean.book_id, &bytes, now));
    json(200, &serde_json::json!({"published_at": now}))
}

fn inbox(state: &State) -> Reply {
    let s = store!(state);
    let items = tryr!(state, s.inbox());
    let lists_book_id = tryr!(state, s.lists()).map(|(b, _, _)| b);
    json(
        200,
        &Inbox {
            items,
            lists_book_id,
        },
    )
}

fn desktop_receipt(state: &State, id: &str) -> Reply {
    let s = store!(state);
    match tryr!(state, s.receipt_bytes(id)) {
        Some((kind, bytes)) => Reply {
            status: 200,
            body: bytes,
            content_type: if kind == "png" {
                "image/png"
            } else {
                "image/jpeg"
            },
        },
        None => error(404, "not_found", "No such receipt."),
    }
}

fn ack(state: &State, id: &str, now: i64) -> Reply {
    let s = store!(state);
    if tryr!(state, s.ack(id, now)) {
        json(200, &serde_json::json!({"collected": true}))
    } else {
        error(404, "not_found", "No such submission.")
    }
}

fn pairing_code(state: &State, now: i64) -> Reply {
    let bytes = tryr!(state, store::random::<PAIRING_CODE_LEN>());
    let code = api::pairing_code(&bytes);
    let s = store!(state);
    tryr!(
        state,
        s.new_pairing(&store::token_hash(&code), now + PAIRING_TTL_SECS)
    );
    json(
        201,
        &PairingCode {
            code,
            expires_at: now + PAIRING_TTL_SECS,
            expires_in: PAIRING_TTL_SECS,
            client_url: state.config.client_url.clone(),
        },
    )
}

fn devices(state: &State) -> Reply {
    let s = store!(state);
    json(
        200,
        &api::Devices {
            devices: tryr!(state, s.devices()),
        },
    )
}

fn desktop_status(state: &State) -> Reply {
    let s = store!(state);
    let (_, waiting, _) = tryr!(state, s.counts());
    json(
        200,
        &api::DesktopStatus {
            waiting,
            last_activity: tryr!(state, s.last_activity()),
            version: crate::VERSION.to_owned(),
            access_problem: state.access_problem.lock().ok().and_then(|p| p.clone()),
        },
    )
}

fn revoke(state: &State, id: &str) -> Reply {
    let s = store!(state);
    if tryr!(state, s.revoke(id)) {
        json(200, &serde_json::json!({"revoked": true}))
    } else {
        error(404, "not_found", "No such phone.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes() {
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(route("POST", "/api/v1/pair"), Route::Pair);
        assert_eq!(
            route("PATCH", &format!("/api/v1/expenses/{id}")),
            Route::PatchExpense(id.into())
        );
        assert_eq!(route("PATCH", "/api/v1/expenses/../x"), Route::NotFound);
        assert_eq!(
            route("POST", &format!("/api/v1/desktop/inbox/{id}/ack")),
            Route::DesktopAck(id.into())
        );
        assert_eq!(route("GET", "/other"), Route::Page("/other".into()));
        assert_eq!(route("POST", "/other"), Route::NotFound);
        assert_eq!(route("GET", "/api/v1/health"), Route::Health);
        assert!(route("GET", "/api/v1/desktop/status").desktop());
        assert!(!route("GET", "/api/v1/lists").service_allowed());
        assert!(route("GET", "/api/v1/desktop/inbox").desktop());
        assert!(api::DESKTOP_PREFIX.starts_with(api::API_PREFIX));
    }
}
