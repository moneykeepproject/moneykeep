//! Sales → Recurring (recurring-invoices.md): the list of recurring invoices, their
//! form (the invoice editor's own parts with a Repeats card), and the invoice editor
//! filled in for one date. Dates, totals and placeholders come from the commands.

use serde_json::{Value, json};

use super::form::set;
use super::lists::names;
use super::sales::{self, Editor, cell, money};
use super::scheduled::{self, ScheduleForm};
use super::tags;
use super::ui::{Align, Column, Tone, Ui, col, col_num};
use super::util::{Json, array};
use super::{App, MessageAction};
use crate::fmt;

/// What happens when an invoice is due: the stored value, the list's word, the form's.
const CREATE_AS: [(&str, &str, &str); 3] = [
    ("remind", "Remind me", "Remind me"),
    ("draft", "Draft", "Create a draft for me to check"),
    ("open", "Finalise", "Create and finalise it"),
];

#[derive(Debug, Clone, Default)]
pub(crate) struct Form {
    pub editing: Option<String>,
    /// Customer, lines and the rest: the invoice editor's own state.
    pub invoice: Editor,
    /// Name, recurrence, dates and reminder days: the Scheduled form's own state.
    pub repeats: ScheduleForm,
    pub create_as: usize,
    /// An empty message means none (and not the default message).
    pub no_message: bool,
    pub default_message: String,
    pub paused: bool,
    /// Why the stored schedule can't create anything (its details are missing).
    pub problem: String,
    pub next: Next,
    pub confirm_delete: bool,
    pub error: Option<String>,
}

/// `schedule.preview`'s answer for what the form holds.
#[derive(Debug, Clone, Default)]
pub(crate) struct Next {
    key: String,
    error: Option<String>,
    dates: Vec<String>,
    /// The texts with a placeholder replaced, as the next invoice has them.
    texts: Vec<String>,
}

fn word(create_as: &str) -> &'static str {
    CREATE_AS
        .iter()
        .find(|c| c.0 == create_as)
        .map_or("", |c| c.1)
}

// ----- the list -------------------------------------------------------------------------

pub(crate) fn tab(app: &mut App, ui: &mut Ui) {
    ui.wrap(|ui| {
        if ui.primary("New recurring invoice…").clicked() {
            open_new(app);
        }
    });
    let rows = array(app.read("schedule.list", json!({"creates": "invoice"})));
    if rows.is_empty() {
        ui.card("", |ui| {
            ui.label(
                "Nothing repeats yet. Create one here, or open an invoice and choose Make recurring….",
            );
        });
        return;
    }
    let today = app.today();
    let cols = vec![
        Column {
            weight: 3,
            ..col("Name")
        },
        Column {
            weight: 3,
            ..col("Customer")
        },
        Column {
            width: 104,
            ..col_num("Total")
        },
        Column {
            weight: 3,
            ..col("Repeats")
        },
        Column {
            weight: 3,
            ..col("Next invoice")
        },
        Column {
            width: 92,
            ..col("When due")
        },
        Column {
            width: 72,
            ..col("Status")
        },
        Column {
            width: 138,
            align: Align::Center,
            ..col("Actions")
        },
    ];
    let mut open = None;
    let mut create = None;
    let mut skip = None;
    ui.table("", cols, |ui| {
        for (i, s) in rows.iter().enumerate() {
            let name = s.str("name").to_owned();
            let due = s.at("next_due").str("due").to_owned();
            let ended = due.is_empty();
            let overdue = !ended && due < today;
            let status = match (ended, s.str("status")) {
                (true, _) => "Ended",
                (_, "paused") => "Paused",
                _ => "Active",
            };
            let problem = s.str("problem");
            let row = ui.table_row(&format!("recurring:{}", s.str("id")), false, true, |ui| {
                ui.tip(name.clone());
                if ui.link(name.clone()).clicked() {
                    open = Some(i);
                }
                cell(ui, s.str("customer_name"));
                if problem.is_empty() {
                    money(ui, s.str("total"));
                } else {
                    cell(ui, problem);
                }
                cell(ui, s.str("summary"));
                if ended {
                    ui.label("");
                } else if overdue {
                    let text = format!("Overdue {}", fmt::date(&due));
                    ui.tip(text.clone()).tone(Tone::Decrease);
                    ui.label(text);
                } else {
                    cell(ui, fmt::date(&due));
                }
                ui.label(word(s.str("create_as")));
                ui.label(status);
                ui.row(|ui| {
                    if ended {
                        return;
                    }
                    let on = fmt::date(&due);
                    ui.enabled(!s.at("invoice").is_null())
                        .named(format!("Create {name} due {on}"));
                    if ui.button("Create").clicked() {
                        create = Some(i);
                    }
                    ui.named(format!("Skip {name} due {on}"));
                    if ui.button("Skip").clicked() {
                        skip = Some(i);
                    }
                });
            });
            ui.keyboard_row(format!("Open recurring invoice {name}"));
            if row.clicked() {
                open = Some(i);
            }
        }
    });
    let nominal = |s: &Value| s.at("next_due").str("nominal").to_owned();
    if let Some(s) = create.and_then(|i| rows.get(i)) {
        create_one(app, s.str("id"), &nominal(s));
    } else if let Some(s) = skip.and_then(|i| rows.get(i)) {
        match app.run(
            "schedule.skip",
            json!({"schedule": s.str("id"), "date": nominal(s)}),
        ) {
            Ok(_) => app.notify_with("Skipped —", MessageAction::Undo),
            Err(e) => app.notify_error(&e),
        }
    } else if let Some(s) = open.and_then(|i| rows.get(i)) {
        edit(app, s);
    }
}

// ----- one date -------------------------------------------------------------------------

/// The message new invoices get when none is given.
fn default_message(app: &mut App) -> String {
    app.read("module.settings", json!({"module": "invoicing"}))
        .and_then(|v| {
            v.list("settings")
                .iter()
                .find(|s| s.str("key") == "invoicing.default_message")
                .map(|s| s.str("value").to_owned())
        })
        .unwrap_or_default()
}

/// The invoice editor filled in for one occurrence. Nothing is saved until the user
/// saves it.
pub(crate) fn create_one(app: &mut App, schedule: &str, nominal: &str) {
    let args = match app.backend.invoke(
        "schedule.invoice_args",
        json!({"schedule": schedule, "date": nominal}),
    ) {
        Ok(a) => a,
        Err(e) => {
            app.notify_error(&e);
            return;
        }
    };
    let mut e = sales::filled(app, "invoice", &args);
    if args.at("message").is_null() {
        e.message = default_message(app);
    }
    e.from_schedule = Some((schedule.to_owned(), nominal.to_owned()));
    sales::show_tab(app, "Invoices");
    app.sales.editor = Some(e);
}

// ----- opening the form -----------------------------------------------------------------

fn show(app: &mut App, f: Form) {
    sales::show_tab(app, "Recurring");
    app.sales.recurring = Some(f);
}

fn open_new(app: &mut App) {
    let mut f = Form {
        repeats: scheduled::new_form(app),
        default_message: default_message(app),
        ..Form::default()
    };
    f.invoice.kind = "invoice";
    f.invoice.repeating = true;
    f.invoice.lines = vec![sales::LineDraft::default()];
    show(app, f);
}

/// The form for a stored recurring invoice (from `schedule.get` or `schedule.list`).
pub(crate) fn edit(app: &mut App, s: &Value) {
    let t = s.at("invoice");
    let mut invoice = sales::filled(app, "invoice", t);
    if invoice.lines.is_empty() {
        invoice.lines.push(sales::LineDraft::default());
    }
    invoice.repeating = true;
    let mut repeats = scheduled::new_form(app);
    repeats.name = s.str("name").to_owned();
    repeats.start = fmt::date(s.str("start"));
    scheduled::fill_recurrence(&mut repeats, s.at("recurrence"));
    scheduled::fill_end(&mut repeats, s);
    let f = Form {
        editing: Some(s.str("id").to_owned()),
        invoice,
        repeats,
        create_as: CREATE_AS
            .iter()
            .position(|c| c.0 == t.str("create_as"))
            .unwrap_or(0),
        no_message: t.at("message").as_str() == Some(""),
        default_message: default_message(app),
        paused: s.str("status") == "paused",
        problem: if t.is_null() {
            s.str("problem").to_owned()
        } else {
            String::new()
        },
        ..Form::default()
    };
    show(app, f);
}

/// Make recurring…: the form filled in from a saved invoice, its first invoice one
/// month after it.
pub(crate) fn from_invoice(app: &mut App, invoice: &str) -> Result<(), String> {
    let d = app
        .backend
        .invoke("invoice.get", json!({"invoice": invoice}))
        .map_err(|e| e.display())?;
    let mut e = sales::filled(app, "invoice", &d);
    e.tags = tags::Tags::from_names(d.at("tag_names"));
    if d.at("tax_rate").is_null() {
        e.tax = "-".into();
    }
    for l in &mut e.lines {
        l.billable_items.clear();
    }
    e.repeating = true;
    let mut repeats = scheduled::new_form(app);
    repeats.name = d.str("customer_name").to_owned();
    // An invoice of the 29th to 31st repeats on that day, not on the day a shorter
    // month gives the first one.
    let day = d
        .str("date")
        .parse::<mk_core::Date>()
        .map_or(0, mk_core::Date::day);
    let mut recurrence = json!({"frequency": "monthly"});
    if day > 28 {
        set(&mut recurrence, "day", json!(day));
    }
    scheduled::fill_recurrence(&mut repeats, &recurrence);
    let p = app
        .backend
        .invoke(
            "schedule.preview",
            json!({"recurrence": recurrence, "after": d.str("date")}),
        )
        .map_err(|e| e.display())?;
    repeats.start = fmt::date(p.str("start"));
    let f = Form {
        invoice: e,
        repeats,
        default_message: default_message(app),
        ..Form::default()
    };
    show(app, f);
    Ok(())
}

// ----- the form -------------------------------------------------------------------------

/// The texts that may hold placeholders, as typed.
fn typed(e: &Editor) -> Vec<String> {
    e.lines
        .iter()
        .map(|l| &l.description)
        .chain([&e.message, &e.memo])
        .filter(|t| t.contains('{'))
        .cloned()
        .collect()
}

fn refresh_next(app: &mut App, f: &mut Form) {
    let texts = typed(&f.invoice);
    let mut args = json!({
        "recurrence": scheduled::recurrence(&f.repeats),
        "start": fmt::date_arg_lenient(&f.repeats.start),
        "end": scheduled::end_value(&f.repeats),
        "weekend": scheduled::weekend_value(&f.repeats),
        "count": 3,
        "texts": texts,
    });
    if let Some(id) = &f.editing {
        set(&mut args, "schedule", json!(id));
    }
    let key = format!("{}|{args}", app.generation);
    if f.next.key == key {
        return;
    }
    f.next = match app.backend.invoke("schedule.preview", args) {
        Ok(p) => Next {
            key,
            error: None,
            dates: p
                .list("next")
                .iter()
                .map(|d| fmt::date(d.str("due")))
                .collect(),
            texts: p
                .list("texts")
                .iter()
                .filter_map(Value::as_str)
                .zip(&texts)
                .filter(|(now, was)| now != was)
                .map(|(now, _)| now.to_owned())
                .collect(),
        },
        Err(e) => Next {
            key,
            error: Some(e.display()),
            ..Next::default()
        },
    };
}

/// "a, b and c"
fn listed(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [head @ .., last] => format!("{} and {last}", head.join(", ")),
    }
}

pub(crate) fn form(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.sales.recurring.take() else {
        return;
    };
    sales::refresh_preview(app, &mut f.invoice);
    refresh_next(app, &mut f);
    let mut close = false;
    ui.row(|ui| {
        if ui.icon_button("back", "< Back", false).clicked() {
            close = true;
        }
        ui.heading("Recurring invoice");
        if f.paused {
            ui.badge("Paused", Tone::Secondary);
        }
    });
    if !f.problem.is_empty() {
        ui.error_text(f.problem.clone());
    }
    repeats_card(ui, &mut f);
    let customers = names(&app.lists().customers, true);
    let tax_on = sales::on(app, "sales-tax");
    let rates = names(&app.lists().rates, true);
    let mut new_customer = false;
    ui.card("", |ui| {
        ui.form("Customer", |ui| {
            super::form::pick(ui, "Customer", &mut f.invoice.customer, &customers, None);
            if ui.button("New customer…").clicked() {
                new_customer = true;
            }
        });
        sales::terms_row(ui, &mut f.invoice);
        if tax_on {
            sales::tax_row(ui, &mut f.invoice, &rates);
        }
    });
    if new_customer {
        app.sales.customer_form = Some(sales::CustomerForm {
            for_editor: true,
            ..sales::CustomerForm::default()
        });
    }
    let tags_on = tags::options(app);
    if tags_on.any() {
        ui.card("", |ui| {
            tags::rows(ui, &tags_on, &mut f.invoice.tags, "");
        });
    }
    sales::lines_grid(app, ui, &mut f.invoice);
    ui.secondary(
        "In descriptions, the message and the memo you can use {month}, {previous_month}, \
         {next_month}, {year} and {date}. An empty rate uses the item's current price when \
         the invoice is created.",
    );
    sales::totals(ui, &f.invoice);
    sales::message_card(ui, &mut f.invoice);
    if f.invoice.message.trim().is_empty() && (f.no_message || !f.default_message.is_empty()) {
        ui.card("", |ui| {
            ui.checkbox(&mut f.no_message, "No message, not even the default one");
        });
    }
    if !f.next.texts.is_empty() {
        ui.card("The next invoice will say", |ui| {
            for t in &f.next.texts {
                ui.label(t.clone());
            }
        });
    }
    if let Some(e) = f.error.as_ref().or(f.invoice.preview_error.as_ref()) {
        ui.error_text(e.clone());
    }
    let (mut save, mut pause) = (false, false);
    ui.wrap(|ui| {
        ui.enabled(f.invoice.preview.is_some());
        if ui.primary("Save").clicked() {
            save = true;
        }
        if f.editing.is_some() {
            if ui
                .button(if f.paused { "Resume" } else { "Pause" })
                .clicked()
            {
                pause = true;
            }
            if ui.button("Delete…").clicked() {
                f.confirm_delete = true;
            }
        }
    });
    if close {
        return;
    }
    if pause && let Some(id) = f.editing.clone() {
        let command = if f.paused {
            "schedule.resume"
        } else {
            "schedule.pause"
        };
        match app.run(command, json!({"schedule": id})) {
            Ok(_) => {
                f.paused = !f.paused;
                f.error = None;
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    if save {
        match save_form(app, &f) {
            Ok(name) => {
                app.notify_with(
                    format!("Recurring invoice {name} saved"),
                    MessageAction::Undo,
                );
                return;
            }
            Err(e) => f.error = Some(e),
        }
    }
    app.sales.recurring = Some(f);
}

fn repeats_card(ui: &mut Ui, f: &mut Form) {
    let hint = f.invoice.customer.clone();
    ui.card("Repeats", |ui| {
        ui.form("Name", |ui| {
            ui.width(260).hint(hint);
            ui.field("Name", &mut f.repeats.name);
        });
        scheduled::recurrence_rows(ui, &mut f.repeats);
        ui.form("First invoice", |ui| {
            super::register::date_field(ui, "First invoice", &mut f.repeats.start);
        });
        scheduled::end_rows(ui, &mut f.repeats);
        for (i, (_, _, text)) in CREATE_AS.iter().enumerate() {
            ui.form(if i == 0 { "When it's due" } else { "" }, |ui| {
                ui.radio(&mut f.create_as, i, text);
            });
        }
        if f.create_as == 2 {
            ui.form("", |ui| {
                ui.secondary(
                    "Posts to Accounts Receivable without asking. MoneyKeep doesn't send it to \
                     the customer.",
                );
            });
        }
        if f.create_as > 0 {
            ui.form("", |ui| {
                ui.secondary("MoneyKeep creates them when you open this book.");
            });
        }
        ui.form("Remind me", |ui| {
            ui.width(56);
            ui.field("Remind me days before", &mut f.repeats.remind);
            ui.label("days before");
        });
        if let Some(e) = &f.next.error {
            ui.error_text(e.clone());
        } else if f.next.dates.is_empty() {
            ui.label("No more invoices.");
        } else {
            ui.label(format!("Next invoices: {}", listed(&f.next.dates)));
        }
    });
}

fn save_form(app: &mut App, f: &Form) -> Result<String, String> {
    if let Some(m) = tags::missing(&tags::options(app), &f.invoice.tags) {
        return Err(m);
    }
    let remind = f
        .repeats
        .remind
        .trim()
        .parse::<u64>()
        .map_err(|_| "Enter the reminder days as a whole number.".to_owned())?;
    let mut invoice = sales::doc_args(app, &f.invoice, false);
    if let Some(o) = invoice.as_object_mut() {
        for k in ["date", "due_date", "number", "from_schedule"] {
            o.remove(k);
        }
        if f.invoice.message.trim().is_empty() && !f.no_message {
            o.remove("message");
        }
    }
    let create_as = CREATE_AS.get(f.create_as).map_or("remind", |c| c.0);
    set(&mut invoice, "create_as", json!(create_as));
    let name = f.repeats.name.trim();
    let name = if name.is_empty() {
        f.invoice.customer.trim()
    } else {
        name
    };
    let mut args = json!({
        "creates": "invoice",
        "name": name,
        "invoice": invoice,
        "recurrence": scheduled::recurrence(&f.repeats),
        "start": fmt::date_arg_lenient(&f.repeats.start),
        "end": scheduled::end_value(&f.repeats),
        "weekend": scheduled::weekend_value(&f.repeats),
        "remind_days": remind,
    });
    let result = match &f.editing {
        Some(id) => {
            set(&mut args, "schedule", json!(id));
            app.run("schedule.update", args)
        }
        None => app.run("schedule.create", args),
    };
    result
        .map(|s| s.str("name").to_owned())
        .map_err(|e| e.display())
}

pub(crate) fn delete_dialog(app: &mut App, ui: &mut Ui) {
    let Some((id, name)) = app
        .sales
        .recurring
        .as_ref()
        .filter(|f| f.confirm_delete)
        .and_then(|f| Some((f.editing.clone()?, f.repeats.name.clone())))
    else {
        return;
    };
    let mut go = false;
    let mut cancel = ui.dialog_closed("delete-recurring");
    ui.dialog(
        "delete-recurring",
        &format!("Delete recurring invoice {name}?"),
        440,
        |ui| {
            ui.label("No more invoices are created. The invoices already created stay.");
            ui.actions(|ui| {
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
                if ui.primary("Delete recurring invoice").clicked() {
                    go = true;
                }
            });
        },
    );
    if cancel && let Some(f) = app.sales.recurring.as_mut() {
        f.confirm_delete = false;
    }
    if go {
        match app.run("schedule.delete", json!({"schedule": id})) {
            Ok(_) => {
                app.notify_with(format!("{name} deleted"), MessageAction::Undo);
                app.sales.recurring = None;
            }
            Err(e) => {
                if let Some(f) = app.sales.recurring.as_mut() {
                    f.confirm_delete = false;
                    f.error = Some(e.display());
                }
            }
        }
    }
}
