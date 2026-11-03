//! Hands each frame to the Slint window: converts shapes and items into the
//! window's models, keeping each widget in its slot from frame to frame.

use std::collections::HashMap;
use std::rc::Rc;

use slint::{Color, Model, ModelRc, VecModel};

use crate::context::{Context, FrameOut, HandleInfo, ItemKind, ItemOut, ShapeKind, ShapeOut};
use crate::geom::Rect;
use crate::input::Id;
use crate::sl::{GItem, GShape, GuiWindow};
use crate::style::Color32;

fn color(c: Color32) -> Color {
    Color::from_argb_u8(c.a(), c.r(), c.g(), c.b())
}

/// Handles: layer × 1 000 000, hits from 500 000.
const LAYER_SPAN: i32 = 1_000_000;
const HIT_BASE: i32 = 500_000;

#[derive(Default)]
struct LayerModels {
    shapes: Rc<VecModel<GShape>>,
    hits: Rc<VecModel<GItem>>,
    items: Rc<VecModel<GItem>>,
    slot_ids: Vec<Option<Id>>,
}

/// The models of the window and the images made from textures.
pub(crate) struct Renderer {
    layers: [LayerModels; 4],
    images: HashMap<u64, (usize, slint::Image)>,
    pub(crate) last: FrameOut,
    /// Accessible widgets of the last frame with their handles, in paint order.
    pub(crate) nodes: Vec<(i32, ItemOut)>,
    /// Handles whose slot got another widget in the last frame.
    pub(crate) rebound: std::collections::HashSet<i32>,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Renderer")
    }
}

fn sync<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    let old = model.row_count();
    for (i, row) in rows.iter().enumerate() {
        if i < old {
            if model.row_data(i).as_ref() != Some(row) {
                model.set_row_data(i, row.clone());
            }
        } else {
            model.push(row.clone());
        }
    }
    let n = rows.len();
    if old > n {
        for i in (n..old).rev() {
            model.remove(i);
        }
    }
}

impl Renderer {
    pub(crate) fn new(window: &GuiWindow) -> Self {
        let r = Renderer {
            layers: Default::default(),
            images: HashMap::new(),
            last: FrameOut::default(),
            nodes: Vec::new(),
            rebound: Default::default(),
        };
        let [l0, l1, l2, l3] = &r.layers;
        window.set_shapes0(ModelRc::from(l0.shapes.clone()));
        window.set_hits0(ModelRc::from(l0.hits.clone()));
        window.set_items0(ModelRc::from(l0.items.clone()));
        window.set_shapes1(ModelRc::from(l1.shapes.clone()));
        window.set_hits1(ModelRc::from(l1.hits.clone()));
        window.set_items1(ModelRc::from(l1.items.clone()));
        window.set_shapes2(ModelRc::from(l2.shapes.clone()));
        window.set_hits2(ModelRc::from(l2.hits.clone()));
        window.set_items2(ModelRc::from(l2.items.clone()));
        window.set_shapes3(ModelRc::from(l3.shapes.clone()));
        window.set_hits3(ModelRc::from(l3.hits.clone()));
        window.set_items3(ModelRc::from(l3.items.clone()));
        r
    }

    fn image(&mut self, ctx: &Context, id: u64) -> slint::Image {
        image_of(&mut self.images, ctx, id)
    }

    /// Show `out` in the window; returns the handle → id table for events.
    pub(crate) fn apply(&mut self, ctx: &Context, out: FrameOut) -> HashMap<i32, HandleInfo> {
        let zoom = ctx.zoom_factor();
        let screen = ctx.screen_rect().expand(4.0);
        let mut handles = HashMap::new();
        let mut nodes = Vec::new();
        let mut rebound = std::collections::HashSet::new();
        for (li, layer_out) in out.layers.iter().enumerate() {
            #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
            let base = li as i32 * LAYER_SPAN;
            let shapes: Vec<GShape> = layer_out
                .shapes
                .iter()
                .filter(|s| s.kind != ShapeKind::None)
                .map(|s| self.shape(ctx, s, zoom, screen))
                .collect();
            let mut hits = Vec::new();
            let mut items_out: Vec<(usize, &ItemOut)> = Vec::new();
            for it in &layer_out.items {
                if it.kind == ItemKind::None {
                    continue;
                }
                if it.is_hit() && !it.a11y {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
                    let h = base + HIT_BASE + hits.len() as i32;
                    handles.insert(
                        h,
                        HandleInfo {
                            id: it.id,
                            rect: it.rect.intersect(it.clip),
                            click: it.click || it.drag,
                            layer: li,
                            order: order(li, hits.len()),
                        },
                    );
                    hits.push(convert(it, h, zoom, screen, None));
                } else {
                    items_out.push((0, it));
                }
            }
            // Item slots stay with their widget.
            let Some(lm) = self.layers.get_mut(li) else {
                continue;
            };
            let mut used = vec![false; lm.slot_ids.len()];
            let present: std::collections::HashSet<Id> =
                items_out.iter().map(|(_, i)| i.id).collect();
            let mut assign = Vec::with_capacity(items_out.len());
            for (_, it) in &items_out {
                let found = lm.slot_ids.iter().enumerate().position(|(s, sid)| {
                    *sid == Some(it.id) && !used.get(s).copied().unwrap_or(true)
                });
                assign.push(found);
                if let Some(s) = found
                    && let Some(u) = used.get_mut(s)
                {
                    *u = true;
                }
            }
            for (k, slot) in assign.iter_mut().enumerate() {
                if slot.is_some() {
                    continue;
                }
                let free = (0..lm.slot_ids.len()).find(|&s| {
                    !used.get(s).copied().unwrap_or(true)
                        && lm
                            .slot_ids
                            .get(s)
                            .copied()
                            .flatten()
                            .is_none_or(|sid| !present.contains(&sid))
                });
                let s = match free {
                    Some(s) => s,
                    None => {
                        lm.slot_ids.push(None);
                        used.push(false);
                        lm.slot_ids.len() - 1
                    }
                };
                if let Some(u) = used.get_mut(s) {
                    *u = true;
                }
                if let Some((_, it)) = items_out.get(k)
                    && let Some(sid) = lm.slot_ids.get_mut(s)
                {
                    *sid = Some(it.id);
                    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
                    rebound.insert(base + s as i32);
                }
                *slot = Some(s);
            }
            let mut rows: Vec<GItem> = vec![GItem::default(); lm.slot_ids.len()];
            for (k, ((_, it), slot)) in items_out.iter().zip(&assign).enumerate() {
                let Some(s) = *slot else { continue };
                #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
                let h = base + s as i32;
                let clicks = it.click
                    || matches!(
                        it.kind,
                        ItemKind::Button
                            | ItemKind::LineEdit
                            | ItemKind::TextEdit
                            | ItemKind::Checkbox
                            | ItemKind::Slider
                    );
                handles.insert(
                    h,
                    HandleInfo {
                        id: it.id,
                        rect: it.rect.intersect(it.clip),
                        click: clicks,
                        layer: li,
                        order: order(li, 100_000 + k),
                    },
                );
                let img = it.image.map(|t| image_of(&mut self.images, ctx, t));
                if let Some(r) = rows.get_mut(s) {
                    *r = convert(it, h, zoom, screen, img);
                }
                if it.a11y {
                    nodes.push((h, (*it).clone()));
                }
            }
            for (s, sid) in lm.slot_ids.iter_mut().enumerate() {
                if !used.get(s).copied().unwrap_or(false) {
                    *sid = None;
                }
            }
            // Trim trailing free slots.
            while lm.slot_ids.last().is_some_and(Option::is_none) {
                lm.slot_ids.pop();
                rows.pop();
            }
            sync(&lm.shapes, shapes);
            sync(&lm.hits, hits);
            sync(&lm.items, rows);
        }
        self.last = out;
        self.nodes = nodes;
        self.rebound = rebound;
        handles
    }

    fn shape(&mut self, ctx: &Context, s: &ShapeOut, zoom: f32, screen: Rect) -> GShape {
        let clip = s.clip.intersect(screen);
        let clip = if clip.is_positive() { clip } else { Rect::ZERO };
        let image = s.image.map(|t| self.image(ctx, t)).unwrap_or_default();
        GShape {
            kind: match s.kind {
                ShapeKind::None => 0,
                ShapeKind::Rect => 1,
                ShapeKind::Path => 2,
                ShapeKind::Text => 3,
                ShapeKind::Image => 4,
            },
            x: s.rect.min.x * zoom,
            y: s.rect.min.y * zoom,
            w: s.rect.width().max(0.0) * zoom,
            h: s.rect.height().max(0.0) * zoom,
            cx: clip.min.x * zoom,
            cy: clip.min.y * zoom,
            cw: clip.width() * zoom,
            ch: clip.height() * zoom,
            fill: color(s.fill),
            stroke: color(s.stroke.color),
            stroke_w: s.stroke.width * zoom,
            radius: s.radius * zoom,
            commands: scale_commands(&s.commands, zoom).into(),
            text: s.text.as_str().into(),
            size: s.font.size * zoom,
            mono: s.font.is_mono(),
            family: family_of(&s.font),
            bold: s.bold,
            italic: s.italic,
            img: image,
            rotation: s.rotation,
            wrap: s.wrap,
            align: match s.align {
                crate::geom::Align::Min => 0,
                crate::geom::Align::Center => 1,
                crate::geom::Align::Max => 2,
            },
        }
    }
}

fn image_of(
    images: &mut HashMap<u64, (usize, slint::Image)>,
    ctx: &Context,
    id: u64,
) -> slint::Image {
    let Some(tex) = ctx.texture(id) else {
        return slint::Image::default();
    };
    let ptr = std::sync::Arc::as_ptr(&tex.rgba) as usize;
    if let Some((p, img)) = images.get(&id)
        && *p == ptr
    {
        return img.clone();
    }
    let (w, h) = (tex.size[0], tex.size[1]);
    let img = match (u32::try_from(w), u32::try_from(h)) {
        (Ok(w32), Ok(h32)) if tex.rgba.len() >= w.saturating_mul(h).saturating_mul(4) => {
            let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                tex.rgba.get(..w * h * 4).unwrap_or(&[]),
                w32,
                h32,
            );
            slint::Image::from_rgba8(buf)
        }
        _ => slint::Image::default(),
    };
    images.insert(id, (ptr, img.clone()));
    img
}

/// Paint order across layers (hits below items within a layer).
fn order(layer: usize, index: usize) -> usize {
    layer * 1_000_000 + index
}

fn family_of(f: &crate::style::FontId) -> slint::SharedString {
    match &f.family {
        crate::style::FontFamily::Name(n) => n.as_ref().into(),
        _ => slint::SharedString::default(),
    }
}

/// Path commands are written in points; scale their numbers to pixels.
fn scale_commands(cmd: &str, zoom: f32) -> String {
    if (zoom - 1.0).abs() < f32::EPSILON || cmd.is_empty() {
        return cmd.to_owned();
    }
    let mut out = String::with_capacity(cmd.len() + 8);
    let mut arc_index = 0usize;
    let mut in_arc = false;
    for tok in cmd.split_whitespace() {
        if let Ok(v) = tok.parse::<f32>() {
            // Arc flags and rotation stay as they are.
            let keep = in_arc && matches!(arc_index % 7, 2..=4);
            if keep {
                out.push_str(tok);
            } else {
                out.push_str(&format!("{:.2}", v * zoom));
            }
            if in_arc {
                arc_index += 1;
            }
        } else {
            in_arc = tok == "A";
            arc_index = 0;
            out.push_str(tok);
        }
        out.push(' ');
    }
    out
}

fn convert(it: &ItemOut, handle: i32, zoom: f32, screen: Rect, img: Option<slint::Image>) -> GItem {
    let clip = it.clip.intersect(screen);
    let clip = if clip.is_positive() { clip } else { Rect::ZERO };
    let kind = match it.kind {
        ItemKind::None => 0,
        ItemKind::Label => {
            if it.a11y {
                1
            } else {
                16
            }
        }
        ItemKind::Button => 2,
        ItemKind::Filled => 3,
        ItemKind::LineEdit => 4,
        ItemKind::TextEdit => 5,
        ItemKind::Checkbox => 6,
        ItemKind::Radio => 7,
        ItemKind::Link => 8,
        ItemKind::Hit => {
            if it.a11y {
                10
            } else {
                9
            }
        }
        ItemKind::Spinner => 11,
        ItemKind::Progress => 12,
        ItemKind::Slider => 13,
        ItemKind::Combo => 14,
        ItemKind::AboutSlint => 17,
    };
    GItem {
        kind,
        role: it.role.hit_role(),
        h: handle,
        wid: format!("w{handle}:{}", it.role.tag()).into(),
        x: it.rect.min.x * zoom,
        y: it.rect.min.y * zoom,
        w: it.rect.width().max(0.0) * zoom,
        h_px: it.rect.height().max(0.0) * zoom,
        cx: clip.min.x * zoom,
        cy: clip.min.y * zoom,
        cw: clip.width() * zoom,
        ch: clip.height() * zoom,
        text: it.text.as_str().into(),
        label: it.label.as_str().into(),
        value: it.value.as_str().into(),
        description: it.description.as_str().into(),
        placeholder: it.placeholder.as_str().into(),
        size: it.font.size * zoom,
        mono: it.font.is_mono(),
        family: family_of(&it.font),
        bold: it.bold,
        italic: it.italic,
        strike: it.strike,
        underline: it.underline,
        color: color(it.color),
        fill: color(it.fill),
        hover_fill: color(it.hover_fill),
        stroke: color(it.stroke),
        align: match it.align {
            crate::geom::Align::Min => 0,
            crate::geom::Align::Center => 1,
            crate::geom::Align::Max => 2,
        },
        wrap: it.wrap,
        enabled: it.enabled,
        checked: it.checked,
        selected: it.selected,
        password: it.password,
        read_only: it.read_only,
        focus_req: it.focus_req,
        select_req: it.select_req,
        sync_req: it.sync_req,
        click: it.click,
        drag: it.drag,
        hover: it.hover,
        wheel: it.wheel,
        minimum: it.minimum,
        maximum: it.maximum,
        number: it.number,
        img: img.unwrap_or_default(),
        radius: it.radius * zoom,
    }
}
