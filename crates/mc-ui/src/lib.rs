//! MoneyKeep desktop UI (spec: app-desktop.md).
//!
//! The UI never touches storage and never computes business results. Every change to
//! a book goes through a [`Backend`], which runs registry commands (actor `app`); the
//! views show what those commands return. The app crate supplies a backend that runs
//! commands on a worker thread and owns files, dialogs and config; tests use an
//! in-process backend.

pub mod fmt;
mod layout;
pub mod theme;
mod views;

pub use theme::{Density, Theme};
pub use views::{App, AppEvent, FileRequest, Screen, UserConfig, View};

use serde_json::Value;

/// A command error as the UI shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct UiError {
    pub code: String,
    pub message: String,
}

impl UiError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into(),
        }
    }

    /// Plain words for the user.
    pub fn display(&self) -> String {
        if self.code == "busy" {
            format!("The book is busy: {}", self.message)
        } else {
            self.message.clone()
        }
    }
}

/// Runs registry commands against the open book.
pub trait Backend {
    /// Run one command and wait for its result.
    fn invoke(&mut self, command: &str, args: Value) -> Result<Value, UiError>;
    /// The open book's display name, or `None` when no book is open.
    fn book_name(&self) -> Option<String>;
    /// Create a book at `path` and open it.
    fn create_book(&mut self, path: &str, name: &str, currency: &str) -> Result<(), UiError>;
    /// Open the book at `path`.
    fn open_book(&mut self, path: &str) -> Result<(), UiError>;
    /// Close the open book.
    fn close_book(&mut self);
}
