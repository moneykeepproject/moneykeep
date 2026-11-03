//! Display preferences (app-desktop.md revision 7): text size, interface and number
//! fonts, Reset display settings. All per user (app config).

use std::collections::{BTreeMap, BTreeSet};

use gui::{FontFamily, RichText, Ui};

use super::{App, AppEvent};
use crate::theme::{self, Density, Theme};
use crate::{FontBytes, FontInfo, FontProvider};

/// Text size steps in percent.
pub(crate) const STEPS: [u32; 7] = [90, 100, 115, 130, 150, 175, 200];
pub(crate) const DEFAULT_SIZE: u32 = 100;

/// A configured size kept within 90–200 %.
pub fn clamp_size(percent: u32) -> u32 {
    percent.clamp(90, 200)
}

pub(crate) fn larger_size(p: u32) -> u32 {
    larger(p)
}

pub(crate) fn smaller_size(p: u32) -> u32 {
    smaller(p)
}

fn larger(p: u32) -> u32 {
    STEPS.iter().copied().find(|s| *s > p).unwrap_or(200)
}

fn smaller(p: u32) -> u32 {
    STEPS.iter().rev().copied().find(|s| *s < p).unwrap_or(90)
}

#[derive(Default)]
pub(crate) struct FontState {
    pub provider: Option<Box<dyn FontProvider>>,
    families: Option<Vec<FontInfo>>,
    /// Loaded font files by family.
    loaded: BTreeMap<String, FontBytes>,
    failed: BTreeSet<String>,
    /// Families wanted as previews (their name drawn in their own font).
    preview: BTreeSet<String>,
    /// Families registered with egui in an earlier frame (safe to use now).
    usable: BTreeSet<String>,
    /// Registered this frame; usable from the next.
    pending: BTreeSet<String>,
    /// The fonts actually in use (None = built-in).
    pub active_ui: Option<String>,
    pub active_number: Option<String>,
    pub dirty: bool,
    pub search_ui: String,
    pub search_number: String,
    started: bool,
}

impl std::fmt::Debug for FontState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontState")
            .field("active_ui", &self.active_ui)
            .field("active_number", &self.active_number)
            .finish()
    }
}

impl FontState {
    fn families(&mut self) -> Vec<FontInfo> {
        if self.families.is_none() {
            let mut list = self
                .provider
                .as_ref()
                .map(|p| p.families())
                .unwrap_or_default();
            list.sort_by_key(|a| a.family.to_lowercase());
            list.dedup_by(|a, b| a.family == b.family);
            self.families = Some(list);
        }
        self.families.clone().unwrap_or_default()
    }

    fn load(&mut self, family: &str) -> bool {
        if self.loaded.contains_key(family) {
            return true;
        }
        if self.failed.contains(family) {
            return false;
        }
        let listed = self.families().iter().any(|f| f.family == family);
        let bytes = if listed {
            self.provider.as_ref().and_then(|p| p.load(family))
        } else {
            None
        };
        match bytes {
            Some(b) if !b.data.is_empty() => {
                self.loaded.insert(family.to_owned(), b);
                true
            }
            _ => {
                self.failed.insert(family.to_owned());
                false
            }
        }
    }
}

impl App {
    /// Give the app the installed fonts (the app crate finds them; tests inject a list).
    pub fn set_font_provider(&mut self, provider: Box<dyn FontProvider>) {
        self.fonts.provider = Some(provider);
        self.fonts.families = None;
        self.fonts.dirty = true;
    }

    /// The current text size in percent.
    pub fn text_size(&self) -> u32 {
        clamp_size(self.config.text_size)
    }

    /// The scroll bar width in points (revision 27), within 6–30.
    pub fn scroll_bar_width(&self) -> u32 {
        theme::clamp_scroll_width(self.config.scroll_bar_width)
    }

    pub(crate) fn set_scroll_bar_width(&mut self, ctx: &gui::Context, width: u32) {
        let w = theme::clamp_scroll_width(width);
        if w != self.config.scroll_bar_width {
            self.config.scroll_bar_width = w;
            self.emit(AppEvent::ConfigChanged);
        }
        theme::apply_scroll(ctx, w);
    }

    /// The fonts in use: (interface, number); `None` means built-in.
    pub fn active_fonts(&self) -> (Option<String>, Option<String>) {
        (
            self.fonts.active_ui.clone(),
            self.fonts.active_number.clone(),
        )
    }

    /// Apply the saved display settings before the first frame: text size (zoom),
    /// keyboard handling and fonts. Called by the app shell at start-up and again by
    /// the first frame (idempotent).
    pub fn apply_startup_display(&mut self, ctx: &gui::Context) {
        if std::mem::replace(&mut self.fonts.started, true) {
            return;
        }
        // MoneyKeep moves through its own size steps.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        self.config.text_size = clamp_size(self.config.text_size);
        self.config.scroll_bar_width = theme::clamp_scroll_width(self.config.scroll_bar_width);
        theme::apply_scroll(ctx, self.config.scroll_bar_width);
        ctx.set_zoom_factor(crate::layout::zoom(self.config.text_size));
        let mut missing = Vec::new();
        for f in [self.config.ui_font.clone(), self.config.number_font.clone()]
            .into_iter()
            .flatten()
        {
            if !self.fonts.load(&f) && !missing.contains(&f) {
                missing.push(f);
            }
        }
        if let Some(f) = missing.first() {
            self.notify(format!(
                "The font {f} isn't available, so the built-in font is used."
            ));
        }
        self.fonts.dirty = true;
        self.rebuild_fonts(ctx);
    }

    pub(crate) fn set_text_size(&mut self, ctx: &gui::Context, percent: u32) {
        let p = clamp_size(percent);
        if p != self.config.text_size {
            self.config.text_size = p;
            self.emit(AppEvent::ConfigChanged);
        }
        ctx.set_zoom_factor(crate::layout::zoom(p));
    }

    /// Ctrl/Cmd + "+" / "=" larger, "−" smaller, 0 reset.
    pub(crate) fn display_shortcuts(&mut self, ctx: &gui::Context) {
        let (up, down, reset) = ctx.input_mut(|i| {
            let cmd = gui::Modifiers::COMMAND;
            let shift = gui::Modifiers::COMMAND | gui::Modifiers::SHIFT;
            let up = i.consume_key(cmd, gui::Key::Plus)
                || i.consume_key(shift, gui::Key::Plus)
                || i.consume_key(cmd, gui::Key::Equals)
                || i.consume_key(shift, gui::Key::Equals);
            let down = i.consume_key(cmd, gui::Key::Minus);
            let reset = i.consume_key(cmd, gui::Key::Num0);
            (up, down, reset)
        });
        let p = self.text_size();
        if up {
            self.set_text_size(ctx, larger(p));
        } else if down {
            self.set_text_size(ctx, smaller(p));
        } else if reset {
            self.set_text_size(ctx, DEFAULT_SIZE);
        }
    }

    /// Apply the chosen interface and number fonts (installed families, found by
    /// name) when the choice or the previews changed. Slint falls back to its
    /// default fonts for missing characters.
    pub(crate) fn rebuild_fonts(&mut self, ctx: &gui::Context) {
        let pending = std::mem::take(&mut self.fonts.pending);
        self.fonts.usable.extend(pending);
        if !std::mem::take(&mut self.fonts.dirty) {
            return;
        }
        let ui_font = self.config.ui_font.clone().filter(|f| self.fonts.load(f));
        let number_font = self
            .config
            .number_font
            .clone()
            .filter(|f| self.fonts.load(f));
        let mut wanted: BTreeSet<String> = self.fonts.preview.clone();
        wanted.extend(ui_font.iter().cloned());
        wanted.extend(number_font.iter().cloned());
        for family in &wanted {
            if self.fonts.load(family) && !self.fonts.usable.contains(family) {
                self.fonts.pending.insert(family.clone());
            }
        }
        self.fonts.active_ui = ui_font.clone();
        self.fonts.active_number = number_font.clone();
        ctx.set_font_families(ui_font, number_font);
    }

    fn choose_font(&mut self, number: bool, family: Option<String>) {
        if number {
            self.config.number_font = family;
        } else {
            self.config.ui_font = family;
        }
        self.fonts.dirty = true;
        self.emit(AppEvent::ConfigChanged);
    }

    /// Theme, density, text size, both fonts and the scroll bar width back to their
    /// defaults.
    pub(crate) fn reset_display(&mut self, ctx: &gui::Context) {
        self.config.theme = Theme::default();
        self.set_scroll_bar_width(ctx, theme::SCROLL_WIDTH_DEFAULT);
        self.config.density = Density::default();
        self.config.ui_font = None;
        self.config.number_font = None;
        self.fonts.dirty = true;
        self.reset_panels();
        self.reset_calculator();
        theme::apply(ctx, self.config.theme);
        self.set_text_size(ctx, DEFAULT_SIZE);
        self.emit(AppEvent::ConfigChanged);
    }
}

/// Settings → Display.
pub(crate) fn section(app: &mut App, ui: &mut Ui) {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Theme");
        for (t, label) in [
            (Theme::System, "Follow system"),
            (Theme::Light, "Light"),
            (Theme::Dark, "Dark"),
        ] {
            changed |= ui.radio_value(&mut app.config.theme, t, label).changed();
        }
    });
    ui.horizontal(|ui| {
        ui.label("Density");
        for (d, label) in [
            (Density::Comfortable, "Comfortable"),
            (Density::Compact, "Compact"),
        ] {
            changed |= ui.radio_value(&mut app.config.density, d, label).changed();
        }
    });
    if changed {
        theme::apply(ui.ctx(), app.config.theme);
        app.emit(AppEvent::ConfigChanged);
    }
    let shortcuts = if cfg!(target_os = "macos") {
        "Cmd + = larger, Cmd + − smaller, Cmd + 0 reset"
    } else {
        "Ctrl + = larger, Ctrl + − smaller, Ctrl + 0 reset"
    };
    ui.horizontal(|ui| {
        ui.label("Text size").on_hover_text(shortcuts);
        let p = app.text_size();
        if ui
            .button("−")
            .on_hover_text(shortcuts)
            .accessible_name("Smaller text")
            .clicked()
        {
            app.set_text_size(ui.ctx(), smaller(p));
        }
        let p = app.text_size();
        ui.label(format!("{p} %"))
            .on_hover_text(shortcuts)
            .widget_info(|| {
                gui::WidgetInfo::labeled(gui::Role::Label, true, format!("Text size {p} %"))
            });
        if ui
            .button("+")
            .on_hover_text(shortcuts)
            .accessible_name("Larger text")
            .clicked()
        {
            app.set_text_size(ui.ctx(), larger(p));
        }
        if ui
            .button("Reset")
            .on_hover_text(shortcuts)
            .accessible_name("Reset text size")
            .clicked()
        {
            app.set_text_size(ui.ctx(), DEFAULT_SIZE);
        }
    });
    font_picker(app, ui, false);
    font_picker(app, ui, true);
    scroll_width(app, ui);
    ui.add_space(6.0);
    if ui.button("Reset display settings").clicked() {
        app.reset_display(ui.ctx());
    }
}

/// Scroll bar width (revision 27): a slider with a number box, 6–30 points.
fn scroll_width(app: &mut App, ui: &mut Ui) {
    let mut w = app.scroll_bar_width();
    let changed = ui
        .horizontal(|ui| {
            let l = ui.label("Scroll bar width");
            ui.add(
                gui::Slider::new(&mut w, theme::SCROLL_WIDTH_MIN..=theme::SCROLL_WIDTH_MAX)
                    .suffix(" px")
                    .clamping(gui::SliderClamping::Always),
            )
            .labelled_by(l.id)
            .changed()
        })
        .inner;
    if changed {
        app.set_scroll_bar_width(ui.ctx(), w);
    }
}

fn font_picker(app: &mut App, ui: &mut Ui, number: bool) {
    let (label, builtin) = if number {
        ("Number font", "Built-in monospace")
    } else {
        ("Interface font", "Built-in")
    };
    let current = if number {
        app.config.number_font.clone()
    } else {
        app.config.ui_font.clone()
    };
    let families: Vec<FontInfo> = app
        .fonts
        .families()
        .into_iter()
        .filter(|f| !number || f.monospace)
        .collect();
    let mut chosen: Option<Option<String>> = None;
    let mut wanted: Vec<String> = Vec::new();
    ui.horizontal(|ui| {
        let l = ui.label(label);
        gui::ComboBox::from_id_salt(("font", number))
            .selected_text(current.clone().unwrap_or_else(|| builtin.to_owned()))
            .width(240.0)
            .height(320.0)
            .show_ui(ui, |ui| {
                let search = if number {
                    &mut app.fonts.search_number
                } else {
                    &mut app.fonts.search_ui
                };
                ui.add(gui::TextEdit::singleline(search).hint_text("Search fonts"))
                    .accessible_name(format!("Search {}", label.to_lowercase()));
                let q = search.trim().to_lowercase();
                if ui.selectable_label(current.is_none(), builtin).clicked() {
                    chosen = Some(None);
                }
                for f in families
                    .iter()
                    .filter(|f| q.is_empty() || f.family.to_lowercase().contains(&q))
                    .take(200)
                {
                    // Each name in its own font once it has loaded.
                    let text = if app.fonts.usable.contains(&f.family) {
                        RichText::new(&f.family).family(FontFamily::Name(f.family.as_str().into()))
                    } else {
                        wanted.push(f.family.clone());
                        RichText::new(&f.family)
                    };
                    let selected = current.as_deref() == Some(f.family.as_str());
                    if ui
                        .selectable_label(selected, text)
                        .accessible_name(format!("{label}: {}", f.family))
                        .clicked()
                    {
                        chosen = Some(Some(f.family.clone()));
                    }
                }
            })
            .response
            .labelled_by(l.id);
    });
    // Load previews a few at a time (each load reads a font file).
    let mut added = false;
    for f in wanted.into_iter().take(12) {
        if !app.fonts.failed.contains(&f) && app.fonts.preview.insert(f) {
            added = true;
        }
    }
    if added {
        app.fonts.dirty = true;
    }
    if let Some(c) = chosen {
        app.choose_font(number, c);
    }
}
