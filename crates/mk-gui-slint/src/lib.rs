//! Shows mk-gui frames in a Slint window (ui-slint.md): `ui/gui.slint` (Fluent
//! style) draws each frame's shapes and widgets; widgets keep their slot from frame
//! to frame so a focused field keeps its focus. With the `testing` feature, a
//! harness on Slint's testing backend finds widgets by accessible name and drives
//! them like a user.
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

mod host;
mod render;

#[cfg(feature = "testing")]
pub mod testing;

pub use host::Host;
