//! The Expenses screen (app-desktop.md revision 28, spec expenses.md): the Expenses
//! tab (list, filters, + New expense, Add receipts…, Expense report…, Record
//! reimbursement…) and the Inbox tab (receipts not attached to anything), the
//! expense pop-up with its receipts strip and match choice, and the report and
//! reimbursement dialogs. Everything goes through `expense.*` and `receipt.*`.

use std::collections::BTreeSet;

use base64::Engine;
use egui::{Id, RichText, Ui};
use serde_json::{Value, json};

use super::receipts::{self, ReceiptTarget, StripAction};
use super::sales::{accounts_where, date_row, pick};
use super::widgets::{self, Json};
use super::{App, AppEvent};
use crate::fmt;

/// The module this screen belongs to.
pub(crate) const MODULE: &str = "expenses";
const PERSONAL_LABEL: &str = "Personal funds (reimbursable)";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tab {
    #[default]
    Expenses,
    Inbox,
}

/// The expense pop-up.
#[derive(Debug, Clone, Default)]
pub(crate) struct Form {
    /// The expense being edited (None: new, not saved yet).
    pub id: Option<String>,
    pub date: String,
    pub merchant: String,
    pub amount: String,
    pub category: String,
    pub paid_with: String,
    pub purpose: String,
    pub tags: super::tags::Tags,
    pub tags_on: super::tags::TagsOn,
    /// Receipts added before the first save (attached by `expense.create`).
    pub pending: Vec<String>,
    pub status: String,
    /// Posting found transactions to match: they are offered with Match.
    pub candidates: Option<Vec<Value>>,
    pub error: Option<String>,
    pub confirm_delete: bool,
    /// Expenses added in this pop-up (fast entry).
    pub added: usize,
    /// Notes from collecting it off the phone (mobile-capture.md).
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ReportDialog {
    pub from: String,
    pub to: String,
    pub reimbursable: bool,
    pub paid_with: String,
    pub category: String,
    pub include_receipts: bool,
    pub mark_reported: bool,
    pub title: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Reimburse {
    pub expenses: Vec<Value>,
    pub from_account: String,
    pub date: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Attach {
    pub receipt: String,
    pub file_name: String,
    pub amount: String,
    pub date: String,
    pub payee: String,
    pub results: Option<Vec<Value>>,
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct ExpensesState {
    pub tab: Tab,
    pub from: String,
    pub to: String,
    pub status: usize,
    pub paid_with: String,
    pub text: String,
    pub selected: BTreeSet<String>,
    pub form: Option<Form>,
    pub report: Option<ReportDialog>,
    pub reimburse: Option<Reimburse>,
    pub attach: Option<Attach>,
    cache: Option<(u64, String, Vec<Value>)>,
    inbox: Option<(u64, Vec<Value>)>,
}

const STATUSES: [&str; 6] = ["All", "Draft", "Ready", "Posted", "Matched", "Reported"];

fn status_word(s: &str) -> &'static str {
    match s {
        "draft" => "Draft",
        "ready" => "Ready",
        "posted" => "Posted",
        "matched" => "Matched",
        _ => "",
    }
}

/// The expense list for the current filters (cached per generation).
fn rows(app: &mut App) -> Vec<Value> {
    let st = &app.expenses;
    let mut args = json!({});
    if let Ok(Some(d)) = fmt::read_date(&st.from) {
        widgets::set(&mut args, "from", json!(d.to_string()));
    }
    if let Ok(Some(d)) = fmt::read_date(&st.to) {
        widgets::set(&mut args, "to", json!(d.to_string()));
    }
    if st.status > 0 {
        let s = STATUSES.get(st.status).copied().unwrap_or("All");
        widgets::set(&mut args, "status", json!(s.to_lowercase()));
    }
    if !st.paid_with.is_empty() {
        widgets::set(&mut args, "paid_with", json!(paid_with_arg(&st.paid_with)));
    }
    if !st.text.trim().is_empty() {
        widgets::set(&mut args, "text", json!(st.text.trim()));
    }
    let key = args.to_string();
    if let Some((g, k, v)) = &app.expenses.cache {
        if *g == app.generation && *k == key {
            return v.clone();
        }
    }
    let list = app
        .read("expense.list", args)
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    app.expenses.cache = Some((app.generation, key, list.clone()));
    list
}

/// Receipts in the inbox (cached per generation).
pub(crate) fn inbox(app: &mut App) -> Vec<Value> {
    if let Some((g, v)) = &app.expenses.inbox {
        if *g == app.generation {
            return v.clone();
        }
    }
    let list = app
        .backend
        .invoke("receipt.inbox", json!({}))
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    app.expenses.inbox = Some((app.generation, list.clone()));
    list
}

fn paid_with_arg(shown: &str) -> String {
    if shown == PERSONAL_LABEL {
        "personal".into()
    } else {
        shown.to_owned()
    }
}

fn paid_with_options(app: &mut App) -> Vec<String> {
    super::sales::refresh_lists(app);
    let mut v = accounts_where(app, |a| {
        matches!(a.str("subtype"), "bank" | "cash" | "credit-card")
    });
    v.push(PERSONAL_LABEL.into());
    v
}

fn category_options(app: &mut App) -> Vec<String> {
    super::sales::refresh_lists(app);
    accounts_where(app, |a| a.str("type") == "expense")
}

/// Draw the screen.
pub(crate) fn view(app: &mut App, ui: &mut Ui) {
    ui.heading("Expenses");
    let inbox_n = inbox(app).len();
    ui.horizontal(|ui| {
        for (tab, label) in [
            (Tab::Expenses, "Expenses".to_owned()),
            (Tab::Inbox, format!("Inbox ({inbox_n})")),
        ] {
            let selected = app.expenses.tab == tab;
            let name = if tab == Tab::Inbox {
                "Inbox"
            } else {
                "Expenses"
            };
            let resp = ui.selectable_label(selected, &label);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, name));
            if resp.clicked() {
                app.expenses.tab = tab;
            }
        }
    });
    ui.separator();
    match app.expenses.tab {
        Tab::Expenses => expenses_tab(app, ui),
        Tab::Inbox => inbox_tab(app, ui),
    }
    form_dialog(app, ui);
    report_dialog(app, ui);
    reimburse_dialog(app, ui);
    attach_dialog(app, ui);
}

fn expenses_tab(app: &mut App, ui: &mut Ui) {
    let list = rows(app);
    let reimbursable: Vec<Value> = list
        .iter()
        .filter(|e| app.expenses.selected.contains(e.str("id")))
        .filter(|e| {
            e.at("reimbursable").as_bool() == Some(true)
                && e.str("status") == "posted"
                && e.at("reimbursement").is_null()
        })
        .cloned()
        .collect();
    ui.horizontal_wrapped(|ui| {
        if ui.add(crate::theme::primary("+ New expense")).clicked() {
            open_new(app, Vec::new());
        }
        if ui.button("Add receipts…").clicked() {
            app.emit(AppEvent::ChooseReceiptFiles {
                target: ReceiptTarget::Inbox,
            });
        }
        if ui.button("Expense report…").clicked() {
            open_report(app);
        }
        let r = ui
            .add_enabled(
                !reimbursable.is_empty(),
                egui::Button::new("Record reimbursement…"),
            )
            .on_disabled_hover_text(
                "Select posted expenses paid with personal funds that are not reimbursed yet.",
            );
        if r.clicked() {
            app.expenses.reimburse = Some(Reimburse {
                expenses: reimbursable.clone(),
                date: fmt::date(&app.today()),
                ..Reimburse::default()
            });
        }
    });
    let paid_options = paid_with_options(app);
    ui.horizontal_wrapped(|ui| {
        let w = widgets::date_width(ui);
        ui.label("From");
        widgets::date_field(ui, "Expenses from", &mut app.expenses.from, w);
        ui.label("To");
        widgets::date_field(ui, "Expenses to", &mut app.expenses.to, w);
        super::sales::choice(ui, "Status filter", &mut app.expenses.status, &STATUSES);
        pick(
            ui,
            "Paid with filter",
            &mut app.expenses.paid_with,
            &paid_options,
            Some("Any paid with"),
        );
        widgets::field(ui, "Search expenses", &mut app.expenses.text, 160.0);
    });
    ui.add_space(4.0);
    if list.is_empty() {
        ui.label("No expenses yet. Add one with + New expense, or drop receipt pictures here.");
        return;
    }
    let mut open: Option<Value> = None;
    egui::ScrollArea::vertical()
        .id_salt("expense-list")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            egui::Grid::new("expense-grid")
                .num_columns(9)
                .striped(true)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label("");
                    for h in [
                        "Date",
                        "Merchant",
                        "Category",
                        "Paid with",
                        "Amount",
                        "Receipt",
                        "Status",
                        "",
                    ] {
                        ui.label(RichText::new(h).strong());
                    }
                    ui.end_row();
                    for e in &list {
                        let id = e.str("id").to_owned();
                        let merchant = if e.str("merchant").is_empty() {
                            "(no merchant)".to_owned()
                        } else {
                            e.str("merchant").to_owned()
                        };
                        let mut on = app.expenses.selected.contains(&id);
                        if ui
                            .checkbox(&mut on, "")
                            .accessible_name(format!("Select {merchant} {}", e.str("date")))
                            .changed()
                        {
                            if on {
                                app.expenses.selected.insert(id.clone());
                            } else {
                                app.expenses.selected.remove(&id);
                            }
                        }
                        ui.label(fmt::date(e.str("date")));
                        if ui
                            .link(&merchant)
                            .on_hover_text("Open this expense")
                            .clicked()
                        {
                            open = Some(e.clone());
                        }
                        ui.label(e.str("category_name"));
                        ui.label(e.str("paid_with_name"));
                        widgets::amount(ui, e.str("amount"));
                        if e.at("receipt_count").as_u64().unwrap_or(0) > 0 {
                            paperclip(ui, "Has receipts");
                        } else {
                            ui.label(widgets::secondary(ui, "Missing"));
                        }
                        let mut status = status_word(e.str("status")).to_owned();
                        if e.at("reported").as_bool() == Some(true) {
                            status.push_str(", reported");
                        }
                        ui.label(status);
                        if e.str("source") == "phone" {
                            widgets::chip(ui, "From phone");
                        } else {
                            ui.label("");
                        }
                        ui.end_row();
                    }
                });
        });
    if let Some(e) = open {
        open_edit(app, &e);
    }
}

/// A small drawn paperclip with an accessible name.
pub(crate) fn paperclip(ui: &mut Ui, name: &str) -> egui::Response {
    let side = ui.text_style_height(&egui::TextStyle::Body);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, name));
    super::icons::paint(
        ui.painter(),
        rect,
        super::icons::Icon::Paperclip,
        ui.visuals().text_color(),
    );
    resp.on_hover_text(name)
}

fn inbox_tab(app: &mut App, ui: &mut Ui) {
    if ui.button("Add receipts…").clicked() {
        app.emit(AppEvent::ChooseReceiptFiles {
            target: ReceiptTarget::Inbox,
        });
    }
    ui.label(widgets::secondary(
        ui,
        "Receipts you add or drop here wait in the inbox until they become an expense or are attached to a transaction.",
    ));
    let list = inbox(app);
    if list.is_empty() {
        ui.label("The inbox is empty.");
        return;
    }
    let ctx = ui.ctx().clone();
    let items: Vec<(Value, Option<egui::TextureHandle>)> = list
        .iter()
        .map(|r| (r.clone(), receipts::thumbnail(app, &ctx, r.str("id"))))
        .collect();
    let mut act: Option<(&str, Value)> = None;
    egui::ScrollArea::vertical()
        .id_salt("receipt-inbox")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (r, tex) in &items {
                ui.horizontal(|ui| {
                    let name = r.str("file_name").to_owned();
                    if receipts::tile(ui, r, tex.as_ref(), &name).clicked() {
                        act = Some(("view", r.clone()));
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&name).strong());
                        let added = r.str("added_at").get(..10).unwrap_or_default().to_owned();
                        let source = match r.str("source") {
                            "phone" => "from your phone",
                            "import" => "imported",
                            _ => "added on this computer",
                        };
                        ui.label(format!("Added {}, {source}", fmt::date(&added)));
                        ui.horizontal(|ui| {
                            if ui
                                .button("New expense")
                                .accessible_name(format!("New expense from {name}"))
                                .clicked()
                            {
                                act = Some(("new", r.clone()));
                            }
                            if ui
                                .button("Attach to transaction…")
                                .accessible_name(format!("Attach {name} to a transaction"))
                                .clicked()
                            {
                                act = Some(("attach", r.clone()));
                            }
                            if ui
                                .button("Delete")
                                .accessible_name(format!("Delete {name}"))
                                .clicked()
                            {
                                act = Some(("delete", r.clone()));
                            }
                        });
                    });
                });
                ui.separator();
            }
        });
    match act {
        Some(("view", r)) => receipts::view(app, &r),
        Some(("new", r)) => open_new(app, vec![r.str("id").to_owned()]),
        Some(("attach", r)) => {
            app.expenses.attach = Some(Attach {
                receipt: r.str("id").to_owned(),
                file_name: r.str("file_name").to_owned(),
                date: fmt::date(r.str("added_at").get(..10).unwrap_or_default()),
                ..Attach::default()
            });
        }
        Some(("delete", r)) => match app.run("receipt.delete", json!({"receipt": r.str("id")})) {
            Ok(_) => {
                receipts::forget(app, r.str("id"));
                app.notify_with("Deleted the receipt.", super::MessageAction::Undo);
            }
            Err(e) => app.notify_error(&e),
        },
        _ => {}
    }
}

// ----- the expense pop-up ---------------------------------------------------------

fn new_form(app: &mut App, date: &str, pending: Vec<String>, added: usize) -> Form {
    let tags_on = super::tags::options(app);
    let paid_with = app
        .backend
        .invoke("module.settings", json!({"module": MODULE}))
        .ok()
        .and_then(|s| {
            s.list("settings")
                .iter()
                .find(|x| x.str("key") == "expenses.default_paid_with")
                .map(|x| x.str("shown").to_owned())
        })
        .unwrap_or_default();
    Form {
        date: fmt::date(date),
        paid_with,
        pending,
        tags_on,
        added,
        ..Form::default()
    }
}

/// Open "New expense", with inbox receipts already in it.
pub(crate) fn open_new(app: &mut App, pending: Vec<String>) {
    let today = app.today();
    app.expenses.form = Some(new_form(app, &today, pending, 0));
}

fn open_edit(app: &mut App, e: &Value) {
    let tags_on = super::tags::options(app);
    app.expenses.form = Some(Form {
        id: Some(e.str("id").to_owned()),
        date: fmt::date(e.str("date")),
        merchant: e.str("merchant").to_owned(),
        amount: e.str("amount").to_owned(),
        category: e.str("category_name").to_owned(),
        paid_with: e.str("paid_with_name").to_owned(),
        purpose: e.str("purpose").to_owned(),
        tags: super::tags::Tags::from_names(e.at("tag_names")),
        tags_on,
        status: e.str("status").to_owned(),
        notes: e
            .list("notes")
            .iter()
            .filter_map(|n| n.as_str().map(str::to_owned))
            .collect(),
        ..Form::default()
    });
}

/// The receipts the pop-up shows: the expense's own, or those added before the
/// first save.
fn form_receipts(app: &mut App, f: &Form) -> Vec<Value> {
    match &f.id {
        Some(id) => app
            .backend
            .invoke("receipt.list", json!({"expense": id}))
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default(),
        None => inbox(app)
            .into_iter()
            .filter(|r| f.pending.iter().any(|p| p == r.str("id")))
            .collect(),
    }
}

#[derive(Default)]
struct FormActs {
    save: bool,
    post: bool,
    cancel: bool,
    delete: Option<Option<bool>>,
    add_receipt: bool,
    strip: Option<StripAction>,
    matched: Option<String>,
    create_new: bool,
    toggle_fast: bool,
}

fn form_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.expenses.form.take() else {
        return;
    };
    let ctx = ui.ctx().clone();
    let list = form_receipts(app, &f);
    let items: Vec<(Value, Option<egui::TextureHandle>)> = list
        .iter()
        .map(|r| (r.clone(), receipts::thumbnail(app, &ctx, r.str("id"))))
        .collect();
    let categories = category_options(app);
    let paid_options = paid_with_options(app);
    let fast = app.config.fast_entry;
    let posted = matches!(f.status.as_str(), "posted" | "matched");
    let mut act = FormActs::default();
    let title = if f.id.is_some() {
        "Edit expense"
    } else {
        "New expense"
    };
    let max_h = crate::layout::remaining(ui.ctx().content_rect().height(), 180.0, 200.0);
    egui::Modal::new(Id::unique("expense-form")).show(ui.ctx(), |ui| {
        ui.set_width(520.0);
        egui::Sides::new().show(
            ui,
            |ui| {
                ui.heading(title);
            },
            |ui| {
                if super::icons::icon_button(
                    ui,
                    super::icons::Icon::Close,
                    "Close",
                    "Close",
                    true,
                    None,
                    egui::Role::Button,
                )
                .clicked()
                {
                    act.cancel = true;
                }
            },
        );
        if f.added > 0 {
            ui.label(if f.added == 1 {
                "1 expense added".to_owned()
            } else {
                format!("{} expenses added", f.added)
            });
        }
        if posted {
            ui.label(widgets::secondary(
                ui,
                "This expense is in your books: changes also change its transaction.",
            ));
        }
        egui::ScrollArea::vertical()
            .id_salt("expense-form-scroll")
            .max_height(max_h)
            .show(ui, |ui| {
                ui.label(RichText::new("Receipts").strong());
                if items.is_empty() {
                    ui.label(widgets::secondary(
                        ui,
                        "No receipt yet. Add a picture or PDF, or drop it on this window.",
                    ));
                }
                act.strip = receipts::strip(ui, &items, true);
                if ui.button("Add receipt…").clicked() {
                    act.add_receipt = true;
                }
                ui.add_space(6.0);
                egui::Grid::new("expense-form-grid")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        date_row(ui, "Expense date", &mut f.date);
                        widgets::form_label(ui, "Merchant");
                        ui.add(egui::TextEdit::singleline(&mut f.merchant).desired_width(280.0))
                            .accessible_name("Merchant");
                        ui.end_row();
                        widgets::form_label(ui, "Amount");
                        ui.add(
                            egui::TextEdit::singleline(&mut f.amount)
                                .desired_width(120.0)
                                .font(egui::TextStyle::Monospace),
                        )
                        .accessible_name("Amount");
                        ui.end_row();
                        widgets::form_label(ui, "Category");
                        pick(ui, "Category", &mut f.category, &categories, Some("None"));
                        ui.end_row();
                        widgets::form_label(ui, "Paid with");
                        pick(ui, "Paid with", &mut f.paid_with, &paid_options, Some("None"));
                        ui.end_row();
                        widgets::form_label(ui, "Purpose");
                        ui.add(
                            egui::TextEdit::multiline(&mut f.purpose)
                                .desired_rows(2)
                                .desired_width(280.0),
                        )
                        .accessible_name("Purpose");
                        ui.end_row();
                        super::tags::rows(ui, &f.tags_on, &mut f.tags, "Expense");
                    });
                for n in &f.notes {
                    ui.label(widgets::secondary(ui, n));
                }
                if let Some(c) = &f.candidates {
                    ui.separator();
                    ui.label(RichText::new("This expense may already be in your books").strong());
                    ui.label("Match it to the transaction below, or create a new one.");
                    for t in c {
                        ui.horizontal(|ui| {
                            ui.label(fmt::date(t.str("date")));
                            ui.label(t.str("payee"));
                            widgets::amount(ui, t.str("amount"));
                            if !t.str("category").is_empty() {
                                ui.label(widgets::secondary(ui, t.str("category")));
                            }
                            if ui
                                .button("Match")
                                .accessible_name(if c.len() == 1 {
                                    "Match".to_owned()
                                } else {
                                    format!("Match {} {}", t.str("payee"), t.str("date"))
                                })
                                .clicked()
                            {
                                act.matched = Some(t.str("id").to_owned());
                            }
                        });
                    }
                    if ui.button("Create new").clicked() {
                        act.create_new = true;
                    }
                }
            });
        if let Some(e) = &f.error {
            widgets::error_text(ui, e);
        }
        if f.confirm_delete {
            ui.separator();
            if f.status == "posted" {
                ui.label("Delete this expense? Its transaction can go too, or stay in your books.");
                ui.horizontal(|ui| {
                    if ui.button("Delete expense and transaction").clicked() {
                        act.delete = Some(Some(true));
                    }
                    if ui.button("Delete expense, keep transaction").clicked() {
                        act.delete = Some(Some(false));
                    }
                    if ui.button("Keep it").clicked() {
                        f.confirm_delete = false;
                    }
                });
            } else {
                ui.label("Delete this expense? You can undo it afterwards.");
                ui.horizontal(|ui| {
                    if ui.button("Delete expense").clicked() {
                        act.delete = Some(None);
                    }
                    if ui.button("Keep it").clicked() {
                        f.confirm_delete = false;
                    }
                });
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            if f.id.is_some() && ui.button("Delete…").clicked() {
                f.confirm_delete = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Cancel").clicked() {
                    act.cancel = true;
                }
                if !posted
                    && ui
                        .button("Save and post")
                        .on_hover_text("Save, then put it in your books (matching a transaction already there)")
                        .clicked()
                {
                    act.save = true;
                    act.post = true;
                }
                if ui.add(crate::theme::primary("Save")).clicked() {
                    act.save = true;
                }
                if super::icons::row_toggle_button(
                    ui,
                    super::icons::Icon::WingedFoot { filled: fast },
                    fast,
                    "Fast entry",
                )
                .on_hover_text("Fast entry: after saving, a new blank expense opens.")
                .clicked()
                {
                    act.toggle_fast = true;
                }
            });
        });
    });
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) && app.receipts.viewer.is_none() {
        act.cancel = true;
    }
    finish_form(app, f, act);
}

fn form_args(f: &Form) -> Result<Value, String> {
    let date = fmt::date_arg(&f.date)?;
    let amount = match fmt::parse_entry(&f.amount)? {
        Some(a) => json!(a.abs().to_string()),
        None => json!(null),
    };
    let mut args = json!({
        "date": date,
        "merchant": f.merchant.trim(),
        "category": f.category,
        "paid_with": paid_with_arg(&f.paid_with),
        "purpose": f.purpose.trim(),
    });
    if !amount.is_null() {
        widgets::set(&mut args, "amount", amount);
    }
    f.tags.apply_given(&mut args, &f.tags_on);
    Ok(args)
}

/// Save the form: create or update; returns the expense.
fn save(app: &mut App, f: &mut Form) -> Result<Value, String> {
    let mut args = form_args(f)?;
    let out = match &f.id {
        Some(id) => {
            widgets::set(&mut args, "expense", json!(id));
            app.run("expense.update", args)
        }
        None => {
            if let Some(o) = args.as_object_mut() {
                // Empty fields are simply left out of a new expense.
                o.retain(|_, v| v.as_str() != Some(""));
                o.insert("receipts".into(), json!(f.pending));
            }
            app.run("expense.create", args)
        }
    }
    .map_err(|e| e.display())?;
    f.id = Some(out.str("id").to_owned());
    f.pending.clear();
    f.status = out.str("status").to_owned();
    Ok(out)
}

fn post(app: &mut App, f: &mut Form, choice: Option<&str>) -> Result<bool, String> {
    let mut args = json!({"expense": f.id});
    if let Some(c) = choice {
        widgets::set(&mut args, "match", json!(c));
    }
    let out = app.run("expense.post", args).map_err(|e| e.display())?;
    if out.str("status") == "needs_choice" {
        f.candidates = Some(out.list("candidates").to_vec());
        return Ok(false);
    }
    f.candidates = None;
    f.status = out.str("status").to_owned();
    let what = if f.status == "matched" {
        "Matched the expense to the transaction in your books."
    } else {
        "Posted the expense."
    };
    app.notify_with(what, super::MessageAction::Undo);
    Ok(true)
}

fn finish_form(app: &mut App, mut f: Form, act: FormActs) {
    if act.toggle_fast {
        app.config.fast_entry = !app.config.fast_entry;
        app.emit(AppEvent::ConfigChanged);
    }
    if act.add_receipt {
        app.expenses.form = Some(f);
        app.emit(AppEvent::ChooseReceiptFiles {
            target: ReceiptTarget::ExpenseForm,
        });
        return;
    }
    match act.strip {
        Some(StripAction::View(r)) => receipts::view(app, &r),
        Some(StripAction::Remove(id)) => {
            let pending = f.pending.contains(&id);
            let cmd = if pending {
                "receipt.delete"
            } else {
                "receipt.unlink"
            };
            match app.run(cmd, json!({"receipt": id})) {
                Ok(_) => {
                    f.pending.retain(|p| *p != id);
                    receipts::forget(app, &id);
                }
                Err(e) => f.error = Some(e.display()),
            }
        }
        None => {}
    }
    if let Some(choice) = act.delete {
        let mut args = json!({"expense": f.id});
        if let Some(t) = choice {
            widgets::set(&mut args, "delete_transaction", json!(t));
        }
        match app.run("expense.delete", args) {
            Ok(_) => {
                app.notify_with("Deleted the expense.", super::MessageAction::Undo);
                return;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    let mut close = act.cancel;
    if let Some(t) = &act.matched {
        match post(app, &mut f, Some(t)) {
            Ok(true) => close = true,
            Ok(false) => {}
            Err(e) => f.error = Some(e),
        }
    } else if act.create_new {
        match post(app, &mut f, Some("new")) {
            Ok(true) => close = true,
            Ok(false) => {}
            Err(e) => f.error = Some(e),
        }
    } else if act.save {
        f.error = None;
        match save(app, &mut f) {
            Ok(_) if act.post => match post(app, &mut f, None) {
                Ok(true) => close = true,
                Ok(false) => {}
                Err(e) => f.error = Some(e),
            },
            Ok(_) => {
                app.notify_with("Saved the expense.", super::MessageAction::Undo);
                close = true;
            }
            Err(e) => f.error = Some(e),
        }
        if close && app.config.fast_entry {
            let iso = fmt::date_arg(&f.date).unwrap_or_else(|_| app.today());
            let added = f.added + 1;
            app.expenses.form = Some(new_form(app, &iso, Vec::new(), added));
            return;
        }
    }
    if !close {
        app.expenses.form = Some(f);
    }
}

// ----- report and reimbursement ---------------------------------------------------

fn open_report(app: &mut App) {
    let today = app.today();
    let first = format!("{}-01", today.get(..7).unwrap_or("2026-01"));
    let last = first
        .parse::<mk_core::Date>()
        .ok()
        .map(|d| {
            let days = mk_core::Date::days_in_month(d.year(), d.month());
            format!("{}-{days:02}", today.get(..7).unwrap_or("2026-01"))
        })
        .unwrap_or_else(|| today.clone());
    app.expenses.report = Some(ReportDialog {
        from: fmt::date(&first),
        to: fmt::date(&last),
        include_receipts: true,
        title: "Expense report".into(),
        ..ReportDialog::default()
    });
}

fn report_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut d) = app.expenses.report.take() else {
        return;
    };
    let categories = category_options(app);
    let paid_options = paid_with_options(app);
    let (mut save, mut cancel) = (false, false);
    egui::Modal::new(Id::unique("expense-report")).show(ui.ctx(), |ui| {
        ui.set_width(460.0);
        ui.heading("Expense report");
        egui::Grid::new("expense-report-grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                date_row(ui, "Report from", &mut d.from);
                date_row(ui, "Report to", &mut d.to);
                widgets::form_label(ui, "Include");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut d.reimbursable, false, "All expenses");
                    ui.radio_value(&mut d.reimbursable, true, "Reimbursable only");
                });
                ui.end_row();
                widgets::form_label(ui, "Paid with");
                pick(
                    ui,
                    "Report paid with",
                    &mut d.paid_with,
                    &paid_options,
                    Some("Any"),
                );
                ui.end_row();
                widgets::form_label(ui, "Category");
                pick(
                    ui,
                    "Report category",
                    &mut d.category,
                    &categories,
                    Some("Any"),
                );
                ui.end_row();
                widgets::form_label(ui, "Title");
                ui.add(egui::TextEdit::singleline(&mut d.title).desired_width(260.0))
                    .accessible_name("Report title");
                ui.end_row();
            });
        ui.checkbox(&mut d.include_receipts, "Include receipt pictures");
        ui.checkbox(&mut d.mark_reported, "Mark these expenses as reported");
        if let Some(e) = &d.error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Save PDF…")).clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        return;
    }
    if !save {
        app.expenses.report = Some(d);
        return;
    }
    let (from, to) = match (fmt::date_arg(&d.from), fmt::date_arg(&d.to)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            d.error = Some(e);
            app.expenses.report = Some(d);
            return;
        }
    };
    let mut args = json!({
        "from": from, "to": to,
        "filter": if d.reimbursable { "reimbursable" } else { "all" },
        "include_receipts": d.include_receipts,
        "title": d.title.trim(),
    });
    if !d.paid_with.is_empty() {
        widgets::set(&mut args, "paid_with", json!(paid_with_arg(&d.paid_with)));
    }
    if !d.category.is_empty() {
        widgets::set(&mut args, "category", json!(d.category));
    }
    match app.run("expense.report", args) {
        Ok(v) => match base64::engine::general_purpose::STANDARD.decode(v.str("content_base64")) {
            Ok(data) => {
                for w in v.list("warnings") {
                    if let Some(t) = w.as_str() {
                        app.notify(t.to_owned());
                    }
                }
                let file_name = v.str("file_name").to_owned();
                if d.mark_reported {
                    // Marked only once the file is written (revision 2).
                    let expenses = v
                        .list("expense_ids")
                        .iter()
                        .filter_map(|x| x.as_str().map(str::to_owned))
                        .collect();
                    app.emit(AppEvent::SaveExpenseReport {
                        file_name,
                        data,
                        expenses,
                    });
                } else {
                    app.emit(AppEvent::SaveBytes { file_name, data });
                }
            }
            Err(_) => {
                d.error = Some("The report could not be made.".into());
                app.expenses.report = Some(d);
            }
        },
        Err(e) => {
            d.error = Some(e.display());
            app.expenses.report = Some(d);
        }
    }
}

/// After the report PDF was saved: flag its expenses reported.
pub(crate) fn report_saved(app: &mut App, expenses: &[String]) {
    if expenses.is_empty() {
        return;
    }
    match app.run("expense.mark_reported", json!({ "expenses": expenses })) {
        Ok(v) => {
            let n = v
                .get("marked_reported")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            if n > 0 {
                app.notify(format!(
                    "Marked {n} expense{} as reported.",
                    if n == 1 { "" } else { "s" }
                ));
            }
        }
        Err(e) => app.notify_error(&e),
    }
}

fn reimburse_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut d) = app.expenses.reimburse.take() else {
        return;
    };
    super::sales::refresh_lists(app);
    let banks = accounts_where(app, |a| matches!(a.str("subtype"), "bank" | "cash"));
    let total: mk_core::Decimal = d
        .expenses
        .iter()
        .filter_map(|e| e.str("amount").parse::<mk_core::Decimal>().ok())
        .sum();
    let (mut ok, mut cancel) = (false, false);
    egui::Modal::new(Id::unique("expense-reimburse")).show(ui.ctx(), |ui| {
        ui.set_width(440.0);
        ui.heading("Record reimbursement");
        ui.label("Paying yourself back for these expenses records one transfer for their total:");
        for e in &d.expenses {
            ui.label(format!(
                "{}  {}  {}",
                fmt::date(e.str("date")),
                e.str("merchant"),
                fmt::group(e.str("amount"))
            ));
        }
        ui.label(RichText::new(format!("Total {}", fmt::group(&total.to_string()))).strong());
        egui::Grid::new("reimburse-grid")
            .num_columns(2)
            .show(ui, |ui| {
                widgets::form_label(ui, "From account");
                pick(ui, "Reimburse from", &mut d.from_account, &banks, None);
                ui.end_row();
                date_row(ui, "Reimbursement date", &mut d.date);
            });
        if let Some(e) = &d.error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Record")).clicked() {
                ok = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if cancel {
        return;
    }
    if !ok {
        app.expenses.reimburse = Some(d);
        return;
    }
    let date = match fmt::date_arg(&d.date) {
        Ok(x) => x,
        Err(e) => {
            d.error = Some(e);
            app.expenses.reimburse = Some(d);
            return;
        }
    };
    let ids: Vec<&str> = d.expenses.iter().map(|e| e.str("id")).collect();
    match app.run(
        "expense.record_reimbursement",
        json!({"expenses": ids, "from_account": d.from_account, "date": date}),
    ) {
        Ok(v) => {
            app.expenses.selected.clear();
            app.notify_with(
                format!(
                    "Recorded a reimbursement of {}.",
                    fmt::group(v.str("total"))
                ),
                super::MessageAction::Undo,
            );
        }
        Err(e) => {
            d.error = Some(e.display());
            app.expenses.reimburse = Some(d);
        }
    }
}

fn attach_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut d) = app.expenses.attach.take() else {
        return;
    };
    let (mut search, mut cancel, mut chosen) = (false, false, None);
    egui::Modal::new(Id::unique("receipt-attach")).show(ui.ctx(), |ui| {
        ui.set_width(520.0);
        ui.heading(format!("Attach {} to a transaction", d.file_name));
        ui.horizontal_wrapped(|ui| {
            widgets::field(ui, "Find amount", &mut d.amount, 90.0);
            let w = widgets::date_width(ui);
            widgets::date_field(ui, "Find date", &mut d.date, w);
            widgets::field(ui, "Find payee", &mut d.payee, 140.0);
            if ui.button("Search").clicked() {
                search = true;
            }
        });
        if let Some(e) = &d.error {
            widgets::error_text(ui, e);
        }
        if let Some(list) = &d.results {
            if list.is_empty() {
                ui.label("No transactions found. Try fewer details.");
            }
            egui::ScrollArea::vertical()
                .id_salt("attach-results")
                .max_height(300.0)
                .show(ui, |ui| {
                    for t in list {
                        ui.horizontal(|ui| {
                            ui.label(fmt::date(t.str("date")));
                            ui.label(t.str("payee"));
                            widgets::amount(ui, t.str("amount"));
                            if ui
                                .button("Attach")
                                .accessible_name(format!(
                                    "Attach to {} {}",
                                    t.str("payee"),
                                    t.str("date")
                                ))
                                .clicked()
                            {
                                chosen = Some(t.str("id").to_owned());
                            }
                        });
                    }
                });
        }
        if ui.button("Cancel").clicked() {
            cancel = true;
        }
    });
    if cancel {
        return;
    }
    if let Some(t) = chosen {
        match app.run(
            "receipt.link",
            json!({"receipt": d.receipt, "transaction": t}),
        ) {
            Ok(_) => {
                app.notify_with("Attached the receipt.", super::MessageAction::Undo);
                return;
            }
            Err(e) => d.error = Some(e.display()),
        }
    }
    if search || d.results.is_none() {
        let mut args = json!({});
        if let Ok(Some(a)) = fmt::parse_entry(&d.amount) {
            widgets::set(&mut args, "amount", json!(a.abs().to_string()));
        }
        if let Ok(Some(dt)) = fmt::read_date(&d.date) {
            widgets::set(&mut args, "date", json!(dt.to_string()));
        }
        if !d.payee.trim().is_empty() {
            widgets::set(&mut args, "text", json!(d.payee.trim()));
        }
        d.results = app
            .read("receipt.find_transactions", args)
            .and_then(|v| v.as_array().cloned());
    }
    app.expenses.attach = Some(d);
}

/// Files dropped while the Expenses screen shows (no pop-up): to the inbox.
pub(crate) fn drop_target(app: &App) -> Option<ReceiptTarget> {
    if app.expenses.form.is_some() {
        return Some(ReceiptTarget::ExpenseForm);
    }
    matches!(app.view, super::View::Expenses).then_some(ReceiptTarget::Inbox)
}
