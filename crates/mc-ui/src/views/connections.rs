//! Bank feeds (app-desktop revision 17): Settings → Connections, the Add connection
//! flow (masked setup token, confirmation, remote accounts), feed markers, Sync now
//! and the scheduled syncs while the app is open.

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
}

/// The Add connection dialog.
#[derive(Default)]
pub(crate) struct AddFlow {
    /// 0 token, 1 confirm, 2 accounts.
    pub step: u8,
    /// The pasted setup token (cleared once claimed or cancelled).
    pub token: String,
    pub show: bool,
    pub label: String,
    pub host: String,
    pub connection: Option<String>,
    pub accounts: Vec<RemoteChoice>,
    pub start: String,
    pub pending: bool,
    pub auto: bool,
    pub error: Option<String>,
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

#[derive(Debug, Default)]
pub(crate) struct ConnState {
    pub add: Option<AddFlow>,
    /// (connection id, new label) being renamed.
    pub rename: Option<(String, String)>,
    /// Connection id whose Disconnect… is being confirmed.
    pub disconnect: Option<String>,
    pub error: Option<String>,
    /// The `ui.input` time of the last scheduled sync check.
    pub last_check: Option<f64>,
    /// Background syncs.
    pub jobs: Vec<Job>,
    /// Linked accounts for the generation they were read in.
    linked: Option<(u64, Vec<Linked>)>,
}

pub(crate) fn module_on(app: &mut App) -> bool {
    super::sales::module_on(app, "bank-feeds")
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
        (Some(d), Some(h)) => format!("{d} {h} UTC"),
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
    match app.backend.net_start("connect.sync", args.clone()) {
        Ok(id) => app.conn.jobs.push(Job {
            id,
            connection: connection.to_owned(),
            report,
        }),
        Err(e) if e.code == "unsupported" => match app.run("connect.sync", args) {
            Ok(v) if report => app.notify(sync_message(&v)),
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
    if app.conn.jobs.is_empty() {
        return;
    }
    for (id, out) in app.backend.net_poll() {
        let Some(pos) = app.conn.jobs.iter().position(|j| j.id == id) else {
            continue;
        };
        let job = app.conn.jobs.remove(pos);
        match out {
            Ok(v) => {
                app.generation += 1;
                app.refresh_history_hints();
                if job.report {
                    app.notify(sync_message(&v));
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
    if !app.conn.jobs.is_empty() {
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

/// Settings → Connections.
pub(crate) fn settings_section(app: &mut App, ui: &mut Ui) {
    ui.label("Bank feeds bring transactions in through a provider you authorise. New transactions wait for review like an imported file.");
    if ui.add(crate::theme::primary("Add connection…")).clicked() {
        app.conn.add = Some(AddFlow {
            start: app
                .today()
                .get(..8)
                .map_or_else(String::new, |m| format!("{m}01")),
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
                ui.label(widgets::secondary(
                    ui,
                    format!("SimpleFIN · {}", c.str("host")),
                ));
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
            for a in c.list("accounts") {
                let target = if a.str("account_name").is_empty() {
                    "ignored".to_owned()
                } else {
                    format!("to {}", a.str("account_name"))
                };
                let mut line = format!("{} ({}) {target}", a.str("name"), a.str("currency"));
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
                    sync_now(app, &id);
                }
                if ui
                    .button("Rename…")
                    .accessible_name(format!("Rename {label}"))
                    .clicked()
                {
                    app.conn.rename = Some((id.clone(), label.clone()));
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
                    .map_or_else(String::new, |m| format!("{m}01")),
                ..AddFlow::default()
            });
        }
        Err(e) => app.conn.error = Some(e.display()),
    }
}

fn remote_choices(v: &Value) -> Vec<RemoteChoice> {
    v.list("accounts")
        .iter()
        .map(|a| RemoteChoice {
            remote: a.str("remote_account_id").to_owned(),
            name: a.str("name").to_owned(),
            currency: a.str("currency").to_owned(),
            target: String::new(),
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
    rename_dialog(app, ui);
    disconnect_dialog(app, ui);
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
    anchored(ui, "add-connection").show(ui.ctx(), |ui| {
        ui.set_width(560.0);
        ui.heading("Add connection");
        match f.step {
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
                    ui.horizontal(|ui| {
                        ui.label(format!("{} ({})", r.name, r.currency));
                        let options: Vec<String> = accounts
                            .iter()
                            .filter(|a| {
                                a.at("placeholder").as_bool() != Some(true)
                                    && matches!(a.str("type"), "asset" | "liability")
                                    && a.str("commodity") == r.currency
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
                widgets::field(ui, "Start from", &mut f.start, 110.0);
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
                1 => "Claim",
                4 => "Resume",
                _ => "Done",
            };
            next = ui.add(crate::theme::primary(go)).clicked();
            if f.step < 2 {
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
    match f.step {
        0 => {
            let mut a = json!({"setup_input": f.token});
            put(&mut a, "label", &f.label);
            match app.test_invoke("connect.add", a) {
                Ok(v) => {
                    f.host = v.at("confirm").str("host").to_owned();
                    f.step = 1;
                }
                Err(e) => f.error = Some(e.display()),
            }
        }
        1 => {
            let mut a = json!({"setup_input": f.token, "confirm": true});
            put(&mut a, "label", &f.label);
            let out = app.run("connect.add", a);
            // The token is used up either way: forget it.
            f.token.clear();
            match out {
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
                    let acc = json!({"name": r.name, "type": "asset", "subtype": "bank",
                                     "commodity": r.currency});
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
                put(&mut a, "sync_from", &f.start);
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
