//! Settings → Templates (app-desktop revision 16): document templates for invoices,
//! estimates, credit memos, statements and purchase orders — accent colour, font,
//! what to show, payment instructions, footer and logo — and the default template.

use base64::Engine;
use egui::{RichText, Ui};
use serde_json::{Value, json};

use super::sales::{choice, text_row};
use super::widgets::{self, Json};
use super::{App, AppEvent};

const FONTS: [(&str, &str); 2] = [("helvetica", "Helvetica"), ("times", "Times")];

/// (key in `show`, label)
const SHOW: [(&str, &str); 6] = [
    ("terms", "Show terms"),
    ("due_date", "Show due date"),
    ("sku", "Show SKU"),
    ("quantity_rate", "Show quantity and rate"),
    ("customer_email", "Show customer email"),
    ("payment_instructions", "Show payment instructions"),
];

/// The logo limits, as stated next to the upload button.
pub(crate) const LOGO_LIMITS: &str = "PNG or JPEG, at most 512 KB and 2,000 × 2,000 pixels.";

#[derive(Debug, Clone, Default)]
pub(crate) struct TemplateForm {
    /// Editing this template (id); `None` for a new one.
    pub editing: Option<String>,
    pub name: String,
    pub accent: String,
    pub font: usize,
    pub show: Vec<(String, bool)>,
    pub payment_instructions: String,
    pub footer: String,
    pub error: Option<String>,
}

#[derive(Default)]
pub(crate) struct TemplatesState {
    pub form: Option<TemplateForm>,
    /// The last logo upload's refusal (shown under the logo).
    pub logo_error: Option<String>,
    /// The logo preview texture for (template id, generation).
    preview: Option<((String, u64), egui::TextureHandle)>,
}

impl std::fmt::Debug for TemplatesState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TemplatesState")
            .field("form", &self.form)
            .field("logo_error", &self.logo_error)
            .finish_non_exhaustive()
    }
}

fn form_from(t: &Value) -> TemplateForm {
    TemplateForm {
        editing: Some(t.str("id").to_owned()),
        name: t.str("name").to_owned(),
        accent: t.str("accent_color").to_owned(),
        font: FONTS.iter().position(|f| f.0 == t.str("font")).unwrap_or(0),
        show: SHOW
            .iter()
            .map(|(k, _)| ((*k).to_owned(), t.at("show").at(k).as_bool() == Some(true)))
            .collect(),
        payment_instructions: t.str("payment_instructions").to_owned(),
        footer: t.str("footer").to_owned(),
        error: None,
    }
}

fn new_form() -> TemplateForm {
    TemplateForm {
        show: SHOW
            .iter()
            .map(|(k, _)| ((*k).to_owned(), !matches!(*k, "sku" | "customer_email")))
            .collect(),
        ..TemplateForm::default()
    }
}

/// Upload a logo file for a template (the app calls this after `ChooseLogoFile`).
pub(crate) fn set_logo(app: &mut App, template: &str, bytes: &[u8]) {
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    match app.run(
        "template.set_logo",
        json!({"template": template, "content_base64": b64}),
    ) {
        Ok(_) => app.templates.logo_error = None,
        Err(e) => app.templates.logo_error = Some(e.display()),
    }
}

pub(crate) fn settings_section(app: &mut App, ui: &mut Ui) {
    let list = app
        .read("template.list", json!({}))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    ui.label("Templates set the look of invoices, estimates, credit memos, statements and purchase orders.");
    default_picker(app, ui, &list);
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        if ui.add(crate::theme::primary("New template…")).clicked() {
            app.templates.form = Some(new_form());
            app.templates.logo_error = None;
        }
        for t in &list {
            let editing = app
                .templates
                .form
                .as_ref()
                .and_then(|f| f.editing.as_deref())
                == Some(t.str("id"));
            let resp = ui.selectable_label(editing, t.str("name"));
            let name = format!("Template {}", t.str("name"));
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, editing, &name)
            });
            if resp.clicked() {
                app.templates.form = Some(form_from(t));
                app.templates.logo_error = None;
            }
        }
    });
    if list.is_empty() && app.templates.form.is_none() {
        ui.label(widgets::secondary(
            ui,
            "No templates yet; documents use the built-in look.",
        ));
    }
    editor(app, ui);
}

fn default_picker(app: &mut App, ui: &mut Ui, list: &[Value]) {
    let current = app
        .read("module.settings", json!({"module": "invoicing"}))
        .and_then(|s| {
            s.list("settings")
                .iter()
                .find(|x| x.str("key") == "invoicing.default_template")
                .map(|x| x.at("value").as_str().unwrap_or_default().to_owned())
        })
        .unwrap_or_default();
    let shown = list
        .iter()
        .find(|t| t.str("id") == current)
        .map_or("Built-in", |t| t.str("name"))
        .to_owned();
    let mut picked: Option<Value> = None;
    ui.horizontal(|ui| {
        widgets::form_label(ui, "Default template");
        egui::ComboBox::from_id_salt("default-template")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(current.is_empty(), "Built-in")
                    .clicked()
                {
                    picked = Some(Value::Null);
                }
                for t in list {
                    if ui
                        .selectable_label(t.str("id") == current, t.str("name"))
                        .clicked()
                    {
                        picked = Some(json!(t.str("id")));
                    }
                }
            })
            .response
            .accessible_name("Default template");
    });
    if let Some(v) = picked {
        if let Err(e) = app.run(
            "module.set_setting",
            json!({"key": "invoicing.default_template", "value": v}),
        ) {
            app.notify_error(&e);
        }
    }
}

/// `#RRGGBB` → colour (for the swatch and preview only).
fn swatch(text: &str) -> Option<egui::Color32> {
    let h = text.trim().strip_prefix('#')?;
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let p = |i: usize| h.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok());
    Some(egui::Color32::from_rgb(p(0)?, p(2)?, p(4)?))
}

fn editor(app: &mut App, ui: &mut Ui) {
    let Some(mut f) = app.templates.form.take() else {
        return;
    };
    ui.separator();
    let heading = if f.editing.is_some() {
        format!("Template {}", f.name)
    } else {
        "New template".to_owned()
    };
    ui.heading(heading);
    let (mut save, mut close, mut delete) = (false, false, false);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            egui::Grid::new("template-form")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    text_row(ui, "Template name", &mut f.name, "");
                    widgets::form_label(ui, "Accent colour");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut f.accent)
                                .desired_width(90.0)
                                .hint_text("#RRGGBB"),
                        )
                        .accessible_name("Accent colour");
                        if let Some(c) = swatch(&f.accent) {
                            let (r, _) = ui
                                .allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                            ui.painter().rect_filled(r, 3.0, c);
                        }
                    });
                    ui.end_row();
                    widgets::form_label(ui, "Font");
                    let items: Vec<&str> = FONTS.iter().map(|x| x.1).collect();
                    choice(ui, "Font", &mut f.font, &items);
                    ui.end_row();
                    widgets::form_label(ui, "Show");
                    ui.vertical(|ui| {
                        for (k, on) in &mut f.show {
                            let label = SHOW.iter().find(|s| s.0 == k).map_or("", |s| s.1);
                            ui.checkbox(on, label);
                        }
                    });
                    ui.end_row();
                    widgets::form_label(ui, "Payment instructions");
                    ui.add(
                        egui::TextEdit::multiline(&mut f.payment_instructions)
                            .desired_rows(2)
                            .desired_width(300.0),
                    )
                    .accessible_name("Payment instructions");
                    ui.end_row();
                    text_row(ui, "Footer", &mut f.footer, "");
                });
            if let Some(e) = &f.error {
                widgets::error_text(ui, e);
            }
            ui.horizontal(|ui| {
                if ui.add(crate::theme::primary("Save template")).clicked() {
                    save = true;
                }
                if f.editing.is_some() && ui.button("Delete template").clicked() {
                    delete = true;
                }
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });
        if let Some(id) = f.editing.clone() {
            ui.add_space(24.0);
            ui.vertical(|ui| logo_and_preview(app, ui, &id, &f));
        }
    });
    if save {
        let show: serde_json::Map<String, Value> =
            f.show.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
        let font = FONTS.get(f.font).map_or("helvetica", |x| x.0);
        let mut a = json!({"name": f.name.trim(), "accent_color": f.accent.trim(), "font": font,
            "show": show, "payment_instructions": f.payment_instructions, "footer": f.footer});
        let cmd = match &f.editing {
            Some(id) => {
                widgets::set(&mut a, "template", json!(id));
                "template.update"
            }
            None => "template.create",
        };
        match app.run(cmd, a) {
            Ok(t) => {
                f = form_from(&t);
                app.notify("Template saved.");
            }
            Err(e) => f.error = Some(e.display()),
        }
    }
    if delete {
        let id = f.editing.clone().unwrap_or_default();
        match app.run("template.delete", json!({"template": id})) {
            Ok(_) => close = true,
            Err(e) => f.error = Some(e.display()),
        }
    }
    if !close {
        app.templates.form = Some(f);
    }
}

fn logo_and_preview(app: &mut App, ui: &mut Ui, id: &str, f: &TemplateForm) {
    let t = app.read("template.get", json!({"template": id}));
    let t = t.unwrap_or(Value::Null);
    ui.label(RichText::new("Logo").strong());
    ui.horizontal(|ui| {
        if ui.button("Upload logo…").clicked() {
            app.emit(AppEvent::ChooseLogoFile {
                template: id.to_owned(),
            });
        }
        if t.at("logo").is_object() && ui.button("Remove logo").clicked() {
            match app.run("template.clear_logo", json!({"template": id})) {
                Ok(_) => app.templates.logo_error = None,
                Err(e) => app.notify_error(&e),
            }
        }
    });
    ui.label(widgets::secondary(ui, LOGO_LIMITS));
    if let Some(e) = app.templates.logo_error.clone() {
        widgets::error_text(ui, &e).on_hover_text("Logo refused");
    }
    // The preview: accent bar, logo, title and footer as the document shows them.
    ui.add_space(8.0);
    ui.label(RichText::new("Preview").strong());
    egui::Frame::new()
        .fill(egui::Color32::WHITE)
        .stroke(egui::Stroke::new(1.0, egui::Color32::GRAY))
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.set_width(280.0);
            let accent = swatch(&f.accent).unwrap_or(egui::Color32::from_rgb(40, 40, 40));
            let (bar, _) = ui.allocate_exact_size(egui::vec2(256.0, 4.0), egui::Sense::hover());
            ui.painter().rect_filled(bar, 0.0, accent);
            if let Some(p) = t.at("logo_preview").as_object() {
                let p = Value::Object(p.clone());
                logo_image(app, ui, id, &p, &t);
            }
            let family = if f.font == 1 {
                egui::FontFamily::Name("serif".into())
            } else {
                egui::FontFamily::Proportional
            };
            let family = if ui.fonts(|fo| fo.families().contains(&family)) {
                family
            } else {
                egui::FontFamily::Proportional
            };
            ui.label(
                RichText::new("Invoice")
                    .color(accent)
                    .size(18.0)
                    .family(family),
            );
            ui.label(RichText::new("INV-1001 · Customer name").color(egui::Color32::DARK_GRAY));
            if !f.payment_instructions.trim().is_empty() {
                ui.label(
                    RichText::new(f.payment_instructions.trim()).color(egui::Color32::DARK_GRAY),
                );
            }
            if !f.footer.trim().is_empty() {
                ui.label(
                    RichText::new(f.footer.trim())
                        .small()
                        .color(egui::Color32::GRAY),
                );
            }
        });
}

fn logo_image(app: &mut App, ui: &mut Ui, id: &str, p: &Value, t: &Value) {
    let (w, h) = (
        p.at("width").as_u64().unwrap_or(0) as usize,
        p.at("height").as_u64().unwrap_or(0) as usize,
    );
    let key = (id.to_owned(), app.generation);
    let fresh = app
        .templates
        .preview
        .as_ref()
        .is_some_and(|(k, _)| *k == key);
    if !fresh {
        let Ok(rgb) = base64::engine::general_purpose::STANDARD.decode(p.str("rgb_base64")) else {
            return;
        };
        if w == 0 || h == 0 || rgb.len() != w * h * 3 {
            return;
        }
        let img = egui::ColorImage::from_rgb([w, h], &rgb);
        let tex = ui
            .ctx()
            .load_texture(format!("logo-{id}"), img, egui::TextureOptions::LINEAR);
        app.templates.preview = Some((key, tex));
    }
    if let Some((_, tex)) = &app.templates.preview {
        let size = tex.size_vec2();
        let label = format!(
            "Logo preview {} × {}",
            t.at("logo").at("width").as_u64().unwrap_or(0),
            t.at("logo").at("height").as_u64().unwrap_or(0)
        );
        let resp = ui.add(egui::Image::new((tex.id(), size)));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &label));
    }
}
