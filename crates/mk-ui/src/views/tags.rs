//! Class / Location / Fund pickers (app-desktop revision 16) shared by the edit
//! pop-up and the document editors. Each picker shows while its module is on; with
//! `*.required` on, an empty value is marked before saving.

use egui::Ui;
use serde_json::{Value, json};

use super::App;
use super::widgets::{self, Json};

/// Tag names as typed (empty: no tag).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Tags {
    pub class: String,
    pub location: String,
    pub fund: String,
}

impl Tags {
    /// From a `tag_names` object (`{"class": name|null, ...}`).
    pub(crate) fn from_names(v: &Value) -> Self {
        Self {
            class: v.str("class").to_owned(),
            location: v.str("location").to_owned(),
            fund: v.str("fund").to_owned(),
        }
    }

    /// From an object's `class` / `location` / `fund` texts (document lines keep the
    /// names or ids they were given).
    pub(crate) fn from_fields(v: &Value) -> Self {
        Self {
            class: v.str("class").to_owned(),
            location: v.str("location").to_owned(),
            fund: v.str("fund").to_owned(),
        }
    }

    /// From an object's `class` / `location` / `fund` ids, shown by name (from the
    /// lists as last loaded; unknown ids stay as they are).
    pub(crate) fn from_ids(v: &Value, app: &App) -> Self {
        let l = &app.sales.lists;
        let one = |dim: &str, list: &[Value]| {
            let id = v.str(dim);
            list.iter()
                .find(|x| x.str("id") == id)
                .map_or_else(|| id.to_owned(), |x| x.str("name").to_owned())
        };
        Self {
            class: one("class", &l.classes),
            location: one("location", &l.locations),
            fund: one("fund", &l.funds),
        }
    }

    /// Put the tags of the modules that are on into command arguments. An empty
    /// value is sent as "" so that an edit clears the tag.
    pub(crate) fn apply(&self, args: &mut Value, on: &TagsOn) {
        for (key, list, v) in [
            ("class", &on.classes, &self.class),
            ("location", &on.locations, &self.location),
            ("fund", &on.funds, &self.fund),
        ] {
            if list.is_some() {
                widgets::set(args, key, json!(v.trim()));
            }
        }
    }

    /// Like `apply`, leaving empty values out (for new records).
    pub(crate) fn apply_given(&self, args: &mut Value, on: &TagsOn) {
        for (key, list, v) in [
            ("class", &on.classes, &self.class),
            ("location", &on.locations, &self.location),
            ("fund", &on.funds, &self.fund),
        ] {
            if list.is_some() && !v.trim().is_empty() {
                widgets::set(args, key, json!(v.trim()));
            }
        }
    }
}

/// The pickers to show: active names per module that is on.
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

fn active_names(list: &[Value]) -> Vec<String> {
    super::sales::names(list, true)
}

/// Which pickers are on, with their choices.
pub(crate) fn options(app: &mut App) -> TagsOn {
    super::sales::refresh_lists(app);
    options_of(app)
}

/// Like `options`, from the lists as last loaded.
pub(crate) fn options_of(app: &App) -> TagsOn {
    let l = &app.sales.lists;
    let on = |m: &str| l.modules.iter().any(|x| x == m);
    let (classes, locations, funds) = (on("classes"), on("locations"), on("funds"));
    TagsOn {
        classes: classes.then(|| active_names(&l.classes)),
        locations: locations.then(|| active_names(&l.locations)),
        funds: funds.then(|| active_names(&l.funds)),
        class_required: l.class_required,
        location_required: l.location_required,
    }
}

/// What is missing for the required tags, in words.
pub(crate) fn missing(on: &TagsOn, t: &Tags) -> Option<String> {
    if on.classes.is_some() && on.class_required && t.class.trim().is_empty() {
        return Some("Choose a class.".into());
    }
    if on.locations.is_some() && on.location_required && t.location.trim().is_empty() {
        return Some("Choose a location.".into());
    }
    None
}

/// Grid rows (label, picker) for the pickers that are on; `prefix` starts each
/// picker's accessible name ("Edit" gives "Edit class"). Returns whether one changed.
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
        let label = if required {
            format!("{title} *")
        } else {
            title.to_owned()
        };
        widgets::form_label(ui, &label);
        let name = if prefix.is_empty() {
            title.to_owned()
        } else {
            format!("{prefix} {}", title.to_lowercase())
        };
        ui.horizontal(|ui| {
            changed |= picker(ui, &name, v, list);
            if required && v.trim().is_empty() {
                widgets::error_text(ui, "Required");
            }
        });
        ui.end_row();
    }
    changed
}

/// One compact picker: "None" plus the names.
pub(crate) fn picker(ui: &mut Ui, name: &str, v: &mut String, list: &[String]) -> bool {
    let before = v.clone();
    let shown = if v.is_empty() {
        "None".to_owned()
    } else {
        v.clone()
    };
    egui::ComboBox::from_id_salt(("tag-pick", name))
        .selected_text(shown)
        .width(180.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(v, String::new(), "None");
            for o in list {
                ui.selectable_value(v, o.clone(), o);
            }
        })
        .response
        .accessible_name(name);
    *v != before
}
