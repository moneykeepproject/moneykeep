//! Visual design: warm-grey surfaces, one deep-teal accent for focus, selection and
//! primary buttons, muted red for amounts that lower a balance. Light and dark
//! variants; text colours chosen for WCAG AA contrast on their surfaces.

use egui::{Color32, Stroke, Visuals};
use serde::{Deserialize, Serialize};

/// Theme preference stored in the per-user config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// Row density of the register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

impl Density {
    /// Register row height in points.
    pub fn row_height(self) -> f32 {
        match self {
            Density::Comfortable => 28.0,
            Density::Compact => 22.0,
        }
    }
}

pub const TEAL: Color32 = Color32::from_rgb(0x0F, 0x5E, 0x5C);
pub const TEAL_DARK_MODE: Color32 = Color32::from_rgb(0x4F, 0xB3, 0xAE);

/// Muted red for decreases, with AA contrast on the theme's surface.
pub fn decrease_color(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(0xF0, 0x8A, 0x80)
    } else {
        Color32::from_rgb(0xA3, 0x2D, 0x24)
    }
}

/// The accent colour for the theme.
pub fn accent(dark: bool) -> Color32 {
    if dark { TEAL_DARK_MODE } else { TEAL }
}

/// Apply the theme to an egui context.
pub fn apply(ctx: &egui::Context, theme: Theme) {
    apply_text_sizes(ctx);
    ctx.set_theme(match theme {
        Theme::System => egui::ThemePreference::System,
        Theme::Light => egui::ThemePreference::Light,
        Theme::Dark => egui::ThemePreference::Dark,
    });
    ctx.style_mut_of(egui::Theme::Light, |s| s.visuals = light());
    ctx.style_mut_of(egui::Theme::Dark, |s| s.visuals = dark());
}

/// Smallest text size anywhere in the app, in logical points.
pub const MIN_TEXT: f32 = 12.0;

/// Text sizes: body 14, small 12 (never below [`MIN_TEXT`]), headings 20.
pub fn apply_text_sizes(ctx: &egui::Context) {
    use egui::{FontFamily, FontId, TextStyle};
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        ctx.style_mut_of(theme, |s| {
            s.text_styles = [
                (
                    TextStyle::Small,
                    FontId::new(MIN_TEXT, FontFamily::Proportional),
                ),
                (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
                (
                    TextStyle::Button,
                    FontId::new(14.0, FontFamily::Proportional),
                ),
                (
                    TextStyle::Heading,
                    FontId::new(20.0, FontFamily::Proportional),
                ),
                (
                    TextStyle::Monospace,
                    FontId::new(14.0, FontFamily::Monospace),
                ),
            ]
            .into();
        });
    }
}

fn light() -> Visuals {
    let mut v = Visuals::light();
    v.panel_fill = Color32::from_rgb(0xF4, 0xF2, 0xEF);
    v.window_fill = Color32::from_rgb(0xFA, 0xF9, 0xF7);
    v.extreme_bg_color = Color32::from_rgb(0xFF, 0xFE, 0xFC);
    v.faint_bg_color = Color32::from_rgb(0xEC, 0xE9, 0xE4);
    v.override_text_color = Some(Color32::from_rgb(0x26, 0x24, 0x21));
    v.selection.bg_fill = Color32::from_rgb(0xCF, 0xE6, 0xE4);
    v.selection.stroke = Stroke::new(1.0, TEAL);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, TEAL);
    v.widgets.active.bg_fill = TEAL;
    v.hyperlink_color = TEAL;
    v
}

fn dark() -> Visuals {
    let mut v = Visuals::dark();
    v.panel_fill = Color32::from_rgb(0x24, 0x22, 0x20);
    v.window_fill = Color32::from_rgb(0x2B, 0x29, 0x26);
    v.extreme_bg_color = Color32::from_rgb(0x1B, 0x1A, 0x18);
    v.faint_bg_color = Color32::from_rgb(0x30, 0x2D, 0x2A);
    v.override_text_color = Some(Color32::from_rgb(0xEC, 0xE8, 0xE2));
    v.selection.bg_fill = Color32::from_rgb(0x1E, 0x4C, 0x4A);
    v.selection.stroke = Stroke::new(1.0, TEAL_DARK_MODE);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, TEAL_DARK_MODE);
    v.widgets.active.bg_fill = TEAL_DARK_MODE;
    v.hyperlink_color = TEAL_DARK_MODE;
    v
}

/// A primary (accent) button.
pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_owned()).color(Color32::WHITE)).fill(TEAL)
}
