//! Colours, strokes, text styles and the visual theme.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::geom::{CornerRadius, Margin, Vec2, vec2};

/// An sRGB colour with premultiplied-free alpha (straight alpha).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Color32 {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

impl Color32 {
    pub const TRANSPARENT: Color32 = Color32::from_rgba_unmultiplied(0, 0, 0, 0);
    pub const BLACK: Color32 = Color32::from_rgb(0, 0, 0);
    pub const WHITE: Color32 = Color32::from_rgb(255, 255, 255);
    pub const GRAY: Color32 = Color32::from_rgb(160, 160, 160);
    pub const DARK_GRAY: Color32 = Color32::from_rgb(96, 96, 96);
    pub const LIGHT_GRAY: Color32 = Color32::from_rgb(220, 220, 220);
    pub const RED: Color32 = Color32::from_rgb(255, 0, 0);
    pub const GREEN: Color32 = Color32::from_rgb(0, 255, 0);
    pub const BLUE: Color32 = Color32::from_rgb(0, 0, 255);
    pub const YELLOW: Color32 = Color32::from_rgb(255, 255, 0);
    pub const PLACEHOLDER: Color32 = Color32::from_rgba_unmultiplied(64, 254, 0, 128);

    pub const fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Color32 { r, g, b, a: 255 }
    }
    pub const fn from_rgba_unmultiplied(r: u8, g: u8, b: u8, a: u8) -> Self {
        Color32 { r, g, b, a }
    }
    pub const fn from_rgba_premultiplied(r: u8, g: u8, b: u8, a: u8) -> Self {
        Color32 { r, g, b, a }
    }
    pub const fn from_gray(l: u8) -> Self {
        Color32::from_rgb(l, l, l)
    }
    pub const fn from_black_alpha(a: u8) -> Self {
        Color32::from_rgba_unmultiplied(0, 0, 0, a)
    }
    pub const fn from_white_alpha(a: u8) -> Self {
        Color32::from_rgba_unmultiplied(255, 255, 255, a)
    }
    pub const fn r(&self) -> u8 {
        self.r
    }
    pub const fn g(&self) -> u8 {
        self.g
    }
    pub const fn b(&self) -> u8 {
        self.b
    }
    pub const fn a(&self) -> u8 {
        self.a
    }
    pub fn to_array(&self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }
    pub fn is_opaque(&self) -> bool {
        self.a == 255
    }
    /// Multiply the alpha by `f` (0–1).
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn gamma_multiply(self, f: f32) -> Self {
        let a = (f32::from(self.a) * f.clamp(0.0, 1.0)).round() as u8;
        Color32 { a, ..self }
    }
    pub fn linear_multiply(self, f: f32) -> Self {
        self.gamma_multiply(f)
    }
    /// Mix towards `other` by `t` (0–1).
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn lerp_to_gamma(self, other: Color32, t: f32) -> Self {
        let m = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
        Color32 {
            r: m(self.r, other.r),
            g: m(self.g, other.g),
            b: m(self.b, other.b),
            a: m(self.a, other.a),
        }
    }
    pub fn additive(self) -> Self {
        self
    }
}

/// A line's width and colour.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Stroke {
    pub width: f32,
    pub color: Color32,
}

impl Stroke {
    pub const NONE: Stroke = Stroke {
        width: 0.0,
        color: Color32::TRANSPARENT,
    };
    pub fn new(width: f32, color: impl Into<Color32>) -> Self {
        Stroke {
            width,
            color: color.into(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.width <= 0.0 || self.color.a() == 0
    }
}

impl From<(f32, Color32)> for Stroke {
    fn from((width, color): (f32, Color32)) -> Self {
        Stroke { width, color }
    }
}

/// Where a rectangle's outline goes relative to its edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrokeKind {
    Inside,
    Middle,
    Outside,
}

/// A font family.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum FontFamily {
    #[default]
    Proportional,
    Monospace,
    Name(Arc<str>),
}

/// A font: size in points and family.
#[derive(Debug, Clone, PartialEq)]
pub struct FontId {
    pub size: f32,
    pub family: FontFamily,
}

impl Default for FontId {
    fn default() -> Self {
        FontId::proportional(14.0)
    }
}

impl FontId {
    pub fn new(size: f32, family: FontFamily) -> Self {
        FontId { size, family }
    }
    pub fn proportional(size: f32) -> Self {
        FontId::new(size, FontFamily::Proportional)
    }
    pub fn monospace(size: f32) -> Self {
        FontId::new(size, FontFamily::Monospace)
    }
    pub fn is_mono(&self) -> bool {
        self.family == FontFamily::Monospace
    }
}

/// Named text styles.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TextStyle {
    Small,
    Body,
    Monospace,
    Button,
    Heading,
    Name(Arc<str>),
}

impl TextStyle {
    /// The font this style stands for in `style`.
    pub fn resolve(&self, style: &Style) -> FontId {
        style
            .text_styles
            .get(self)
            .cloned()
            .unwrap_or_else(|| FontId::proportional(14.0))
    }
}

/// The look of an interactive widget in one state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidgetVisuals {
    pub bg_fill: Color32,
    pub weak_bg_fill: Color32,
    pub bg_stroke: Stroke,
    pub fg_stroke: Stroke,
    pub corner_radius: CornerRadius,
    pub expansion: f32,
}

impl WidgetVisuals {
    pub fn text_color(&self) -> Color32 {
        self.fg_stroke.color
    }
}

/// Widget visuals per state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Widgets {
    pub noninteractive: WidgetVisuals,
    pub inactive: WidgetVisuals,
    pub hovered: WidgetVisuals,
    pub active: WidgetVisuals,
    pub open: WidgetVisuals,
}

/// Selection colours.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Selection {
    pub bg_fill: Color32,
    pub stroke: Stroke,
}

/// Colours of the theme.
#[derive(Debug, Clone, PartialEq)]
pub struct Visuals {
    pub dark_mode: bool,
    pub override_text_color: Option<Color32>,
    pub widgets: Widgets,
    pub selection: Selection,
    pub hyperlink_color: Color32,
    pub faint_bg_color: Color32,
    pub extreme_bg_color: Color32,
    pub text_edit_bg_color: Option<Color32>,
    pub code_bg_color: Color32,
    pub warn_fg_color: Color32,
    pub error_fg_color: Color32,
    pub window_fill: Color32,
    pub window_stroke: Stroke,
    pub panel_fill: Color32,
    pub window_corner_radius: CornerRadius,
    pub popup_shadow: crate::containers::Shadow,
    pub window_shadow: crate::containers::Shadow,
}

fn wv(bg: Color32, stroke: Stroke, fg: Color32) -> WidgetVisuals {
    WidgetVisuals {
        bg_fill: bg,
        weak_bg_fill: bg,
        bg_stroke: stroke,
        fg_stroke: Stroke::new(1.0, fg),
        corner_radius: CornerRadius(4.0),
        expansion: 0.0,
    }
}

impl Visuals {
    pub fn light() -> Self {
        Visuals {
            dark_mode: false,
            override_text_color: None,
            widgets: Widgets {
                noninteractive: wv(
                    Color32::from_gray(248),
                    Stroke::new(1.0, Color32::from_gray(190)),
                    Color32::from_gray(80),
                ),
                inactive: wv(
                    Color32::from_gray(230),
                    Stroke::new(1.0, Color32::from_gray(180)),
                    Color32::from_gray(60),
                ),
                hovered: wv(
                    Color32::from_gray(220),
                    Stroke::new(1.0, Color32::from_gray(105)),
                    Color32::BLACK,
                ),
                active: wv(
                    Color32::from_gray(165),
                    Stroke::new(1.0, Color32::BLACK),
                    Color32::BLACK,
                ),
                open: wv(
                    Color32::from_gray(220),
                    Stroke::new(1.0, Color32::from_gray(160)),
                    Color32::BLACK,
                ),
            },
            selection: Selection {
                bg_fill: Color32::from_rgb(144, 209, 255),
                stroke: Stroke::new(1.0, Color32::from_rgb(0, 83, 125)),
            },
            hyperlink_color: Color32::from_rgb(0, 155, 255),
            faint_bg_color: Color32::from_gray(245),
            extreme_bg_color: Color32::from_gray(255),
            text_edit_bg_color: None,
            code_bg_color: Color32::from_gray(230),
            warn_fg_color: Color32::from_rgb(255, 100, 0),
            error_fg_color: Color32::from_rgb(255, 0, 0),
            window_fill: Color32::from_gray(248),
            window_stroke: Stroke::new(1.0, Color32::from_gray(190)),
            panel_fill: Color32::from_gray(248),
            window_corner_radius: CornerRadius(6.0),
            popup_shadow: crate::containers::Shadow,
            window_shadow: crate::containers::Shadow,
        }
    }

    pub fn dark() -> Self {
        Visuals {
            dark_mode: true,
            override_text_color: None,
            widgets: Widgets {
                noninteractive: wv(
                    Color32::from_gray(27),
                    Stroke::new(1.0, Color32::from_gray(60)),
                    Color32::from_gray(140),
                ),
                inactive: wv(
                    Color32::from_gray(60),
                    Stroke::new(1.0, Color32::from_gray(80)),
                    Color32::from_gray(180),
                ),
                hovered: wv(
                    Color32::from_gray(70),
                    Stroke::new(1.0, Color32::from_gray(150)),
                    Color32::from_gray(240),
                ),
                active: wv(
                    Color32::from_gray(55),
                    Stroke::new(1.0, Color32::WHITE),
                    Color32::WHITE,
                ),
                open: wv(
                    Color32::from_gray(45),
                    Stroke::new(1.0, Color32::from_gray(60)),
                    Color32::from_gray(210),
                ),
            },
            selection: Selection {
                bg_fill: Color32::from_rgb(0, 92, 128),
                stroke: Stroke::new(1.0, Color32::from_rgb(192, 222, 255)),
            },
            hyperlink_color: Color32::from_rgb(90, 170, 255),
            faint_bg_color: Color32::from_gray(35),
            extreme_bg_color: Color32::from_gray(10),
            text_edit_bg_color: None,
            code_bg_color: Color32::from_gray(64),
            warn_fg_color: Color32::from_rgb(255, 143, 0),
            error_fg_color: Color32::from_rgb(255, 0, 0),
            window_fill: Color32::from_gray(27),
            window_stroke: Stroke::new(1.0, Color32::from_gray(60)),
            panel_fill: Color32::from_gray(27),
            window_corner_radius: CornerRadius(6.0),
            popup_shadow: crate::containers::Shadow,
            window_shadow: crate::containers::Shadow,
        }
    }

    /// The normal text colour.
    pub fn text_color(&self) -> Color32 {
        self.override_text_color
            .unwrap_or(self.widgets.noninteractive.fg_stroke.color)
    }
    /// Muted text.
    pub fn weak_text_color(&self) -> Color32 {
        self.text_color().gamma_multiply(0.6)
    }
    /// Emphasised text.
    pub fn strong_text_color(&self) -> Color32 {
        if self.dark_mode {
            Color32::WHITE
        } else {
            Color32::BLACK
        }
    }
    /// Background of text fields.
    pub fn text_edit_bg_color(&self) -> Color32 {
        self.text_edit_bg_color.unwrap_or(self.extreme_bg_color)
    }
}

/// Scroll bar style.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollStyle {
    pub floating: bool,
    pub bar_width: f32,
    pub handle_min_length: f32,
    pub foreground_color: bool,
    pub bar_inner_margin: f32,
    pub bar_outer_margin: f32,
}

impl ScrollStyle {
    pub fn solid() -> Self {
        ScrollStyle {
            floating: false,
            bar_width: 14.0,
            handle_min_length: 24.0,
            foreground_color: true,
            bar_inner_margin: 2.0,
            bar_outer_margin: 0.0,
        }
    }
}

impl ScrollStyle {
    /// Width the bar takes from the content.
    pub fn allocated_width(&self) -> f32 {
        self.bar_width + self.bar_inner_margin + self.bar_outer_margin
    }
}

impl Default for ScrollStyle {
    fn default() -> Self {
        ScrollStyle::solid()
    }
}

/// Sizes and gaps.
#[derive(Debug, Clone, PartialEq)]
pub struct Spacing {
    pub item_spacing: Vec2,
    pub button_padding: Vec2,
    pub interact_size: Vec2,
    pub indent: f32,
    pub combo_width: f32,
    pub text_edit_width: f32,
    pub icon_width: f32,
    pub icon_spacing: f32,
    pub slider_width: f32,
    pub menu_margin: Margin,
    pub window_margin: Margin,
    pub scroll: ScrollStyle,
}

impl Default for Spacing {
    fn default() -> Self {
        Spacing {
            item_spacing: vec2(8.0, 4.0),
            button_padding: vec2(12.0, 4.0),
            interact_size: vec2(40.0, 28.0),
            indent: 18.0,
            combo_width: 120.0,
            text_edit_width: 280.0,
            icon_width: 18.0,
            icon_spacing: 6.0,
            slider_width: 120.0,
            menu_margin: Margin::same(6),
            window_margin: Margin::same(12),
            scroll: ScrollStyle::solid(),
        }
    }
}

/// Interaction settings.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Interaction {
    pub selectable_labels: bool,
}

/// The whole style.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub text_styles: BTreeMap<TextStyle, FontId>,
    pub override_text_style: Option<TextStyle>,
    pub spacing: Spacing,
    pub visuals: Visuals,
    pub interaction: Interaction,
    pub wrap: Option<bool>,
}

impl Default for Style {
    fn default() -> Self {
        Style::with_visuals(Visuals::light())
    }
}

impl Style {
    pub fn with_visuals(visuals: Visuals) -> Self {
        let text_styles = [
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Heading, FontId::proportional(20.0)),
            (TextStyle::Monospace, FontId::monospace(14.0)),
        ]
        .into();
        Style {
            text_styles,
            override_text_style: None,
            spacing: Spacing::default(),
            visuals,
            interaction: Interaction::default(),
            wrap: None,
        }
    }
    /// The widget look for a response's state.
    pub fn interact(&self, r: &crate::Response) -> &WidgetVisuals {
        if !r.enabled {
            &self.visuals.widgets.noninteractive
        } else if r.dragged() {
            &self.visuals.widgets.active
        } else if r.hovered() || r.has_focus() {
            &self.visuals.widgets.hovered
        } else {
            &self.visuals.widgets.inactive
        }
    }
    pub fn body_size(&self) -> f32 {
        TextStyle::Body.resolve(self).size
    }
}

/// Light or dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
}

/// Which theme to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

/// Mouse cursor shapes (informational: the window shows the pointer per item).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorIcon {
    #[default]
    Default,
    PointingHand,
    Grab,
    Grabbing,
    ResizeHorizontal,
    ResizeVertical,
    ResizeNwSe,
    Text,
    Move,
}
