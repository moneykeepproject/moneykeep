//! Start screen, sidebar and Home.

use egui::{RichText, Ui};
use serde_json::{Value, json};

use super::widgets::{self, Json};
use super::{App, AppEvent, View};
use crate::fmt;

#[derive(Debug)]
pub(crate) struct StartState {
    pub name: String,
    pub currency: String,
}

impl Default for StartState {
    fn default() -> Self {
        Self {
            name: "My Books".into(),
            currency: "USD".into(),
        }
    }
}

pub(crate) fn start_screen(app: &mut App, ui: &mut Ui) {
    egui::CentralPanel::default().show(ui, |ui| {
        ui.heading("MoneyKeep");
        if let Some((text, _)) = app.message.clone() {
            widgets::error_text(ui, &text);
        }
        ui.add_space(12.0);
        ui.group(|ui| {
            ui.label(RichText::new("Create a new book").strong());
            widgets::form_row(ui, "Book name", &mut app.start.name);
            widgets::form_row(ui, "Base currency", &mut app.start.currency);
            if ui.add(crate::theme::primary("Create book…")).clicked() {
                let (name, currency) = (
                    app.start.name.trim().to_owned(),
                    app.start.currency.trim().to_uppercase(),
                );
                if name.is_empty() {
                    app.notify("Give the book a name.");
                } else {
                    app.emit(AppEvent::ChooseNewBookPath { name, currency });
                }
            }
        });
        ui.add_space(8.0);
        if ui.button("Open a book…").clicked() {
            app.emit(AppEvent::ChooseBookToOpen);
        }
        ui.add_space(12.0);
        ui.label(RichText::new("Recent books").strong());
        if app.config.recent.is_empty() {
            ui.label("None yet.");
        }
        let mut remove = None;
        let mut open = None;
        for path in app.config.recent.clone() {
            ui.horizontal(|ui| {
                if ui.link(&path).on_hover_text("Open this book").clicked() {
                    open = Some(path.clone());
                }
                if let Some((_, err)) = app.open_errors.iter().find(|(p, _)| *p == path) {
                    widgets::error_text(ui, err);
                    if ui.button("Remove from list").clicked() {
                        remove = Some(path.clone());
                    }
                }
            });
        }
        if let Some(p) = open {
            app.open_book(&p);
        }
        if let Some(p) = remove {
            app.config.recent.retain(|x| *x != p);
            app.open_errors.retain(|(x, _)| *x != p);
            app.emit(AppEvent::ConfigChanged);
        }
    });
}

// ----- sidebar -----------------------------------------------------------------

/// Accounts with their display balances, cached per book generation.
type SidebarCache = (u64, bool, Vec<Value>, Vec<(String, String)>);

#[derive(Debug, Default)]
pub(crate) struct Sidebar {
    pub show_archived: bool,
    cache: Option<SidebarCache>,
}

/// Sidebar groups, in display order.
pub(crate) const GROUPS: [&str; 7] = [
    "Cash & bank",
    "Credit cards",
    "Investments",
    "Other assets",
    "Loans & other debts",
    "Equity",
    "Categories",
];

/// Which sidebar group an account belongs to.
pub(crate) fn group_of(account: &Value) -> usize {
    match (account.str("type"), account.str("subtype")) {
        (_, "bank" | "cash") => 0,
        (_, "credit-card") => 1,
        (_, "brokerage" | "security") => 2,
        ("asset", _) => 3,
        ("liability", _) => 4,
        ("equity", _) => 5,
        _ => 6,
    }
}

/// Accounts and their display balances (`account.list` + `account.balance`).
fn accounts_with_balances(app: &mut App) -> (Vec<Value>, Vec<(String, String)>) {
    let generation = app.generation;
    let archived = app.sidebar.show_archived;
    if let Some((g, a, list, bal)) = &app.sidebar.cache {
        if *g == generation && *a == archived {
            return (list.clone(), bal.clone());
        }
    }
    let list = app
        .read("account.list", json!({"include_archived": archived}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let mut balances = Vec::new();
    for a in &list {
        let id = a.str("id").to_owned();
        let shown = app
            .read(
                "account.balance",
                json!({"account": id, "include_children": true}),
            )
            .map(|b| first_amount(b.at("display"), a.str("commodity")))
            .unwrap_or_default();
        balances.push((id, shown));
    }
    app.sidebar.cache = Some((generation, archived, list.clone(), balances.clone()));
    (list, balances)
}

/// The amount in `commodity` from a commodity map, else zero in that commodity.
pub(crate) fn first_amount(map: &Value, commodity: &str) -> String {
    map.get(commodity)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            map.as_object()
                .and_then(|o| o.values().next())
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "0.00".into())
}

/// Group totals from top-level (or ungrouped-parent) account balances, as strings.
fn group_totals(list: &[Value], balances: &[(String, String)]) -> Vec<mc_core::Decimal> {
    let mut totals = vec![mc_core::Decimal::ZERO; GROUPS.len()];
    for a in list {
        // Count each account once: only accounts whose parent is not in the same group.
        let parent_same_group = list
            .iter()
            .any(|p| Some(p.str("id")) == a.at("parent").as_str() && group_of(p) == group_of(a));
        if parent_same_group {
            continue;
        }
        let bal = balances
            .iter()
            .find(|(id, _)| id == a.str("id"))
            .map_or("0", |(_, b)| b.as_str());
        if let (Some(t), Ok(v)) = (totals.get_mut(group_of(a)), bal.parse::<mc_core::Decimal>()) {
            *t = t.checked_add(v).unwrap_or(*t);
        }
    }
    totals
}

pub(crate) fn sidebar(app: &mut App, ui: &mut Ui) {
    let (list, balances) = accounts_with_balances(app);
    let totals = group_totals(&list, &balances);
    egui::ScrollArea::vertical().show(ui, |ui| {
        for (gi, group) in GROUPS.iter().enumerate() {
            let members: Vec<&Value> = list.iter().filter(|a| group_of(a) == gi).collect();
            if members.is_empty() {
                continue;
            }
            let total = totals.get(gi).map(|t| t.to_string()).unwrap_or_default();
            let title = format!("{group}  {}", fmt::group(&total));
            egui::CollapsingHeader::new(RichText::new(title).strong())
                .id_salt(group)
                .default_open(gi != 6)
                .show(ui, |ui| {
                    ui.label(RichText::new(format!("{group} total {}", fmt::group(&total))).small())
                        .on_hover_text("Group total");
                    for a in members {
                        let depth = a.at("depth").as_u64().unwrap_or(0);
                        let id = a.str("id").to_owned();
                        let bal = balances.iter().find(|(i, _)| *i == id).map_or("0.00".to_owned(), |(_, b)| b.clone());
                        ui.horizontal(|ui| {
                            ui.add_space(crate::layout::indent(depth, 12.0));
                            let name = a.str("name");
                            if a.at("placeholder").as_bool() == Some(true) {
                                ui.label(RichText::new(name).strong());
                            } else {
                                let selected = matches!(&app.view, View::Register { account } if *account == id);
                                let resp = ui.selectable_label(selected, name);
                                let resp = resp.accessible_name(format!("Account {}", a.str("full_name")));
                                if resp.clicked() {
                                    app.navigate(View::Register { account: id.clone() });
                                }
                            }
                            widgets::amount(ui, &bal).on_hover_text(format!("{} balance", a.str("full_name")));
                        });
                    }
                });
        }
        ui.checkbox(&mut app.sidebar.show_archived, "Show archived");
    });
}

// ----- home ----------------------------------------------------------------------

pub(crate) fn home(app: &mut App, ui: &mut Ui) {
    let Some(tb) = app.read("report.trial_balance", json!({})) else {
        return;
    };
    let eq = tb.at("equation").clone();
    let assets: mc_core::Decimal = eq.str("assets").parse().unwrap_or_default();
    let liabilities: mc_core::Decimal = eq.str("liabilities").parse().unwrap_or_default();
    let net = assets.checked_sub(liabilities).unwrap_or_default();
    let dp = mc_core::currency::minor_units(eq.str("currency"));
    let net_text = mc_core::currency::format_amount(net, Some(dp));
    ui.heading("Home");
    ui.horizontal(|ui| {
        ui.label(RichText::new("Net worth").size(18.0));
        ui.label(
            RichText::new(format!("{} {}", fmt::group(&net_text), eq.str("currency")))
                .size(18.0)
                .monospace(),
        )
        .accessible_name(format!("Net worth {net_text}"));
    });
    ui.label(format!(
        "Assets {}  ·  Liabilities {}",
        fmt::group(eq.str("assets")),
        fmt::group(eq.str("liabilities"))
    ));
    ui.add_space(12.0);
    ui.label(RichText::new("Attention").strong());
    let mut items: Vec<(String, View)> = Vec::new();
    for b in app
        .read("import.list", json!({"status": "staged"}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
    {
        let label = format!(
            "Import waiting for review: {} ({} rows)",
            b.str("source").to_owned()
                + if b.str("source").is_empty() {
                    "file"
                } else {
                    ""
                },
            b.at("rows")
        );
        items.push((
            label,
            View::Import {
                batch: b.str("id").to_owned(),
            },
        ));
        if let Some(full) = app.read("import.get", json!({"batch": b.str("id")})) {
            let review = full
                .list("rows")
                .iter()
                .filter(|r| r.at("needs_review").as_bool() == Some(true))
                .count();
            if review > 0 {
                items.push((
                    format!("{review} imported row(s) need review"),
                    View::Import {
                        batch: b.str("id").to_owned(),
                    },
                ));
            }
        }
    }
    let accounts = app
        .read("account.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    for a in accounts.iter().filter(|a| {
        matches!(a.str("type"), "asset" | "liability")
            && a.at("placeholder").as_bool() != Some(true)
    }) {
        if app
            .backend
            .invoke("reconcile.get", json!({"account": a.str("id")}))
            .is_ok()
        {
            items.push((
                format!("Reconciliation open: {}", a.str("full_name")),
                View::Reconcile {
                    account: a.str("id").to_owned(),
                },
            ));
        }
    }
    if items.is_empty() {
        ui.label("Nothing needs your attention.");
    }
    for (label, view) in items {
        if ui.link(&label).clicked() {
            app.navigate(view);
        }
    }
}
