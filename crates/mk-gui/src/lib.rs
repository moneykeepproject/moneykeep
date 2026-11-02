//! MoneyKeep's immediate-mode UI layer over Slint (ui-slint.md).
//!
//! Views describe each frame in Rust (`ui.label(..)`, `ui.button(..)`, text fields,
//! grids, scroll areas, dialogs); this crate lays the frame out and hands it to a
//! Slint window (`ui/gui.slint`, Fluent style) as flat lists of shapes and widgets.
//! Widgets are Slint's Fluent widgets with accessible roles and names, so screen
//! readers and the tests (Slint's testing backend) find them by name.
//!
//! Geometry is the one place floating point is the right type: this crate is
//! screen layout only and never touches amounts.
#![allow(clippy::float_arithmetic)]

mod sl {
    #![allow(
        clippy::all,
        clippy::pedantic,
        clippy::restriction,
        clippy::nursery,
        missing_debug_implementations,
        unused_qualifications
    )]
    slint::include_modules!();
}

pub mod accesskit;
mod containers;
mod context;
mod geom;
mod host;
mod image;
mod input;
mod painter;
mod render;
mod response;
mod style;
mod text;
mod ui;
mod widgets;

#[cfg(feature = "testing")]
pub mod testing;

pub use containers::{
    Area, CentralPanel, CollapsingHeader, CollapsingResponse, ComboBox, Frame, Grid, Modal,
    ModalResponse, Panel, Popup, PopupCloseBehavior, ScrollArea, ScrollAreaOutput,
    ScrollBarVisibility, ScrollState, Shadow, SidePanel, Sides, TopBottomPanel, UiKind,
};
pub use context::{
    A11yNode, Context, IdTypeMap, LayerId, Memory, Order, Role, Sense, WidgetInfo, WidgetType,
};
pub use geom::{
    Align, Align2, CornerRadius, Direction, Margin, Pos2, Rect, Vec2, clamp, lerp, pos2, remap,
    remap_clamp, vec2,
};
pub use host::Host;
pub use image::{ColorImage, ImageSource, SizedTexture, TextureHandle, TextureId, TextureOptions};
pub use input::{
    DroppedFile, Event, EventFilter, Id, InputState, Key, KeyboardShortcut, Modifiers,
    MouseWheelUnit, PointerButton, PointerState, RawInput,
};
pub use painter::{CircleShape, Painter, PathShape, RectShape, Shape, TextShape};
pub use response::{InnerResponse, Response};
pub use style::{
    Color32, CursorIcon, FontFamily, FontId, Interaction, ScrollStyle, Selection, Spacing, Stroke,
    StrokeKind, Style, TextStyle, Theme, ThemePreference, Visuals, WidgetVisuals, Widgets,
};
pub use text::{
    CCursor, CCursorRange, Galley, LayoutJob, RichText, TextCursorState, TextEditState, TextFormat,
    WidgetText,
};
pub use ui::{Fonts, Layout, Ui, UiBuilder};
pub use widgets::{
    AboutSlint, Button, Checkbox, FontSelection, Hyperlink, Image, Label, Link, Numeric,
    ProgressBar, RadioButton, Separator, Slider, SliderClamping, Spinner, TextBuffer, TextEdit,
    TextEditInner, TextEditOutput, TextWrapMode, Widget,
};

/// egui-style module paths.
pub mod text_module {
    pub use crate::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
}
pub mod style_module {
    pub use crate::style::ScrollStyle;
}
pub mod scroll_area {
    pub use crate::containers::ScrollBarVisibility;
}
pub mod epaint {
    pub use crate::painter::{CircleShape, PathShape, RectShape, Shape, TextShape};
}
