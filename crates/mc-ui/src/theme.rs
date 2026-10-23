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

/// Scroll bar width in points (revision 27): default, smallest and largest.
pub const SCROLL_WIDTH_DEFAULT: u32 = 14;
pub const SCROLL_WIDTH_MIN: u32 = 6;
pub const SCROLL_WIDTH_MAX: u32 = 30;
/// The scroll handle is never shorter than this (points).
pub const SCROLL_HANDLE_MIN: f32 = 24.0;

/// A configured scroll bar width kept within 6–30.
pub fn clamp_scroll_width(width: u32) -> u32 {
    width.clamp(SCROLL_WIDTH_MIN, SCROLL_WIDTH_MAX)
}

/// Every scroll area's bars (revision 27): solid (they take their own space and are
/// shown whenever the content overflows, without hovering), `width` points wide,
/// with a handle at least 24 points long drawn in the widgets' foreground colour
/// (darker / brighter on hover and while dragging) on a track of
/// `extreme_bg_color`.
pub fn scroll_style(width: u32) -> egui::style::ScrollStyle {
    let mut s = egui::style::ScrollStyle::solid();
    s.bar_width = clamp_scroll_width(width) as f32;
    s.handle_min_length = SCROLL_HANDLE_MIN;
    s.foreground_color = true;
    s
}

/// Apply the scroll bar style to both themes; does nothing when already applied.
pub fn apply_scroll(ctx: &egui::Context, width: u32) {
    let wanted = scroll_style(width);
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let current = ctx.style_of(theme).spacing.scroll;
        if current.bar_width != wanted.bar_width
            || current.floating
            || !current.foreground_color
            || current.handle_min_length != wanted.handle_min_length
        {
            ctx.style_mut_of(theme, |s| s.spacing.scroll = wanted);
        }
    }
}

/// Background of text fields (and other "canvas" surfaces): the near-white /
/// near-black field colour. `extreme_bg_color` is the scroll track instead.
pub fn field_bg(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(0x1B, 0x1A, 0x18)
    } else {
        Color32::from_rgb(0xFF, 0xFE, 0xFC)
    }
}

/// The scroll bar track: a tone distinct from the panel and window surfaces.
pub fn scroll_track(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(0x40, 0x3D, 0x39)
    } else {
        Color32::from_rgb(0xDB, 0xD7, 0xD1)
    }
}

/// Relative luminance of a colour (WCAG 2.2 definition). Colour math, not money.
#[allow(clippy::float_arithmetic)]
pub fn luminance(c: Color32) -> f64 {
    let ch = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
}

/// WCAG contrast ratio of two opaque colours (1 to 21). Colour math, not money.
#[allow(clippy::float_arithmetic)]
pub fn contrast(a: Color32, b: Color32) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// The theme's visuals (light or dark), as [`apply`] sets them.
pub fn visuals(dark: bool) -> Visuals {
    if dark { self::dark() } else { light() }
}

fn light() -> Visuals {
    let mut v = Visuals::light();
    v.panel_fill = Color32::from_rgb(0xF4, 0xF2, 0xEF);
    v.window_fill = Color32::from_rgb(0xFA, 0xF9, 0xF7);
    v.extreme_bg_color = scroll_track(false);
    v.text_edit_bg_color = Some(field_bg(false));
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
    v.extreme_bg_color = scroll_track(true);
    v.text_edit_bg_color = Some(field_bg(true));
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

#[cfg(test)]
#[allow(clippy::float_arithmetic)]
mod scroll_tests {
    use super::{
        SCROLL_HANDLE_MIN, clamp_scroll_width, contrast, field_bg, scroll_style, scroll_track,
        visuals,
    };

    /// Revision 27: the handle (inactive, hovered and dragged) has at least 3:1
    /// contrast against the track, and the track is a tone distinct from the panel
    /// and window surfaces, in both themes.
    #[test]
    fn scroll_bar_colours_have_contrast_in_both_themes_revision_27() {
        for dark in [false, true] {
            let v = visuals(dark);
            let track = v.extreme_bg_color;
            assert_eq!(track, scroll_track(dark));
            for (state, w) in [
                ("inactive", &v.widgets.inactive),
                ("hovered", &v.widgets.hovered),
                ("active", &v.widgets.active),
            ] {
                let ratio = contrast(w.fg_stroke.color, track);
                assert!(ratio >= 3.0, "dark={dark} {state}: {ratio:.2}");
            }
            // Hover and drag make the handle stand out more, never less.
            let rest = contrast(v.widgets.inactive.fg_stroke.color, track);
            assert!(contrast(v.widgets.hovered.fg_stroke.color, track) >= rest);
            assert!(contrast(v.widgets.active.fg_stroke.color, track) >= rest);
            for surface in [v.panel_fill, v.window_fill] {
                let ratio = contrast(track, surface);
                assert!(ratio >= 1.2, "dark={dark}: track vs surface {ratio:.2}");
            }
            // Text fields keep their own background.
            assert_eq!(v.text_edit_bg_color(), field_bg(dark));
        }
    }

    #[test]
    fn scroll_style_is_solid_and_clamped_revision_27() {
        let s = scroll_style(24);
        assert!(!s.floating);
        assert!(s.foreground_color);
        assert_eq!(s.bar_width, 24.0);
        assert_eq!(s.handle_min_length, SCROLL_HANDLE_MIN);
        assert_eq!(scroll_style(2).bar_width, 6.0);
        assert_eq!(scroll_style(99).bar_width, 30.0);
        assert_eq!(clamp_scroll_width(14), 14);
    }

    #[test]
    fn contrast_matches_known_values() {
        let r = contrast(egui::Color32::BLACK, egui::Color32::WHITE);
        assert!((r - 21.0).abs() < 0.01, "{r}");
        assert!((contrast(egui::Color32::WHITE, egui::Color32::WHITE) - 1.0).abs() < 1e-9);
    }
}
