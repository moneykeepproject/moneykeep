//! The start screen (app-desktop.md revision 26): the product name, book tiles
//! with the Create tile, Open a book…, the About link, and the Create a new book
//! dialog.

use super::App;
use super::ui::{Item, Kind, Ui};
use super::util::{png_picture, tile_color};
use crate::AppEvent;
use crate::base::recent::{TileCache, TileIcon, fallback_tile};

#[derive(Debug)]
pub(crate) struct StartState {
    pub name: String,
    pub currency: String,
    pub description: String,
    pub protect: bool,
    pub password: String,
    pub confirm: String,
    pub no_recovery: bool,
    pub dialog: bool,
    /// The chart of accounts list and its panel (chart-presets.md).
    pub picker: super::presets::Picker,
    /// The chart the next created book starts from (set by Create book…).
    pub preset: Option<String>,
}

impl Default for StartState {
    fn default() -> Self {
        StartState {
            name: "My Books".into(),
            currency: "USD".into(),
            description: String::new(),
            protect: false,
            password: String::new(),
            confirm: String::new(),
            no_recovery: false,
            dialog: false,
            picker: super::presets::Picker {
                selected: super::presets::DEFAULT_PRESET.into(),
                show_accounts: false,
            },
            preset: None,
        }
    }
}

/// What the start screen shows for one recent book.
struct TileRow {
    path: String,
    tile: TileCache,
    locked: bool,
    error: Option<String>,
}

/// The tile item of a book.
pub(crate) fn book_tile_item(
    app: &mut App,
    path: Option<&str>,
    tile: &TileCache,
    locked: bool,
    name: &str,
) -> Item {
    let picture = match (&tile.icon, path) {
        (TileIcon::Image, Some(p)) => {
            if !app.tile_pictures.contains_key(p) {
                let pic = app
                    .backend
                    .load_tile_image(p)
                    .and_then(|png| png_picture(&png, 512));
                app.tile_pictures.insert(p.to_owned(), pic);
            }
            app.tile_pictures.get(p).cloned().flatten()
        }
        _ => None,
    };
    let (letter, icon) = match &tile.icon {
        TileIcon::Letter { text } => (text.to_uppercase(), String::new()),
        TileIcon::Symbol { symbol } => (String::new(), format!("sym-{symbol}")),
        TileIcon::Image => (String::new(), String::new()),
    };
    Item {
        kind: Kind::Tile,
        text: tile.name.clone(),
        label: name.to_owned(),
        desc: tile.description.clone(),
        value: letter,
        icon,
        color: Some(tile_color(&tile.color)),
        strike: locked,
        picture,
        ..Item::default()
    }
}

pub(crate) fn screen(app: &mut App, ui: &mut Ui) {
    ui.group(|ui| {
        ui.next().bold().grow().align(super::ui::Align::Center);
        ui.big_heading(mk_core::brand::PRODUCT);
        ui.next().grow().align(super::ui::Align::Center);
        ui.secondary(mk_core::brand::TAGLINE);
    });
    if let Some((text, is_error)) = app.message.clone().filter(|_| !app.start.dialog) {
        ui.banner(
            if is_error {
                super::ui::Tone::Error
            } else {
                super::ui::Tone::Accent
            },
            |ui| {
                ui.next().grow();
                if is_error {
                    ui.error_text(&text);
                } else {
                    ui.label(&text);
                }
                if let Some(d) = app.message_details.clone() {
                    let mut open = app.message_details_open;
                    if ui
                        .link(if open { "Hide details" } else { "Details" })
                        .clicked()
                    {
                        open = !open;
                    }
                    app.message_details_open = open;
                    if open {
                        ui.secondary(d);
                    }
                }
            },
        );
    }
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
                tile: r.tile.clone().unwrap_or_else(|| fallback_tile(&r.path)),
                locked: protected == Some(true),
                error,
                path: r.path,
            }
        })
        .collect();
    let mut open = None;
    let mut remove = None;
    let mut create = false;
    ui.tiles("Books", |ui| {
        ui.center_section();
        for row in &rows {
            let mut item = book_tile_item(
                app,
                Some(&row.path),
                &row.tile,
                row.locked,
                &format!("Open {}", row.tile.name),
            );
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
            item.placeholder = tip;
            item.checked = row.error.is_some();
            item.options = vec!["Open".into(), "Remove from list".into()];
            ui.next().id(format!("tile:{}", row.path));
            let resp = ui.item(item, true);
            if resp.clicked() {
                open = Some(row.path.clone());
            }
            match resp.secondary {
                Some(Some(0)) => open = Some(row.path.clone()),
                Some(Some(1)) => remove = Some(row.path.clone()),
                _ => {}
            }
            if let Some(k) = resp.key {
                tile_key(app, &rows, &row.path, &k);
            }
        }
        let resp = ui.item(
            Item {
                kind: Kind::Tile,
                text: "Create a New Book".into(),
                value: "+".into(),
                icon: "plus".into(),
                ..Item::default()
            },
            true,
        );
        if resp.clicked() {
            create = true;
        }
    });
    let broken: Vec<&TileRow> = rows.iter().filter(|r| r.error.is_some()).collect();
    if !broken.is_empty() {
        ui.card("", |ui| {
            for row in broken {
                ui.row(|ui| {
                    ui.next().bold();
                    ui.label(&row.tile.name);
                    ui.next().grow();
                    ui.error_text(row.error.clone().unwrap_or_default());
                    ui.tip(format!("Remove {} from the list", row.tile.name));
                    ui.id(format!("remove:{}", row.path));
                    if ui.button("Remove from list").clicked() {
                        remove = Some(row.path.clone());
                    }
                });
            }
        });
    }
    ui.group(|ui| {
        ui.row(|ui| {
            ui.spacer();
            if ui.button("Open a book…").clicked() {
                app.emit(AppEvent::ChooseBookToOpen);
            }
            ui.spacer();
        });
        ui.row(|ui| {
            ui.spacer();
            // The footer link to About MoneyKeep (ui-slint.md).
            if ui.link("About").clicked() {
                super::about::open(app);
            }
            ui.spacer();
        });
    });
    if create {
        app.start.dialog = true;
        app.start.picker = super::presets::Picker {
            selected: super::presets::DEFAULT_PRESET.into(),
            show_accounts: false,
        };
        app.clear_message();
    }
    create_dialog(app, ui);
    if let Some(p) = open {
        app.open_book(&p);
    }
    if let Some(p) = remove {
        app.forget_recent(&p);
    }
}

/// Arrow keys move between tiles (left/right along the list; up/down by the
/// columns the window reported, else by one).
fn tile_key(app: &mut App, rows: &[TileRow], path: &str, key: &str) {
    let Some(i) = rows.iter().position(|r| r.path == path) else {
        return;
    };
    let count = rows.len() + 1;
    let target = match key {
        "left" => i.checked_sub(1),
        "right" => Some(i + 1).filter(|n| *n < count),
        _ => None,
    };
    if let Some(t) = target {
        let id = rows.get(t).map_or_else(
            || "Create a New Book".to_owned(),
            |r| format!("tile:{}", r.path),
        );
        app.request_focus(&id);
    }
}

/// The Create a new book dialog (revision 26).
fn create_dialog(app: &mut App, ui: &mut Ui) {
    if !app.start.dialog {
        return;
    }
    let mut close = ui.dialog_closed("create-book");
    let presets = super::presets::presets(app);
    ui.dialog("create-book", "Create a new book", 760, |ui| {
        if let Some((text, true)) = app.message.clone() {
            ui.error_text(text);
        }
        ui.group(|ui| {
            ui.form("Book name", |ui| {
                ui.next().grow();
                ui.field("Book name", &mut app.start.name);
            });
            ui.form("Base currency", |ui| {
                ui.next().width(120);
                ui.field("Base currency", &mut app.start.currency);
            });
            ui.form("Description (optional)", |ui| {
                ui.next().grow();
                let r = ui.field("Description (optional)", &mut app.start.description);
                if r.changed {
                    let max = crate::base::about::MAX_DESCRIPTION;
                    if app.start.description.chars().count() > max {
                        app.start.description = app.start.description.chars().take(max).collect();
                    }
                }
            });
        });
        if !presets.is_empty() {
            super::presets::picker(ui, &presets, &mut app.start.picker);
        }
        ui.group(|ui| {
            ui.checkbox(&mut app.start.protect, "Protect with a password");
            if app.start.protect {
                ui.form("Password", |ui| {
                    ui.next().grow();
                    ui.password("Password", &mut app.start.password);
                });
                ui.form("Confirm password", |ui| {
                    ui.next().grow();
                    ui.password("Confirm password", &mut app.start.confirm);
                });
                ui.secondary(crate::base::security::PASSPHRASE_NOTE);
                let mut recovery = !app.start.no_recovery;
                ui.checkbox(&mut recovery, "Create a recovery key");
                app.start.no_recovery = !recovery;
            }
        });
        ui.actions(|ui| {
            if ui.button("Cancel").clicked() {
                app.clear_message();
                close = true;
            }
            if ui.primary("Create book…").clicked() {
                let (name, currency) = (
                    app.start.name.trim().to_owned(),
                    app.start.currency.trim().to_uppercase(),
                );
                let problem = app
                    .start
                    .protect
                    .then(|| {
                        crate::base::security::new_password_problem(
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
                    app.clear_message();
                    close = true;
                    app.start.preset =
                        Some(app.start.picker.selected.clone()).filter(|p| !p.is_empty());
                    app.emit(AppEvent::ChooseNewBookPath { name, currency });
                }
            }
        });
    });
    if close {
        app.start.dialog = false;
    }
}
