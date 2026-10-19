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

/// A password or recovery key typed by the user. Its text is never shown in debug
/// output.
#[derive(Clone, PartialEq, Eq)]
pub enum UiSecret {
    Password(String),
    RecoveryKey(String),
}

impl std::fmt::Debug for UiSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            UiSecret::Password(_) => "UiSecret::Password(…)",
            UiSecret::RecoveryKey(_) => "UiSecret::RecoveryKey(…)",
        })
    }
}

/// Key operations on the open book (book-encryption.md session operations).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecurityOp {
    /// Protect the open plain book; returns the recovery key when asked for.
    Encrypt {
        password: String,
        recovery: bool,
    },
    ChangePassword {
        current: UiSecret,
        new: String,
    },
    /// Returns the new recovery key.
    NewRecoveryKey {
        current: UiSecret,
    },
    RemoveRecoveryKey {
        current: UiSecret,
    },
    /// Check the secret only (before asking where to save an unencrypted copy).
    Verify {
        current: UiSecret,
    },
    SaveUnencryptedCopy {
        path: String,
    },
    RemoveEncryption {
        current: UiSecret,
    },
}

fn unsupported() -> UiError {
    UiError::new("unsupported", "Password protection is not available here.")
}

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
        } else if self.code == "book_in_use" {
            "This book is open in another MoneyKeep window.".to_owned()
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
    /// Create a password-protected book at `path` and open it; returns the recovery
    /// key when one was asked for.
    fn create_protected_book(
        &mut self,
        _path: &str,
        _name: &str,
        _currency: &str,
        _password: &str,
        _recovery: bool,
    ) -> Result<Option<String>, UiError> {
        Err(unsupported())
    }
    /// Open a password-protected book with its password or recovery key.
    fn open_book_with(&mut self, _path: &str, _secret: &UiSecret) -> Result<(), UiError> {
        Err(unsupported())
    }
    /// Whether the file at `path` is a password-protected book (from its first
    /// bytes); `None` when it cannot be read.
    fn is_protected_file(&self, _path: &str) -> Option<bool> {
        Some(false)
    }
    /// Whether the open book is password protected, and whether it has a recovery key.
    fn protection(&self) -> (bool, bool) {
        (false, false)
    }
    /// Run a key operation on the open book.
    fn security(&mut self, _op: SecurityOp) -> Result<Option<String>, UiError> {
        Err(unsupported())
    }
    /// Replace a damaged book with `<path>.prev` (keeping the damaged file as
    /// `<path>.damaged`) and open it.
    fn open_previous(&mut self, _path: &str, _secret: &UiSecret) -> Result<(), UiError> {
        Err(unsupported())
    }
}
