//! Class / Location / Fund pickers (app-desktop.md revision 16) shared by the
//! transaction pop-up, schedules and the document editors.

use serde_json::{Value, json};

use super::App;
use super::form::set;
use super::lists::names;
use super::ui::Ui;
use super::util::Json;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Tags {
    pub class: String,
    pub location: String,
    pub fund: String,
}

impl Tags {
    /// From a split's `tag_names` (or a record's class/location/fund names).
    pub(crate) fn from_names(v: &Value) -> Self {
        Tags {
            class: v.str("class").to_owned(),
            location: v.str("location").to_owned(),
            fund: v.str("fund").to_owned(),
        }
    }

    /// From ids, named through the lists.
    pub(crate) fn from_ids(v: &Value, app: &mut App) -> Self {
        let l = app.lists().clone();
        let one = |dim: &str, list: &[Value]| {
            let id = v.str(dim);
            list.iter()
                .find(|x| x.str("id") == id)
                .map_or_else(|| id.to_owned(), |x| x.str("name").to_owned())
        };
        Tags {
            class: one("class", &l.classes),
            location: one("location", &l.locations),
            fund: one("fund", &l.funds),
        }
    }

    /// Set every offered tag on `args` (empty clears).
    pub(crate) fn apply(&self, args: &mut Value, on: &TagsOn) {
        for (key, list, v) in [
            ("class", &on.classes, &self.class),
            ("location", &on.locations, &self.location),
            ("fund", &on.funds, &self.fund),
        ] {
            if list.is_some() {
                set(args, key, json!(v.trim()));
            }
        }
    }

    /// Set the offered tags that have a value.
    pub(crate) fn apply_given(&self, args: &mut Value, on: &TagsOn) {
        for (key, list, v) in [
            ("class", &on.classes, &self.class),
            ("location", &on.locations, &self.location),
            ("fund", &on.funds, &self.fund),
        ] {
            if list.is_some() && !v.trim().is_empty() {
                set(args, key, json!(v.trim()));
            }
        }
    }
}

/// Which pickers show (their names) and which are required.
#[derive(Debug, Clone, Default)]
pub(crate) struct TagsOn {
    pub classes: Option<Vec<String>>,
    pub locations: Option<Vec<String>>,
    pub funds: Option<Vec<String>>,
    pub class_required: bool,
    pub location_required: bool,
}

impl TagsOn {
    pub(crate) fn any(&self) -> bool {
        self.classes.is_some() || self.locations.is_some() || self.funds.is_some()
    }
}

pub(crate) fn options(app: &mut App) -> TagsOn {
    let l = app.lists().clone();
    let on = |m: &str| l.modules.iter().any(|x| x == m);
    TagsOn {
        classes: on("classes").then(|| names(&l.classes, true)),
        locations: on("locations").then(|| names(&l.locations, true)),
        funds: on("funds").then(|| names(&l.funds, true)),
        class_required: l.class_required,
        location_required: l.location_required,
    }
}

pub(crate) fn missing(on: &TagsOn, t: &Tags) -> Option<String> {
    if on.classes.is_some() && on.class_required && t.class.trim().is_empty() {
        return Some("Choose a class.".into());
    }
    if on.locations.is_some() && on.location_required && t.location.trim().is_empty() {
        return Some("Choose a location.".into());
    }
    None
}

/// The pickers as form rows; returns whether a value changed.
pub(crate) fn rows(ui: &mut Ui, on: &TagsOn, t: &mut Tags, prefix: &str) -> bool {
    let mut changed = false;
    for (title, list, required, v) in [
        ("Class", &on.classes, on.class_required, &mut t.class),
        (
            "Location",
            &on.locations,
            on.location_required,
            &mut t.location,
        ),
        ("Fund", &on.funds, false, &mut t.fund),
    ] {
        let Some(list) = list else {
            continue;
        };
        let caption = if required {
            format!("{title} *")
        } else {
            title.to_owned()
        };
        let name = if prefix.is_empty() {
            title.to_owned()
        } else {
            format!("{prefix} {}", title.to_lowercase())
        };
        ui.form(&caption, |ui| {
            changed |= picker(ui, &name, v, list);
            if required && v.trim().is_empty() {
                ui.error_text("Required");
            }
        });
    }
    changed
}

/// One picker with a None choice.
pub(crate) fn picker(ui: &mut Ui, name: &str, v: &mut String, list: &[String]) -> bool {
    super::form::pick(ui, name, v, list, Some("None"))
}
