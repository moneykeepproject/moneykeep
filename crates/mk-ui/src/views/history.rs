//! History: the audit log in plain words, with Undo and Redo.

use egui::{RichText, Ui};
use serde_json::json;

use super::widgets::Json;
use super::{App, describe_command};

pub(crate) fn view(app: &mut App, ui: &mut Ui) {
    ui.heading("History");
    ui.horizontal(|ui| {
        if ui.button("Undo").clicked() {
            app.undo();
        }
        if ui.button("Redo").clicked() {
            app.redo();
        }
    });
    let entries = app
        .read("history.list", json!({"limit": 200}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    egui::ScrollArea::vertical().show(ui, |ui| {
        egui::Grid::new("history").striped(true).show(ui, |ui| {
            for t in ["When", "Who", "What"] {
                ui.label(RichText::new(t).strong());
            }
            ui.end_row();
            for e in entries {
                let when = crate::fmt::date(&e.str("at").get(..16).unwrap_or("").replace('T', " "));
                ui.label(when);
                ui.label(e.str("actor"));
                let mut what = describe_command(e.str("command"));
                let args = e.at("args");
                if !args.str("sha256").is_empty() && !args.str("name").is_empty() {
                    let sha = args.str("sha256");
                    what.push_str(&format!(
                        " — {} (SHA-256 {})",
                        args.str("name"),
                        sha.get(..12).unwrap_or(sha)
                    ));
                }
                if e.at("undone").as_bool() == Some(true) {
                    what.push_str(" (undone)");
                }
                ui.label(what);
                ui.end_row();
            }
        });
    });
}
