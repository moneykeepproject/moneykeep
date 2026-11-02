//! Accessibility vocabulary (named after AccessKit's) used by widget details.

pub use crate::context::Role;

/// How a live region announces changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Live {
    Off,
    Polite,
    Assertive,
}

/// What kind of popup a widget opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HasPopup {
    Menu,
    Listbox,
    Dialog,
}

/// Checked state of a check box or toggle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggled {
    False,
    True,
    Mixed,
}
