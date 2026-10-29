//! Dashboards (dashboards.md, app-desktop.md revision 31): the dashboard view with
//! its snap-to-grid blocks, Edit layout (drag, resize, keyboard and menu moves), the
//! Add block picker and block settings, and the Dashboards list in the rail's pane.
//! Layout rules live in `mc_core::dashboard`; this module only does screen geometry.
#![allow(clippy::float_arithmetic)]

use std::collections::{BTreeSet, HashMap};

use egui::{Id, Pos2, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use mc_core::Decimal;
use mc_core::dashboard::{self as grid, Cell, Step};
use serde_json::{Value, json};

use super::icons::{self, Icon};
use super::widgets::{self, Json};
use super::{App, View, charts};
use crate::fmt;

/// Name a label for assistive technology (labels carry their text as the value).
fn named(resp: egui::Response, name: String) -> egui::Response {
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &name));
    resp
}

/// The narrowest a grid column may be before blocks stack in one column.
const MIN_COLUMN: f32 = 60.0;
/// Space between blocks.
const GAP: f32 = 8.0;

/// One edit-layout session: the layout being edited and the one saved.
#[derive(Debug, Clone)]
struct Edit {
    dashboard: String,
    cells: Vec<(String, Cell)>,
    drag: Option<Drag>,
    resize: Option<Drag>,
}

/// A block being dragged (or resized): where the pointer took hold and the cell it
/// would land on.
#[derive(Debug, Clone)]
struct Drag {
    block: String,
    grab: egui::Vec2,
    target: Cell,
}

#[derive(Debug, Clone, PartialEq)]
enum Naming {
    New,
    Rename(String),
    Duplicate(String),
}

/// One shortcut button in the settings form.
#[derive(Debug, Clone, Default)]
struct ButtonForm {
    label: String,
    /// A chosen symbol; empty shows the default for the target.
    icon: String,
    kind: String,
    account: String,
    report: String,
    screen: String,
    dashboard: String,
    action: String,
}

/// The block settings form (new block or Settings…).
#[derive(Debug, Clone, Default)]
struct BlockForm {
    dashboard: String,
    block: Option<String>,
    kind: String,
    title: String,
    account: String,
    mode: String,
    n: String,
    amount: String,
    direction: String,
    days: String,
    include_children: bool,
    source: String,
    accounts: BTreeSet<String>,
    groups: BTreeSet<String>,
    chart: String,
    period: String,
    from: String,
    to: String,
    report: String,
    buttons: Vec<ButtonForm>,
    button_size: String,
    text: String,
    error: Option<String>,
}

#[derive(Debug, Default)]
pub(crate) struct DashState {
    list: Option<(u64, Vec<Value>)>,
    current: Option<(u64, String, Value)>,
    data: HashMap<(String, String), (String, Value)>,
    edit: Option<Edit>,
    /// The icon chosen in the Rename dialog.
    naming_icon: String,
    picker: Option<String>,
    form: Option<BlockForm>,
    naming: Option<(Naming, String, Option<String>)>,
    confirm_delete: Option<(String, String)>,
    error: Option<String>,
}

// ----- data -------------------------------------------------------------------------

/// The dashboards in list order (cached per book change).
pub(crate) fn list(app: &mut App) -> Vec<Value> {
    if let Some((g, l)) = &app.dash.list {
        if *g == app.generation {
            return l.clone();
        }
    }
    let l = app
        .backend
        .invoke("dashboard.list", json!({}))
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    app.dash.list = Some((app.generation, l.clone()));
    l
}

/// The dashboards' names, in order (the rail tab's tooltip).
pub(crate) fn names(app: &mut App) -> Vec<String> {
    list(app).iter().map(|d| d.str("name").to_owned()).collect()
}

fn startup_id(app: &mut App) -> String {
    list(app)
        .iter()
        .find(|d| d.at("startup").as_bool() == Some(true))
        .map_or_else(|| "home".to_owned(), |d| d.str("id").to_owned())
}

/// Open a dashboard: the startup one is the Home view.
pub(crate) fn open(app: &mut App, id: &str) {
    if id == startup_id(app) {
        app.navigate(View::Home);
    } else {
        app.navigate(View::Dashboard { id: id.to_owned() });
    }
}

/// The dashboard shown by the current view (`None` while no book is open).
fn current_id(app: &mut App) -> String {
    match app.view.clone() {
        View::Dashboard { id } => id,
        _ => startup_id(app),
    }
}

fn get(app: &mut App, id: &str) -> Option<Value> {
    if let Some((g, i, v)) = &app.dash.current {
        if *g == app.generation && i == id {
            return Some(v.clone());
        }
    }
    let v = app
        .backend
        .invoke("dashboard.get", json!({"dashboard": id}))
        .ok()?;
    app.dash.current = Some((app.generation, id.to_owned(), v.clone()));
    Some(v)
}

fn block_data(app: &mut App, dash: &str, block: &str) -> Value {
    let key = (dash.to_owned(), block.to_owned());
    let stamp = format!("{}|{}", app.generation, app.today());
    if let Some((s, v)) = app.dash.data.get(&key) {
        if *s == stamp {
            return v.clone();
        }
    }
    let v = match app.backend.invoke(
        "dashboard.block_data",
        json!({"dashboard": dash, "block": block, "today": app.today()}),
    ) {
        Ok(v) => v,
        Err(e) => json!({"status": "error", "message": e.display()}),
    };
    app.dash.data.insert(key, (stamp, v.clone()));
    v
}

fn cells_of(d: &Value) -> Vec<(String, Cell)> {
    d.list("blocks")
        .iter()
        .map(|b| {
            let n = |k: &str| {
                b.at(k)
                    .as_u64()
                    .and_then(|x| u32::try_from(x).ok())
                    .unwrap_or(0)
            };
            (
                b.str("id").to_owned(),
                Cell::new(n("x"), n("y"), n("w"), n("h")),
            )
        })
        .collect()
}

fn min_of(d: &Value, block: &str) -> (u32, u32) {
    d.list("blocks")
        .iter()
        .find(|b| b.str("id") == block)
        .map_or((grid::MIN_W, grid::MIN_H), |b| {
            grid::min_size(b.str("type"))
        })
}

/// Keep an edit session in step with the stored blocks: added blocks join at the
/// bottom, removed ones leave.
fn sync_edit(app: &mut App, d: &Value) {
    let id = d.str("id").to_owned();
    let Some(e) = app.dash.edit.as_mut().filter(|e| e.dashboard == id) else {
        return;
    };
    let stored = cells_of(d);
    e.cells.retain(|(b, _)| stored.iter().any(|(s, _)| s == b));
    let mut added = false;
    for (b, c) in stored {
        if !e.cells.iter().any(|(x, _)| *x == b) {
            let all: Vec<Cell> = e.cells.iter().map(|x| x.1).collect();
            let at = grid::append(&all, c.w, c.h);
            e.cells.push((b, at));
            added = true;
        }
    }
    if added {
        let all: Vec<Cell> = e.cells.iter().map(|x| x.1).collect();
        for (slot, c) in e.cells.iter_mut().zip(grid::compact(&all)) {
            slot.1 = c;
        }
    }
}

fn editing(app: &App, dash: &str) -> bool {
    app.dash.edit.as_ref().is_some_and(|e| e.dashboard == dash)
}

/// Apply a move or resize step to the edited layout.
fn step_block(app: &mut App, d: &Value, block: &str, s: Step) {
    let min = min_of(d, block);
    let Some(e) = app.dash.edit.as_mut() else {
        return;
    };
    let Some(i) = e.cells.iter().position(|(b, _)| b == block) else {
        return;
    };
    let all: Vec<Cell> = e.cells.iter().map(|x| x.1).collect();
    for (slot, c) in e.cells.iter_mut().zip(grid::step(&all, i, s, min)) {
        slot.1 = c;
    }
}

/// Done: save the edited layout as one `dashboard.move_blocks` (one undo step).
fn finish_edit(app: &mut App, d: &Value) {
    let Some(e) = app.dash.edit.take() else {
        return;
    };
    if e.cells == cells_of(d) {
        return;
    }
    let layout: Vec<Value> = e
        .cells
        .iter()
        .map(|(b, c)| json!({"block": b, "x": c.x, "y": c.y, "w": c.w, "h": c.h}))
        .collect();
    if let Err(err) = app.run(
        "dashboard.move_blocks",
        json!({"dashboard": e.dashboard, "layout": layout}),
    ) {
        app.dash.error = Some(err.display());
        app.dash.edit = Some(e);
    }
}

// ----- navigation targets ------------------------------------------------------------

/// Go where an attention item, a shortcut or a block points.
fn go(app: &mut App, ui: &Ui, t: &Value) {
    match (t.str("kind"), t.str("screen")) {
        ("account", _) => app.navigate(View::Register {
            account: t.str("account").to_owned(),
        }),
        ("dashboard", _) => {
            let id = t.str("dashboard").to_owned();
            open(app, &id);
        }
        ("report", _) => super::reports::open(
            app,
            t.str("report"),
            t.str("preset"),
            t.str("from"),
            t.str("to"),
        ),
        ("action", _) => action(app, ui, t),
        (_, "import") => app.navigate(View::Import {
            batch: t.str("batch").to_owned(),
        }),
        (_, "reconcile") => app.navigate(View::Reconcile {
            account: t.str("account").to_owned(),
        }),
        (_, "register") => app.navigate(View::Register {
            account: t.str("account").to_owned(),
        }),
        (_, "scheduled") => app.navigate(View::Scheduled),
        (_, "purchases") => app.navigate(View::Purchases),
        (_, "sales") => app.navigate(View::Sales),
        (_, "budget") => app.navigate(View::Budget),
        (_, "securities") => app.navigate(View::Securities),
        (_, "reports") => app.navigate(View::Reports),
        (_, "home") => app.navigate(View::Home),
        (_, "accounts") => {
            if t.str("tab") == "fund" {
                app.accounts.tab = "fund".into();
            }
            app.navigate(View::Accounts);
        }
        (_, "expenses") => {
            app.expenses.tab = if t.str("tab") == "inbox" {
                super::expenses::Tab::Inbox
            } else {
                super::expenses::Tab::Expenses
            };
            app.navigate(View::Expenses);
        }
        (_, "settings") => {
            if !t.str("section").is_empty() {
                app.config.settings_section = t.str("section").to_owned();
            }
            app.navigate(View::Settings);
        }
        _ => {}
    }
}

/// A shortcut's action: each opens its dialog or screen; nothing posts by itself.
fn action(app: &mut App, ui: &Ui, t: &Value) {
    let account = t.str("account").to_owned();
    match t.str("action") {
        "new_transaction" => {
            app.register.pending_new = true;
            app.navigate(View::Register { account });
        }
        "reconcile" => app.navigate(View::Reconcile { account }),
        "import_file" => app.emit(super::AppEvent::ChooseImportFile),
        "calculator" => {
            if !app.calc.open {
                app.toggle_calculator(ui.ctx());
            }
        }
        "new_expense" => {
            app.navigate(View::Expenses);
            super::expenses::open_new(app, Vec::new());
        }
        "collect_from_phone" => {
            app.config.settings_section = "Phone capture".to_owned();
            app.navigate(View::Settings);
        }
        _ => {}
    }
}

// ----- the view ----------------------------------------------------------------------

/// The dashboard view: `id` names it (`None`: the startup dashboard, the Home view).
pub(crate) fn view(app: &mut App, ui: &mut Ui, id: Option<String>) {
    let id = id.unwrap_or_else(|| startup_id(app));
    let Some(d) = get(app, &id).or_else(|| {
        let s = startup_id(app);
        get(app, &s)
    }) else {
        ui.heading("Home");
        return;
    };
    let id = d.str("id").to_owned();
    sync_edit(app, &d);
    header(app, ui, &d);
    if let Some(e) = app.dash.error.clone() {
        widgets::error_text(ui, &e);
    }
    ui.add_space(4.0);
    blocks(app, ui, &d, &id);
}

/// The header: the dashboard's icon and name on the left, the ⋯ menu at the far
/// right, and Done just left of it while editing (dashboards.md revision 3).
fn header(app: &mut App, ui: &mut Ui, d: &Value) {
    let id = d.str("id").to_owned();
    let edit = editing(app, &id);
    ui.horizontal(|ui| {
        if let Some(sym) = d.at("icon").as_str() {
            let side = ui.text_style_height(&egui::TextStyle::Heading);
            let (r, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
            super::tiles::paint_symbol(ui.painter(), r, sym, ui.visuals().text_color());
        }
        ui.heading(d.str("name"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let menu = more_button(ui, "Dashboard menu");
            egui::Popup::menu(&menu).show(|ui| {
                if !edit && ui.button("Edit layout").clicked() {
                    start_edit(app, d);
                    ui.close();
                }
                if ui.button("+ Add block").clicked() {
                    app.dash.picker = Some(id.clone());
                    ui.close();
                }
                ui.separator();
                dashboard_menu(
                    app,
                    ui,
                    d.str("id"),
                    d.str("name"),
                    d.at("home").as_bool() == Some(true),
                    false,
                );
            });
            if edit && ui.add(crate::theme::primary("Done")).clicked() {
                finish_edit(app, d);
            }
        });
    });
    if edit {
        ui.label(widgets::secondary(
            ui,
            "Drag a block by its title bar, or focus it and use the arrow keys (Shift to resize).",
        ));
    }
}

fn start_edit(app: &mut App, d: &Value) {
    app.dash.error = None;
    app.dash.edit = Some(Edit {
        dashboard: d.str("id").to_owned(),
        cells: cells_of(d),
        drag: None,
        resize: None,
    });
}

/// The items of a dashboard's menu (its header, or its line in the list).
fn dashboard_menu(app: &mut App, ui: &mut Ui, id: &str, name: &str, home: bool, in_list: bool) {
    if in_list && ui.button("Open").clicked() {
        open(app, id);
        ui.close();
    }
    if ui.button("Rename…").clicked() {
        app.dash.naming_icon = list(app)
            .iter()
            .find(|d| d.str("id") == id)
            .and_then(|d| d.at("icon").as_str().map(str::to_owned))
            .unwrap_or_default();
        app.dash.naming = Some((Naming::Rename(id.to_owned()), name.to_owned(), None));
        ui.close();
    }
    if ui.button("Duplicate…").clicked() {
        app.dash.naming = Some((
            Naming::Duplicate(id.to_owned()),
            format!("{name} copy"),
            None,
        ));
        ui.close();
    }
    if ui.button("Set as startup").clicked() {
        if let Err(e) = app.run("dashboard.set_startup", json!({"dashboard": id})) {
            app.dash.error = Some(e.display());
        }
        ui.close();
    }
    if in_list {
        for (label, delta) in [("Move up", -1i64), ("Move down", 1)] {
            if ui.button(label).clicked() {
                reorder(app, id, delta);
                ui.close();
            }
        }
    }
    if home && ui.button("Reset to standard").clicked() {
        if let Err(e) = app.run("dashboard.reset_home", json!({})) {
            app.dash.error = Some(e.display());
        }
        ui.close();
    }
    if !home && ui.button("Delete…").clicked() {
        app.dash.confirm_delete = Some((id.to_owned(), name.to_owned()));
        ui.close();
    }
}

fn reorder(app: &mut App, id: &str, delta: i64) {
    let mut ids: Vec<String> = list(app).iter().map(|d| d.str("id").to_owned()).collect();
    let Some(i) = ids.iter().position(|x| x == id) else {
        return;
    };
    let j = if delta < 0 {
        i.checked_sub(1)
    } else {
        Some(i + 1).filter(|j| *j < ids.len())
    };
    let Some(j) = j else {
        return;
    };
    ids.swap(i, j);
    if let Err(e) = app.run("dashboard.reorder", json!({"ids": ids})) {
        app.dash.error = Some(e.display());
    }
}

/// A small button showing three dots (a menu), named `name`.
fn more_button(ui: &mut Ui, name: &str) -> egui::Response {
    let side = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let visuals = ui.visuals();
    if resp.hovered() || resp.has_focus() {
        ui.painter()
            .rect_filled(rect, 3.0, visuals.widgets.hovered.weak_bg_fill);
    }
    icons::paint(
        ui.painter(),
        rect.shrink(3.0),
        Icon::More,
        visuals.text_color(),
    );
    resp.on_hover_text("More")
}

/// Row height of the grid: about four text lines.
fn row_height(ui: &Ui) -> f32 {
    4.0 * ui.text_style_height(&egui::TextStyle::Body) + 16.0
}

/// The screen rectangle of a cell.
fn cell_rect(origin: Pos2, col: f32, row: f32, c: Cell) -> Rect {
    let x = origin.x + c.x as f32 * (col + GAP);
    let y = origin.y + c.y as f32 * (row + GAP);
    let w = c.w as f32 * col + (c.w.saturating_sub(1)) as f32 * GAP;
    let h = c.h as f32 * row + (c.h.saturating_sub(1)) as f32 * GAP;
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

/// The cell under a block's top-left corner at `p` (snapped, inside the grid).
fn snap(origin: Pos2, col: f32, row: f32, p: Pos2, w: u32, h: u32) -> Cell {
    let fx = ((p.x - origin.x) / (col + GAP)).round().max(0.0);
    let fy = ((p.y - origin.y) / (row + GAP)).round().max(0.0);
    let x = (fx as u32).min(grid::COLUMNS.saturating_sub(w));
    let y = (fy as u32).min(grid::MAX_Y);
    Cell::new(x, y, w, h)
}

fn blocks(app: &mut App, ui: &mut Ui, d: &Value, id: &str) {
    let edit = editing(app, id);
    let stored = cells_of(d);
    let mut cells: Vec<(String, Cell)> = match &app.dash.edit {
        Some(e) if edit => e.cells.clone(),
        _ => stored,
    };
    let narrow = ui.available_width() < grid::COLUMNS as f32 * MIN_COLUMN;
    let row = row_height(ui);
    // While dragging or resizing, the others make room where the block would land.
    let moving = app
        .dash
        .edit
        .as_ref()
        .and_then(|e| e.drag.clone().or_else(|| e.resize.clone()));
    if let (Some(m), true) = (&moving, edit) {
        if let Some(i) = cells.iter().position(|(b, _)| *b == m.block) {
            let all: Vec<Cell> = cells.iter().map(|x| x.1).collect();
            for (slot, c) in cells.iter_mut().zip(grid::drop_at(&all, i, m.target)) {
                slot.1 = c;
            }
        }
    }
    if d.list("blocks").is_empty() {
        ui.label(widgets::secondary(
            ui,
            "This dashboard has no blocks yet. Add one with + Add block in the dashboard menu.",
        ));
    }
    egui::ScrollArea::vertical()
        .id_salt(("dashboard-area", id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let width = ui.available_width();
            let origin = ui.cursor().min;
            let col = ((width - GAP * (grid::COLUMNS - 1) as f32) / grid::COLUMNS as f32).max(1.0);
            // Narrow windows: one column in reading order, the saved layout unchanged.
            let mut rects: Vec<(String, Rect)> = Vec::new();
            if narrow {
                let only: Vec<Cell> = cells.iter().map(|x| x.1).collect();
                let mut y = origin.y;
                for i in grid::reading_order(&only) {
                    if let Some((b, c)) = cells.get(i) {
                        let h = c.h as f32 * row + c.h.saturating_sub(1) as f32 * GAP;
                        rects.push((
                            b.clone(),
                            Rect::from_min_size(pos2(origin.x, y), vec2(width, h)),
                        ));
                        y += h + GAP;
                    }
                }
            } else {
                for (b, c) in &cells {
                    rects.push((b.clone(), cell_rect(origin, col, row, *c)));
                }
            }
            let bottom = rects
                .iter()
                .map(|(_, r)| r.bottom())
                .fold(origin.y, f32::max);
            ui.allocate_rect(
                Rect::from_min_max(origin, pos2(origin.x + width, bottom + GAP)),
                Sense::hover(),
            );
            for (b, rect) in rects {
                let Some(block) = d.list("blocks").iter().find(|x| x.str("id") == b).cloned()
                else {
                    continue;
                };
                let dragged = moving.as_ref().is_some_and(|m| m.block == b) && edit;
                let mut shown = rect;
                if dragged {
                    // The block follows the pointer; a dashed outline marks where it lands.
                    if let (Some(p), Some(m)) = (ui.ctx().pointer_interact_pos(), &moving) {
                        if app.dash.edit.as_ref().is_some_and(|e| e.drag.is_some()) {
                            shown = Rect::from_min_size(p - m.grab, rect.size());
                        } else {
                            shown =
                                Rect::from_min_max(rect.min, p.max(rect.min + vec2(20.0, 20.0)));
                        }
                    }
                    let stroke = ui.visuals().selection.stroke;
                    for side in [
                        [rect.left_top(), rect.right_top()],
                        [rect.right_top(), rect.right_bottom()],
                        [rect.right_bottom(), rect.left_bottom()],
                        [rect.left_bottom(), rect.left_top()],
                    ] {
                        ui.painter()
                            .extend(egui::Shape::dashed_line(&side, stroke, 6.0, 4.0));
                    }
                }
                block_frame(
                    app,
                    ui,
                    d,
                    &block,
                    shown,
                    BlockGeom {
                        origin,
                        col,
                        row,
                        narrow,
                        edit,
                    },
                );
            }
        });
}

#[derive(Debug, Clone, Copy)]
struct BlockGeom {
    origin: Pos2,
    col: f32,
    row: f32,
    narrow: bool,
    edit: bool,
}

/// One block: title bar (drag handle in edit mode), ⋯ menu, body, resize handle.
fn block_frame(app: &mut App, ui: &mut Ui, d: &Value, b: &Value, rect: Rect, g: BlockGeom) {
    let dash = d.str("id").to_owned();
    let bid = b.str("id").to_owned();
    let title = b.str("display_title").to_owned();
    let visuals = ui.visuals().clone();
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 6.0, visuals.extreme_bg_color);
    painter.rect_stroke(
        rect,
        6.0,
        visuals.widgets.noninteractive.bg_stroke,
        egui::StrokeKind::Inside,
    );
    let line = ui.text_style_height(&egui::TextStyle::Body) + 10.0;
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), line));
    let data = block_data(app, &dash, &bid);
    // The title bar: in edit mode the whole bar is a drag handle that can take focus.
    if g.edit {
        let resp = ui.interact(
            bar,
            Id::unique(("block-handle", &dash, &bid)),
            Sense::click_and_drag(),
        );
        let name = format!("Block {title}");
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        let hover = resp.hovered() || resp.dragged();
        painter.rect_filled(
            bar.shrink(1.0),
            5.0,
            if hover {
                visuals.widgets.hovered.weak_bg_fill
            } else {
                visuals.faint_bg_color
            },
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if resp.has_focus() {
            painter.rect_stroke(
                rect,
                6.0,
                visuals.selection.stroke,
                egui::StrokeKind::Outside,
            );
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    resp.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                );
            });
            keys(app, ui, d, &bid);
        }
        if resp.clicked() {
            resp.request_focus();
        }
        drag(app, ui, &resp, &bid, rect, g);
    }
    let mut title_clicked = false;
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(bar.shrink2(vec2(8.0, 4.0))),
        |ui| {
            ui.horizontal(|ui| {
                let clickable = !g.edit && opens_something(b, &data);
                let text = RichText::new(&title).strong();
                if clickable {
                    let r = ui.add(egui::Label::new(text).sense(Sense::click()).truncate());
                    if r.clicked() {
                        title_clicked = true;
                    }
                    r.on_hover_cursor(egui::CursorIcon::PointingHand);
                } else {
                    ui.add(egui::Label::new(text).truncate());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let menu = more_button(ui, &format!("Menu for {title}"));
                    egui::Popup::menu(&menu).show(|ui| block_menu(app, ui, d, b, g.edit));
                    if b.str("type") == "account_transactions" && data.str("status") == "ok" {
                        let bal = fmt::group(data.str("balance"));
                        let name = format!("{} balance {bal}", data.at("account").str("name"));
                        named(widgets::amount(ui, &bal), name);
                    }
                });
            });
        },
    );
    if title_clicked {
        open_block(app, b, &data);
    }
    // The body.
    let body = Rect::from_min_max(
        pos2(rect.left() + 8.0, bar.bottom() + 2.0),
        rect.max - vec2(8.0, 6.0),
    );
    if body.height() > 4.0 {
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            ui.set_clip_rect(body.intersect(ui.clip_rect()));
            egui::ScrollArea::vertical()
                .id_salt(("block-body", &dash, &bid))
                .max_height(body.height())
                .auto_shrink([false, false])
                .show(ui, |ui| body_ui(app, ui, b, &data, body.height()));
        });
    }
    // The resize handle (edit mode, wide layout).
    if g.edit && !g.narrow {
        let handle = Rect::from_min_max(rect.max - vec2(14.0, 14.0), rect.max);
        let resp = ui.interact(
            handle,
            Id::unique(("block-resize", &dash, &bid)),
            Sense::drag(),
        );
        let name = format!("Resize {title}");
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        let stroke = Stroke::new(1.5, visuals.text_color());
        for k in [4.0, 8.0, 12.0] {
            painter.line_segment(
                [
                    pos2(handle.right() - k, handle.bottom() - 2.0),
                    pos2(handle.right() - 2.0, handle.bottom() - k),
                ],
                stroke,
            );
        }
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
        }
        resize(app, ui, &resp, &bid, rect, g);
    }
}

fn drag(app: &mut App, ui: &Ui, resp: &egui::Response, bid: &str, rect: Rect, g: BlockGeom) {
    if g.narrow {
        return;
    }
    let Some(e) = app.dash.edit.as_mut() else {
        return;
    };
    let Some(cur) = e.cells.iter().find(|(b, _)| b == bid).map(|x| x.1) else {
        return;
    };
    let pointer = ui.ctx().pointer_interact_pos();
    if resp.drag_started() {
        if let Some(p) = pointer {
            e.drag = Some(Drag {
                block: bid.to_owned(),
                grab: p - rect.min,
                target: cur,
            });
        }
    }
    if let (Some(dr), Some(p)) = (e.drag.as_mut().filter(|d| d.block == bid), pointer) {
        if resp.dragged() || resp.drag_stopped() {
            dr.target = snap(g.origin, g.col, g.row, p - dr.grab, cur.w, cur.h);
        }
    }
    if resp.drag_stopped() {
        if let Some(dr) = e.drag.take().filter(|d| d.block == bid) {
            if let Some(i) = e.cells.iter().position(|(b, _)| b == bid) {
                let all: Vec<Cell> = e.cells.iter().map(|x| x.1).collect();
                for (slot, c) in e.cells.iter_mut().zip(grid::drop_at(&all, i, dr.target)) {
                    slot.1 = c;
                }
            }
        }
    }
}

fn resize(app: &mut App, ui: &Ui, resp: &egui::Response, bid: &str, rect: Rect, g: BlockGeom) {
    let Some(e) = app.dash.edit.as_mut() else {
        return;
    };
    let Some(cur) = e.cells.iter().find(|(b, _)| b == bid).map(|x| x.1) else {
        return;
    };
    let pointer = ui.ctx().pointer_interact_pos();
    if resp.drag_started() {
        e.resize = Some(Drag {
            block: bid.to_owned(),
            grab: egui::Vec2::ZERO,
            target: cur,
        });
    }
    if let (Some(r), Some(p)) = (e.resize.as_mut().filter(|d| d.block == bid), pointer) {
        let w = ((p.x - rect.left() + GAP) / (g.col + GAP)).round().max(1.0) as u32;
        let h = ((p.y - rect.top() + GAP) / (g.row + GAP)).round().max(1.0) as u32;
        r.target = Cell::new(cur.x, cur.y, w, h);
    }
    if resp.drag_stopped() {
        if let Some(r) = e.resize.take().filter(|d| d.block == bid) {
            if let Some(i) = e.cells.iter().position(|(b, _)| b == bid) {
                let all: Vec<Cell> = e.cells.iter().map(|x| x.1).collect();
                // Sizes respect the type's minimum.
                let (min_w, min_h) = app
                    .dash
                    .current
                    .as_ref()
                    .map_or((grid::MIN_W, grid::MIN_H), |(_, _, d)| min_of(d, bid));
                let t = Cell::new(
                    r.target.x,
                    r.target.y,
                    r.target
                        .w
                        .max(min_w)
                        .min(grid::COLUMNS - r.target.x.min(grid::COLUMNS - 1)),
                    r.target.h.max(min_h),
                );
                for (slot, c) in e.cells.iter_mut().zip(grid::drop_at(&all, i, t)) {
                    slot.1 = c;
                }
            }
        }
    }
}

/// Arrow keys move the focused block; Shift+arrows resize it.
fn keys(app: &mut App, ui: &Ui, d: &Value, bid: &str) {
    let steps = [
        (egui::Key::ArrowUp, Step::Up, Step::Shorter),
        (egui::Key::ArrowDown, Step::Down, Step::Taller),
        (egui::Key::ArrowLeft, Step::Left, Step::Narrower),
        (egui::Key::ArrowRight, Step::Right, Step::Wider),
    ];
    for (key, plain, shifted) in steps {
        // Shift first: a plain key match ignores Shift.
        let (s, p) = ui.input_mut(|i| {
            let s = i.consume_key(egui::Modifiers::SHIFT, key);
            (s, !s && i.consume_key(egui::Modifiers::NONE, key))
        });
        if p {
            step_block(app, d, bid, plain);
        }
        if s {
            step_block(app, d, bid, shifted);
        }
    }
}

fn block_menu(app: &mut App, ui: &mut Ui, d: &Value, b: &Value, edit: bool) {
    let dash = d.str("id").to_owned();
    let bid = b.str("id").to_owned();
    if ui.button("Settings…").clicked() {
        app.dash.form = Some(form_for(app, &dash, b));
        ui.close();
    }
    if ui.button("Refresh").clicked() {
        app.dash.data.remove(&(dash.clone(), bid.clone()));
        ui.close();
    }
    if ui.button("Duplicate").clicked() {
        let mut args =
            json!({"dashboard": dash, "type": b.str("type"), "settings": b.at("settings")});
        if let Some(t) = b.at("title").as_str() {
            widgets::set(&mut args, "title", json!(t));
        }
        if let Err(e) = app.run("dashboard.add_block", args) {
            app.dash.error = Some(e.display());
        }
        ui.close();
    }
    if ui.button("Remove").clicked() {
        if let Err(e) = app.run(
            "dashboard.remove_block",
            json!({"dashboard": dash, "block": bid}),
        ) {
            app.dash.error = Some(e.display());
        }
        ui.close();
    }
    if edit {
        ui.separator();
        for (label, s) in [
            ("Move up", Step::Up),
            ("Move down", Step::Down),
            ("Move left", Step::Left),
            ("Move right", Step::Right),
            ("Wider", Step::Wider),
            ("Narrower", Step::Narrower),
            ("Taller", Step::Taller),
            ("Shorter", Step::Shorter),
        ] {
            if ui.button(label).clicked() {
                step_block(app, d, &bid, s);
            }
        }
    }
}

/// Whether clicking the block's title goes somewhere.
fn opens_something(b: &Value, data: &Value) -> bool {
    matches!(
        b.str("type"),
        "account_transactions" | "net_worth" | "report_summary" | "chart"
    ) && data.str("status") == "ok"
}

fn open_block(app: &mut App, b: &Value, data: &Value) {
    if b.str("type") == "account_transactions" {
        let account = data.at("account").str("id").to_owned();
        app.navigate(View::Register { account });
        return;
    }
    let o = data.at("open");
    if !o.str("register").is_empty() {
        let account = o.str("register").to_owned();
        app.navigate(View::Register { account });
    } else if o.str("screen") == "budget" {
        app.navigate(View::Budget);
    } else if !o.str("report").is_empty() {
        super::reports::open(
            app,
            o.str("report"),
            o.str("preset"),
            o.str("from"),
            o.str("to"),
        );
    }
}

/// The text with "→" written as ">" when the interface font lacks the arrow.
fn with_glyphs(ui: &Ui, text: &str) -> String {
    let font = egui::TextStyle::Body.resolve(ui.style());
    if ui.ctx().fonts_mut(|f| f.has_glyph(&font, '→')) {
        text.to_owned()
    } else {
        text.replace('→', ">")
    }
}

fn dec(s: &str) -> Decimal {
    s.parse().unwrap_or_default()
}

fn to_f(d: Decimal) -> f32 {
    d.to_string().parse().unwrap_or(0.0)
}

fn body_ui(app: &mut App, ui: &mut Ui, b: &Value, data: &Value, height: f32) {
    if data.str("status") != "ok" {
        let message = with_glyphs(ui, data.str("message"));
        ui.label(widgets::secondary(ui, message));
        return;
    }
    match b.str("type") {
        "account_transactions" => account_rows(app, ui, data),
        "scheduled" => scheduled_rows(app, ui, data),
        "balances" => balances(app, ui, data),
        "net_worth" => net_worth(ui, data),
        "chart" => chart(ui, data, height),
        "report_summary" => summary(ui, data),
        "shortcuts" => shortcuts(app, ui, data),
        "attention" => attention(app, ui, data),
        "bills_due" => bills(app, ui, data),
        "note" => {
            ui.add(egui::Label::new(data.str("text")).wrap());
        }
        _ => {
            ui.label(widgets::secondary(
                ui,
                "This block needs a newer MoneyKeep",
            ));
        }
    }
}

/// A clickable full-width row named `name`; returns whether it was clicked.
fn row_button(ui: &mut Ui, name: &str, cells: &[(String, egui::Align, bool)]) -> bool {
    let h = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    if resp.hovered() || resp.has_focus() {
        ui.painter()
            .rect_filled(rect, 2.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let n = cells.len().max(1) as f32;
    let font = egui::TextStyle::Body.resolve(ui.style());
    let w = rect.width() / n;
    for (k, (text, align, mono)) in cells.iter().enumerate() {
        let cell = Rect::from_min_size(
            pos2(rect.left() + k as f32 * w, rect.top()),
            vec2(w - 4.0, h),
        );
        let font = if *mono {
            egui::TextStyle::Monospace.resolve(ui.style())
        } else {
            font.clone()
        };
        let color = if text.starts_with("Overdue") {
            crate::theme::decrease_color(ui.visuals().dark_mode)
        } else {
            ui.visuals().text_color()
        };
        let galley = ui.painter().layout(text.clone(), font, color, cell.width());
        let galley = if galley.size().x > cell.width() {
            ui.painter().layout_no_wrap(
                text.chars().take(12).collect::<String>() + "…",
                egui::TextStyle::Body.resolve(ui.style()),
                color,
            )
        } else {
            galley
        };
        let x = match align {
            egui::Align::Max => cell.right() - galley.size().x,
            _ => cell.left(),
        };
        ui.painter_at(cell).galley(
            pos2(x, cell.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
    }
    resp.clicked()
}

fn account_rows(app: &mut App, ui: &mut Ui, data: &Value) {
    let rows = data.list("rows").to_vec();
    if rows.is_empty() {
        ui.label(widgets::secondary(ui, "No transactions to show."));
        return;
    }
    let wide = ui.available_width() > 420.0;
    let account = data.at("account").str("id").to_owned();
    for r in rows {
        let date = fmt::date(r.str("date"));
        let payee = r.str("payee").to_owned();
        let amount = fmt::group(r.str("amount"));
        let mut cells = vec![
            (date.clone(), egui::Align::Min, false),
            (payee.clone(), egui::Align::Min, false),
        ];
        if wide {
            cells.push((r.str("category").to_owned(), egui::Align::Min, false));
        }
        cells.push((amount.clone(), egui::Align::Max, true));
        if row_button(ui, &format!("{date} {payee} {amount}"), &cells) {
            app.register.pending_select = Some(r.str("txn").to_owned());
            app.navigate(View::Register {
                account: account.clone(),
            });
        }
    }
}

fn scheduled_rows(app: &mut App, ui: &mut Ui, data: &Value) {
    let rows = data.list("rows").to_vec();
    if rows.is_empty() {
        ui.label("Nothing scheduled.");
        return;
    }
    for o in rows {
        let due = fmt::date(o.str("due"));
        let payee = o.str("shown_payee").to_owned();
        let amount = fmt::group(o.str("shown_amount"));
        let overdue = o.at("overdue").as_bool() == Some(true);
        ui.horizontal(|ui| {
            let enter = ui
                .small_button("Enter")
                .accessible_name(format!("Enter {payee} due {due}"));
            let when = if overdue {
                format!("Overdue {due}")
            } else {
                due.clone()
            };
            let cells = vec![
                (when, egui::Align::Min, false),
                (payee.clone(), egui::Align::Min, false),
                (o.str("shown_account").to_owned(), egui::Align::Min, false),
                (amount.clone(), egui::Align::Max, true),
            ];
            let label = format!(
                "Scheduled {payee} due {due}, {amount}{}",
                if overdue { ", overdue" } else { "" }
            );
            if row_button(ui, &label, &cells) {
                super::scheduled::edit(app, o.str("schedule"));
            }
            if enter.clicked() {
                super::scheduled::enter(app, &o);
            }
        });
    }
}

fn balances(app: &mut App, ui: &mut Ui, data: &Value) {
    let line = |app: &mut App, ui: &mut Ui, a: &Value| {
        ui.horizontal(|ui| {
            let name = a.str("name");
            let full = a.str("full_name").to_owned();
            let r = ui
                .add(egui::Label::new(RichText::new(name).underline()).sense(Sense::click()))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{full} register"))
            });
            if r.clicked() {
                app.navigate(View::Register {
                    account: a.str("id").to_owned(),
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let bal = fmt::group(a.str("balance"));
                named(widgets::amount(ui, &bal), format!("{full} balance {bal}"));
            });
        });
    };
    for a in data.list("accounts").to_vec() {
        line(app, ui, &a);
    }
    for g in data.list("groups").to_vec() {
        let name = g.str("name").to_owned();
        ui.horizontal(|ui| {
            named(
                ui.label(RichText::new(&name).strong()),
                format!("{name} group"),
            );
            if let Some(t) = g.at("total").as_str() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let t = fmt::group(t);
                    named(
                        ui.label(RichText::new(&t).strong().monospace()),
                        format!("{name} balance {t}"),
                    );
                });
            }
        });
        for a in g.list("accounts").to_vec() {
            line(app, ui, &a);
        }
    }
    if data.at("missing").as_u64().unwrap_or(0) > 0 {
        ui.label(widgets::secondary(
            ui,
            "Some chosen accounts no longer exist.",
        ));
    }
}

fn net_worth(ui: &mut Ui, data: &Value) {
    let cur = data.str("currency");
    ui.label(
        RichText::new(format!(
            "Net worth {} {cur}",
            fmt::group(data.str("net_worth"))
        ))
        .size(18.0),
    );
    ui.label(format!(
        "Assets {}  ·  Liabilities {}",
        fmt::group(data.str("assets")),
        fmt::group(data.str("liabilities"))
    ));
    let change = data.str("change");
    let sign = if fmt::is_negative(change) || fmt::is_zero(change) {
        ""
    } else {
        "+"
    };
    ui.label(widgets::secondary(
        ui,
        format!("Change this month {sign}{}", fmt::group(change)),
    ));
    let values: Vec<Decimal> = data
        .list("sparkline")
        .iter()
        .map(|v| dec(v.as_str().unwrap_or("0")))
        .collect();
    if values.len() > 1 {
        let h = (ui.available_height() - 4.0).clamp(16.0, 60.0);
        let (rect, resp) =
            ui.allocate_exact_size(vec2(ui.available_width().min(240.0), h), Sense::hover());
        let desc = format!(
            "Net worth, last 12 months: {}",
            values
                .iter()
                .map(|v| fmt::group(&v.to_string()))
                .collect::<Vec<_>>()
                .join(", ")
        );
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &desc));
        let lo = values.iter().map(|v| to_f(*v)).fold(f32::MAX, f32::min);
        let hi = values.iter().map(|v| to_f(*v)).fold(f32::MIN, f32::max);
        let span = (hi - lo).max(1.0);
        let n = (values.len() - 1) as f32;
        let pts: Vec<Pos2> = values
            .iter()
            .enumerate()
            .map(|(i, v)| {
                pos2(
                    rect.left() + rect.width() * i as f32 / n,
                    rect.bottom() - (to_f(*v) - lo) / span * rect.height(),
                )
            })
            .collect();
        let accent = crate::theme::accent(ui.visuals().dark_mode);
        ui.painter()
            .add(egui::Shape::line(pts, Stroke::new(2.0, accent)));
    }
}

fn chart(ui: &mut Ui, data: &Value, height: f32) {
    let h = (height - 12.0).max(80.0);
    let strs = |v: &Value| -> Vec<Decimal> {
        v.as_array()
            .map(|a| a.iter().map(|x| dec(x.as_str().unwrap_or("0"))).collect())
            .unwrap_or_default()
    };
    let labels: Vec<String> = data
        .list("labels")
        .iter()
        .map(|l| {
            let s = l.as_str().unwrap_or_default();
            if s.len() == 10 {
                fmt::date(s)
            } else {
                s.to_owned()
            }
        })
        .collect();
    let series = data.list("series");
    match data.str("chart") {
        "hbars" => {
            let items: Vec<(String, Decimal)> = data
                .list("items")
                .iter()
                .map(|i| (i.str("label").to_owned(), dec(i.str("amount"))))
                .collect();
            if items.is_empty() {
                ui.label(widgets::secondary(ui, "Nothing spent in this period."));
                return;
            }
            let desc = format!(
                "Spending chart: {}",
                items
                    .iter()
                    .map(|(n, v)| format!("{n} {}", fmt::group(&v.to_string())))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            charts::hbars(ui, &items, &desc);
        }
        "paired" => {
            let get = |k: usize| {
                series
                    .get(k)
                    .map(|s| strs(s.at("values")))
                    .unwrap_or_default()
            };
            let name = |k: usize| {
                series
                    .get(k)
                    .map(|s| s.str("name").to_owned())
                    .unwrap_or_default()
            };
            let (a, b, c) = (get(0), get(1), get(2));
            let (na, nb, nc) = (name(0), name(1), name(2));
            let desc = format!(
                "Chart: {}",
                labels
                    .iter()
                    .enumerate()
                    .map(|(i, l)| format!(
                        "{l} {na} {} {nb} {}",
                        fmt::group(&a.get(i).copied().unwrap_or_default().to_string()),
                        fmt::group(&b.get(i).copied().unwrap_or_default().to_string())
                    ))
                    .collect::<Vec<_>>()
                    .join("; ")
            );
            charts::paired_sized(ui, h, &labels, [(&na, &a), (&nb, &b), (&nc, &c)], &desc);
        }
        _ => {
            let lines: Vec<(String, Vec<Decimal>)> = series
                .iter()
                .map(|s| (s.str("name").to_owned(), strs(s.at("values"))))
                .collect();
            let refs: Vec<(&str, Vec<Decimal>)> =
                lines.iter().map(|(n, v)| (n.as_str(), v.clone())).collect();
            let desc = format!(
                "Chart: {}",
                lines
                    .iter()
                    .map(|(n, v)| format!(
                        "{n} ending at {}",
                        fmt::group(&v.last().copied().unwrap_or_default().to_string())
                    ))
                    .collect::<Vec<_>>()
                    .join("; ")
            );
            charts::lines_sized(ui, h, &labels, &refs, &desc);
        }
    }
}

fn summary(ui: &mut Ui, data: &Value) {
    let label = data.str("label");
    let figure = fmt::group(data.str("figure"));
    named(
        ui.label(RichText::new(&figure).size(20.0).monospace()),
        format!("{label} {figure}"),
    );
    ui.label(widgets::secondary(
        ui,
        format!(
            "Previous period {} (change {})",
            fmt::group(data.str("previous")),
            fmt::group(data.str("change"))
        ),
    ));
}

/// Every symbol a dashboard or shortcut button can show: the book-profile symbols
/// and those dashboards add (dashboards.md revision 3).
pub(crate) fn icon_symbols() -> Vec<&'static str> {
    super::recent::SYMBOLS
        .iter()
        .copied()
        .chain([
            "register",
            "report",
            "calendar",
            "receipt",
            "camera",
            "calculator",
            "import",
            "reconcile",
            "dashboard",
            "gear",
            "invoice",
            "bill",
            "plus",
        ])
        .collect()
}

/// An icon field: a button showing the chosen symbol (named `label`) that opens a
/// grid of every symbol; with `default`, a first choice leaves it to the target.
fn icon_picker(ui: &mut Ui, label: &str, value: &mut String, default: bool) {
    ui.horizontal(|ui| {
        ui.label(label);
        let side = ui.text_style_height(&egui::TextStyle::Body) + 8.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(side * 2.4, side), Sense::click());
        let shown = if value.is_empty() {
            if default { "Default" } else { "None" }.to_owned()
        } else {
            value.clone()
        };
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{label}: {shown}"))
        });
        let v = ui.visuals();
        let fill = if resp.hovered() {
            v.widgets.hovered.weak_bg_fill
        } else {
            v.widgets.inactive.weak_bg_fill
        };
        ui.painter().rect_filled(rect, 4.0, fill);
        let color = v.text_color();
        if value.is_empty() {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                &shown,
                egui::TextStyle::Small.resolve(ui.style()),
                color,
            );
        } else {
            super::tiles::paint_symbol(
                ui.painter(),
                Rect::from_center_size(rect.center(), vec2(side - 6.0, side - 6.0)),
                value,
                color,
            );
        }
        egui::Popup::menu(&resp).show(|ui| {
            let cell = ui.text_style_height(&egui::TextStyle::Body) * 1.8;
            let none = if default {
                "Default for the target"
            } else {
                "No icon"
            };
            if ui.selectable_label(value.is_empty(), none).clicked() {
                value.clear();
                ui.close();
            }
            egui::Grid::new("icon-grid")
                .spacing(vec2(4.0, 4.0))
                .show(ui, |ui| {
                    for (i, sym) in icon_symbols().into_iter().enumerate() {
                        let (r, c) = ui.allocate_exact_size(vec2(cell, cell), Sense::click());
                        let on = value == sym;
                        c.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::Button,
                                true,
                                on,
                                format!("Icon {sym}"),
                            )
                        });
                        let v = ui.visuals();
                        if on {
                            ui.painter().rect_filled(r, 4.0, v.selection.bg_fill);
                        } else if c.hovered() {
                            ui.painter()
                                .rect_filled(r, 4.0, v.widgets.hovered.weak_bg_fill);
                        }
                        super::tiles::paint_symbol(
                            ui.painter(),
                            r.shrink(4.0),
                            sym,
                            v.text_color(),
                        );
                        let c = c.on_hover_text(sym);
                        if c.clicked() {
                            *value = sym.to_owned();
                            ui.close();
                        }
                        if i % 6 == 5 {
                            ui.end_row();
                        }
                    }
                });
        });
    });
}

/// The height of a shortcut button of `size` (Small one line, Medium about two,
/// Large about four with the icon above the label).
fn button_height(ui: &Ui, size: &str) -> f32 {
    let line = ui.text_style_height(&egui::TextStyle::Body);
    match size {
        "small" => line + 6.0,
        "large" => line * 4.0 + 8.0,
        _ => line * 2.0 + 4.0,
    }
}

fn shortcuts(app: &mut App, ui: &mut Ui, data: &Value) {
    let buttons = data.list("buttons").to_vec();
    let size = match data.str("button_size") {
        "" => "medium",
        x => x,
    }
    .to_owned();
    let h = button_height(ui, &size);
    let line = ui.text_style_height(&egui::TextStyle::Body);
    let font = egui::TextStyle::Button.resolve(ui.style());
    // All buttons in the block share one width: the widest label's, or a square-ish
    // tile for Large.
    let widest = buttons
        .iter()
        .map(|b| {
            ui.ctx()
                .fonts_mut(|f| {
                    f.layout_no_wrap(
                        b.str("label").to_owned(),
                        font.clone(),
                        egui::Color32::WHITE,
                    )
                })
                .size()
                .x
        })
        .fold(0.0_f32, f32::max);
    let icon_side = if size == "large" { line * 2.0 } else { line };
    let w = if size == "large" {
        (widest + 16.0).max(h)
    } else {
        widest + icon_side + 24.0
    }
    .min(ui.available_width().max(h));
    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
    ui.horizontal_wrapped(|ui| {
        for b in buttons {
            let label = b.str("label").to_owned();
            let missing = b.at("missing").as_bool() == Some(true);
            let sense = if missing {
                Sense::hover()
            } else {
                Sense::click()
            };
            let (rect, resp) = ui.allocate_exact_size(vec2(w, h), sense);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !missing, &label));
            let v = ui.visuals();
            let fill = if missing {
                v.widgets.noninteractive.weak_bg_fill
            } else if resp.is_pointer_button_down_on() {
                v.widgets.active.weak_bg_fill
            } else if resp.hovered() {
                v.widgets.hovered.weak_bg_fill
            } else {
                v.widgets.inactive.weak_bg_fill
            };
            let color = if missing {
                v.weak_text_color()
            } else {
                v.text_color()
            };
            let p = ui.painter();
            p.rect_filled(rect, 6.0, fill);
            p.rect_stroke(
                rect,
                6.0,
                v.widgets.inactive.bg_stroke,
                egui::StrokeKind::Inside,
            );
            if resp.has_focus() {
                p.rect_stroke(
                    rect.expand(1.0),
                    6.0,
                    v.selection.stroke,
                    egui::StrokeKind::Outside,
                );
            }
            let sym = b.str("icon");
            let galley = ui.ctx().fonts_mut(|f| {
                f.layout(
                    label.clone(),
                    font.clone(),
                    color,
                    (rect.width() - 8.0).max(10.0),
                )
            });
            if size == "large" {
                let gap = 6.0;
                let total = icon_side + gap + galley.size().y;
                let top = rect.center().y - total / 2.0;
                let ir = Rect::from_center_size(
                    Pos2::new(rect.center().x, top + icon_side / 2.0),
                    vec2(icon_side, icon_side),
                );
                super::tiles::paint_symbol(p, ir, sym, color);
                let tp = Pos2::new(
                    rect.center().x - galley.size().x / 2.0,
                    top + icon_side + gap,
                );
                ui.painter().galley(tp, galley, color);
            } else {
                let total = icon_side + 6.0 + galley.size().x;
                let left = rect.center().x - total / 2.0;
                let ir = Rect::from_min_size(
                    Pos2::new(left, rect.center().y - icon_side / 2.0),
                    vec2(icon_side, icon_side),
                );
                super::tiles::paint_symbol(p, ir, sym, color);
                let tp = Pos2::new(
                    left + icon_side + 6.0,
                    rect.center().y - galley.size().y / 2.0,
                );
                ui.painter().galley(tp, galley, color);
            }
            if missing {
                resp.on_hover_text("Choose an account or dashboard for this button in Settings…");
            } else if resp.clicked() {
                go(app, ui, b.at("target"));
            }
        }
    });
}

fn attention(app: &mut App, ui: &mut Ui, data: &Value) {
    let failures = app.schedule_failures.clone();
    let items = data.list("items").to_vec();
    if items.is_empty() && failures.is_empty() {
        ui.label("Nothing needs your attention.");
    }
    for f in &failures {
        widgets::error_text(ui, f);
    }
    for it in items {
        if ui.link(it.str("label")).clicked() {
            go(app, ui, it.at("target"));
        }
    }
}

fn bills(app: &mut App, ui: &mut Ui, data: &Value) {
    let rows = data.list("rows").to_vec();
    if rows.is_empty() {
        ui.label("Nothing due.");
        return;
    }
    for r in rows {
        let due = fmt::date(r.str("due"));
        let overdue = r.at("overdue").as_bool() == Some(true);
        let when = if overdue {
            format!("Overdue {due}")
        } else {
            due.clone()
        };
        let amount = fmt::group(r.str("amount"));
        let what = if r.str("kind") == "bill" {
            "Bill"
        } else {
            "Invoice"
        };
        let cells = vec![
            (when, egui::Align::Min, false),
            (r.str("name").to_owned(), egui::Align::Min, false),
            (
                format!("{what} {}", r.str("number")),
                egui::Align::Min,
                false,
            ),
            (amount.clone(), egui::Align::Max, true),
        ];
        let name = format!(
            "{what} {} {} due {due}, {amount}",
            r.str("number"),
            r.str("name")
        );
        if row_button(ui, &name, &cells) {
            app.navigate(if r.str("kind") == "bill" {
                View::Purchases
            } else {
                View::Sales
            });
        }
    }
}

// ----- the Dashboards list (rail pane) -------------------------------------------------

pub(crate) fn list_pane(app: &mut App, ui: &mut Ui) {
    if ui.button("+ New dashboard").clicked() {
        app.dash.naming = Some((Naming::New, String::new(), None));
    }
    ui.add_space(4.0);
    let current = current_id(app);
    let on_dashboard = matches!(app.view, View::Home | View::Dashboard { .. });
    for d in list(app) {
        let id = d.str("id").to_owned();
        let name = d.str("name").to_owned();
        ui.horizontal(|ui| {
            let side = ui.text_style_height(&egui::TextStyle::Body);
            let (r, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
            let color = ui.visuals().text_color();
            match d.at("icon").as_str() {
                Some(sym) => super::tiles::paint_symbol(ui.painter(), r, sym, color),
                None => icons::paint(ui.painter(), r, Icon::Tiles, color),
            }
            let selected = on_dashboard && id == current;
            let resp = ui
                .selectable_label(selected, &name)
                .accessible_name(format!("Dashboard {name}"));
            if resp.clicked() {
                open(app, &id);
            }
            if d.at("startup").as_bool() == Some(true) {
                let (r, star) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
                star.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Image, true, "Startup dashboard")
                });
                icons::paint(
                    ui.painter(),
                    r,
                    Icon::Star,
                    crate::theme::accent(ui.visuals().dark_mode),
                );
                star.on_hover_text("Opens when the book opens");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let menu = more_button(ui, &format!("Menu for dashboard {name}"));
                egui::Popup::menu(&menu).show(|ui| {
                    dashboard_menu(
                        app,
                        ui,
                        &id,
                        &name,
                        d.at("home").as_bool() == Some(true),
                        true,
                    );
                });
            });
        });
    }
}

// ----- dialogs ---------------------------------------------------------------------------

pub(crate) fn dialogs(app: &mut App, ui: &mut Ui) {
    naming_dialog(app, ui);
    delete_dialog(app, ui);
    picker(app, ui);
    form_dialog(app, ui);
}

fn naming_dialog(app: &mut App, ui: &mut Ui) {
    let Some((kind, mut name, error)) = app.dash.naming.clone() else {
        return;
    };
    let mut icon = app.dash.naming_icon.clone();
    let mut close = false;
    let mut error = error;
    egui::Modal::new(Id::unique("dashboard-name")).show(ui.ctx(), |ui| {
        ui.heading(match kind {
            Naming::New => "New dashboard",
            Naming::Rename(_) => "Rename dashboard",
            Naming::Duplicate(_) => "Duplicate dashboard",
        });
        let resp = widgets::form_row(ui, "Dashboard name", &mut name);
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if matches!(kind, Naming::Rename(_)) {
            icon_picker(ui, "Dashboard icon", &mut icon, false);
        }
        if let Some(e) = &error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            let label = match kind {
                Naming::Rename(_) => "Save",
                _ => "Create",
            };
            if ui.add(crate::theme::primary(label)).clicked() || enter {
                let r = match &kind {
                    Naming::New => app.run("dashboard.create", json!({"name": name})),
                    Naming::Rename(id) => app.run(
                        "dashboard.update",
                        json!({"dashboard": id, "name": name, "icon": icon}),
                    ),
                    Naming::Duplicate(id) => {
                        app.run("dashboard.create", json!({"name": name, "from": id}))
                    }
                };
                match r {
                    Ok(v) => {
                        close = true;
                        if !matches!(kind, Naming::Rename(_)) {
                            let id = v.str("id").to_owned();
                            open(app, &id);
                        }
                    }
                    Err(e) => error = Some(e.display()),
                }
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
    });
    app.dash.naming_icon = icon;
    app.dash.naming = if close {
        None
    } else {
        Some((kind, name, error))
    };
}

fn delete_dialog(app: &mut App, ui: &mut Ui) {
    let Some((id, name)) = app.dash.confirm_delete.clone() else {
        return;
    };
    let mut close = false;
    egui::Modal::new(Id::unique("dashboard-delete")).show(ui.ctx(), |ui| {
        ui.label(format!("Delete the dashboard {name}? You can undo this."));
        ui.horizontal(|ui| {
            if ui.button("Delete").clicked() {
                match app.run("dashboard.delete", json!({"dashboard": id})) {
                    Ok(_) => {
                        if matches!(&app.view, View::Dashboard { id: v } if *v == id) {
                            app.navigate(View::Home);
                        }
                    }
                    Err(e) => app.dash.error = Some(e.display()),
                }
                close = true;
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
    });
    if close {
        app.dash.confirm_delete = None;
    }
}

/// + Add block: the block types with one-line descriptions.
fn picker(app: &mut App, ui: &mut Ui) {
    let Some(dash) = app.dash.picker.clone() else {
        return;
    };
    let mut close = false;
    egui::Modal::new(Id::unique("add-block")).show(ui.ctx(), |ui| {
        ui.heading("Add block");
        egui::Grid::new("block-types")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                for t in grid::BLOCK_TYPES {
                    if ui.button(t.title).clicked() {
                        close = true;
                        if matches!(t.name, "net_worth" | "attention") {
                            if let Err(e) = app.run(
                                "dashboard.add_block",
                                json!({"dashboard": dash, "type": t.name}),
                            ) {
                                app.dash.error = Some(e.display());
                            }
                        } else {
                            app.dash.form = Some(new_form(&dash, t.name));
                        }
                    }
                    ui.label(widgets::secondary(ui, t.description));
                    ui.end_row();
                }
            });
        if ui.button("Cancel").clicked() {
            close = true;
        }
    });
    if close {
        app.dash.picker = None;
    }
}

fn new_form(dash: &str, kind: &str) -> BlockForm {
    let mut f = BlockForm {
        dashboard: dash.to_owned(),
        kind: kind.to_owned(),
        mode: if kind == "scheduled" {
            "next".into()
        } else {
            "recent".into()
        },
        n: "5".into(),
        direction: "either".into(),
        days: if kind == "bills_due" {
            "14".into()
        } else {
            "30".into()
        },
        source: "groups".into(),
        chart: "spending".into(),
        period: "this_month".into(),
        report: "profit_loss".into(),
        ..BlockForm::default()
    };
    if kind == "shortcuts" {
        f.buttons.push(ButtonForm {
            kind: "screen".into(),
            screen: "reports".into(),
            label: "Reports".into(),
            ..ButtonForm::default()
        });
    }
    f
}

/// The accounts list (id, full name).
fn accounts(app: &mut App) -> Vec<(String, String)> {
    app.backend
        .invoke("account.list", json!({}))
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter(|a| a.at("placeholder").as_bool() != Some(true))
        .map(|a| (a.str("id").to_owned(), a.str("full_name").to_owned()))
        .collect()
}

fn form_for(app: &mut App, dash: &str, b: &Value) -> BlockForm {
    let accts = accounts(app);
    let name = |id: &str| {
        accts
            .iter()
            .find(|(i, _)| i == id)
            .map(|(_, n)| n.clone())
            .unwrap_or_default()
    };
    let st = b.at("settings");
    let num = |k: &str, d: &str| {
        st.at(k)
            .as_u64()
            .map_or_else(|| d.to_owned(), |n| n.to_string())
    };
    let mut f = new_form(dash, b.str("type"));
    f.block = Some(b.str("id").to_owned());
    f.title = b.at("title").as_str().unwrap_or_default().to_owned();
    f.account = name(st.str("account"));
    if !st.str("mode").is_empty() {
        f.mode = st.str("mode").to_owned();
    }
    f.n = num("n", "5");
    f.days = num("days", &f.days);
    f.amount = st.str("amount").to_owned();
    if !st.str("direction").is_empty() {
        f.direction = st.str("direction").to_owned();
    }
    f.include_children = st.at("include_children").as_bool() == Some(true);
    if !st.str("source").is_empty() {
        f.source = st.str("source").to_owned();
    }
    f.accounts = st
        .list("accounts")
        .iter()
        .map(|x| name(x.as_str().unwrap_or_default()))
        .collect();
    f.groups = st
        .list("groups")
        .iter()
        .filter_map(|x| x.as_str().map(str::to_owned))
        .collect();
    if !st.str("chart").is_empty() {
        f.chart = st.str("chart").to_owned();
    }
    if !st.str("period").is_empty() {
        f.period = st.str("period").to_owned();
    }
    f.from = st.at("from").as_str().map(fmt::date).unwrap_or_default();
    f.to = st.at("to").as_str().map(fmt::date).unwrap_or_default();
    if !st.str("report").is_empty() {
        f.report = st.str("report").to_owned();
    }
    f.text = st.str("text").to_owned();
    if b.str("type") == "shortcuts" {
        let dashes = list(app);
        f.buttons = st
            .list("buttons")
            .iter()
            .map(|x| {
                let t = x.at("target");
                ButtonForm {
                    label: x.str("label").to_owned(),
                    icon: x.str("icon").to_owned(),
                    kind: t.str("kind").to_owned(),
                    account: name(t.str("account")),
                    report: t.str("report").to_owned(),
                    screen: t.str("screen").to_owned(),
                    dashboard: dashes
                        .iter()
                        .find(|d| d.str("id") == t.str("dashboard"))
                        .map(|d| d.str("name").to_owned())
                        .unwrap_or_default(),
                    action: t.str("action").to_owned(),
                }
            })
            .collect();
        f.button_size = st.str("button_size").to_owned();
    }
    f
}

fn combo(ui: &mut Ui, label: &str, value: &mut String, choices: &[(&str, &str)]) {
    let shown = choices
        .iter()
        .find(|(v, _)| v == value)
        .map_or(value.as_str(), |(_, t)| *t)
        .to_owned();
    egui::ComboBox::from_label(label)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for (v, t) in choices {
                ui.selectable_value(value, (*v).to_owned(), *t);
            }
        });
}

fn account_combo(ui: &mut Ui, label: &str, value: &mut String, accts: &[(String, String)]) {
    let shown = if value.is_empty() {
        "Choose an account".to_owned()
    } else {
        value.clone()
    };
    egui::ComboBox::from_label(label)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for (_, n) in accts {
                ui.selectable_value(value, n.clone(), n);
            }
        });
}

const PERIODS: [(&str, &str); 6] = [
    ("this_month", "This month"),
    ("last_month", "Last month"),
    ("this_quarter", "This quarter"),
    ("this_year", "This year"),
    ("last_12_months", "Last 12 months"),
    ("custom", "Custom…"),
];

fn form_dialog(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.dash.form.clone() else {
        return;
    };
    let accts = accounts(app);
    let dashes: Vec<String> = names(app);
    let mut close = false;
    let mut save = false;
    let title = grid::block_type(&f.kind).map_or("Block", |t| t.title);
    egui::Modal::new(Id::unique("block-settings")).show(ui.ctx(), |ui| {
        ui.heading(format!("{title} settings"));
        egui::ScrollArea::vertical()
            .max_height(480.0)
            .show(ui, |ui| {
                widgets::form_row(ui, "Block title (optional)", &mut f.title);
                match f.kind.as_str() {
                    "account_transactions" => {
                        account_combo(ui, "Account", &mut f.account, &accts);
                        combo(
                            ui,
                            "Show",
                            &mut f.mode,
                            &[("recent", "Most recent"), ("above", "Above an amount")],
                        );
                        widgets::form_row(ui, "How many", &mut f.n);
                        if f.mode == "above" {
                            widgets::form_row(ui, "Amount at least", &mut f.amount);
                            combo(
                                ui,
                                "Direction",
                                &mut f.direction,
                                &[
                                    ("either", "Either direction"),
                                    ("in", "Money in"),
                                    ("out", "Money out"),
                                ],
                            );
                            widgets::form_row(ui, "Within the last days", &mut f.days);
                        }
                        ui.checkbox(&mut f.include_children, "Include sub-accounts");
                    }
                    "scheduled" => {
                        combo(
                            ui,
                            "Show",
                            &mut f.mode,
                            &[("next", "The next few"), ("days", "The next days")],
                        );
                        if f.mode == "next" {
                            widgets::form_row(ui, "How many", &mut f.n);
                        } else {
                            widgets::form_row(ui, "Days ahead", &mut f.days);
                        }
                        ui.label("Accounts (none ticked: all)");
                        checklist(ui, &mut f.accounts, accts.iter().map(|(_, n)| n.as_str()));
                    }
                    "balances" => {
                        combo(
                            ui,
                            "Show",
                            &mut f.source,
                            &[
                                ("groups", "Account groups"),
                                ("accounts", "Chosen accounts"),
                            ],
                        );
                        if f.source == "groups" {
                            ui.label("Groups (none ticked: all but categories)");
                            checklist(ui, &mut f.groups, super::home::GROUPS.iter().copied());
                        } else {
                            checklist(ui, &mut f.accounts, accts.iter().map(|(_, n)| n.as_str()));
                        }
                    }
                    "chart" => {
                        combo(
                            ui,
                            "Chart",
                            &mut f.chart,
                            &[
                                ("spending", "Spending by category"),
                                ("income_expense", "Income vs expenses"),
                                ("net_worth", "Net worth over time"),
                                ("account_balance", "Account balance over time"),
                                ("budget", "Budget vs actual"),
                                ("portfolio", "Portfolio value"),
                            ],
                        );
                        if f.chart == "account_balance" {
                            account_combo(ui, "Account", &mut f.account, &accts);
                        }
                        period_fields(ui, &mut f);
                    }
                    "report_summary" => {
                        combo(
                            ui,
                            "Report",
                            &mut f.report,
                            &[
                                ("profit_loss", "Profit and loss: net income"),
                                ("cash_flow", "Cash flow: net change"),
                                ("ar_total", "A/R total"),
                                ("ap_total", "A/P total"),
                                ("sales_tax_due", "Sales tax due"),
                                ("1099_total", "1099 total"),
                            ],
                        );
                        period_fields(ui, &mut f);
                    }
                    "shortcuts" => shortcut_fields(ui, &mut f, &accts, &dashes),
                    "bills_due" => {
                        widgets::form_row(ui, "Days ahead", &mut f.days);
                    }
                    "note" => {
                        ui.add(
                            egui::TextEdit::multiline(&mut f.text)
                                .desired_rows(5)
                                .char_limit(2000),
                        )
                        .accessible_name("Note text");
                    }
                    _ => {}
                }
            });
        if let Some(e) = &f.error {
            widgets::error_text(ui, e);
        }
        ui.horizontal(|ui| {
            if ui.add(crate::theme::primary("Save")).clicked() {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
    });
    if save {
        match save_form(app, &f) {
            Ok(()) => close = true,
            Err(e) => f.error = Some(e),
        }
    }
    app.dash.form = if close { None } else { Some(f) };
}

fn checklist<'a>(ui: &mut Ui, set: &mut BTreeSet<String>, items: impl Iterator<Item = &'a str>) {
    for n in items {
        let mut on = set.contains(n);
        if ui.checkbox(&mut on, n).changed() {
            if on {
                set.insert(n.to_owned());
            } else {
                set.remove(n);
            }
        }
    }
}

fn period_fields(ui: &mut Ui, f: &mut BlockForm) {
    combo(ui, "Period", &mut f.period, &PERIODS);
    if f.period == "custom" {
        widgets::date_field(ui, "From", &mut f.from, 140.0);
        widgets::date_field(ui, "To", &mut f.to, 140.0);
    }
}

fn shortcut_fields(ui: &mut Ui, f: &mut BlockForm, accts: &[(String, String)], dashes: &[String]) {
    if f.button_size.is_empty() {
        f.button_size = "medium".into();
    }
    combo(
        ui,
        "Button size",
        &mut f.button_size,
        &[("small", "Small"), ("medium", "Medium"), ("large", "Large")],
    );
    let mut remove = None;
    let n = f.buttons.len();
    for (i, b) in f.buttons.iter_mut().enumerate() {
        ui.separator();
        ui.push_id(("button", i), |ui| {
            widgets::form_row(ui, &format!("Button {} label", i + 1), &mut b.label);
            icon_picker(ui, &format!("Button {} icon", i + 1), &mut b.icon, true);
            combo(
                ui,
                &format!("Button {} goes to", i + 1),
                &mut b.kind,
                &[
                    ("account", "An account register"),
                    ("report", "A report"),
                    ("screen", "A screen"),
                    ("dashboard", "A dashboard"),
                    ("action", "An action"),
                ],
            );
            match b.kind.as_str() {
                "account" => account_combo(
                    ui,
                    &format!("Button {} account", i + 1),
                    &mut b.account,
                    accts,
                ),
                "report" => {
                    let reports: Vec<(&str, &str)> = super::reports::REPORTS.to_vec();
                    combo(
                        ui,
                        &format!("Button {} report", i + 1),
                        &mut b.report,
                        &reports,
                    );
                }
                "screen" => combo(
                    ui,
                    &format!("Button {} screen", i + 1),
                    &mut b.screen,
                    &[
                        ("home", "Home"),
                        ("scheduled", "Scheduled"),
                        ("reports", "Reports"),
                        ("accounts", "Accounts"),
                        ("expenses", "Expenses"),
                        ("sales", "Sales"),
                        ("purchases", "Purchases"),
                        ("budget", "Budget"),
                        ("securities", "Securities"),
                        ("settings", "Settings"),
                    ],
                ),
                "dashboard" => {
                    let d: Vec<(&str, &str)> =
                        dashes.iter().map(|x| (x.as_str(), x.as_str())).collect();
                    combo(
                        ui,
                        &format!("Button {} dashboard", i + 1),
                        &mut b.dashboard,
                        &d,
                    );
                }
                _ => {
                    combo(
                        ui,
                        &format!("Button {} action", i + 1),
                        &mut b.action,
                        &[
                            ("new_transaction", "New transaction"),
                            ("import_file", "Import file…"),
                            ("reconcile", "Reconcile an account"),
                            ("calculator", "Calculator"),
                            ("new_expense", "New expense"),
                            ("collect_from_phone", "Collect from phone"),
                        ],
                    );
                    if matches!(b.action.as_str(), "new_transaction" | "reconcile") {
                        account_combo(
                            ui,
                            &format!("Button {} account", i + 1),
                            &mut b.account,
                            accts,
                        );
                    }
                }
            }
            if n > 1 && ui.button(format!("Remove button {}", i + 1)).clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        f.buttons.remove(i);
    }
    if f.buttons.len() < 12 && ui.button("+ Add button").clicked() {
        f.buttons.push(ButtonForm {
            kind: "screen".into(),
            screen: "home".into(),
            label: "Home".into(),
            ..ButtonForm::default()
        });
    }
}

fn save_form(app: &mut App, f: &BlockForm) -> Result<(), String> {
    let num = |s: &str| -> Value {
        s.trim()
            .parse::<u64>()
            .map_or(json!(s.trim()), |n| json!(n))
    };
    let date = |s: &str| -> Result<String, String> { fmt::date_arg(s) };
    let settings = match f.kind.as_str() {
        "account_transactions" => {
            let mut s = json!({"account": f.account, "mode": f.mode, "n": num(&f.n),
                "include_children": f.include_children});
            if f.mode == "above" {
                widgets::set(&mut s, "amount", json!(f.amount.trim().replace(',', "")));
                widgets::set(&mut s, "direction", json!(f.direction));
                widgets::set(&mut s, "days", num(&f.days));
            }
            s
        }
        "scheduled" => {
            let mut s = json!({"mode": f.mode, "accounts": f.accounts});
            if f.mode == "next" {
                widgets::set(&mut s, "n", num(&f.n));
            } else {
                widgets::set(&mut s, "days", num(&f.days));
            }
            s
        }
        "balances" => {
            if f.source == "groups" {
                json!({"source": "groups", "groups": f.groups})
            } else {
                json!({"source": "accounts", "accounts": f.accounts})
            }
        }
        "chart" | "report_summary" => {
            let mut s = json!({"period": f.period});
            if f.kind == "chart" {
                widgets::set(&mut s, "chart", json!(f.chart));
                if f.chart == "account_balance" {
                    widgets::set(&mut s, "account", json!(f.account));
                }
            } else {
                widgets::set(&mut s, "report", json!(f.report));
            }
            if f.period == "custom" {
                widgets::set(&mut s, "from", json!(date(&f.from)?));
                widgets::set(&mut s, "to", json!(date(&f.to)?));
            }
            s
        }
        "shortcuts" => {
            let buttons: Vec<Value> = f
                .buttons
                .iter()
                .map(|b| {
                    let t = match b.kind.as_str() {
                        "account" => json!({"kind": "account", "account": b.account}),
                        "report" => json!({"kind": "report", "report": b.report}),
                        "screen" => json!({"kind": "screen", "screen": b.screen}),
                        "dashboard" => json!({"kind": "dashboard", "dashboard": b.dashboard}),
                        _ => json!({"kind": "action", "action": b.action, "account": b.account}),
                    };
                    let mut x = json!({"label": b.label, "target": t});
                    if !b.icon.is_empty() {
                        widgets::set(&mut x, "icon", json!(b.icon));
                    }
                    x
                })
                .collect();
            let size = if f.button_size.is_empty() {
                "medium"
            } else {
                f.button_size.as_str()
            };
            json!({"buttons": buttons, "button_size": size})
        }
        "bills_due" => json!({"days": num(&f.days)}),
        "note" => json!({"text": f.text}),
        _ => json!({}),
    };
    let r = match &f.block {
        Some(b) => app.run(
            "dashboard.update_block",
            json!({"dashboard": f.dashboard, "block": b, "title": f.title, "settings": settings}),
        ),
        None => app.run(
            "dashboard.add_block",
            json!({"dashboard": f.dashboard, "type": f.kind, "title": f.title, "settings": settings}),
        ),
    };
    r.map(|_| ()).map_err(|e| e.display())
}
