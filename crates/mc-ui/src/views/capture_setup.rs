//! Phone capture setup dialog and status light (app-desktop.md revision 29,
//! mobile-capture.md revision 2 sections B and C).
//!
//! The dialog is a modal with the numbered steps on the left (check marks for the
//! done ones), the current step on the right, Back / Next, and a collapsible Details
//! list of the Cloudflare calls. Closing it keeps its place; opening it again
//! resumes there. Every step's work is a registry command run in the background.
//!
//! The status light is a round mark whose colour, shape and text all carry the
//! state (WCAG 1.4.1): green filled, yellow with "!", red with "×", grey hollow.

// Drawing the light and the QR code needs pixel arithmetic (no money here).
#![allow(clippy::float_arithmetic)]

use egui::{Color32, RichText, Ui};
use serde_json::{Value, json};

use super::App;
use super::capture::{Kind, busy, settings_json, start};
use super::sales::anchored;
use super::widgets::{self, Json};

pub(crate) const STEPS: [&str; 8] = [
    "Before you start",
    "Connect to Cloudflare",
    "Address and sign-in",
    "Where the tunnel runs",
    "Install",
    "Check",
    "Pair your phone",
    "Finish",
];

/// The permissions the API token needs, as Cloudflare's token page names them.
pub(crate) const PERMISSIONS: [&str; 6] = [
    "Account · Cloudflare Tunnel · Edit",
    "Account · Access: Apps and Policies · Edit",
    "Account · Access: Service Tokens · Edit",
    "Account · Access: Organizations, Identity Providers, and Groups · Read",
    "Zone · DNS · Edit (for the chosen zone)",
    "Zone · Zone · Read",
];
pub(crate) const TOKEN_PAGE: &str = "https://dash.cloudflare.com/profile/api-tokens";
const DELETE_TOKEN: &str = "Delete Cloudflare token — each change requires a new token";

/// The setup dialog's state (kept while closed, so it resumes).
#[derive(Debug)]
pub(crate) struct SetupDialog {
    pub open: bool,
    pub step: usize,
    pub done: [bool; 8],
    token: String,
    check: Option<Value>,
    subdomain: String,
    emails: String,
    /// Empty: a new tunnel; else an existing tunnel's id.
    tunnel: String,
    /// `this` or `lan`.
    device: String,
    lan: String,
    plan: Option<Value>,
    error: Option<String>,
    status: Option<Value>,
    pair: Option<(String, f64)>,
    pair_new: Option<(String, i64)>,
    address: String,
    delete_token: bool,
    finished: Option<bool>,
}

impl SetupDialog {
    fn is_done(&self, i: usize) -> bool {
        self.done.get(i).copied().unwrap_or(false)
    }
    fn mark_done(&mut self, i: usize) {
        if let Some(d) = self.done.get_mut(i) {
            *d = true;
        }
    }
}

impl Default for SetupDialog {
    fn default() -> Self {
        Self {
            open: false,
            step: 0,
            done: [false; 8],
            token: String::new(),
            check: None,
            subdomain: "capture".into(),
            emails: String::new(),
            tunnel: String::new(),
            device: "this".into(),
            lan: String::new(),
            plan: None,
            error: None,
            status: None,
            pair: None,
            pair_new: None,
            address: String::new(),
            delete_token: true,
            finished: None,
        }
    }
}

/// Open the dialog: where it stopped, or at `step` for a later change.
pub(crate) fn open(app: &mut App, step: Option<usize>) {
    let s = settings_json(app);
    let setup = s.at("setup").clone();
    let d = &mut app.capture.setup;
    if d.address.is_empty() {
        d.address = setup.str("address").to_owned();
    }
    if d.emails.is_empty() {
        d.emails = setup
            .list("emails")
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
    }
    if let Some(sub) = d.address.split('.').next().filter(|x| !x.is_empty()) {
        d.subdomain = sub.to_owned();
    }
    if setup.at("complete").as_bool() == Some(true) && step.is_none() && !d.open {
        d.done = [true, true, true, true, true, false, false, false];
        d.step = 5;
    }
    if let Some(s) = step {
        // A change needs a token: ask for one when none is stored.
        d.step = if setup.at("has_cloudflare_token").as_bool() == Some(true) || d.check.is_some() {
            s
        } else {
            1
        };
        d.finished = None;
    }
    d.error = None;
    d.open = true;
}

/// Open the dialog at "Pair your phone" with a fresh QR code.
pub(crate) fn open_pairing(app: &mut App) {
    open(app, Some(6));
    let d = &mut app.capture.setup;
    d.step = 6;
    d.pair = None;
    start(app, "capture.pair_code", json!({}), Kind::QrCode);
}

/// A background setup job ended.
pub(crate) fn finished(app: &mut App, kind: Kind, out: Result<Value, crate::UiError>) {
    let d = &mut app.capture.setup;
    match (kind, out) {
        (Kind::Check, Ok(v)) => {
            d.token.clear();
            d.error = None;
            d.done[1] = v.at("ok").as_bool() == Some(true);
            if d.tunnel.is_empty() && v.str("suggest") == "existing" {
                if let Some(t) = v.list("tunnels").first() {
                    d.tunnel = t.str("id").to_owned();
                }
            }
            if d.lan.is_empty() {
                d.lan = v
                    .at("host")
                    .list("lan_addresses")
                    .first()
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
            }
            d.check = Some(v);
        }
        (Kind::Plan, Ok(v)) => {
            d.error = None;
            d.address = v.str("address").to_owned();
            d.done[2] = true;
            d.done[3] = true;
            d.plan = Some(v);
            d.step = 4;
        }
        (Kind::Apply, Ok(v)) => {
            d.error = None;
            d.address = v.str("address").to_owned();
            d.done[4] = true;
            d.step = 5;
            app.generation += 1;
            app.capture.status_gen = 0;
            start(
                app,
                "capture.status",
                json!({}),
                Kind::Status { dialog: true },
            );
        }
        (Kind::Status { dialog: true }, Ok(v)) => {
            d.done[5] = matches!(v.str("state"), "green" | "yellow");
            d.status = Some(v.clone());
            app.capture.light = Some(v);
        }
        (Kind::QrCode, Ok(v)) => {
            d.error = None;
            d.pair_new = Some((
                v.str("code").to_owned(),
                v.at("expires_in").as_i64().unwrap_or(600),
            ));
            d.done[6] = true;
        }
        (Kind::Check | Kind::Plan | Kind::Apply | Kind::QrCode, Err(e)) => {
            d.error = Some(e.display());
        }
        (Kind::Status { dialog: true }, Err(e)) => d.error = Some(e.display()),
        _ => {}
    }
}

fn step_ready(d: &SetupDialog) -> bool {
    match d.step {
        1 => d.done[1],
        2 => !d.subdomain.trim().is_empty() && !emails(&d.emails).is_empty(),
        4 => d.done[4],
        5 => d.done[5],
        _ => true,
    }
}

fn emails(text: &str) -> Vec<String> {
    text.split([',', ';', ' ', '\n'])
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(str::to_owned)
        .collect()
}

fn plan_args(d: &SetupDialog) -> Value {
    let mut a = json!({"subdomain": d.subdomain.trim(), "emails": emails(&d.emails)});
    if !d.tunnel.is_empty() {
        widgets::set(&mut a, "tunnel", json!(d.tunnel));
        widgets::set(&mut a, "device", json!(d.device));
        if d.device == "lan" && !d.lan.trim().is_empty() {
            widgets::set(&mut a, "lan_address", json!(d.lan.trim()));
        }
    }
    a
}

/// Work started when a step is entered.
fn entered(app: &mut App, step: usize) {
    match step {
        5 if !busy(app, Kind::Status { dialog: true }) => {
            start(
                app,
                "capture.status",
                json!({}),
                Kind::Status { dialog: true },
            );
        }
        6 if app.capture.setup.pair.is_none() && !busy(app, Kind::QrCode) => {
            start(app, "capture.pair_code", json!({}), Kind::QrCode);
        }
        _ => {}
    }
}

/// The setup dialog, when open.
pub(crate) fn dialog(app: &mut App, ui: &mut Ui) {
    if !app.capture.setup.open {
        return;
    }
    let now = ui.input(|i| i.time);
    if let Some((code, secs)) = app.capture.setup.pair_new.take() {
        app.capture.setup.pair = Some((code, crate::layout::add_secs(now, secs)));
    }
    let details = settings_json(app).at("setup").list("details").to_vec();
    let mut go: Option<usize> = None;
    let mut close = false;
    anchored(ui, "capture-setup").show(ui.ctx(), |ui| {
        ui.set_width(760.0);
        ui.horizontal(|ui| {
            ui.heading("Set up phone capture");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });
        ui.separator();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(190.0);
                let d = &app.capture.setup;
                for (i, name) in STEPS.iter().enumerate() {
                    let text = format!("{}. {name}", i + 1);
                    let selected = d.step == i;
                    let reachable =
                        i <= d.step || d.done.get(i.saturating_sub(1)).copied().unwrap_or(true);
                    let resp = ui
                        .horizontal(|ui| {
                            check_mark(ui, d.is_done(i));
                            ui.add_enabled(reachable, egui::Button::selectable(selected, text))
                        })
                        .inner;
                    let label = format!(
                        "Step {}: {name}{}",
                        i + 1,
                        if d.is_done(i) { ", done" } else { "" }
                    );
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Tab, reachable, selected, &label)
                    });
                    if resp.clicked() && !selected {
                        go = Some(i);
                    }
                }
            });
            // (A separator here would stretch to the window's height.)
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_min_height(320.0);
                step_content(app, ui, now);
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            let step = app.capture.setup.step;
            if step > 0 && step < 7 && ui.button("Back").clicked() {
                go = Some(step - 1);
            }
            let ready = step_ready(&app.capture.setup);
            if step < 7 {
                let working = busy(app, Kind::Plan);
                if ui
                    .add_enabled(ready && !working, egui::Button::new("Next"))
                    .clicked()
                {
                    if step == 3 {
                        app.capture.setup.error = None;
                        let args = plan_args(&app.capture.setup);
                        start(app, "capture.setup_plan", args, Kind::Plan);
                    } else {
                        if matches!(step, 0 | 2 | 6) {
                            app.capture.setup.mark_done(step);
                        }
                        go = Some(step + 1);
                    }
                }
                if working {
                    ui.add(egui::Spinner::new());
                }
            }
        });
        egui::CollapsingHeader::new("Details")
            .id_salt("capture-setup-details")
            .show(ui, |ui| {
                if details.is_empty() {
                    ui.label(widgets::secondary(ui, "No Cloudflare calls yet."));
                }
                egui::Grid::new("capture-details")
                    .striped(true)
                    .show(ui, |ui| {
                        for d in &details {
                            ui.label(d.str("method"));
                            ui.label(d.str("path"));
                            ui.label(d.str("result"));
                            ui.end_row();
                        }
                    });
            });
    });
    if close {
        app.capture.setup.open = false;
    }
    if let Some(step) = go {
        app.capture.setup.error = None;
        app.capture.setup.step = step;
        entered(app, step);
    }
    if app.capture.setup.pair.is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
    }
}

fn error_line(app: &App, ui: &mut Ui) {
    if let Some(e) = &app.capture.setup.error {
        ui.add_space(6.0);
        widgets::error_text(ui, e);
    }
}

fn step_content(app: &mut App, ui: &mut Ui, now: f64) {
    let step = app.capture.setup.step;
    ui.heading(STEPS.get(step).copied().unwrap_or(""));
    ui.add_space(6.0);
    match step {
        0 => before_you_start(app, ui),
        1 => connect(app, ui),
        2 => address(app, ui),
        3 => tunnel(app, ui),
        4 => install(app, ui),
        5 => check(app, ui),
        6 => pair(app, ui, now),
        _ => finish(app, ui),
    }
}

fn before_you_start(app: &mut App, ui: &mut Ui) {
    ui.label("You need:");
    ui.label("• your domain on Cloudflare;");
    ui.label("• Zero Trust turned on once in the Cloudflare dashboard (choose a team name; the free plan is enough);");
    ui.label("• an API token created with these permissions:");
    for p in PERMISSIONS {
        ui.label(format!("    • {p}"));
    }
    ui.horizontal(|ui| {
        if ui.button("Copy list").clicked() {
            ui.ctx().copy_text(PERMISSIONS.join("\n"));
            app.notify("The permission list was copied.");
        }
        if ui.button("Open Cloudflare token page").clicked() {
            app.emit(super::AppEvent::OpenLink {
                url: TOKEN_PAGE.to_owned(),
            });
        }
    });
}

fn connect(app: &mut App, ui: &mut Ui) {
    let stored = settings_json(app)
        .at("setup")
        .at("has_cloudflare_token")
        .as_bool()
        == Some(true);
    ui.label("Paste the API token you created:");
    let hint = if stored {
        "A token is stored — paste a new one to replace it"
    } else {
        "Cloudflare API token"
    };
    ui.add(
        egui::TextEdit::singleline(&mut app.capture.setup.token)
            .password(true)
            .desired_width(380.0)
            .hint_text(hint),
    )
    .accessible_name("Cloudflare API token");
    let checking = busy(app, Kind::Check);
    ui.horizontal(|ui| {
        let can = !checking && (stored || !app.capture.setup.token.trim().is_empty());
        if ui
            .add_enabled(can, crate::theme::primary("Check token"))
            .clicked()
        {
            let t = app.capture.setup.token.trim().to_owned();
            let args = if t.is_empty() {
                json!({})
            } else {
                json!({"token": t})
            };
            app.capture.setup.error = None;
            start(app, "capture.setup_check_token", args, Kind::Check);
        }
        if checking {
            ui.add(egui::Spinner::new());
        }
    });
    let Some(v) = app.capture.setup.check.clone() else {
        error_line(app, ui);
        return;
    };
    ui.add_space(6.0);
    let pick = |ui: &mut Ui, label: &str, list: &[Value], current: &Value| -> Option<String> {
        let mut chosen = None;
        ui.horizontal(|ui| {
            ui.label(label);
            if list.len() > 1 {
                egui::ComboBox::from_id_salt(label)
                    .selected_text(current.str("name"))
                    .show_ui(ui, |ui| {
                        for a in list {
                            if ui
                                .selectable_label(a.str("id") == current.str("id"), a.str("name"))
                                .clicked()
                            {
                                chosen = Some(a.str("id").to_owned());
                            }
                        }
                    });
            } else {
                ui.label(RichText::new(current.str("name")).strong());
            }
        });
        chosen
    };
    if let Some(acc) = pick(ui, "Account", v.list("accounts"), v.at("account")) {
        start(
            app,
            "capture.setup_check_token",
            json!({"account": acc}),
            Kind::Check,
        );
    }
    if let Some(zone) = pick(ui, "Domain", v.list("zones"), v.at("zone")) {
        start(
            app,
            "capture.setup_check_token",
            json!({"account": v.at("account").str("id"), "zone": zone}),
            Kind::Check,
        );
    }
    let missing = v.list("missing");
    if missing.is_empty() {
        ui.horizontal(|ui| {
            check_mark(ui, true);
            ui.label("This token has every permission needed.");
        });
    } else {
        widgets::error_text(ui, "The token is missing these permissions:");
        for m in missing {
            widgets::error_text(ui, &format!("    {}", m.as_str().unwrap_or("")));
        }
        ui.label(widgets::secondary(
            ui,
            "Edit the token at Cloudflare, then press Check token again.",
        ));
    }
    error_line(app, ui);
}

fn zone_name(app: &App) -> String {
    app.capture
        .setup
        .check
        .as_ref()
        .map(|c| c.at("zone").str("name").to_owned())
        .unwrap_or_default()
}

fn address(app: &mut App, ui: &mut Ui) {
    let zone = zone_name(app);
    egui::Grid::new("capture-address").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
        widgets::form_label(ui, "Subdomain");
        ui.horizontal(|ui| {
            widgets::field(ui, "Subdomain", &mut app.capture.setup.subdomain, 140.0);
            ui.label(format!(".{zone}"));
        });
        ui.end_row();
        widgets::form_label(ui, "Address");
        let full = format!("https://{}.{zone}", app.capture.setup.subdomain.trim());
        ui.label(RichText::new(full).strong());
        ui.end_row();
        widgets::form_label(ui, "Email addresses allowed");
        ui.vertical(|ui| {
            widgets::field(ui, "Email addresses allowed", &mut app.capture.setup.emails, 380.0);
            ui.label(widgets::secondary(
                ui,
                "People who may sign in on the phone (Cloudflare emails them a code). Separate several with commas.",
            ));
        });
        ui.end_row();
    });
    ui.label(widgets::secondary(
        ui,
        "The address must not already exist in your DNS unless MoneyKeep made it.",
    ));
}

fn tunnel(app: &mut App, ui: &mut Ui) {
    let tunnels: Vec<Value> = app
        .capture
        .setup
        .check
        .as_ref()
        .map(|c| c.list("tunnels").to_vec())
        .unwrap_or_default();
    let d = &mut app.capture.setup;
    ui.radio_value(
        &mut d.tunnel,
        String::new(),
        "Create a new tunnel on this computer",
    );
    for t in &tunnels {
        let label = format!("Add to my existing tunnel {}", t.str("name"));
        ui.radio_value(&mut d.tunnel, t.str("id").to_owned(), label);
    }
    if !d.tunnel.is_empty() {
        ui.add_space(6.0);
        ui.label("Where does that tunnel run?");
        ui.radio_value(&mut d.device, "this".to_owned(), "This computer");
        ui.radio_value(
            &mut d.device,
            "lan".to_owned(),
            "Another device on my network (e.g. a router or server)",
        );
        if d.device == "lan" {
            ui.horizontal(|ui| {
                ui.label("This computer's network address");
                ui.add(egui::TextEdit::singleline(&mut d.lan).desired_width(140.0))
                    .accessible_name("This computer's network address");
            });
            ui.label(widgets::secondary(
                ui,
                "The capture server will listen on this address only, and the tunnel will send requests to it on port 8787.",
            ));
        }
    }
    error_line(app, ui);
}

fn install(app: &mut App, ui: &mut Ui) {
    let plan = app.capture.setup.plan.clone().unwrap_or(Value::Null);
    ui.label(format!("Address: https://{}", plan.str("address")));
    ui.label("MoneyKeep will:");
    for a in plan.list("actions") {
        ui.label(format!("• {}", a.as_str().unwrap_or("")));
    }
    let problems = plan.list("problems");
    for p in problems {
        widgets::error_text(ui, p.as_str().unwrap_or(""));
    }
    ui.label(widgets::secondary(
        ui,
        "Windows asks once for permission to install the services.",
    ));
    let working = busy(app, Kind::Apply);
    ui.horizontal(|ui| {
        let label = if app.capture.setup.error.is_some() {
            "Try again"
        } else {
            "Install"
        };
        if ui
            .add_enabled(
                !working && problems.is_empty() && !app.capture.setup.done[4],
                crate::theme::primary(label),
            )
            .clicked()
        {
            app.capture.setup.error = None;
            let args = plan_args(&app.capture.setup);
            start(app, "capture.setup_apply", args, Kind::Apply);
        }
        if working {
            ui.add(egui::Spinner::new());
            ui.label("Installing…");
        }
        if app.capture.setup.done[4] {
            check_mark(ui, true);
            ui.label("Installed.");
        }
    });
    error_line(app, ui);
}

fn check(app: &mut App, ui: &mut Ui) {
    let status = app.capture.setup.status.clone();
    match &status {
        Some(v) => {
            ui.horizontal(|ui| {
                let resp = light(ui, v.str("state"), 28.0, v.str("accessible_name"));
                resp.on_hover_text(tooltip(v));
                ui.label(RichText::new(v.str("text")).strong());
            });
            for p in v.list("problems").iter().skip(1) {
                ui.label(p.as_str().unwrap_or(""));
            }
        }
        None => {
            ui.label("Checking…");
        }
    }
    let working = busy(app, Kind::Status { dialog: true });
    ui.horizontal(|ui| {
        if ui
            .add_enabled(!working, crate::theme::primary("Check now"))
            .clicked()
        {
            start(
                app,
                "capture.status",
                json!({}),
                Kind::Status { dialog: true },
            );
        }
        if working {
            ui.add(egui::Spinner::new());
        }
    });
    error_line(app, ui);
}

fn pair(app: &mut App, ui: &mut Ui, now: f64) {
    let address = app.capture.setup.address.clone();
    match app.capture.setup.pair.clone() {
        Some((code, until)) => {
            let url = mc_capture_api::pair_url(&address, &code);
            ui.label("Scan this with your phone's camera. The phone signs in with Cloudflare's email code once, then pairs.");
            qr(ui, &url, 5.0);
            let spaced = format!(
                "{} {}",
                code.get(..4).unwrap_or(&code),
                code.get(4..).unwrap_or("")
            );
            ui.label(RichText::new(spaced).monospace().size(32.0).strong())
                .accessible_name(format!("Pairing code {code}"));
            let left = crate::layout::remaining_secs(now, until);
            if left > 0 {
                ui.label(format!("Expires in {}:{:02}", left / 60, left % 60));
            } else {
                widgets::error_text(ui, "This code has expired.");
                if ui.button("New code").clicked() {
                    app.capture.setup.pair = None;
                    start(app, "capture.pair_code", json!({}), Kind::QrCode);
                }
            }
        }
        None => {
            if busy(app, Kind::QrCode) {
                ui.label("Making a pairing code…");
            } else if ui.add(crate::theme::primary("Show QR code")).clicked() {
                start(app, "capture.pair_code", json!({}), Kind::QrCode);
            }
        }
    }
    error_line(app, ui);
}

fn finish(app: &mut App, ui: &mut Ui) {
    match app.capture.setup.finished {
        None => {
            ui.label(format!(
                "Phone capture is set up at https://{}.",
                app.capture.setup.address
            ));
            ui.checkbox(&mut app.capture.setup.delete_token, DELETE_TOKEN);
            ui.label(widgets::secondary(
                ui,
                "Unticked, MoneyKeep keeps the token for later changes (address, emails, removing phone capture).",
            ));
            if ui.add(crate::theme::primary("Finish")).clicked() {
                let erase = app.capture.setup.delete_token;
                if erase {
                    if let Err(e) = app.run("capture.forget_cloudflare_token", json!({})) {
                        app.capture.setup.error = Some(e.display());
                        return;
                    }
                }
                app.capture.setup.done[7] = true;
                app.capture.setup.finished = Some(erase);
            }
        }
        Some(erased) => {
            if erased {
                ui.label("MoneyKeep erased its copy of the Cloudflare token. Revoke it at Cloudflare too:");
                if ui.link("Open Cloudflare token page").clicked() {
                    app.emit(super::AppEvent::OpenLink {
                        url: TOKEN_PAGE.to_owned(),
                    });
                }
            } else {
                ui.label("The Cloudflare token stays in MoneyKeep's secrets for later changes.");
            }
            if ui.add(crate::theme::primary("Done")).clicked() {
                app.capture.setup = SetupDialog::default();
            }
        }
    }
    error_line(app, ui);
}

/// A check mark (drawn, so no font needs the glyph); empty space when not done.
fn check_mark(ui: &mut Ui, done: bool) {
    let side = ui.text_style_height(&egui::TextStyle::Body);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
    if done {
        let col = colour("green", ui.visuals().dark_mode);
        let p = |x: f32, y: f32| rect.min + egui::vec2(x * side, y * side);
        ui.painter().add(egui::Shape::line(
            vec![p(0.18, 0.55), p(0.42, 0.78), p(0.84, 0.25)],
            egui::Stroke::new((side * 0.14).max(1.5), col),
        ));
    }
}

// ----- the light ------------------------------------------------------------------------------

fn colour(state: &str, dark: bool) -> Color32 {
    match (state, dark) {
        ("green", false) => Color32::from_rgb(0x1e, 0x7d, 0x46),
        ("green", true) => Color32::from_rgb(0x4c, 0xc3, 0x7a),
        ("yellow", false) => Color32::from_rgb(0xb8, 0x86, 0x00),
        ("yellow", true) => Color32::from_rgb(0xf2, 0xc1, 0x3d),
        ("red", false) => Color32::from_rgb(0xb3, 0x26, 0x1e),
        ("red", true) => Color32::from_rgb(0xf0, 0x6a, 0x5f),
        _ => Color32::GRAY,
    }
}

/// The status light: `diameter` points, accessible name `name`, clickable.
pub(crate) fn light(ui: &mut Ui, state: &str, diameter: f32, name: &str) -> egui::Response {
    let side = diameter.max(ui.spacing().interact_size.y);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let dark = ui.visuals().dark_mode;
    let painter = ui.painter();
    let c = rect.center();
    let r = diameter * 0.42;
    let col = colour(state, dark);
    let mark_col = if dark { Color32::BLACK } else { Color32::WHITE };
    match state {
        "green" => {
            painter.circle_filled(c, r, col);
        }
        "yellow" => {
            painter.circle_filled(c, r, col);
            let w = (r * 0.22).max(1.5);
            painter.line_segment(
                [
                    c + egui::vec2(0.0, -r * 0.55),
                    c + egui::vec2(0.0, r * 0.15),
                ],
                egui::Stroke::new(w, Color32::BLACK),
            );
            painter.circle_filled(c + egui::vec2(0.0, r * 0.5), w * 0.6, Color32::BLACK);
        }
        "red" => {
            painter.circle_filled(c, r, col);
            let k = r * 0.45;
            let s = egui::Stroke::new((r * 0.22).max(1.5), mark_col);
            painter.line_segment([c + egui::vec2(-k, -k), c + egui::vec2(k, k)], s);
            painter.line_segment([c + egui::vec2(-k, k), c + egui::vec2(k, -k)], s);
        }
        _ => {
            painter.circle_stroke(
                c,
                r,
                egui::Stroke::new((r * 0.18).max(1.5), ui.visuals().weak_text_color()),
            );
        }
    }
    if resp.has_focus() {
        painter.circle_stroke(c, r + 2.0, ui.visuals().selection.stroke);
    }
    resp
}

/// Unix seconds as local "date HH:MM".
fn when(secs: i64, offset: i64) -> String {
    let local = secs.saturating_add(offset);
    let day = local.div_euclid(86_400);
    let rem = local.rem_euclid(86_400);
    format!(
        "{} {:02}:{:02}",
        crate::fmt::date(&mc_capture_api::format_date(day)),
        rem / 3600,
        (rem % 3600) / 60
    )
}

/// The light's tooltip: the state, other problems, last phone activity, items
/// waiting, last check.
pub(crate) fn tooltip(v: &Value) -> String {
    let mut lines = vec![v.str("text").to_owned()];
    for p in v.list("problems").iter().skip(1) {
        lines.push(p.as_str().unwrap_or("").to_owned());
    }
    let offset = v.at("utc_offset_secs").as_i64().unwrap_or(0);
    match v.at("last_activity").as_i64() {
        Some(t) => lines.push(format!("Last phone activity: {}", when(t, offset))),
        None if v.at("local_ok").as_bool() == Some(true) => {
            lines.push("Last phone activity: none yet".into());
        }
        None => {}
    }
    if let Some(n) = v.at("waiting").as_u64() {
        lines.push(format!("Waiting to be collected: {n}"));
    }
    if let Some(t) = v.at("checked_at").as_i64() {
        lines.push(format!("Last checked: {}", when(t, offset)));
    }
    if v.at("can_update").as_bool() == Some(true) {
        lines.push("Update server: Settings > Phone capture".into());
    }
    lines.join("\n")
}

// ----- the QR code ----------------------------------------------------------------------------

/// The QR code's modules (row-major, `size` × `size`), error correction level M
/// (ISO/IEC 18004).
pub(crate) fn qr_matrix(text: &str) -> Option<(usize, Vec<bool>)> {
    let code = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium).ok()?;
    let n = code.size();
    let size = usize::try_from(n).ok()?;
    let mut out = Vec::with_capacity(size * size);
    for y in 0..n {
        for x in 0..n {
            out.push(code.get_module(x, y));
        }
    }
    Some((size, out))
}

/// Draw a QR code of `text` with a four-module quiet zone; accessible name
/// "QR code for <text>".
pub(crate) fn qr(ui: &mut Ui, text: &str, module: f32) {
    let Some((size, cells)) = qr_matrix(text) else {
        widgets::error_text(
            ui,
            "The QR code could not be made; type the code below instead.",
        );
        return;
    };
    let quiet = 4.0;
    let side = (size as f32 + 2.0 * quiet) * module;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
    let name = format!("QR code for {text}");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &name));
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, Color32::WHITE);
    for (i, on) in cells.iter().enumerate() {
        if *on {
            let x = (i % size) as f32;
            let y = (i / size) as f32;
            let min = rect.min + egui::vec2((x + quiet) * module, (y + quiet) * module);
            painter.rect_filled(
                egui::Rect::from_min_size(min, egui::vec2(module, module)),
                0.0,
                Color32::BLACK,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    /// mobile-capture.md AT26 (desktop part): the QR code decodes to
    /// `https://<address>/#pair=<code>`.
    #[test]
    fn at26_qr_code_decodes_to_the_pairing_address() {
        let url = mc_capture_api::pair_url("capture.example.com", "ABCD2345");
        let (size, cells) = qr_matrix(&url).unwrap();
        // Render with a quiet zone, 4 pixels per module, and decode.
        let scale = 4;
        let quiet = 4;
        let px = (size + 2 * quiet) * scale;
        let mut img = rqrr::PreparedImage::prepare_from_greyscale(px, px, |x, y| {
            let (mx, my) = (x / scale, y / scale);
            let inside = mx >= quiet && my >= quiet && mx < size + quiet && my < size + quiet;
            if inside && cells[(my - quiet) * size + (mx - quiet)] {
                0
            } else {
                255
            }
        });
        let grids = img.detect_grids();
        assert_eq!(grids.len(), 1);
        let (_, content) = grids[0].decode().unwrap();
        assert_eq!(content, "https://capture.example.com/#pair=ABCD2345");
        assert_eq!(
            mc_capture_api::code_from_fragment(content.split_once('#').unwrap().1).as_deref(),
            Some("ABCD2345")
        );
    }

    #[test]
    fn tooltip_lines() {
        let v = json!({"text": "Phone capture is working", "problems": [], "last_activity": 86_400 + 3600,
                       "waiting": 2, "checked_at": 86_400 + 7200, "utc_offset_secs": 0, "local_ok": true});
        let t = tooltip(&v);
        assert!(
            t.starts_with("Phone capture is working\nLast phone activity: "),
            "{t}"
        );
        assert!(
            t.contains("01:00")
                && t.contains("Waiting to be collected: 2")
                && t.contains("Last checked: ")
        );
    }
}
