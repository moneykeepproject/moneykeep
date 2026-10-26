//! Bank feeds (app-desktop revision 17): Settings → Connections, the Add connection
//! flow (masked setup token, confirmation, remote accounts), feed markers, Sync now
//! and the scheduled syncs while the app is open. Revision 19 adds OFX Direct Connect
//! (profile, host acknowledgement, extra credentials and questions) and SnapTrade.

use egui::{RichText, Ui};
use serde_json::{Value, json};

use super::App;
use super::sales::{anchored, put};
use super::widgets::{self, Json};

/// One remote account in the Add connection flow.
#[derive(Debug, Clone, Default)]
pub(crate) struct RemoteChoice {
    pub remote: String,
    pub name: String,
    pub currency: String,
    /// "" ignore, "+new" create an account, else an account's full name.
    pub target: String,
    /// OFX/SnapTrade: whether it can be linked, and its status in words.
    pub linkable: bool,
    pub status: String,
    /// `bank`, `card`, `investment`, `deposit`… ("" for SimpleFIN).
    pub kind: String,
}

/// The Add connection dialog.
#[derive(Default)]
pub(crate) struct AddFlow {
    /// 0 token, 1 confirm, 2 accounts.
    pub step: u8,
    /// "" (SimpleFIN), `stripe`, `square` or `paypal`.
    pub provider: String,
    /// The pasted setup token, key or client id (cleared once used or cancelled).
    pub token: String,
    /// PayPal: the client secret (cleared once used).
    pub secret: String,
    pub show: bool,
    pub label: String,
    pub host: String,
    pub connection: Option<String>,
    pub accounts: Vec<RemoteChoice>,
    pub start: String,
    pub pending: bool,
    pub auto: bool,
    pub error: Option<String>,
    /// OFX: the installed profile chosen ("" = enter details).
    pub profile: String,
    pub inst: OfxForm,
    pub user_id: String,
    /// OFX password (cleared once used).
    pub password: String,
    pub cred1: String,
    pub cred2: String,
    /// (field, label) of extra credentials the bank asks for.
    pub cred_labels: Vec<(String, String)>,
    /// "I recognise this address as my bank's".
    pub ack: bool,
    pub ask_each: bool,
    pub client_uid: String,
    /// The bank's questions: (id, label, automatic, answer).
    pub questions: Vec<(String, String, bool, String)>,
    pub auth_token_label: String,
    pub auth_token: String,
    /// Add an account by hand.
    pub manual: Option<ManualForm>,
}

/// An OFX institution entered by hand.
#[derive(Debug, Clone, Default)]
pub(crate) struct OfxForm {
    pub name: String,
    pub url: String,
    pub org: String,
    pub fid: String,
    pub broker_id: String,
    pub version: usize,
    pub app_id: String,
    pub app_ver: String,
    pub advanced: bool,
}

/// A remote account added by hand.
#[derive(Debug, Clone, Default)]
pub(crate) struct ManualForm {
    /// 0 bank, 1 card, 2 investment.
    pub kind: usize,
    pub id: String,
    pub number: String,
    /// Index in `BANK_TYPES`.
    pub acct_type: usize,
}

const OFX_VERSIONS: [&str; 8] = ["103", "102", "151", "160", "200", "203", "211", "220"];
const BANK_TYPES: [&str; 5] = ["CHECKING", "SAVINGS", "MONEYMRKT", "CREDITLINE", "CD"];

/// The extra questions / password dialog of a sync (revision 19).
#[derive(Clone, Default)]
pub(crate) struct ChallengeForm {
    pub connection: String,
    pub label: String,
    /// (id, label, automatic, answer).
    pub questions: Vec<(String, String, bool, String)>,
    pub token: bool,
    pub token_text: String,
    pub password: bool,
    pub password_text: String,
    pub error: Option<String>,
}

impl std::fmt::Debug for ChallengeForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChallengeForm")
            .field("connection", &self.connection)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for AddFlow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print the token.
        f.debug_struct("AddFlow")
            .field("step", &self.step)
            .field("host", &self.host)
            .finish_non_exhaustive()
    }
}

/// A background sync: its job id, connection ("" for all) and whether its outcome is
/// shown (Sync now) or quiet (scheduled).
#[derive(Debug, Clone)]
pub(crate) struct Job {
    pub id: u64,
    pub connection: String,
    pub report: bool,
}

/// Processor settings (revision 18).
#[derive(Debug, Clone, Default)]
pub(crate) struct ProcForm {
    pub connection: String,
    pub label: String,
    /// 0 summary, 1 detailed.
    pub mode: usize,
    pub clearing: String,
    /// (category key, label, chosen account full name or "" for the default, default text)
    pub accounts: Vec<(String, String, String, String)>,
    pub match_invoices: bool,
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct ConnState {
    pub proc_form: Option<ProcForm>,
    pub add: Option<AddFlow>,
    /// Extra questions, a one-time code or this sync's password (revision 19).
    pub challenge: Option<ChallengeForm>,
    /// (connection id, label, new host, ticked): switching to a profile's new host.
    pub switch_host: Option<(String, String, String, bool)>,
    /// (connection id, new label) being renamed.
    pub rename: Option<(String, String)>,
    /// Connection id whose Disconnect… is being confirmed.
    pub disconnect: Option<String>,
    /// (connection id, label, earliest imported date) whose "Fix dates of imported
    /// transactions…" is being confirmed (revision 21).
    pub fix_dates: Option<(String, String, String)>,
    pub error: Option<String>,
    /// The `ui.input` time of the last scheduled sync check.
    pub last_check: Option<f64>,
    /// Background syncs.
    pub jobs: Vec<Job>,
    /// Linked accounts for the generation they were read in.
    linked: Option<(u64, Vec<Linked>)>,
}

/// Bank feeds, payment processors or investments are on (Settings → Connections shows).
pub(crate) fn module_on(app: &mut App) -> bool {
    super::sales::module_on(app, "bank-feeds")
        || super::sales::module_on(app, "payment-processing")
        || super::sales::module_on(app, "investments")
}

/// (provider key, title) offered by Add connection.
fn providers(app: &mut App) -> Vec<(&'static str, &'static str)> {
    let mut v = Vec::new();
    if super::sales::module_on(app, "bank-feeds") {
        v.push(("", "SimpleFIN Bridge (bank and card feeds)"));
        v.push(("ofx", "Bank (OFX Direct Connect)"));
    }
    if super::sales::module_on(app, "investments") {
        v.push(("snaptrade", "Brokerage (SnapTrade)"));
    }
    if super::sales::module_on(app, "payment-processing") {
        v.extend([
            ("stripe", "Stripe"),
            ("square", "Square"),
            ("paypal", "PayPal"),
        ]);
    }
    v
}

fn masked(ui: &mut Ui, label: &str, text: &mut String, show: bool) {
    ui.horizontal(|ui| {
        widgets::form_label(ui, label);
        ui.add(
            egui::TextEdit::singleline(text)
                .password(!show)
                .desired_width(320.0),
        )
        .accessible_name(label);
    });
}

fn conns(app: &mut App) -> Vec<Value> {
    app.read("connect.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

/// A linked account: (account id, connection id, connection label, last sync).
pub(crate) type Linked = (String, String, String, String);

/// Linked MoneyKeep accounts.
pub(crate) fn linked_accounts(app: &mut App) -> Vec<Linked> {
    if !module_on(app) {
        return Vec::new();
    }
    if let Some((g, v)) = &app.conn.linked {
        if *g == app.generation {
            return v.clone();
        }
    }
    let mut out = Vec::new();
    for c in conns(app) {
        for a in c.list("accounts") {
            if a.at("active").as_bool() == Some(true) && !a.str("account").is_empty() {
                out.push((
                    a.str("account").to_owned(),
                    c.str("id").to_owned(),
                    c.str("label").to_owned(),
                    c.str("last_sync_at").to_owned(),
                ));
            }
        }
    }
    app.conn.linked = Some((app.generation, out.clone()));
    out
}

/// "2026-10-01T12:30:05.1Z" → "2026-10-01 12:30 UTC".
fn when(t: &str) -> String {
    if t.is_empty() {
        return "never".into();
    }
    match (t.get(..10), t.get(11..16)) {
        (Some(d), Some(h)) => format!("{} {h} UTC", crate::fmt::date(d)),
        _ => t.to_owned(),
    }
}

/// The result of a sync in words (banner).
fn sync_message(v: &Value) -> String {
    let r = v
        .at("connections")
        .as_array()
        .and_then(|a| a.first())
        .cloned();
    match r {
        Some(r) if r.at("challenge").is_array() => {
            format!("{}: Your bank asks extra questions.", r.str("label"))
        }
        Some(r) if r.at("error").is_object() => {
            format!("{}: {}", r.str("label"), r.at("error").str("message"))
        }
        Some(r) if !r.str("skipped").is_empty() => {
            format!("{}: {}", r.str("label"), r.str("skipped"))
        }
        Some(r) => {
            let n = r.at("new").as_u64().unwrap_or(0);
            let s = if n == 1 { "" } else { "s" };
            format!("{}: {n} new transaction{s} to review.", r.str("label"))
        }
        None => "Nothing to sync.".into(),
    }
}

/// Start a sync in the background (revision 17a); `connection` "" syncs every
/// connection on its schedule. Backends without background jobs run it at once.
fn start(app: &mut App, connection: &str, args: Value, report: bool) {
    start_cmd(app, "connect.sync", connection, args, report);
}

fn start_cmd(app: &mut App, cmd: &str, connection: &str, args: Value, report: bool) {
    match app.backend.net_start(cmd, args.clone()) {
        Ok(id) => app.conn.jobs.push(Job {
            id,
            connection: connection.to_owned(),
            report,
        }),
        Err(e) if e.code == "unsupported" => match app.run(cmd, args) {
            Ok(v) if report => {
                app.notify(sync_message(&v));
                open_challenge(app, &v);
            }
            Ok(_) => {}
            Err(e) if report => app.notify_error(&e),
            Err(_) => {}
        },
        Err(e) if report => app.notify_error(&e),
        Err(_) => {}
    }
}

/// Sync one connection now (Sync now buttons).
pub(crate) fn sync_now(app: &mut App, connection: &str) {
    if syncing(app, connection) {
        return;
    }
    start(
        app,
        connection,
        json!({"connection": connection, "now": true}),
        true,
    );
}

/// The running background sync of a connection ("" for a scheduled run of all).
pub(crate) fn job_of(app: &App, connection: &str) -> Option<u64> {
    app.conn
        .jobs
        .iter()
        .find(|j| j.connection == connection || j.connection.is_empty())
        .map(|j| j.id)
}

pub(crate) fn syncing(app: &App, connection: &str) -> bool {
    job_of(app, connection).is_some()
}

pub(crate) fn cancel(app: &mut App, id: u64) {
    app.backend.net_cancel(id);
}

/// "Syncing…" with a spinner and Cancel (connection rows, register toolbar).
pub(crate) fn syncing_row(app: &mut App, ui: &mut Ui, id: u64, label: &str) {
    ui.add(egui::Spinner::new());
    ui.label("Syncing…");
    if ui
        .button("Cancel")
        .accessible_name(format!("Cancel sync {label}"))
        .clicked()
    {
        cancel(app, id);
    }
}

/// Apply finished background syncs (every frame while any runs).
pub(crate) fn poll(app: &mut App, ctx: &egui::Context) {
    if app.conn.jobs.is_empty() && !super::capture::has_jobs(app) {
        return;
    }
    for (id, out) in app.backend.net_poll() {
        let Some(pos) = app.conn.jobs.iter().position(|j| j.id == id) else {
            // Phone capture jobs share the backend's network runner.
            super::capture::claim(app, id, out);
            continue;
        };
        let job = app.conn.jobs.remove(pos);
        match out {
            Ok(v) => {
                app.generation += 1;
                app.refresh_history_hints();
                if job.report {
                    app.notify(sync_message(&v));
                    open_challenge(app, &v);
                }
            }
            Err(e) if e.code == "cancelled" => {
                if job.report {
                    app.notify("Sync cancelled; nothing was recorded.");
                }
            }
            Err(e) if job.report => app.notify_error(&e),
            Err(_) => {}
        }
    }
    if !app.conn.jobs.is_empty() || super::capture::has_jobs(app) {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
}

/// On book open and then every hour while the app is open: sync connections whose
/// last sync is older than `bank-feeds.sync_interval_hours` (the command decides).
pub(crate) fn scheduled(app: &mut App, now: f64) {
    if app
        .conn
        .last_check
        .is_some_and(|t| !crate::layout::elapsed(now, t, 3600.0))
    {
        return;
    }
    app.conn.last_check = Some(now);
    if !module_on(app) || !app.conn.jobs.is_empty() {
        return;
    }
    start(app, "", json!({"scheduled": true}), false);
}

/// A Sync now that came back with the bank's questions, a request for a one-time
/// code, or "Sync needs your password" opens the dialog that answers it.
fn open_challenge(app: &mut App, v: &Value) {
    let Some(r) = v
        .at("connections")
        .as_array()
        .and_then(|a| a.first())
        .cloned()
    else {
        return;
    };
    let qs: Vec<(String, String, bool, String)> = r
        .list("challenge")
        .iter()
        .map(|q| {
            (
                q.str("id").to_owned(),
                q.str("label").to_owned(),
                q.at("automatic").as_bool() == Some(true),
                String::new(),
            )
        })
        .collect();
    let token = r.at("error").str("code") == "auth_token";
    let password = r.str("skipped") == "Sync needs your password";
    if qs.is_empty() && !token && !password {
        return;
    }
    app.conn.challenge = Some(ChallengeForm {
        connection: r.str("connection").to_owned(),
        label: r.str("label").to_owned(),
        questions: qs,
        token,
        password,
        ..ChallengeForm::default()
    });
}

/// Ask for this sync's password ("Ask for my password each time") from Sync now.
pub(crate) fn sync_with_password(app: &mut App, connection: &str, label: &str) {
    app.conn.challenge = Some(ChallengeForm {
        connection: connection.to_owned(),
        label: label.to_owned(),
        password: true,
        ..ChallengeForm::default()
    });
}

fn challenge_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.conn.challenge.take() else {
        return;
    };
    let (mut send, mut cancel) = (false, false);
    anchored(ui, "connection-challenge").show(ui.ctx(), |ui| {
        ui.set_width(520.0);
        if f.password && f.questions.is_empty() && !f.token {
            ui.heading("Password");
            ui.label(format!(
                "{}: Sync needs your password. It is used for this sync only and not stored.",
                f.label
            ));
            masked(ui, "Password", &mut f.password_text, false);
        } else {
            ui.heading("Extra questions");
            ui.label(format!(
                "{}: your bank asks extra questions before it sends your statements.",
                f.label
            ));
            for (i, (_, label, auto, answer)) in f.questions.iter_mut().enumerate() {
                if *auto {
                    ui.label(widgets::secondary(
                        ui,
                        format!("{label}: answered by MoneyKeep"),
                    ));
                    continue;
                }
                ui.label(label.as_str());
                ui.add(
                    egui::TextEdit::singleline(answer)
                        .password(true)
                        .desired_width(320.0),
                )
                .accessible_name(format!("Answer {}", i + 1));
            }
            if f.token {
                masked(ui, "One-time code", &mut f.token_text, false);
            }
            if f.password {
                masked(ui, "Password", &mut f.password_text, false);
            }
        }
        if let Some(e) = &f.error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            send = ui.add(crate::theme::primary("Send and sync")).clicked();
            cancel = ui.button("Cancel").clicked();
        });
    });
    if cancel {
        // The connection keeps needing attention.
        return;
    }
    if send {
        let answers: Vec<Value> = f
            .questions
            .iter()
            .map(|(id, _, _, a)| json!({"id": id, "answer": a}))
            .collect();
        let mut a = json!({"connection": f.connection, "answers": answers});
        put(&mut a, "auth_token", &f.token_text);
        put(&mut a, "password", &f.password_text);
        // The answers and password go to this sync only.
        f.password_text.clear();
        f.token_text.clear();
        let id = f.connection.clone();
        start_cmd(app, "connect.answer_challenge", &id, a, true);
        return;
    }
    app.conn.challenge = Some(f);
}

fn switch_host_dialog(app: &mut App, ui: &mut Ui) {
    let Some((id, label, host, mut ticked)) = app.conn.switch_host.take() else {
        return;
    };
    let (mut go, mut cancel) = (false, false);
    anchored(ui, "connection-switch-host").show(ui.ctx(), |ui| {
        ui.heading(format!("Switch {label}"));
        ui.label(RichText::new(&host).size(22.0).strong());
        ui.label(format!("Your user id and password will be sent to {host}."));
        ui.checkbox(&mut ticked, "I recognise this address as my bank's");
        ui.horizontal(|ui| {
            go = ui
                .add_enabled(ticked, crate::theme::primary("Switch"))
                .clicked();
            cancel = ui.button("Cancel").clicked();
        });
    });
    if go {
        app.conn.error = app
            .run(
                "connect.set_ofx_profile",
                json!({"connection": id, "accept_new_host": true}),
            )
            .err()
            .map(|e| e.display());
        return;
    }
    if !cancel {
        app.conn.switch_host = Some((id, label, host, ticked));
    }
}

/// Settings → Connections.
pub(crate) fn settings_section(app: &mut App, ui: &mut Ui) {
    ui.label("Bank feeds bring transactions in through a provider you authorise. New transactions wait for review like an imported file.");
    if ui.add(crate::theme::primary("Add connection…")).clicked() {
        app.conn.add = Some(AddFlow {
            start: app
                .today()
                .get(..8)
                .map_or_else(String::new, |m| crate::fmt::date(&format!("{m}01"))),
            ..AddFlow::default()
        });
    }
    if let Some(e) = app.conn.error.clone() {
        widgets::error_text(ui, &e);
    }
    let list = conns(app);
    if list.is_empty() {
        ui.label(widgets::secondary(ui, "No connections yet."));
    }
    // Credentials stored by a claim whose connection was never saved (after a day).
    let unused = app
        .read("connect.unused", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    for (i, u) in unused.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label("Unused credential");
            ui.label(widgets::secondary(
                ui,
                "from a connection that was never finished",
            ));
            if ui
                .button("Delete")
                .accessible_name(format!("Delete unused credential {}", i + 1))
                .clicked()
            {
                app.conn.error = app
                    .run(
                        "connect.delete_credential",
                        json!({"credential": u.str("credential")}),
                    )
                    .err()
                    .map(|e| e.display());
            }
        });
    }
    for c in &list {
        let id = c.str("id").to_owned();
        let label = c.str("label").to_owned();
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&label).strong());
                let mut what = format!("{} · {}", provider_title(c.str("provider")), c.str("host"));
                if c.at("ofx").is_object() {
                    what.push_str(&format!(" · OFX {}", c.at("ofx").str("ofx_version")));
                }
                ui.label(widgets::secondary(ui, what));
                let chip = c.str("status_label");
                let resp = if c.str("status") == "active" {
                    ui.label(chip)
                } else {
                    widgets::error_text(ui, chip)
                };
                resp.on_hover_text("Connection status");
            });
            ui.label(widgets::secondary(
                ui,
                format!("Last sync: {}", when(c.str("last_sync_at"))),
            ));
            if let Some(e) = c.at("last_error").as_object() {
                let msg = e
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                widgets::error_text(ui, &msg);
            }
            let notice = c.at("ofx").str("notice").to_owned();
            if !notice.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Profile changed").strong());
                    ui.label(&notice);
                    let host = notice.rsplit(' ').next().unwrap_or_default().to_owned();
                    if ui
                        .button(format!("Switch to {host}…"))
                        .accessible_name(format!("Switch {label} to {host}"))
                        .clicked()
                    {
                        app.conn.switch_host = Some((id.clone(), label.clone(), host, false));
                    }
                });
            }
            for a in c.list("accounts") {
                let target = if a.str("account_name").is_empty() {
                    "ignored".to_owned()
                } else {
                    format!("to {}", a.str("account_name"))
                };
                let mut line = if a.at("remote").is_object() {
                    format!("{} {target}", a.str("name"))
                } else {
                    format!("{} ({}) {target}", a.str("name"), a.str("currency"))
                };
                if !a.str("attention").is_empty() {
                    line.push_str(&format!(" — {}", a.str("attention")));
                }
                ui.label(widgets::secondary(ui, line));
            }
            if c.str("status") == "unfinished" {
                ui.horizontal(|ui| {
                    ui.label("Not finished — resume");
                    if ui
                        .button("Resume")
                        .accessible_name(format!("Resume {label}"))
                        .clicked()
                    {
                        resume(app, &id);
                    }
                });
            }
            ui.horizontal(|ui| {
                let active = matches!(c.str("status"), "active" | "needs_attention");
                if let Some(job) = job_of(app, &id) {
                    syncing_row(app, ui, job, &label);
                } else if ui
                    .add_enabled(active, egui::Button::new("Sync now"))
                    .accessible_name(format!("Sync now {label}"))
                    .clicked()
                {
                    if c.at("ofx").at("ask_password").as_bool() == Some(true) {
                        sync_with_password(app, &id, &label);
                    } else {
                        sync_now(app, &id);
                    }
                }
                if ui
                    .button("Rename…")
                    .accessible_name(format!("Rename {label}"))
                    .clicked()
                {
                    app.conn.rename = Some((id.clone(), label.clone()));
                }
                if matches!(c.str("provider"), "stripe" | "square" | "paypal")
                    && ui
                        .button("Processor settings…")
                        .accessible_name(format!("Processor settings {label}"))
                        .clicked()
                {
                    open_proc_form(app, &id);
                }
                match c.str("status") {
                    "disabled" => {
                        if ui
                            .button("Enable")
                            .accessible_name(format!("Enable {label}"))
                            .clicked()
                        {
                            run(app, "connect.enable", &id);
                        }
                    }
                    "revoked" => {}
                    _ => {
                        if ui
                            .button("Disable")
                            .accessible_name(format!("Disable {label}"))
                            .clicked()
                        {
                            run(app, "connect.disable", &id);
                        }
                    }
                }
                // Bank feeds (SimpleFIN, OFX) can fetch again to correct dates of
                // imported transactions (revision 21).
                let feed = matches!(c.str("provider"), "simplefin" | "ofx" | "");
                let earliest = c.str("earliest_imported").to_owned();
                if feed
                    && !earliest.is_empty()
                    && job_of(app, &id).is_none()
                    && ui
                        .add_enabled(
                            active,
                            egui::Button::new("Fix dates of imported transactions…"),
                        )
                        .accessible_name(format!("Fix dates of imported transactions {label}"))
                        .clicked()
                {
                    app.conn.fix_dates = Some((id.clone(), label.clone(), earliest));
                }
                if c.str("credential_store").is_empty() {
                    return;
                }
                if ui
                    .button("Disconnect…")
                    .accessible_name(format!("Disconnect {label}"))
                    .clicked()
                {
                    app.conn.disconnect = Some(id.clone());
                }
            });
        });
    }
}

fn provider_title(p: &str) -> &'static str {
    match p {
        "stripe" => "Stripe",
        "square" => "Square",
        "paypal" => "PayPal",
        "ofx" => "OFX Direct Connect",
        "snaptrade" => "SnapTrade",
        _ => "SimpleFIN",
    }
}

const MODES: [(&str, &str); 2] = [("summary", "Summary"), ("detailed", "Detailed")];

fn open_proc_form(app: &mut App, id: &str) {
    let Some(v) = app.read("processor.settings", json!({"connection": id})) else {
        return;
    };
    let accounts = v
        .at("accounts")
        .as_object()
        .map(|m| {
            m.iter()
                .map(|(k, x)| {
                    (
                        k.clone(),
                        x.str("label").to_owned(),
                        x.at("account").str("name").to_owned(),
                        x.str("default").to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    // Categories in their natural order.
    let order = [
        "sale",
        "refund",
        "fee",
        "dispute",
        "dispute_reversal",
        "adjustment",
        "reserve",
        "tax",
        "other",
    ];
    let mut accounts: Vec<(String, String, String, String)> = accounts;
    accounts.sort_by_key(|a| order.iter().position(|o| *o == a.0).unwrap_or(99));
    app.conn.proc_form = Some(ProcForm {
        connection: id.to_owned(),
        label: v.str("label").to_owned(),
        mode: MODES.iter().position(|m| m.0 == v.str("mode")).unwrap_or(0),
        clearing: v.at("clearing").str("name").to_owned(),
        accounts,
        match_invoices: v.at("match_invoices").as_bool() != Some(false),
        error: None,
    });
}

fn proc_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.conn.proc_form.take() else {
        return;
    };
    super::sales::refresh_lists(app);
    let all: Vec<Value> = app.sales.lists.accounts.clone();
    let names = |pred: &dyn Fn(&Value) -> bool| -> Vec<String> {
        all.iter()
            .filter(|a| a.at("placeholder").as_bool() != Some(true) && pred(a))
            .map(|a| a.str("full_name").to_owned())
            .collect()
    };
    let assets = names(&|a| a.str("type") == "asset");
    let any = names(&|_| true);
    let (mut save, mut close) = (false, false);
    anchored(ui, "processor-settings").show(ui.ctx(), |ui| {
        ui.set_width(560.0);
        ui.heading(format!("Processor settings: {}", f.label));
        egui::Grid::new("processor-settings-grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                widgets::form_label(ui, "Mode");
                let items: Vec<&str> = MODES.iter().map(|m| m.1).collect();
                super::sales::choice(ui, "Posting mode", &mut f.mode, &items);
                ui.end_row();
                widgets::form_label(ui, "Clearing account");
                super::sales::pick(ui, "Clearing account", &mut f.clearing, &assets, None);
                ui.end_row();
                for (_, label, chosen, default) in &mut f.accounts {
                    widgets::form_label(ui, label);
                    let none = format!("Default ({default})");
                    super::sales::pick(ui, &format!("{label} account"), chosen, &any, Some(&none));
                    ui.end_row();
                }
            });
        ui.checkbox(&mut f.match_invoices, "Match invoice numbers");
        ui.label(widgets::secondary(
            ui,
            "Summary posts one transaction per payout; detailed posts every sale, refund and fee.",
        ));
        if let Some(e) = &f.error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            save = ui.add(crate::theme::primary("Save settings")).clicked();
            close = ui.button("Cancel").clicked();
        });
    });
    if save {
        let accounts: serde_json::Map<String, Value> = f
            .accounts
            .iter()
            .map(|(k, _, chosen, _)| {
                (
                    k.clone(),
                    if chosen.is_empty() {
                        Value::Null
                    } else {
                        json!(chosen)
                    },
                )
            })
            .collect();
        let mut a = json!({"connection": f.connection, "accounts": accounts,
            "mode": MODES.get(f.mode).map_or("summary", |m| m.0), "match_invoices": f.match_invoices});
        put(&mut a, "clearing_account", &f.clearing);
        match app.run("processor.set", a) {
            Ok(_) => return,
            Err(e) => f.error = Some(e.display()),
        }
    }
    if !close {
        app.conn.proc_form = Some(f);
    }
}

/// Finish an interrupted connection (no new token): list its accounts and open the
/// linking step.
fn resume(app: &mut App, id: &str) {
    match app.run("connect.resume", json!({"connection": id})) {
        Ok(v) if v.at("resumable").as_bool() == Some(true) => {
            app.conn.error = Some(format!(
                "Not finished: {}",
                v.at("last_error").str("message")
            ));
        }
        Ok(v) => {
            app.conn.error = None;
            app.conn.add = Some(AddFlow {
                step: 2,
                connection: Some(id.to_owned()),
                accounts: remote_choices(&v),
                start: app
                    .today()
                    .get(..8)
                    .map_or_else(String::new, |m| crate::fmt::date(&format!("{m}01"))),
                ..AddFlow::default()
            });
        }
        Err(e) => app.conn.error = Some(e.display()),
    }
}

fn remote_choices(v: &Value) -> Vec<RemoteChoice> {
    v.list("accounts")
        .iter()
        .map(|a| {
            let r = a.at("remote");
            RemoteChoice {
                remote: a.str("remote_account_id").to_owned(),
                name: a.str("name").to_owned(),
                currency: a.str("currency").to_owned(),
                target: String::new(),
                linkable: !r.is_object() || r.at("linkable").as_bool() == Some(true),
                status: r.str("status").to_owned(),
                kind: r.str("kind").to_owned(),
            }
        })
        .collect()
}

fn run(app: &mut App, cmd: &str, id: &str) {
    app.conn.error = app
        .run(cmd, json!({"connection": id}))
        .err()
        .map(|e| e.display());
}

/// The dialogs (drawn from Settings).
pub(crate) fn dialogs(app: &mut App, ui: &mut Ui) {
    add_dialog(app, ui);
    proc_dialog(app, ui);
    challenge_dialog(app, ui);
    switch_host_dialog(app, ui);
    rename_dialog(app, ui);
    disconnect_dialog(app, ui);
    fix_dates_dialog(app, ui);
}

/// Revision 21: confirm, then sync the connection again from its earliest imported
/// date (`connect.sync` with `from`); the import pipeline corrects the dates.
fn fix_dates_dialog(app: &mut App, ui: &mut Ui) {
    let Some((id, label, earliest)) = app.conn.fix_dates.take() else {
        return;
    };
    let (mut go, mut cancel) = (false, false);
    anchored(ui, "connection-fix-dates").show(ui.ctx(), |ui| {
        ui.heading(format!("Fix dates: {label}"));
        ui.label(format!(
            "Fetch transactions again from {} and correct dates of ones already imported? Reconciled transactions and ones whose date you changed are left alone.",
            crate::fmt::date(&earliest)
        ));
        ui.horizontal(|ui| {
            go = ui.add(crate::theme::primary("Fetch again")).clicked();
            cancel = ui.button("Cancel").clicked();
        });
    });
    if go {
        if !syncing(app, &id) {
            start(
                app,
                &id,
                json!({"connection": id, "now": true, "from": earliest}),
                true,
            );
        }
    } else if !cancel {
        app.conn.fix_dates = Some((id, label, earliest));
    }
}

fn rename_dialog(app: &mut App, ui: &mut Ui) {
    let Some((id, mut label)) = app.conn.rename.take() else {
        return;
    };
    let (mut save, mut cancel) = (false, false);
    anchored(ui, "connection-rename").show(ui.ctx(), |ui| {
        ui.heading("Rename connection");
        widgets::field(ui, "Connection name", &mut label, 240.0);
        ui.horizontal(|ui| {
            save = ui.add(crate::theme::primary("Save")).clicked();
            cancel = ui.button("Cancel").clicked();
        });
    });
    if save {
        match app.run(
            "connect.set_label",
            json!({"connection": id, "label": label}),
        ) {
            Ok(_) => return,
            Err(e) => app.conn.error = Some(e.display()),
        }
    }
    if !cancel && !save {
        app.conn.rename = Some((id, label));
    }
}

fn disconnect_dialog(app: &mut App, ui: &mut Ui) {
    let Some(id) = app.conn.disconnect.take() else {
        return;
    };
    let (mut yes, mut no) = (false, false);
    anchored(ui, "connection-disconnect").show(ui.ctx(), |ui| {
        ui.heading("Disconnect");
        ui.label("MoneyKeep deletes the saved access. SimpleFIN cannot be told to revoke it from here: also revoke MoneyKeep's access on your SimpleFIN Bridge account. Linked accounts and their transactions stay.");
        ui.horizontal(|ui| {
            yes = ui.add(crate::theme::primary("Disconnect")).clicked();
            no = ui.button("Cancel").clicked();
        });
    });
    if yes {
        run(app, "connect.disconnect", &id);
        return;
    }
    if !no {
        app.conn.disconnect = Some(id);
    }
}

fn add_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.conn.add.take() else {
        return;
    };
    let secure = app
        .read("connect.providers", json!({}))
        .and_then(|p| p.as_array().and_then(|a| a.first()).cloned())
        .is_some_and(|p| p.at("secure_storage").as_bool() == Some(true));
    let (mut next, mut cancel, mut security) = (false, false, false);
    let mut manual_add = false;
    let offered = providers(app);
    if !offered.iter().any(|p| p.0 == f.provider) {
        f.provider = offered.first().map(|p| p.0.to_owned()).unwrap_or_default();
    }
    anchored(ui, "add-connection").show(ui.ctx(), |ui| {
        ui.set_width(560.0);
        ui.heading("Add connection");
        if f.step == 0 && offered.len() > 1 {
            let shown = offered
                .iter()
                .find(|p| p.0 == f.provider)
                .map_or("", |p| p.1);
            egui::ComboBox::from_id_salt("connection-provider")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for (k, t) in &offered {
                        ui.selectable_value(&mut f.provider, (*k).to_owned(), *t);
                    }
                })
                .response
                .accessible_name("Provider");
        }
        match f.step {
            0 if f.provider == "ofx" => {
                ui.label("OFX Direct Connect talks to your bank's own OFX server with your online-banking user id and password. Only some banks still run one.");
                let installed: Vec<Value> = app
                    .read("connect.ofx_institutions", json!({}))
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default();
                let shown = if f.profile.is_empty() { "Enter details".to_owned() } else { f.profile.clone() };
                egui::ComboBox::from_id_salt("ofx-profile")
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut f.profile, String::new(), "Enter details");
                        for i in &installed {
                            ui.selectable_value(&mut f.profile, i.str("name").to_owned(), i.str("name"));
                        }
                    })
                    .response
                    .accessible_name("Institution profile");
                if f.profile.is_empty() {
                    widgets::field(ui, "Institution name", &mut f.inst.name, 260.0);
                    widgets::field(ui, "OFX address", &mut f.inst.url, 320.0);
                    widgets::field(ui, "ORG", &mut f.inst.org, 160.0);
                    widgets::field(ui, "FID", &mut f.inst.fid, 160.0);
                    widgets::field(ui, "Broker id", &mut f.inst.broker_id, 160.0);
                    ui.checkbox(&mut f.inst.advanced, "Advanced");
                    if f.inst.advanced {
                        super::sales::choice(ui, "OFX version", &mut f.inst.version, &OFX_VERSIONS);
                        widgets::field(ui, "Application id", &mut f.inst.app_id, 80.0);
                        widgets::field(ui, "Application version", &mut f.inst.app_ver, 80.0);
                        ui.label(widgets::secondary(ui, "Use only values your institution allows."));
                    }
                }
                ui.horizontal(|ui| {
                    widgets::form_label(ui, "Name");
                    ui.add(egui::TextEdit::singleline(&mut f.label).desired_width(200.0))
                        .accessible_name("Connection name");
                });
            }
            0 if f.provider == "snaptrade" => {
                ui.label("SnapTrade reads the brokerage accounts you connect in SnapTrade's dashboard, with a free personal key.");
                ui.label("1. Create a personal key in the SnapTrade dashboard.");
                ui.label("2. Connect your brokerages there.");
                ui.label("3. Paste the client id and consumer key here.");
                masked(ui, "Client id", &mut f.token, f.show);
                masked(ui, "Consumer key", &mut f.secret, f.show);
                ui.checkbox(&mut f.show, "Show");
                if !secure {
                    widgets::error_text(
                        ui,
                        "This connection can't be saved securely: the book has no password and this computer has no credential store.",
                    );
                    security = ui.button("Open Settings, Security").clicked();
                }
                ui.horizontal(|ui| {
                    widgets::form_label(ui, "Name");
                    ui.add(egui::TextEdit::singleline(&mut f.label).desired_width(200.0))
                        .accessible_name("Connection name");
                });
            }
            5 => {
                ui.label(RichText::new(&f.host).size(22.0).strong());
                ui.label(format!("Your user id and password will be sent to {}.", f.host));
                ui.checkbox(&mut f.ack, "I recognise this address as my bank's");
                widgets::field(ui, "User id", &mut f.user_id, 240.0);
                masked(ui, "Password", &mut f.password, false);
                let labels = f.cred_labels.clone();
                for (field, label) in &labels {
                    let text = if field == "cred2" { &mut f.cred2 } else { &mut f.cred1 };
                    masked(ui, label, text, false);
                }
                ui.checkbox(&mut f.ask_each, "Ask for my password each time");
                if !secure && !f.ask_each {
                    widgets::error_text(
                        ui,
                        "This connection can't be saved securely: the book has no password and this computer has no credential store.",
                    );
                }
                ui.horizontal(|ui| {
                    ui.label(format!("Client id: {}", f.client_uid));
                    if ui.button("Copy").accessible_name("Copy client id").clicked() {
                        ui.ctx().copy_text(f.client_uid.clone());
                    }
                });
                ui.label(widgets::secondary(ui, "Some banks ask you to register this client id first."));
            }
            6 => {
                ui.heading("Extra questions");
                for (i, (_, label, auto, answer)) in f.questions.iter_mut().enumerate() {
                    if *auto {
                        ui.label(widgets::secondary(ui, format!("{label}: answered by MoneyKeep")));
                        continue;
                    }
                    ui.label(label.as_str());
                    ui.add(egui::TextEdit::singleline(answer).password(true).desired_width(320.0))
                        .accessible_name(format!("Answer {}", i + 1));
                }
                if !f.auth_token_label.is_empty() {
                    let l = f.auth_token_label.clone();
                    masked(ui, &l, &mut f.auth_token, false);
                }
            }
            0 if !f.provider.is_empty() => {
                match f.provider.as_str() {
                    "stripe" => {
                        ui.label("Stripe payouts arrive in your bank as one deposit; MoneyKeep splits them into sales, refunds and fees.");
                        ui.label("Create a restricted key with read access only (Stripe Dashboard: Developers, API keys, Create restricted key). A secret key is refused.");
                        masked(ui, "Restricted key", &mut f.token, f.show);
                    }
                    "square" => {
                        ui.label("Square payouts arrive as one deposit; MoneyKeep splits them into sales, refunds and fees.");
                        ui.label("Create a personal access token with payout read permission (Square Developer Dashboard) and paste it here.");
                        masked(ui, "Access token", &mut f.token, f.show);
                    }
                    _ => {
                        ui.label("PayPal withdrawals arrive as one deposit; MoneyKeep splits them into sales, refunds and fees.");
                        ui.label("Create a REST app with Transaction Search (PayPal Developer Dashboard) and copy its client id and secret. MoneyKeep never stores the short-lived token.");
                        ui.horizontal(|ui| {
                            widgets::form_label(ui, "Client id");
                            ui.add(egui::TextEdit::singleline(&mut f.token).desired_width(320.0))
                                .accessible_name("Client id");
                        });
                        masked(ui, "Client secret", &mut f.secret, f.show);
                    }
                }
                ui.checkbox(&mut f.show, "Show");
                if !secure {
                    widgets::error_text(
                        ui,
                        "This connection can't be saved securely: the book has no password and this computer has no credential store.",
                    );
                    security = ui.button("Open Settings, Security").clicked();
                }
                ui.horizontal(|ui| {
                    widgets::form_label(ui, "Name");
                    ui.add(egui::TextEdit::singleline(&mut f.label).desired_width(200.0))
                        .accessible_name("Connection name");
                });
            }
            0 => {
                ui.label("SimpleFIN Bridge connects to your bank for you and gives MoneyKeep read-only access to transactions.");
                ui.label("MoneyKeep never sees your bank password: paste the setup token from your SimpleFIN Bridge account.");
                if !secure {
                    widgets::error_text(
                        ui,
                        "This connection can't be saved securely: the book has no password and this computer has no credential store.",
                    );
                    security = ui.button("Open Settings, Security").clicked();
                }
                ui.horizontal(|ui| {
                    widgets::form_label(ui, "Setup token");
                    ui.add(
                        egui::TextEdit::singleline(&mut f.token)
                            .password(!f.show)
                            .desired_width(320.0),
                    )
                    .accessible_name("Setup token");
                    ui.checkbox(&mut f.show, "Show");
                });
                ui.horizontal(|ui| {
                    widgets::form_label(ui, "Name");
                    ui.add(egui::TextEdit::singleline(&mut f.label).desired_width(200.0))
                        .accessible_name("Connection name");
                });
            }
            1 if !f.provider.is_empty() => {
                ui.label(format!(
                    "MoneyKeep will contact {} to check this credential. Continue?",
                    f.host
                ));
            }
            1 => {
                ui.label(format!(
                    "MoneyKeep will contact {} to claim this token. Continue?",
                    f.host
                ));
            }
            4 => {
                ui.label("The token was claimed and the access is saved. Resume when the provider answers; no new token is needed.");
            }
            _ => {
                ui.label("Accounts at this connection");
                let accounts = app.sales.lists.accounts.clone();
                for (i, r) in f.accounts.iter_mut().enumerate() {
                    if !r.linkable {
                        // Inactive at the bank (or not an investment account): shown, not linkable.
                        ui.label(widgets::secondary(ui, format!("{} — {}", r.name, if r.status.is_empty() { "not linkable" } else { r.status.as_str() })))
                            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, false, format!("{} — {} (not linkable)", r.name, if r.status.is_empty() { "not linkable" } else { r.status.as_str() })));
                        continue;
                    }
                    ui.horizontal(|ui| {
                        if r.kind.is_empty() {
                            ui.label(format!("{} ({})", r.name, r.currency));
                        } else if r.status.is_empty() || r.status == "ACTIVE" {
                            ui.label(&r.name);
                        } else {
                            ui.label(format!("{} — {}", r.name, r.status));
                        }
                        let options: Vec<String> = accounts
                            .iter()
                            .filter(|a| {
                                a.at("placeholder").as_bool() != Some(true)
                                    && matches!(a.str("type"), "asset" | "liability")
                                    && (r.currency.len() != 3 || a.str("commodity") == r.currency)
                                    && (r.kind != "investment" || a.str("subtype") == "brokerage")
                            })
                            .map(|a| a.str("full_name").to_owned())
                            .collect();
                        let shown = match r.target.as_str() {
                            "" => "Ignore".to_owned(),
                            "+new" => "Create a new account".to_owned(),
                            t => t.to_owned(),
                        };
                        egui::ComboBox::from_id_salt(("remote-target", i))
                            .selected_text(shown)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut r.target, String::new(), "Ignore");
                                ui.selectable_value(
                                    &mut r.target,
                                    "+new".to_owned(),
                                    "Create a new account",
                                );
                                for o in &options {
                                    ui.selectable_value(&mut r.target, o.clone(), o);
                                }
                            })
                            .response
                            .accessible_name(format!("Link {}", r.name));
                    });
                }
                if f.provider == "ofx" {
                    if let Some(m) = f.manual.as_mut() {
                        ui.separator();
                        ui.label(RichText::new("Add an account by hand").strong());
                        super::sales::choice(ui, "Account kind", &mut m.kind, &["Bank", "Credit card", "Investment"]);
                        if m.kind == 0 {
                            widgets::field(ui, "Bank id", &mut m.id, 160.0);
                            super::sales::choice(ui, "Account type", &mut m.acct_type, &BANK_TYPES);
                        } else if m.kind == 2 {
                            widgets::field(ui, "Broker id", &mut m.id, 160.0);
                        }
                        widgets::field(ui, "Account number", &mut m.number, 200.0);
                        if ui.button("Add account").clicked() {
                            manual_add = true;
                        }
                    } else if ui.button("Add an account by hand…").clicked() {
                        f.manual = Some(ManualForm::default());
                    }
                }
                let w = widgets::date_width(ui).max(110.0);
                widgets::date_field(ui, "Start from", &mut f.start, w);
                ui.checkbox(&mut f.pending, "Include pending transactions");
                ui.checkbox(
                    &mut f.auto,
                    "Add new transactions automatically when nothing needs review",
                );
            }
        }
        if let Some(e) = &f.error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            let go = match f.step {
                0 => "Continue",
                1 if !f.provider.is_empty() => "Connect",
                1 => "Claim",
                4 => "Resume",
                5 | 6 => "Connect",
                _ => "Done",
            };
            // OFX: Connect stays disabled until the host is acknowledged.
            let enabled = f.step != 5 || f.ack;
            next = ui
                .add_enabled(enabled, crate::theme::primary(go))
                .clicked();
            if f.step < 2 || matches!(f.step, 5 | 6) {
                cancel = ui.button("Cancel").clicked();
            } else if f.step == 4 {
                cancel = ui.button("Close").clicked();
            }
        });
    });
    if security {
        app.config.settings_section = "Security".into();
        app.emit(super::AppEvent::ConfigChanged);
        return;
    }
    if cancel {
        return;
    }
    if manual_add {
        add_manual(app, &mut f);
    }
    if next {
        advance(app, &mut f);
        if f.step == 3 {
            return;
        }
    }
    app.conn.add = Some(f);
}

fn advance(app: &mut App, f: &mut AddFlow) {
    f.error = None;
    let input = if f.provider == "paypal" {
        format!("{}:{}", f.token.trim(), f.secret.trim())
    } else {
        f.token.clone()
    };
    match f.step {
        0 if f.provider == "ofx" => ofx_profile_step(app, f),
        5 | 6 => ofx_connect(app, f),
        0 if f.provider == "snaptrade" => {
            let mut a = json!({"provider": "snaptrade", "client_id": f.token.trim(),
                "consumer_key": f.secret.trim()});
            put(&mut a, "label", &f.label);
            let out = app.run("connect.add", a);
            f.secret.clear();
            match out {
                Ok(v) => {
                    f.token.clear();
                    f.connection = Some(v.str("id").to_owned());
                    f.accounts = remote_choices(&v);
                    f.step = 2;
                }
                Err(e) => f.error = Some(e.display()),
            }
        }
        0 => {
            let mut a = json!({"setup_input": input});
            put(&mut a, "label", &f.label);
            put(&mut a, "provider", &f.provider);
            match app.test_invoke("connect.add", a) {
                Ok(v) => {
                    f.host = v.at("confirm").str("host").to_owned();
                    f.step = 1;
                }
                Err(e) => f.error = Some(e.display()),
            }
        }
        1 => {
            let mut a = json!({"setup_input": input, "confirm": true});
            put(&mut a, "label", &f.label);
            put(&mut a, "provider", &f.provider);
            let out = app.run("connect.add", a);
            // The token is used up either way: forget it.
            f.token.clear();
            f.secret.clear();
            match out {
                Ok(v) if !f.provider.is_empty() => {
                    // A processor connection is ready: sync it in the background.
                    let id = v.str("id").to_owned();
                    sync_now(app, &id);
                    f.step = 3;
                }
                Ok(v) if v.at("resumable").as_bool() == Some(true) => {
                    // The credential is kept: the connection can be resumed later
                    // without a new token.
                    f.connection = Some(v.str("id").to_owned());
                    f.error = Some(format!(
                        "Not finished — resume: {}",
                        v.at("last_error").str("message")
                    ));
                    f.step = 4;
                }
                Ok(v) => {
                    f.connection = Some(v.str("id").to_owned());
                    f.accounts = remote_choices(&v);
                    f.step = 2;
                }
                Err(e) => {
                    f.error = Some(e.display());
                    f.step = 0;
                }
            }
        }
        4 => {
            let Some(conn) = f.connection.clone() else {
                return;
            };
            match app.run("connect.resume", json!({"connection": conn})) {
                Ok(v) if v.at("resumable").as_bool() == Some(true) => {
                    f.error = Some(format!(
                        "Not finished — resume: {}",
                        v.at("last_error").str("message")
                    ));
                }
                Ok(v) => {
                    f.accounts = remote_choices(&v);
                    f.step = 2;
                }
                Err(e) => f.error = Some(e.display()),
            }
        }
        _ => {
            let Some(conn) = f.connection.clone() else {
                return;
            };
            for r in &f.accounts {
                let mut target = r.target.clone();
                if target == "+new" {
                    let (ty, sub) = match r.kind.as_str() {
                        "card" => ("liability", "credit-card"),
                        "investment" => ("asset", "brokerage"),
                        _ => ("asset", "bank"),
                    };
                    let mut acc = json!({"name": r.name, "type": ty, "subtype": sub});
                    if r.currency.len() == 3 {
                        set_field(&mut acc, "commodity", json!(r.currency));
                    }
                    match app.run("account.create", acc) {
                        Ok(v) => target = v.str("full_name").to_owned(),
                        Err(e) => {
                            f.error = Some(e.display());
                            return;
                        }
                    }
                }
                let mut a = json!({"connection": conn, "remote_account": r.remote,
                    "account": target, "include_pending": f.pending, "auto_commit": f.auto});
                put(&mut a, "sync_from", &crate::fmt::date_arg_lenient(&f.start));
                if let Err(e) = app.run("connect.link_account", a) {
                    f.error = Some(e.display());
                    return;
                }
            }
            if f.accounts.iter().any(|r| !r.target.is_empty()) {
                sync_now(app, &conn);
            }
            f.step = 3;
        }
    }
}

/// OFX: the profile is chosen; show its host for the user to acknowledge.
fn ofx_profile_step(app: &mut App, f: &mut AddFlow) {
    let url = if f.profile.is_empty() {
        f.inst.url.trim().to_owned()
    } else {
        app.read("connect.ofx_institutions", json!({}))
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .find(|i| i.str("name") == f.profile)
            .map(|i| i.str("url").to_owned())
            .unwrap_or_default()
    };
    let Some(rest) = url.strip_prefix("https://") else {
        f.error = Some("The OFX address must start with https://".into());
        return;
    };
    if f.profile.is_empty() && f.inst.name.trim().is_empty() {
        f.error = Some("Give the institution's name".into());
        return;
    }
    let auth = rest.split(['/', '?', '#']).next().unwrap_or_default();
    f.host = auth
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    f.client_uid = app
        .read("connect.client_uid", json!({}))
        .map(|v| v.str("client_uid").to_owned())
        .unwrap_or_default();
    f.ack = false;
    f.step = 5;
}

/// OFX: connect (profile, then account information; extra credentials or questions
/// bring the user back here).
fn ofx_connect(app: &mut App, f: &mut AddFlow) {
    let mut a = json!({"provider": "ofx", "user_id": f.user_id.trim(), "password": f.password,
        "host_acknowledged": f.ack, "ask_password_each_time": f.ask_each});
    if f.profile.is_empty() {
        let mut inst = json!({"name": f.inst.name.trim(), "url": f.inst.url.trim()});
        put(&mut inst, "org", f.inst.org.trim());
        put(&mut inst, "fid", f.inst.fid.trim());
        put(&mut inst, "broker_id", f.inst.broker_id.trim());
        if f.inst.advanced {
            put(
                &mut inst,
                "ofx_version",
                OFX_VERSIONS.get(f.inst.version).copied().unwrap_or("103"),
            );
            put(&mut inst, "app_id", f.inst.app_id.trim());
            put(&mut inst, "app_ver", f.inst.app_ver.trim());
        }
        set_field(&mut a, "institution", inst);
    } else {
        set_field(&mut a, "institution_key", json!(f.profile));
    }
    put(&mut a, "label", &f.label);
    put(&mut a, "cred1", &f.cred1);
    put(&mut a, "cred2", &f.cred2);
    put(&mut a, "auth_token", &f.auth_token);
    if !f.questions.is_empty() {
        set_field(
            &mut a,
            "answers",
            Value::Array(
                f.questions
                    .iter()
                    .map(|(id, _, _, ans)| json!({"id": id, "answer": ans}))
                    .collect(),
            ),
        );
    }
    match app.run("connect.add", a) {
        Ok(v) if v.at("needs_credentials").is_array() => {
            f.cred_labels = v
                .list("needs_credentials")
                .iter()
                .map(|c| (c.str("field").to_owned(), c.str("label").to_owned()))
                .collect();
            f.error = Some(v.str("message").to_owned());
            f.step = 5;
        }
        Ok(v) if v.at("challenge").is_array() => {
            f.questions = v
                .list("challenge")
                .iter()
                .map(|q| {
                    (
                        q.str("id").to_owned(),
                        q.str("label").to_owned(),
                        q.at("automatic").as_bool() == Some(true),
                        String::new(),
                    )
                })
                .collect();
            f.step = 6;
        }
        Ok(v) if !v.str("needs_auth_token").is_empty() => {
            f.auth_token_label = v.str("needs_auth_token").to_owned();
            f.step = 6;
        }
        Ok(v) => {
            f.password.clear();
            f.cred1.clear();
            f.cred2.clear();
            f.auth_token.clear();
            f.connection = Some(v.str("id").to_owned());
            f.accounts = remote_choices(&v);
            if !v.str("message").is_empty() {
                f.error = Some(v.str("message").to_owned());
                f.manual = Some(ManualForm::default());
            }
            f.step = 2;
        }
        Err(e) => {
            f.error = Some(e.display());
            if f.step == 6 {
                f.questions.clear();
                f.step = 5;
            }
        }
    }
}

/// OFX: a remote account entered by hand.
fn add_manual(app: &mut App, f: &mut AddFlow) {
    let (Some(conn), Some(m)) = (f.connection.clone(), f.manual.clone()) else {
        return;
    };
    let kind = ["bank", "card", "investment"]
        .get(m.kind)
        .copied()
        .unwrap_or("bank");
    let mut a = json!({"connection": conn, "kind": kind, "account_number": m.number.trim()});
    match kind {
        "bank" => {
            put(&mut a, "bank_id", m.id.trim());
            put(
                &mut a,
                "account_type",
                BANK_TYPES.get(m.acct_type).copied().unwrap_or("CHECKING"),
            );
        }
        "investment" => put(&mut a, "broker_id", m.id.trim()),
        _ => {}
    }
    match app.run("connect.add_manual_account", a) {
        Ok(v) => {
            let keep: Vec<RemoteChoice> = f.accounts.clone();
            f.accounts = remote_choices(&v);
            for r in &mut f.accounts {
                if let Some(old) = keep.iter().find(|k| k.remote == r.remote) {
                    r.target.clone_from(&old.target);
                }
            }
            f.manual = None;
            f.error = None;
        }
        Err(e) => f.error = Some(e.display()),
    }
}

fn set_field(a: &mut Value, k: &str, v: Value) {
    if let Some(o) = a.as_object_mut() {
        o.insert(k.to_owned(), v);
    }
}
