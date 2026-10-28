//! Settings → Phone capture (app-desktop.md revision 28, mobile-capture.md): the
//! capture server's address and desktop token, Test connection, Pair a phone…,
//! paired phones with Revoke, automatic collection and Collect now. Requests run in
//! the background like bank-feed syncs; the window stays responsive.

use egui::{RichText, Ui};
use serde_json::{Value, json};

use super::App;
use super::sales::anchored;
use super::widgets::{self, Json};

/// What a background job is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Test,
    Pair,
    Devices,
    Revoke,
    Collect { report: bool },
    Publish,
    // Guided setup and the status light (revision 29).
    Check,
    Plan,
    Apply,
    Status { dialog: bool },
    QrCode,
    Remove,
    Start,
    Repair,
    Update,
}

/// How often the status light checks while the app is open (seconds).
const STATUS_EVERY: f64 = 60.0;

/// The pairing code on show.
#[derive(Debug, Clone)]
struct PairShown {
    code: String,
    /// egui time at which the code expires.
    until: f64,
    client_url: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct CaptureState {
    jobs: Vec<(u64, Kind)>,
    url: Option<String>,
    token: String,
    trusted: Option<bool>,
    /// (ok, message) of the last Test connection or save.
    status: Option<(bool, String)>,
    pair: Option<PairShown>,
    /// A pairing code just received; shown from the next frame (needs egui time).
    pair_new: Option<(String, i64, Option<String>)>,
    devices: Option<Vec<Value>>,
    devices_gen: u64,
    /// When the last automatic collect started (egui time).
    last_collect: Option<f64>,
    /// Generation seen for the lists debounce, and when a change was first seen.
    lists_gen: u64,
    lists_dirty_since: Option<f64>,
    lists_hash: Option<String>,
    /// Revoke confirmation: (device id, name).
    confirm_revoke: Option<(String, String)>,
    /// The setup dialog (revision 29).
    pub(crate) setup: super::capture_setup::SetupDialog,
    /// The last `capture.status` answer (the light).
    pub(crate) light: Option<Value>,
    /// Generation at which "set up" was last read, and the answer.
    pub(crate) status_gen: u64,
    set_up: bool,
    last_status: Option<f64>,
    /// Remove phone capture: what will go, and a token typed when none is stored.
    confirm_remove: Option<(Vec<String>, bool)>,
    /// Update server asked "Update anyway?" (revision 4a).
    confirm_update: bool,
    remove_token: String,
}

/// Forget per-book state (a new book was opened).
pub(crate) fn reset(app: &mut App) {
    app.capture = CaptureState::default();
}

fn module_on(app: &mut App) -> bool {
    super::sales::module_on(app, super::expenses::MODULE)
}

pub(crate) fn settings_json(app: &mut App) -> Value {
    app.backend
        .invoke("capture.settings", json!({}))
        .unwrap_or(Value::Null)
}

pub(crate) fn busy(app: &App, kind: Kind) -> bool {
    app.capture.jobs.iter().any(|(_, k)| *k == kind)
}

/// Start a capture command in the background (or at once on backends without
/// background jobs).
pub(crate) fn start(app: &mut App, cmd: &str, args: Value, kind: Kind) {
    match app.backend.net_start(cmd, args.clone()) {
        Ok(id) => app.capture.jobs.push((id, kind)),
        Err(e) if e.code == "unsupported" => {
            let out = app.backend.invoke(cmd, args);
            finished(app, kind, out);
        }
        Err(e) => finished(app, kind, Err(e)),
    }
}

/// A background job ended (called by the shared poll of network jobs). Returns
/// false when the job is not a phone capture job.
pub(crate) fn claim(app: &mut App, id: u64, out: Result<Value, crate::UiError>) -> bool {
    let Some(pos) = app.capture.jobs.iter().position(|(j, _)| *j == id) else {
        return false;
    };
    let (_, kind) = app.capture.jobs.remove(pos);
    finished(app, kind, out);
    true
}

pub(crate) fn has_jobs(app: &App) -> bool {
    !app.capture.jobs.is_empty()
}

fn finished(app: &mut App, kind: Kind, out: Result<Value, crate::UiError>) {
    match (kind, out) {
        (
            Kind::Check | Kind::Plan | Kind::Apply | Kind::QrCode | Kind::Status { dialog: true },
            out,
        ) => {
            super::capture_setup::finished(app, kind, out);
        }
        (Kind::Status { dialog: false }, Ok(v)) => app.capture.light = Some(v),
        (Kind::Status { dialog: false }, Err(_)) => {}
        (Kind::Update, Err(e)) if e.code == "confirm_needed" => {
            app.capture.confirm_update = true;
        }
        (Kind::Update, Ok(_)) => {
            app.notify("The capture server was updated.");
            app.capture.last_status = None;
            app.generation += 1;
        }
        (Kind::Repair, Ok(_)) => {
            app.notify("Cloudflare settings repaired: the phone stays signed in for 30 days.");
            app.generation += 1;
        }
        (Kind::Start, Ok(_)) => {
            app.notify("The capture server was started.");
            app.capture.last_status = None;
        }
        (Kind::Remove, Ok(_)) => {
            app.notify("Phone capture was removed.");
            app.generation += 1;
            app.capture.setup = super::capture_setup::SetupDialog::default();
            app.capture.light = None;
            app.capture.status_gen = 0;
            app.capture.url = None;
            app.capture.devices = None;
        }
        (Kind::Test, Ok(v)) => {
            let n = v.at("devices").as_u64().unwrap_or(0);
            let s = if n == 1 { "" } else { "s" };
            app.capture.status = Some((
                true,
                format!("Connected to the capture server ({n} paired phone{s})."),
            ));
        }
        (Kind::Pair, Ok(v)) => {
            app.capture.pair_new = Some((
                v.str("code").to_owned(),
                v.at("expires_in").as_i64().unwrap_or(600),
                v.at("client_url").as_str().map(str::to_owned),
            ));
        }
        (Kind::Devices, Ok(v)) => {
            app.capture.devices = Some(v.list("devices").to_vec());
        }
        (Kind::Revoke, Ok(_)) => {
            app.notify("The phone was disconnected.");
            app.capture.devices_gen = 0;
        }
        (Kind::Collect { report }, Ok(v)) => {
            if v.at("skipped").is_string() {
                return;
            }
            let n = v.at("expenses").as_u64().unwrap_or(0)
                + v.at("inbox_receipts").as_u64().unwrap_or(0);
            if n > 0 {
                app.generation += 1;
                app.refresh_history_hints();
            }
            if let Some(h) = v.at("lists_hash").as_str() {
                app.capture.lists_hash = Some(h.to_owned());
                app.capture.lists_gen = app.generation;
                app.capture.lists_dirty_since = None;
            }
            let e = v.at("expenses").as_u64().unwrap_or(0);
            let r = v.at("inbox_receipts").as_u64().unwrap_or(0);
            let warning = v.str("warning").to_owned();
            if report || n > 0 {
                let mut text = match (e, r) {
                    (0, 0) => "Nothing new from your phone.".to_owned(),
                    (e, 0) => format!("{e} expense{} from your phone collected.", plural(e)),
                    (0, r) => format!(
                        "{r} receipt{} from your phone added to the inbox.",
                        plural(r)
                    ),
                    (e, r) => format!(
                        "{e} expense{} and {r} receipt{} from your phone collected.",
                        plural(e),
                        plural(r)
                    ),
                };
                if !warning.is_empty() {
                    text.push(' ');
                    text.push_str(&warning);
                }
                app.notify(text);
            }
        }
        (Kind::Publish, Ok(v)) => {
            if let Some(h) = v.at("hash").as_str() {
                app.capture.lists_hash = Some(h.to_owned());
            }
        }
        (Kind::Test, Err(e)) => app.capture.status = Some((false, e.display())),
        (Kind::Collect { report: false } | Kind::Publish, Err(_)) => {}
        (_, Err(e)) => app.notify_error(&e),
    }
}

fn plural(n: u64) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// On book open, then every `capture.collect_minutes` while open: collect when
/// automatic collection is on; and publish the lists a minute after the book changes.
pub(crate) fn scheduled(app: &mut App, now: f64) {
    if !module_on(app) {
        // Phone capture is off with its module: no light.
        app.capture.set_up = false;
        app.capture.status_gen = 0;
        return;
    }
    // The status light: whether phone capture is set up, then a check every minute.
    if app.capture.status_gen != app.generation {
        app.capture.status_gen = app.generation;
        let s = settings_json(app);
        app.capture.set_up = s.at("configured").as_bool() == Some(true)
            || s.at("setup").at("complete").as_bool() == Some(true);
        if !app.capture.set_up {
            app.capture.light = None;
        }
    }
    if app.capture.set_up
        && app
            .capture
            .last_status
            .is_none_or(|t| crate::layout::elapsed(now, t, STATUS_EVERY))
        && !busy(app, Kind::Status { dialog: false })
    {
        app.capture.last_status = Some(now);
        start(
            app,
            "capture.status",
            json!({}),
            Kind::Status { dialog: false },
        );
    }
    let minutes = app
        .backend
        .invoke("module.settings", json!({"module": "expenses"}))
        .ok()
        .and_then(|s| {
            s.list("settings")
                .iter()
                .find(|d| d.str("key") == "capture.collect_minutes")
                .and_then(|d| d.at("value").as_i64())
        })
        .unwrap_or(15)
        .clamp(5, 240);
    let due = app.capture.last_collect.is_none_or(|t| {
        crate::layout::elapsed(now, t, crate::layout::secs_f64(minutes.saturating_mul(60)))
    });
    if due
        && !busy(app, Kind::Collect { report: false })
        && !busy(app, Kind::Collect { report: true })
    {
        app.capture.last_collect = Some(now);
        start(
            app,
            "capture.collect",
            json!({"scheduled": true}),
            Kind::Collect { report: false },
        );
        return;
    }
    // Lists: debounced one minute after a change in the book.
    if app.capture.lists_gen != app.generation {
        app.capture.lists_gen = app.generation;
        app.capture.lists_dirty_since = Some(now);
    }
    if let Some(since) = app.capture.lists_dirty_since {
        if crate::layout::elapsed(now, since, 60.0) && !busy(app, Kind::Publish) {
            app.capture.lists_dirty_since = None;
            let s = settings_json(app);
            if s.at("configured").as_bool() == Some(true) {
                let args = match &app.capture.lists_hash {
                    Some(h) => json!({"known_hash": h}),
                    None => json!({}),
                };
                start(app, "capture.publish_lists", args, Kind::Publish);
            }
        }
    }
}

/// Settings → Phone capture.
pub(crate) fn settings_section(app: &mut App, ui: &mut Ui) {
    ui.heading("Phone capture");
    ui.label(widgets::secondary(
        ui,
        "Photograph receipts and enter expenses on your phone; they wait on your capture server until MoneyKeep collects them into this book.",
    ));
    ui.add_space(8.0);
    let s = settings_json(app);
    status_and_setup(app, ui, &s);
    ui.separator();
    ui.label(RichText::new("Connection").strong());
    ui.label(widgets::secondary(
        ui,
        "Filled in by the setup; you can also enter a server you set up yourself (see the deployment guide).",
    ));
    if app.capture.url.is_none() {
        app.capture.url = Some(s.str("url").to_owned());
    }
    if app.capture.trusted.is_none() {
        app.capture.trusted = Some(s.at("trusted").as_bool().unwrap_or(false));
    }
    let has_token = s.at("has_token").as_bool().unwrap_or(false);
    let configured = s.at("configured").as_bool().unwrap_or(false);
    let mut save = false;
    egui::Grid::new("capture-grid")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            widgets::form_label(ui, "Server address");
            ui.vertical(|ui| {
                let url = app.capture.url.get_or_insert_with(String::new);
                widgets::field(ui, "Server address", url, 320.0);
                let mut trusted = app.capture.trusted.unwrap_or(false);
                if ui
                    .checkbox(&mut trusted, "This network is trusted")
                    .on_hover_text("Needed for a plain http:// address on your home network")
                    .changed()
                {
                    app.capture.trusted = Some(trusted);
                }
                ui.label(widgets::secondary(
                    ui,
                    "https://capture-api.example.com, or http://127.0.0.1:8787 when the server runs on this computer.",
                ));
            });
            ui.end_row();
            widgets::form_label(ui, "Desktop token");
            ui.vertical(|ui| {
                let hint = if has_token {
                    "Stored — enter a new one to replace it"
                } else {
                    "Printed by moneykeep-server init"
                };
                ui.add(
                    egui::TextEdit::singleline(&mut app.capture.token)
                        .password(true)
                        .desired_width(320.0)
                        .hint_text(hint),
                )
                .accessible_name("Desktop token");
            });
            ui.end_row();
        });
    ui.horizontal(|ui| {
        save = ui.add(crate::theme::primary("Save")).clicked();
        let testing = busy(app, Kind::Test);
        if testing {
            ui.add(egui::Spinner::new());
        }
        if ui
            .add_enabled(configured && !testing, egui::Button::new("Test connection"))
            .clicked()
        {
            app.capture.status = None;
            start(app, "capture.test", json!({}), Kind::Test);
        }
    });
    if save {
        let url = app.capture.url.clone().unwrap_or_default();
        let token = std::mem::take(&mut app.capture.token);
        let mut args = json!({"url": url.trim(), "trusted": app.capture.trusted.unwrap_or(false)});
        if !token.trim().is_empty() {
            widgets::set(&mut args, "token", json!(token.trim()));
        }
        match app.run("capture.set_server", args) {
            Ok(v) => {
                app.capture.url = Some(v.str("url").to_owned());
                app.capture.status = Some((true, "Saved.".into()));
                app.capture.devices_gen = 0;
            }
            Err(e) => {
                app.capture.token = token;
                app.capture.status = Some((false, e.display()));
            }
        }
    }
    if let Some((ok, m)) = app.capture.status.clone() {
        if ok {
            ui.label(m);
        } else {
            widgets::error_text(ui, &m);
        }
    }
    ui.separator();

    // Pairing and paired phones.
    ui.horizontal(|ui| {
        let pairing = busy(app, Kind::Pair);
        if ui
            .add_enabled(configured && !pairing, egui::Button::new("Pair a phone…"))
            .clicked()
        {
            start(app, "capture.pair_code", json!({}), Kind::Pair);
        }
        if pairing {
            ui.add(egui::Spinner::new());
        }
    });
    ui.add_space(6.0);
    ui.label(RichText::new("Paired phones").strong());
    if configured && app.capture.devices_gen != app.generation && !busy(app, Kind::Devices) {
        app.capture.devices_gen = app.generation;
        start(app, "capture.devices", json!({}), Kind::Devices);
    }
    let devices = app.capture.devices.clone().unwrap_or_default();
    if !configured {
        ui.label(widgets::secondary(
            ui,
            "Set the server address and token first.",
        ));
    } else if devices.is_empty() {
        ui.label(widgets::secondary(ui, "No phones are paired."));
    } else {
        egui::Grid::new("capture-devices")
            .num_columns(4)
            .spacing([16.0, 4.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Name").strong());
                ui.label(RichText::new("Paired").strong());
                ui.label(RichText::new("Last seen").strong());
                ui.label("");
                ui.end_row();
                for d in &devices {
                    let name = d.str("name").to_owned();
                    ui.label(&name);
                    ui.label(epoch_date(d.at("paired_at").as_i64()));
                    ui.label(epoch_date(d.at("last_seen").as_i64()));
                    if ui
                        .button("Revoke")
                        .accessible_name(format!("Revoke {name}"))
                        .clicked()
                    {
                        app.capture.confirm_revoke = Some((d.str("id").to_owned(), name));
                    }
                    ui.end_row();
                }
            });
    }
    ui.separator();

    // Collecting.
    let mut auto = s.at("auto_collect").as_bool().unwrap_or(true);
    if ui.checkbox(&mut auto, "Collect automatically").changed() {
        if let Err(e) = app.run(
            "module.set_setting",
            json!({"key": "capture.auto_collect", "value": auto}),
        ) {
            app.notify_error(&e);
        }
    }
    ui.label(widgets::secondary(
        ui,
        format!(
            "When the book opens and every {} minutes while it is open.",
            s.at("collect_minutes").as_i64().unwrap_or(15)
        ),
    ));
    ui.horizontal(|ui| {
        let collecting =
            busy(app, Kind::Collect { report: true }) || busy(app, Kind::Collect { report: false });
        if ui
            .add_enabled(configured && !collecting, egui::Button::new("Collect now"))
            .clicked()
        {
            start(
                app,
                "capture.collect",
                json!({}),
                Kind::Collect { report: true },
            );
        }
        if collecting {
            ui.add(egui::Spinner::new());
            ui.label("Collecting…");
        }
    });
    if let Some(at) = s.at("last_collect_at").as_str() {
        ui.label(widgets::secondary(
            ui,
            format!(
                "Last collected: {}",
                crate::fmt::date(at.get(..10).unwrap_or(at))
            ),
        ));
    }
}

/// The big status light, Check now / Start server, and the setup buttons.
fn status_and_setup(app: &mut App, ui: &mut Ui, s: &Value) {
    let setup = s.at("setup");
    let off = json!({"state": "grey", "text": "Phone capture is off",
                     "accessible_name": "Phone capture status: Phone capture is off"});
    let status = if app.capture.set_up {
        app.capture.light.clone().unwrap_or_else(|| {
            json!({"state": "grey", "text": "Checking…", "accessible_name": "Phone capture status: Checking…"})
        })
    } else {
        off
    };
    ui.horizontal(|ui| {
        let resp = super::capture_setup::light(
            ui,
            status.str("state"),
            32.0,
            status.str("accessible_name"),
        );
        resp.on_hover_text(super::capture_setup::tooltip(&status));
        ui.label(RichText::new(status.str("text")).strong().size(18.0));
    });
    for p in status.list("problems").iter().skip(1) {
        ui.label(p.as_str().unwrap_or(""));
    }
    ui.horizontal(|ui| {
        if app.capture.set_up {
            let checking = busy(app, Kind::Status { dialog: false });
            if ui
                .add_enabled(!checking, egui::Button::new("Check now"))
                .clicked()
            {
                app.capture.last_status = Some(ui.input(|i| i.time));
                start(
                    app,
                    "capture.status",
                    json!({}),
                    Kind::Status { dialog: false },
                );
            }
            if checking {
                ui.add(egui::Spinner::new());
            }
        }
        if status.at("can_update").as_bool() == Some(true) {
            let updating = busy(app, Kind::Update);
            if ui
                .add_enabled(!updating, crate::theme::primary("Update server"))
                .on_hover_text("Replace the capture server with the newly built one (Windows asks for permission once)")
                .clicked()
            {
                start(app, "capture.update_server", json!({}), Kind::Update);
            }
            if updating {
                ui.add(egui::Spinner::new());
                ui.label("Updating…");
            }
        }
        if status.at("can_start").as_bool() == Some(true)
            && ui
                .add_enabled(
                    !busy(app, Kind::Start),
                    crate::theme::primary("Start server"),
                )
                .clicked()
        {
            start(app, "capture.start_server", json!({}), Kind::Start);
        }
    });
    if app.capture.set_up {
        ui.label(widgets::secondary(
            ui,
            super::capture_setup::tooltip(&status),
        ));
    }
    ui.add_space(6.0);
    let complete = setup.at("complete").as_bool() == Some(true);
    ui.horizontal(|ui| {
        if !complete {
            let label = if setup.at("started").as_bool() == Some(true) {
                "Continue setting up phone capture…"
            } else {
                "Set up phone capture…"
            };
            if ui.add(crate::theme::primary(label)).clicked() {
                super::capture_setup::open(app, None);
            }
        } else {
            if ui.button("Change address or emails…").clicked() {
                super::capture_setup::open(app, Some(2));
            }
            if ui
                .add_enabled(!busy(app, Kind::Repair), egui::Button::new("Repair Cloudflare settings"))
                .on_hover_text("Sets the 30-day sign-in and the policies again (needs a Cloudflare API token)")
                .clicked()
            {
                if setup.at("has_cloudflare_token").as_bool() == Some(true) {
                    start(app, "capture.setup_repair", json!({}), Kind::Repair);
                } else {
                    app.notify("Repairing needs a Cloudflare API token: paste one and press Check token, then Repair again.");
                    super::capture_setup::open(app, Some(1));
                }
            }
            if ui.button("Pair a phone with a QR code…").clicked() {
                super::capture_setup::open_pairing(app);
            }
        }
        if setup.at("started").as_bool() == Some(true)
            && ui.button("Remove phone capture…").clicked()
        {
            let list: Vec<String> = setup
                .list("resources")
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            let needs_token = setup.at("has_cloudflare_token").as_bool() != Some(true);
            app.capture.confirm_remove = Some((list, needs_token));
        }
    });
    if complete {
        ui.label(widgets::secondary(
            ui,
            format!("Phone address: https://{}", setup.str("address")),
        ));
    }
}

/// The status light for the top bar, while phone capture is set up.
pub(crate) fn top_light(app: &App) -> Option<Value> {
    if !app.capture.set_up {
        return None;
    }
    Some(app.capture.light.clone().unwrap_or_else(|| {
        json!({"state": "grey", "text": "Checking phone capture…",
               "accessible_name": "Phone capture status: Checking phone capture…"})
    }))
}

/// "The built server can't be compared with the running one. Update anyway?"
fn update_dialog(app: &mut App, ui: &mut Ui) {
    if !app.capture.confirm_update {
        return;
    }
    let (mut go, mut cancel) = (false, false);
    anchored(ui, "capture-update").show(ui.ctx(), |ui| {
        ui.heading("Update server?");
        ui.label("The built server can't be compared with the running one. Update anyway?");
        ui.horizontal(|ui| {
            go = ui.add(crate::theme::primary("Update")).clicked();
            cancel = ui.button("Cancel").clicked();
        });
    });
    if go {
        app.capture.confirm_update = false;
        start(
            app,
            "capture.update_server",
            json!({"force": true}),
            Kind::Update,
        );
    } else if cancel {
        app.capture.confirm_update = false;
    }
}

/// The removal confirmation.
fn remove_dialog(app: &mut App, ui: &mut Ui) {
    let Some((list, needs_token)) = app.capture.confirm_remove.clone() else {
        return;
    };
    let (mut go, mut cancel) = (false, false);
    anchored(ui, "capture-remove").show(ui.ctx(), |ui| {
        ui.heading("Remove phone capture?");
        ui.label("MoneyKeep will delete these, then forget the server address:");
        for item in &list {
            ui.label(format!("• {item}"));
        }
        if needs_token {
            ui.add_space(6.0);
            ui.label("A Cloudflare API token is needed (the one used for setup was deleted):");
            ui.add(
                egui::TextEdit::singleline(&mut app.capture.remove_token)
                    .password(true)
                    .desired_width(320.0),
            )
            .accessible_name("Cloudflare API token");
        }
        ui.horizontal(|ui| {
            let working = busy(app, Kind::Remove);
            let ready = !needs_token || !app.capture.remove_token.trim().is_empty();
            go = ui
                .add_enabled(ready && !working, crate::theme::primary("Remove"))
                .clicked();
            cancel = ui.button("Cancel").clicked();
            if working {
                ui.add(egui::Spinner::new());
            }
        });
    });
    if go {
        let token = std::mem::take(&mut app.capture.remove_token);
        let args = if token.trim().is_empty() {
            json!({})
        } else {
            json!({"token": token.trim()})
        };
        start(app, "capture.setup_remove", args, Kind::Remove);
        app.capture.confirm_remove = None;
    } else if cancel {
        app.capture.confirm_remove = None;
        app.capture.remove_token.clear();
    }
}

/// "2026-10-23" of Unix seconds ("—" when unknown).
fn epoch_date(secs: Option<i64>) -> String {
    match secs {
        Some(s) => crate::fmt::date(&mc_capture_api::format_date(s.div_euclid(86_400))),
        None => "—".into(),
    }
}

/// The pairing code pop-up, the revoke confirmation, the setup dialog and the
/// removal confirmation.
pub(crate) fn dialogs(app: &mut App, ui: &mut Ui) {
    super::capture_setup::dialog(app, ui);
    remove_dialog(app, ui);
    update_dialog(app, ui);
    let now = ui.input(|i| i.time);
    if let Some((code, secs, url)) = app.capture.pair_new.take() {
        app.capture.pair = Some(PairShown {
            code,
            until: crate::layout::add_secs(now, secs),
            client_url: url,
        });
    }
    if let Some(p) = app.capture.pair.take() {
        let left = crate::layout::remaining_secs(now, p.until);
        let mut close = false;
        anchored(ui, "capture-pair").show(ui.ctx(), |ui| {
            ui.heading("Pair a phone");
            ui.label("On your phone, open the capture page and enter this code:");
            if let Some(u) = &p.client_url {
                ui.label(RichText::new(u).strong());
            }
            ui.add_space(8.0);
            let spaced: String = p
                .code
                .chars()
                .enumerate()
                .flat_map(|(i, c)| {
                    let sep = if i == 4 { Some(' ') } else { None };
                    sep.into_iter().chain(std::iter::once(c))
                })
                .collect();
            ui.label(RichText::new(spaced).monospace().size(40.0).strong())
                .accessible_name(format!("Pairing code {}", p.code));
            ui.add_space(8.0);
            if left > 0 {
                ui.label(format!("Expires in {}:{:02}", left / 60, left % 60));
            } else {
                widgets::error_text(ui, "This code has expired. Create a new one.");
            }
            ui.horizontal(|ui| {
                if left == 0 && ui.button("New code").clicked() {
                    start(app, "capture.pair_code", json!({}), Kind::Pair);
                    close = true;
                }
                if ui.add(crate::theme::primary("Done")).clicked() {
                    close = true;
                }
            });
        });
        if close {
            app.capture.devices_gen = 0;
        } else {
            app.capture.pair = Some(p);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(500));
        }
    }
    if let Some((id, name)) = app.capture.confirm_revoke.take() {
        let (mut go, mut cancel) = (false, false);
        anchored(ui, "capture-revoke").show(ui.ctx(), |ui| {
            ui.heading(format!("Revoke {name}?"));
            ui.label("The phone can no longer send expenses. Anything waiting on it stays there until you pair it again.");
            ui.horizontal(|ui| {
                go = ui.add(crate::theme::primary("Revoke")).clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if go {
            start(
                app,
                "capture.revoke_device",
                json!({"device": id}),
                Kind::Revoke,
            );
        } else if !cancel {
            app.capture.confirm_revoke = Some((id, name));
        }
    }
}
