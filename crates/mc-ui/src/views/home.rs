//! Start screen, the account list (shown in the accounts pane) and Home.

use egui::{RichText, Ui};
use serde_json::{Value, json};

use super::widgets::{self, Json};
use super::{App, AppEvent, View};
use crate::fmt;

pub(crate) struct StartState {
    pub name: String,
    pub currency: String,
    /// Description for the new book's profile (revision 26).
    pub description: String,
    /// "Protect with a password".
    pub protect: bool,
    pub password: String,
    pub confirm: String,
    /// "Create a recovery key" unticked.
    pub no_recovery: bool,
    /// The Create a new book dialog is open (revision 26).
    pub dialog: bool,
    /// Tile pictures loaded from the app's cache: (book path, texture).
    textures: Vec<(String, Option<egui::TextureHandle>)>,
}

impl std::fmt::Debug for StartState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StartState")
            .field("name", &self.name)
            .field("dialog", &self.dialog)
            .finish_non_exhaustive()
    }
}

impl Default for StartState {
    fn default() -> Self {
        Self {
            name: "My Books".into(),
            protect: false,
            password: String::new(),
            confirm: String::new(),
            no_recovery: false,
            currency: "USD".into(),
            description: String::new(),
            dialog: false,
            textures: Vec::new(),
        }
    }
}

impl StartState {
    /// Drop a loaded tile picture so it is read again from the cache.
    pub(crate) fn forget_texture(&mut self, path: &str) {
        self.textures.retain(|(p, _)| p != path);
    }
}

/// Book name and folder from a book path: `/a/b/Household.moneykeep` →
/// (`Household`, `/a/b`).
pub(crate) fn book_label(path: &str) -> (String, String) {
    let p = std::path::Path::new(path);
    let name = p
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_owned();
    let folder = p.parent().and_then(|d| d.to_str()).unwrap_or("").to_owned();
    (name, folder)
}

pub(crate) fn start_screen(app: &mut App, ui: &mut Ui) {
    egui::CentralPanel::default().show(ui, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("start")
            .auto_shrink([false, false])
            .show(ui, |ui| start_column(app, ui));
    });
    create_dialog(app, ui);
}

/// The picture of a recent book's tile, loaded once from the app's cache.
fn tile_texture(app: &mut App, ui: &Ui, path: &str) -> Option<egui::TextureHandle> {
    if let Some((_, t)) = app.start.textures.iter().find(|(p, _)| p == path) {
        return t.clone();
    }
    let tex = app
        .backend
        .load_tile_image(path)
        .and_then(|png| super::recent::png_texture(ui.ctx(), &format!("tile-{path}"), &png));
    app.start.textures.push((path.to_owned(), tex.clone()));
    tex
}

/// What the start screen shows for one recent book.
struct TileRow {
    path: String,
    tile: super::recent::TileCache,
    locked: bool,
    error: Option<String>,
}

fn start_column(app: &mut App, ui: &mut Ui) {
    ui.add_space(24.0);
    ui.vertical_centered(|ui| {
        ui.heading(RichText::new("MoneyKeep").size(28.0));
        if let Some((text, _)) = app.message.clone().filter(|_| !app.start.dialog) {
            widgets::error_text(ui, &text);
            if let Some(d) = app.message_details.clone() {
                egui::CollapsingHeader::new("Details")
                    .id_salt("start-details")
                    .show(ui, |ui| {
                        ui.label(d);
                    });
            }
        }
    });
    ui.add_space(16.0);
    let rows: Vec<TileRow> = app
        .config
        .recent
        .clone()
        .into_iter()
        .map(|r| {
            let protected = app.backend.is_protected_file(&r.path);
            let error = app
                .open_errors
                .iter()
                .find(|(p, _)| *p == r.path)
                .map(|(_, e)| e.clone())
                .or_else(|| {
                    protected
                        .is_none()
                        .then(|| "This book's file can't be found or read.".to_owned())
                });
            TileRow {
                tile: r
                    .tile
                    .clone()
                    .unwrap_or_else(|| super::recent::fallback_tile(&r.path)),
                locked: protected == Some(true),
                error,
                path: r.path,
            }
        })
        .collect();
    let mut open = None;
    let mut remove = None;
    let mut create = false;
    let count = rows.len() + 1;
    // Tiles are in the tab order left to right, then down; arrow keys move between
    // them by position (egui's directional focus).
    super::tiles::grid(ui, count, |ui, i| {
        let Some(row) = rows.get(i) else {
            let resp = super::tiles::create_tile(ui);
            if resp.clicked() {
                create = true;
            }
            return;
        };
        let image = if row.tile.icon == super::recent::TileIcon::Image {
            tile_texture(app, ui, &row.path)
        } else {
            None
        };
        let look = super::tiles::TileLook {
            tile: &row.tile,
            image: image.as_ref(),
            locked: row.locked,
            dimmed: row.error.is_some(),
        };
        let resp = super::tiles::book_tile(ui, &look, &format!("Open {}", row.tile.name), true);
        let mut tip = row.tile.name.clone();
        if !row.tile.description.is_empty() {
            tip.push('\n');
            tip.push_str(&row.tile.description);
        }
        tip.push('\n');
        tip.push_str(&row.path);
        if row.locked {
            tip.push_str("\nPassword protected");
        }
        if row.locked {
            widgets::a11y_note(ui, "Password protected");
        }
        let resp = resp.on_hover_text(tip);
        // The accessible description is the book's description, not the tooltip.
        let description = row.tile.description.clone();
        ui.ctx().accesskit_node_builder(resp.id, |n| {
            if description.is_empty() {
                n.clear_description();
            } else {
                n.set_description(description);
            }
        });
        if resp.clicked() {
            open = Some(row.path.clone());
        }
        resp.context_menu(|ui| {
            if ui.button("Open").clicked() {
                open = Some(row.path.clone());
                ui.close();
            }
            if ui.button("Remove from list").clicked() {
                remove = Some(row.path.clone());
                ui.close();
            }
        });
        if let Some(err) = &row.error {
            widgets::error_text(ui, err);
            if ui
                .button("Remove from list")
                .on_hover_text(format!("Remove {} from the list", row.tile.name))
                .clicked()
            {
                remove = Some(row.path.clone());
            }
        }
    });
    ui.add_space(8.0);
    ui.vertical_centered(|ui| {
        if ui.button("Open a book…").clicked() {
            app.emit(AppEvent::ChooseBookToOpen);
        }
    });
    if create {
        app.start.dialog = true;
        app.message = None;
    }
    if let Some(p) = open {
        app.open_book(&p);
    }
    if let Some(p) = remove {
        app.forget_recent(&p);
    }
}

/// The Create a new book dialog (revision 26): today's create form plus an
/// optional description.
fn create_dialog(app: &mut App, ui: &mut Ui) {
    if !app.start.dialog {
        return;
    }
    let mut close = false;
    let modal = egui::Modal::new(egui::Id::unique("create-book")).show(ui.ctx(), |ui| {
        ui.set_width(440.0);
        ui.heading("Create a new book");
        if let Some((text, true)) = app.message.clone() {
            widgets::error_text(ui, &text);
        }
        widgets::form_row(ui, "Book name", &mut app.start.name);
        widgets::form_row(ui, "Base currency", &mut app.start.currency);
        ui.horizontal(|ui| {
            let l = ui.label("Description (optional)");
            ui.add(
                egui::TextEdit::singleline(&mut app.start.description)
                    .char_limit(super::profile::MAX_DESCRIPTION)
                    .desired_width(240.0),
            )
            .labelled_by(l.id);
        });
        ui.checkbox(&mut app.start.protect, "Protect with a password");
        if app.start.protect {
            for (label, text) in [
                ("Password", &mut app.start.password),
                ("Confirm password", &mut app.start.confirm),
            ] {
                ui.horizontal(|ui| {
                    let l = ui.label(label);
                    ui.add(
                        egui::TextEdit::singleline(text)
                            .password(true)
                            .desired_width(220.0),
                    )
                    .labelled_by(l.id);
                });
            }
            ui.label(widgets::secondary(ui, super::security::PASSPHRASE_NOTE));
            let mut recovery = !app.start.no_recovery;
            ui.checkbox(&mut recovery, "Create a recovery key");
            app.start.no_recovery = !recovery;
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Create book…")).clicked() {
                let (name, currency) = (
                    app.start.name.trim().to_owned(),
                    app.start.currency.trim().to_uppercase(),
                );
                let problem = app
                    .start
                    .protect
                    .then(|| {
                        super::security::new_password_problem(
                            &app.start.password,
                            &app.start.confirm,
                        )
                    })
                    .flatten();
                if name.is_empty() {
                    app.message = Some(("Give the book a name.".into(), true));
                } else if let Some(p) = problem {
                    app.message = Some((p, true));
                } else {
                    app.message = None;
                    close = true;
                    app.emit(AppEvent::ChooseNewBookPath { name, currency });
                }
            }
            if ui.button("Cancel").clicked() {
                app.message = None;
                close = true;
            }
        });
    });
    if modal.should_close() {
        close = true;
    }
    if close {
        app.start.dialog = false;
    }
}

// ----- sidebar -----------------------------------------------------------------

/// Accounts with their display balances, cached per book generation.
type SidebarCache = (u64, bool, Vec<Value>, Vec<(String, String)>);

#[derive(Debug, Default)]
pub(crate) struct Sidebar {
    pub show_archived: bool,
    /// One entry per "include archived" setting (the sidebar and the Accounts view
    /// may ask for different ones in the same frame).
    cache: Vec<SidebarCache>,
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
pub(crate) fn accounts_with_balances(
    app: &mut App,
    archived: bool,
) -> (Vec<Value>, Vec<(String, String)>) {
    let generation = app.generation;
    app.sidebar.cache.retain(|(g, ..)| *g == generation);
    if let Some((_, _, list, bal)) = app.sidebar.cache.iter().find(|(_, a, ..)| *a == archived) {
        return (list.clone(), bal.clone());
    }
    let list = app
        .read(
            "account.list",
            json!({"include_archived": archived, "today": app.today()}),
        )
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let mut balances = Vec::new();
    for a in &list {
        let id = a.str("id").to_owned();
        // Placeholders show their children's total; others their own balance.
        let children = a.at("placeholder").as_bool() == Some(true);
        let shown = app
            .read(
                "account.balance",
                json!({"account": id, "include_children": children}),
            )
            .map(|b| first_amount(b.at("display"), a.str("commodity")))
            .unwrap_or_default();
        balances.push((id, shown));
    }
    app.sidebar
        .cache
        .push((generation, archived, list.clone(), balances.clone()));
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

/// An amount at the scale of its currency ("0" becomes "0.00" for USD).
pub(crate) fn at_scale(amount: &str, commodity: &str) -> String {
    match amount.parse::<mc_core::Decimal>() {
        Ok(v) => {
            mc_core::currency::format_amount(v, Some(mc_core::currency::minor_units(commodity)))
        }
        Err(_) => amount.to_owned(),
    }
}

/// Total of the given accounts' own display balances, at the currency's scale.
fn sum_of(accounts: &[&Value], balances: &[(String, String)]) -> String {
    let commodity = accounts
        .iter()
        .find(|a| a.at("placeholder").as_bool() != Some(true))
        .map_or("USD", |a| a.str("commodity"));
    let dp = mc_core::currency::minor_units(commodity);
    let mut t = mc_core::Decimal::ZERO;
    for a in accounts
        .iter()
        .filter(|a| a.at("placeholder").as_bool() != Some(true))
    {
        if let Some(v) = balances
            .iter()
            .find(|(id, _)| id == a.str("id"))
            .and_then(|(_, b)| b.parse::<mc_core::Decimal>().ok())
        {
            t = t.checked_add(v).unwrap_or(t);
        }
    }
    mc_core::currency::format_amount(t, Some(dp))
}

/// A group's accounts: its non-placeholder members, plus placeholder headings that
/// have a descendant in the group (in tree order).
fn group_members(list: &[Value], gi: usize) -> Vec<&Value> {
    members_where(list, |a| group_of(a) == gi)
}

/// Non-placeholder accounts matching `pred`, plus placeholder headings that have a
/// matching descendant (in tree order).
pub(crate) fn members_where(list: &[Value], pred: impl Fn(&Value) -> bool) -> Vec<&Value> {
    let in_group: Vec<&Value> = list
        .iter()
        .filter(|a| a.at("placeholder").as_bool() != Some(true) && pred(a))
        .collect();
    let is_ancestor = |p: &Value, a: &Value| {
        a.str("full_name")
            .starts_with(&format!("{}:", p.str("full_name")))
    };
    list.iter()
        .filter(|a| {
            if a.at("placeholder").as_bool() == Some(true) {
                in_group.iter().any(|m| is_ancestor(a, m))
            } else {
                pred(a)
            }
        })
        .collect()
}

fn account_line(app: &mut App, ui: &mut Ui, a: &Value, balances: &[(String, String)]) {
    let depth = a.at("depth").as_u64().unwrap_or(0);
    let id = a.str("id").to_owned();
    let bal = balances
        .iter()
        .find(|(i, _)| *i == id)
        .map_or("0.00".to_owned(), |(_, b)| b.clone());
    ui.horizontal(|ui| {
        ui.add_space(crate::layout::indent(depth, 12.0));
        let name = a.str("name");
        if a.at("placeholder").as_bool() == Some(true) {
            ui.label(RichText::new(name).strong());
        } else {
            let selected = matches!(&app.view, View::Register { account } if *account == id);
            let resp = ui
                .selectable_label(selected, name)
                .accessible_name(format!("Account {}", a.str("full_name")));
            if resp.clicked() {
                app.navigate(View::Register {
                    account: id.clone(),
                });
            }
        }
        widgets::amount(ui, &bal).on_hover_text(format!("{} balance", a.str("full_name")));
    });
}

/// What the account list shows: accounts, their display balances and whether a
/// brokerage account has a holding without a price.
#[derive(Debug, Default)]
pub(crate) struct SidebarData {
    pub list: Vec<Value>,
    pub balances: Vec<(String, String)>,
    pub unpriced: bool,
}

/// The accounts the list shows, with their balances.
pub(crate) fn sidebar_data(app: &mut App) -> SidebarData {
    let archived = app.sidebar.show_archived;
    let (mut list, mut balances) = accounts_with_balances(app, archived);
    // With investments on, brokerage accounts show their total market value (cash
    // plus holdings at latest prices) and security accounts are not listed.
    let mut unpriced = false;
    if let Some(h) = super::investments::sidebar_holdings(app) {
        list.retain(|a| a.str("subtype") != "security");
        for acc in h.list("accounts") {
            let id = acc.str("account");
            if let Some(slot) = balances.iter_mut().find(|(i, _)| i == id) {
                slot.1 = acc.str("total").to_owned();
            }
            unpriced |= acc.at("unpriced").as_bool() == Some(true);
        }
    }
    SidebarData {
        list,
        balances,
        unpriced,
    }
}

/// A group's heading ("Cash & bank  1,234.00"; Categories only its name), or `None`
/// when the group has no account to show.
pub(crate) fn group_title(data: &SidebarData, gi: usize) -> Option<String> {
    let group = GROUPS.get(gi)?;
    let members = group_members(&data.list, gi);
    if members
        .iter()
        .all(|a| a.at("placeholder").as_bool() == Some(true))
    {
        return None;
    }
    // The heading carries the total; Categories has none (income plus expenses
    // means nothing), only its Income and Expenses sub-totals.
    Some(if gi == GROUPS.len() - 1 {
        (*group).to_owned()
    } else if gi == 2 && data.unpriced {
        format!(
            "{group}  {}  (no price)",
            fmt::group(&sum_of(&members, &data.balances))
        )
    } else {
        format!("{group}  {}", fmt::group(&sum_of(&members, &data.balances)))
    })
}

/// A group's total as the heading shows it (`None` for Categories).
pub(crate) fn group_total(data: &SidebarData, gi: usize) -> Option<String> {
    (gi + 1 < GROUPS.len())
        .then(|| fmt::group(&sum_of(&group_members(&data.list, gi), &data.balances)))
}

/// The account list: every group (`only` = `None`, as the sidebar always showed
/// it) or one group, then "Show archived".
pub(crate) fn sidebar(app: &mut App, ui: &mut Ui, data: &SidebarData, only: Option<usize>) {
    let SidebarData { list, balances, .. } = data;
    egui::ScrollArea::vertical()
        .id_salt("account-list")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (gi, group) in GROUPS.iter().enumerate() {
                if only.is_some_and(|o| o != gi) {
                    continue;
                }
                let Some(title) = group_title(data, gi) else {
                    continue;
                };
                let members = group_members(list, gi);
                let categories = gi == GROUPS.len() - 1;
                egui::CollapsingHeader::new(RichText::new(title).strong())
                    .id_salt((group, only.is_some()))
                    .default_open(!categories || only.is_some())
                    .show(ui, |ui| {
                        if categories {
                            for (sub, ty) in [("Income", "income"), ("Expenses", "expense")] {
                                let part: Vec<&Value> = members
                                    .iter()
                                    .copied()
                                    .filter(|a| a.str("type") == ty)
                                    .collect();
                                if part.is_empty() {
                                    continue;
                                }
                                ui.label(
                                    RichText::new(format!(
                                        "{sub}  {}",
                                        fmt::group(&sum_of(&part, balances))
                                    ))
                                    .strong(),
                                );
                                for a in part {
                                    account_line(app, ui, a, balances);
                                }
                            }
                        } else {
                            for a in members {
                                account_line(app, ui, a, balances);
                            }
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
    let mut eq = tb.at("equation").clone();
    let assets: mc_core::Decimal = eq.str("assets").parse().unwrap_or_default();
    let liabilities: mc_core::Decimal = eq.str("liabilities").parse().unwrap_or_default();
    let net = assets.checked_sub(liabilities).unwrap_or_default();
    let dp = mc_core::currency::minor_units(eq.str("currency"));
    let mut net_text = mc_core::currency::format_amount(net, Some(dp));
    // With investments on, net worth counts securities at market value.
    if super::investments::enabled(app) {
        let today = app.today();
        if let Some(nw) = app.read(
            "report.net_worth",
            json!({"from": today, "to": today, "today": today}),
        ) {
            let first = |v: &Value| {
                v.as_array()
                    .and_then(|a| a.first())
                    .and_then(Value::as_str)
                    .unwrap_or("0.00")
                    .to_owned()
            };
            net_text = first(nw.at("net_worth"));
            if let Some(o) = eq.as_object_mut() {
                o.insert("assets".into(), json!(first(nw.at("assets").at("totals"))));
                o.insert(
                    "liabilities".into(),
                    json!(first(nw.at("liabilities").at("totals"))),
                );
            }
        }
    }
    ui.heading("Home");
    ui.label(
        RichText::new(format!(
            "Net worth {} {}",
            fmt::group(&net_text),
            eq.str("currency")
        ))
        .size(18.0),
    );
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
    // Scheduled transactions: overdue, and due in the next 7 days.
    let upcoming = super::scheduled::upcoming_rows(app);
    let today = app.today();
    let week = today
        .parse::<mc_core::Date>()
        .ok()
        .and_then(|d| d.add_days(7))
        .map(|d| d.to_string())
        .unwrap_or_default();
    let overdue = upcoming
        .iter()
        .filter(|o| o.str("when") == "overdue")
        .count();
    let soon = upcoming
        .iter()
        .filter(|o| o.str("when") != "overdue" && o.str("due") <= week.as_str())
        .count();
    if overdue > 0 {
        let s = if overdue == 1 { "" } else { "s" };
        items.push((
            format!("{overdue} scheduled transaction{s} overdue"),
            View::Scheduled,
        ));
    }
    if soon > 0 {
        items.push((format!("{soon} due in the next 7 days"), View::Scheduled));
    }
    // Bills (revision 15): overdue and due in the next 7 days.
    if super::sales::module_on(app, "bills") {
        if let Some(a) = app.read("bill.attention", json!({"today": today})) {
            let overdue = a.at("overdue").as_u64().unwrap_or(0);
            let soon = a.at("due_next_7_days").as_u64().unwrap_or(0);
            if overdue > 0 {
                let s = if overdue == 1 { "" } else { "s" };
                items.push((format!("{overdue} bill{s} overdue"), View::Purchases));
            }
            if soon > 0 {
                let s = if soon == 1 { "" } else { "s" };
                items.push((
                    format!("{soon} bill{s} due in the next 7 days"),
                    View::Purchases,
                ));
            }
        }
    }
    // Overspent restricted funds (revision 16).
    if super::sales::module_on(app, "funds") {
        if let Some(a) = app.read("fund.attention", json!({"today": today})) {
            for f in a.as_array().into_iter().flatten() {
                items.push((f.str("message").to_owned(), View::Accounts));
            }
        }
    }
    // Expenses (revision 28): phone expenses to review and receipts in the inbox.
    if super::sales::module_on(app, super::expenses::MODULE) {
        let phone = app
            .read("expense.list", json!({}))
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter(|e| e.str("source") == "phone" && matches!(e.str("status"), "draft" | "ready"))
            .count();
        if phone > 0 {
            let s = if phone == 1 { "" } else { "s" };
            items.push((
                format!("{phone} expense{s} from your phone to review"),
                View::Expenses,
            ));
        }
        let n = super::expenses::inbox(app).len();
        if n > 0 {
            let s = if n == 1 { "" } else { "s" };
            items.push((format!("{n} receipt{s} in the inbox"), View::Expenses));
        }
    }
    // Bank feeds (revision 17): staged feed batches and connections needing attention.
    let mut conn_items: Vec<String> = Vec::new();
    if super::connections::module_on(app) {
        if let Some(a) = app.read("connect.attention", json!({"today": today})) {
            for it in a.as_array().into_iter().flatten() {
                let msg = it.str("message").to_owned();
                if it.str("kind") == "batch" {
                    items.push((
                        msg,
                        View::Import {
                            batch: it.str("batch").to_owned(),
                        },
                    ));
                } else if matches!(it.str("kind"), "clearing" | "holdings") {
                    items.push((
                        msg,
                        View::Register {
                            account: it.str("account").to_owned(),
                        },
                    ));
                } else {
                    conn_items.push(msg.clone());
                    items.push((msg, View::Settings));
                }
            }
        }
    }
    let failures = app.schedule_failures.clone();
    if items.is_empty() && failures.is_empty() {
        ui.label("Nothing needs your attention.");
    }
    for f in &failures {
        widgets::error_text(ui, f);
    }
    for (label, view) in items {
        if ui.link(&label).clicked() {
            if label.contains(" fund is overspent by ") {
                app.accounts.tab = "fund".into();
            }
            if conn_items.contains(&label) {
                app.config.settings_section = "Connections".into();
            }
            if view == View::Expenses {
                app.expenses.tab = if label.ends_with("in the inbox") {
                    super::expenses::Tab::Inbox
                } else {
                    super::expenses::Tab::Expenses
                };
            }
            app.navigate(view);
        }
    }
    // Coming up: the next five occurrences.
    ui.add_space(12.0);
    ui.label(RichText::new("Coming up").strong());
    let coming = super::scheduled::coming_up(app);
    let next: Vec<&Value> = coming.iter().collect();
    if next.is_empty() {
        ui.label("Nothing scheduled.");
    }
    egui::Grid::new("coming-up")
        .num_columns(3)
        .spacing([16.0, 4.0])
        .show(ui, |ui| {
            for o in next {
                let payee = if o.str("payee").is_empty() {
                    o.str("name")
                } else {
                    o.str("payee")
                };
                ui.label(crate::fmt::date(o.str("due")));
                ui.label(payee);
                let amount = o.at("money").str("amount");
                ui.label(
                    RichText::new(fmt::group(if amount.is_empty() {
                        o.str("amount")
                    } else {
                        amount
                    }))
                    .monospace(),
                );
                ui.end_row();
            }
        });
}
