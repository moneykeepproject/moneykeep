//! Scheduled transactions (scheduled-transactions.md). Filled in by a later step.

use serde_json::Value;

use super::App;
use super::ui::Ui;

/// Enter an estimate occurrence: its form asks for the amount first.
pub(crate) fn enter_estimate(app: &mut App, o: &Value) {
    let _ = o;
    app.navigate(crate::View::Scheduled);
}

/// Repeat this…: a new schedule from the transaction.
pub(crate) fn repeat_txn(app: &mut App, txn: &str) {
    let _ = txn;
    app.navigate(crate::View::Scheduled);
}

pub(crate) fn view(app: &mut App, ui: &mut Ui) {
    let _ = app;
    ui.title("Scheduled");
}
