//! Text with formatting, measured text ("galleys"), and text-field cursor state.

use std::sync::Arc;

use crate::geom::{Rect, Vec2, pos2};
use crate::style::{Color32, FontFamily, FontId, Style, TextStyle};

/// Text with formatting.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RichText {
    pub(crate) text: String,
    pub(crate) size: Option<f32>,
    pub(crate) family: Option<FontFamily>,
    pub(crate) style: Option<TextStyle>,
    pub(crate) strong: bool,
    pub(crate) weak: bool,
    pub(crate) italics: bool,
    pub(crate) underline: bool,
    pub(crate) strikethrough: bool,
    pub(crate) color: Option<Color32>,
    pub(crate) background: Option<Color32>,
}

impl RichText {
    pub fn new(text: impl Into<String>) -> Self {
        RichText {
            text: text.into(),
            ..Default::default()
        }
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn strong(mut self) -> Self {
        self.strong = true;
        self
    }
    pub fn weak(mut self) -> Self {
        self.weak = true;
        self
    }
    pub fn italics(mut self) -> Self {
        self.italics = true;
        self
    }
    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }
    pub fn strikethrough(mut self) -> Self {
        self.strikethrough = true;
        self
    }
    pub fn monospace(mut self) -> Self {
        self.family = Some(FontFamily::Monospace);
        self
    }
    pub fn small(mut self) -> Self {
        self.style = Some(TextStyle::Small);
        self
    }
    pub fn heading(mut self) -> Self {
        self.style = Some(TextStyle::Heading);
        self
    }
    pub fn text_style(mut self, s: TextStyle) -> Self {
        self.style = Some(s);
        self
    }
    pub fn size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }
    pub fn family(mut self, f: FontFamily) -> Self {
        self.family = Some(f);
        self
    }
    pub fn font(mut self, f: FontId) -> Self {
        self.size = Some(f.size);
        self.family = Some(f.family);
        self
    }
    pub fn color(mut self, c: impl Into<Color32>) -> Self {
        self.color = Some(c.into());
        self
    }
    pub fn background_color(mut self, c: impl Into<Color32>) -> Self {
        self.background = Some(c.into());
        self
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    /// The font this text uses in `style`, given a default style.
    pub(crate) fn font_id(&self, style: &Style, default: TextStyle) -> FontId {
        let base = self
            .style
            .clone()
            .or_else(|| style.override_text_style.clone())
            .unwrap_or(default)
            .resolve(style);
        FontId {
            size: self.size.unwrap_or(base.size),
            family: self.family.clone().unwrap_or(base.family),
        }
    }
    /// The colour this text uses in `style`.
    pub(crate) fn resolved_color(&self, style: &Style, fallback: Color32) -> Color32 {
        if let Some(c) = self.color {
            return c;
        }
        if self.weak {
            return style.visuals.weak_text_color();
        }
        if self.strong {
            return style.visuals.strong_text_color();
        }
        fallback
    }
}

impl From<&str> for RichText {
    fn from(s: &str) -> Self {
        RichText::new(s)
    }
}

impl From<&String> for RichText {
    fn from(s: &String) -> Self {
        RichText::new(s.clone())
    }
}

impl From<String> for RichText {
    fn from(s: String) -> Self {
        RichText::new(s)
    }
}

/// Text given to a widget: plain or rich.
#[derive(Debug, Clone, PartialEq)]
pub enum WidgetText {
    Rich(RichText),
    Job(Arc<LayoutJob>),
    Galley(Arc<Galley>),
}

impl Default for WidgetText {
    fn default() -> Self {
        WidgetText::Rich(RichText::default())
    }
}

impl WidgetText {
    pub fn text(&self) -> &str {
        match self {
            WidgetText::Rich(r) => &r.text,
            WidgetText::Job(j) => &j.text,
            WidgetText::Galley(g) => &g.text,
        }
    }
    pub(crate) fn rich(&self) -> RichText {
        match self {
            WidgetText::Rich(r) => r.clone(),
            WidgetText::Job(j) => {
                let mut r = RichText::new(j.text.clone());
                if let Some(s) = j.sections.first() {
                    r.size = Some(s.format.font_id.size);
                    r.family = Some(s.format.font_id.family.clone());
                    r.color = Some(s.format.color);
                }
                r
            }
            WidgetText::Galley(g) => {
                let mut r = RichText::new(g.text.clone());
                r.size = Some(g.font.size);
                r.family = Some(g.font.family.clone());
                r.color = Some(g.color);
                r
            }
        }
    }
    pub fn is_empty(&self) -> bool {
        self.text().is_empty()
    }
}

impl From<&str> for WidgetText {
    fn from(s: &str) -> Self {
        WidgetText::Rich(RichText::new(s))
    }
}
impl From<&String> for WidgetText {
    fn from(s: &String) -> Self {
        WidgetText::Rich(RichText::new(s.clone()))
    }
}
impl From<String> for WidgetText {
    fn from(s: String) -> Self {
        WidgetText::Rich(RichText::new(s))
    }
}
impl From<&mut String> for WidgetText {
    fn from(s: &mut String) -> Self {
        WidgetText::Rich(RichText::new(s.clone()))
    }
}
impl From<RichText> for WidgetText {
    fn from(r: RichText) -> Self {
        WidgetText::Rich(r)
    }
}
impl From<&RichText> for WidgetText {
    fn from(r: &RichText) -> Self {
        WidgetText::Rich(r.clone())
    }
}
impl From<LayoutJob> for WidgetText {
    fn from(j: LayoutJob) -> Self {
        WidgetText::Job(Arc::new(j))
    }
}
impl From<Arc<Galley>> for WidgetText {
    fn from(g: Arc<Galley>) -> Self {
        WidgetText::Galley(g)
    }
}

/// Formatting of a text section.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextFormat {
    pub font_id: FontId,
    pub color: Color32,
    pub italics: bool,
    pub underline: crate::style::Stroke,
    pub strikethrough: crate::style::Stroke,
}

impl TextFormat {
    pub fn simple(font_id: FontId, color: Color32) -> Self {
        TextFormat {
            font_id,
            color,
            ..Default::default()
        }
    }
}

/// One formatted run of a [`LayoutJob`].
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutSection {
    pub byte_range: std::ops::Range<usize>,
    pub format: TextFormat,
}

/// Text with formatted sections, laid out as one unit.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LayoutJob {
    pub text: String,
    pub sections: Vec<LayoutSection>,
    pub wrap_width: f32,
    pub wrap: TextWrapping,
    pub halign: crate::geom::Align,
}

/// How a laid-out text wraps.
#[derive(Debug, Clone, PartialEq)]
pub struct TextWrapping {
    pub max_width: f32,
    pub max_rows: usize,
    pub break_anywhere: bool,
    pub overflow_character: Option<char>,
}

impl Default for TextWrapping {
    fn default() -> Self {
        TextWrapping {
            max_width: f32::INFINITY,
            max_rows: usize::MAX,
            break_anywhere: false,
            overflow_character: Some('…'),
        }
    }
}

impl LayoutJob {
    pub fn simple(text: String, font_id: FontId, color: Color32, wrap_width: f32) -> Self {
        let len = text.len();
        LayoutJob {
            text,
            sections: vec![LayoutSection {
                byte_range: 0..len,
                format: TextFormat::simple(font_id, color),
            }],
            wrap_width,
            wrap: TextWrapping::default(),
            halign: crate::geom::Align::Min,
        }
    }
    pub fn append(&mut self, text: &str, _leading_space: f32, format: TextFormat) {
        let start = self.text.len();
        self.text.push_str(text);
        self.sections.push(LayoutSection {
            byte_range: start..self.text.len(),
            format,
        });
    }
}

/// Measured text, ready to paint.
#[derive(Debug, Clone, PartialEq)]
pub struct Galley {
    pub text: String,
    pub font: FontId,
    pub color: Color32,
    pub size: Vec2,
    /// Where the text sits relative to the paint position (centred and
    /// right-aligned text extends to the left of it).
    pub rect: Rect,
    /// Laid out on several lines.
    pub wrapped: bool,
    /// Cut short with "…".
    pub elided: bool,
    pub halign: crate::geom::Align,
}

impl Galley {
    pub fn size(&self) -> Vec2 {
        self.size
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub(crate) fn new(text: String, font: FontId, color: Color32, size: Vec2) -> Self {
        Galley {
            text,
            font,
            color,
            size,
            rect: Rect::from_min_size(pos2(0.0, 0.0), size),
            wrapped: false,
            elided: false,
            halign: crate::geom::Align::Min,
        }
    }
}

pub mod cursor {
    //! Character cursors in a text field.

    /// A cursor position counted in characters.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct CCursor {
        pub index: usize,
    }

    impl CCursor {
        pub fn new(index: usize) -> Self {
            CCursor { index }
        }
    }

    /// A selection between two cursors.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct CCursorRange {
        pub primary: CCursor,
        pub secondary: CCursor,
    }

    impl CCursorRange {
        pub fn two(min: CCursor, max: CCursor) -> Self {
            CCursorRange {
                primary: max,
                secondary: min,
            }
        }
        pub fn one(c: CCursor) -> Self {
            CCursorRange {
                primary: c,
                secondary: c,
            }
        }
    }
}

pub use cursor::{CCursor, CCursorRange};

/// Cursor state of a text field.
#[derive(Debug, Clone, Default)]
pub struct TextCursorState {
    pub(crate) range: Option<CCursorRange>,
    pub(crate) changed: bool,
}

impl TextCursorState {
    pub fn set_char_range(&mut self, range: Option<CCursorRange>) {
        self.range = range;
        self.changed = true;
    }
    pub fn char_range(&self) -> Option<CCursorRange> {
        self.range
    }
}

/// The remembered state of a text field (its cursor), by widget id.
#[derive(Debug, Clone, Default)]
pub struct TextEditState {
    pub cursor: TextCursorState,
}

impl TextEditState {
    pub fn load(ctx: &crate::Context, id: crate::Id) -> Option<Self> {
        ctx.load_text_state(id)
    }
    pub fn store(self, ctx: &crate::Context, id: crate::Id) {
        ctx.store_text_state(id, self);
    }
}
