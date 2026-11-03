//! The desktop UI acceptance tests (app-desktop.md and the screen specs), driving
//! the real `.slint` window on Slint's testing backend (ui-slint.md revision 2).
//! One test binary keeps the build small; each module holds one revision's tests
//! under their AT numbers.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod app_desktop;
mod branding;
mod common;
mod ui_slint;
