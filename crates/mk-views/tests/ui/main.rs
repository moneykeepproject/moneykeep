//! The desktop UI acceptance tests (app-desktop.md and the screen specs), driving
//! the real `.slint` window on Slint's testing backend (ui-slint.md revision 2).
//! One test binary keeps the build small; each module holds one revision's tests
//! under their AT numbers.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod app_desktop;
mod app_desktop_r20;
mod app_desktop_r22;
mod app_desktop_r23;
mod app_desktop_r24;
mod app_desktop_r27;
mod app_desktop_r31;
mod app_desktop_r4;
mod app_desktop_r6;
mod app_desktop_r7;
mod app_desktop_r8;
mod app_desktop_r9;
mod branding;
mod common;
mod ui_slint;
