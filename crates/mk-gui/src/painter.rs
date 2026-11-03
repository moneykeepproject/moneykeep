//! Painting shapes: rectangles, circles, lines, paths, text and images.

use std::fmt::Write as _;
use std::sync::Arc;

use crate::context::{Context, LayerId, ShapeKind, ShapeOut};
use crate::geom::{Align2, Pos2, Rect, Vec2, pos2, vec2};
use crate::style::{Color32, FontId, Stroke, StrokeKind};
use crate::text::Galley;

/// A shape to paint.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Noop,
    Vec(Vec<Shape>),
    LineSegment { points: [Pos2; 2], stroke: Stroke },
    Path(PathShape),
    Rect(RectShape),
    Circle(CircleShape),
    Text(TextShape),
}

/// A polyline or polygon.
#[derive(Debug, Clone, PartialEq)]
pub struct PathShape {
    pub points: Vec<Pos2>,
    pub closed: bool,
    pub fill: Color32,
    pub stroke: Stroke,
}

impl PathShape {
    pub fn line(points: Vec<Pos2>, stroke: impl Into<Stroke>) -> Self {
        PathShape {
            points,
            closed: false,
            fill: Color32::TRANSPARENT,
            stroke: stroke.into(),
        }
    }
    pub fn closed_line(points: Vec<Pos2>, stroke: impl Into<Stroke>) -> Self {
        PathShape {
            closed: true,
            ..PathShape::line(points, stroke)
        }
    }
    pub fn convex_polygon(
        points: Vec<Pos2>,
        fill: impl Into<Color32>,
        stroke: impl Into<Stroke>,
    ) -> Self {
        PathShape {
            points,
            closed: true,
            fill: fill.into(),
            stroke: stroke.into(),
        }
    }
}

/// A rectangle.
#[derive(Debug, Clone, PartialEq)]
pub struct RectShape {
    pub rect: Rect,
    pub radius: f32,
    pub fill: Color32,
    pub stroke: Stroke,
}

/// A circle.
#[derive(Debug, Clone, PartialEq)]
pub struct CircleShape {
    pub center: Pos2,
    pub radius: f32,
    pub fill: Color32,
    pub stroke: Stroke,
}

/// Painted text.
#[derive(Debug, Clone, PartialEq)]
pub struct TextShape {
    pub pos: Pos2,
    pub galley: Arc<Galley>,
    pub color: Color32,
}

impl Shape {
    pub fn line(points: Vec<Pos2>, stroke: impl Into<Stroke>) -> Shape {
        Shape::Path(PathShape::line(points, stroke))
    }
    pub fn line_segment(points: [Pos2; 2], stroke: impl Into<Stroke>) -> Shape {
        Shape::LineSegment {
            points,
            stroke: stroke.into(),
        }
    }
    pub fn closed_line(points: Vec<Pos2>, stroke: impl Into<Stroke>) -> Shape {
        Shape::Path(PathShape::closed_line(points, stroke))
    }
    pub fn convex_polygon(
        points: Vec<Pos2>,
        fill: impl Into<Color32>,
        stroke: impl Into<Stroke>,
    ) -> Shape {
        Shape::Path(PathShape::convex_polygon(points, fill, stroke))
    }
    pub fn circle_filled(center: Pos2, radius: f32, fill: impl Into<Color32>) -> Shape {
        Shape::Circle(CircleShape {
            center,
            radius,
            fill: fill.into(),
            stroke: Stroke::NONE,
        })
    }
    pub fn circle_stroke(center: Pos2, radius: f32, stroke: impl Into<Stroke>) -> Shape {
        Shape::Circle(CircleShape {
            center,
            radius,
            fill: Color32::TRANSPARENT,
            stroke: stroke.into(),
        })
    }
    pub fn rect_filled(
        rect: Rect,
        radius: impl Into<crate::geom::CornerRadius>,
        fill: impl Into<Color32>,
    ) -> Shape {
        Shape::Rect(RectShape {
            rect,
            radius: radius.into().0,
            fill: fill.into(),
            stroke: Stroke::NONE,
        })
    }
    /// Dashes along a polyline.
    pub fn dashed_line(
        points: &[Pos2],
        stroke: impl Into<Stroke>,
        dash: f32,
        gap: f32,
    ) -> Vec<Shape> {
        let stroke = stroke.into();
        let mut out = Vec::new();
        let dash = dash.max(0.5);
        let gap = gap.max(0.5);
        for pair in points.windows(2) {
            let (Some(&a), Some(&b)) = (pair.first(), pair.get(1)) else {
                continue;
            };
            let d = b - a;
            let len = d.length();
            if len <= 0.0 {
                continue;
            }
            let dir = d / len;
            let mut t = 0.0;
            while t < len {
                let e = (t + dash).min(len);
                out.push(Shape::line_segment([a + dir * t, a + dir * e], stroke));
                t = e + gap;
            }
        }
        out
    }
}

/// Paints into one layer, clipped.
#[derive(Debug, Clone)]
pub struct Painter {
    ctx: Context,
    layer: LayerId,
    clip: Rect,
    invisible: bool,
}

fn num(s: &mut String, v: f32) {
    let _ = write!(s, "{:.2} ", v);
}

impl Painter {
    pub(crate) fn new(ctx: Context, layer: LayerId, clip: Rect, invisible: bool) -> Self {
        Painter {
            ctx,
            layer,
            clip,
            invisible,
        }
    }
    pub fn ctx(&self) -> &Context {
        &self.ctx
    }
    pub fn layer_id(&self) -> LayerId {
        self.layer
    }
    pub fn clip_rect(&self) -> Rect {
        self.clip
    }
    pub fn set_clip_rect(&mut self, r: Rect) {
        self.clip = r;
    }
    pub fn with_clip_rect(&self, r: Rect) -> Painter {
        let mut p = self.clone();
        p.clip = self.clip.intersect(r);
        p
    }
    pub fn with_layer_id(&self, layer: LayerId) -> Painter {
        let mut p = self.clone();
        p.layer = layer;
        p
    }

    fn push(&self, s: ShapeOut) {
        if self.invisible {
            return;
        }
        self.ctx.add_shape(self.layer.index, s);
    }

    pub fn rect_filled(
        &self,
        rect: Rect,
        radius: impl Into<crate::geom::CornerRadius>,
        fill: impl Into<Color32>,
    ) {
        self.push(ShapeOut {
            kind: ShapeKind::Rect,
            rect,
            clip: self.clip,
            fill: fill.into(),
            radius: radius.into().0,
            ..Default::default()
        });
    }
    pub fn rect_stroke(
        &self,
        rect: Rect,
        radius: impl Into<crate::geom::CornerRadius>,
        stroke: impl Into<Stroke>,
        kind: StrokeKind,
    ) {
        let stroke = stroke.into();
        let rect = match kind {
            StrokeKind::Inside => rect,
            StrokeKind::Middle => rect.expand(stroke.width / 2.0),
            StrokeKind::Outside => rect.expand(stroke.width),
        };
        self.push(ShapeOut {
            kind: ShapeKind::Rect,
            rect,
            clip: self.clip,
            fill: Color32::TRANSPARENT,
            stroke,
            radius: radius.into().0,
            ..Default::default()
        });
    }
    pub fn rect(
        &self,
        rect: Rect,
        radius: impl Into<crate::geom::CornerRadius>,
        fill: impl Into<Color32>,
        stroke: impl Into<Stroke>,
        kind: StrokeKind,
    ) {
        let r = radius.into();
        self.rect_filled(rect, r, fill);
        self.rect_stroke(rect, r, stroke, kind);
    }
    pub fn circle_filled(&self, center: Pos2, radius: f32, fill: impl Into<Color32>) {
        self.add(Shape::circle_filled(center, radius, fill));
    }
    pub fn circle_stroke(&self, center: Pos2, radius: f32, stroke: impl Into<Stroke>) {
        self.add(Shape::circle_stroke(center, radius, stroke));
    }
    pub fn circle(
        &self,
        center: Pos2,
        radius: f32,
        fill: impl Into<Color32>,
        stroke: impl Into<Stroke>,
    ) {
        self.add(Shape::Circle(CircleShape {
            center,
            radius,
            fill: fill.into(),
            stroke: stroke.into(),
        }));
    }
    pub fn line_segment(&self, points: [Pos2; 2], stroke: impl Into<Stroke>) {
        self.add(Shape::line_segment(points, stroke));
    }
    pub fn line(&self, points: Vec<Pos2>, stroke: impl Into<Stroke>) {
        self.add(Shape::line(points, stroke));
    }
    pub fn hline(&self, x: std::ops::RangeInclusive<f32>, y: f32, stroke: impl Into<Stroke>) {
        self.line_segment([pos2(*x.start(), y), pos2(*x.end(), y)], stroke);
    }
    pub fn vline(&self, x: f32, y: std::ops::RangeInclusive<f32>, stroke: impl Into<Stroke>) {
        self.line_segment([pos2(x, *y.start()), pos2(x, *y.end())], stroke);
    }
    pub fn extend(&self, shapes: impl IntoIterator<Item = Shape>) {
        for s in shapes {
            self.add(s);
        }
    }

    /// Paint a shape.
    pub fn add(&self, shape: impl Into<Shape>) {
        match shape.into() {
            Shape::Noop => {}
            Shape::Vec(v) => self.extend(v),
            Shape::Rect(r) => {
                self.push(ShapeOut {
                    kind: ShapeKind::Rect,
                    rect: r.rect,
                    clip: self.clip,
                    fill: r.fill,
                    stroke: r.stroke,
                    radius: r.radius,
                    ..Default::default()
                });
            }
            Shape::Circle(c) => {
                let pad = c.stroke.width.max(0.0) + 1.0;
                let rect = Rect::from_center_size(c.center, Vec2::splat((c.radius + pad) * 2.0));
                let (cx, cy, r) = (c.radius + pad, c.radius + pad, c.radius.max(0.0));
                let mut cmd = String::new();
                let _ = write!(
                    cmd,
                    "M {:.2} {:.2} A {r:.2} {r:.2} 0 1 0 {:.2} {:.2} A {r:.2} {r:.2} 0 1 0 {:.2} {:.2} Z",
                    cx - r,
                    cy,
                    cx + r,
                    cy,
                    cx - r,
                    cy
                );
                self.push(ShapeOut {
                    kind: ShapeKind::Path,
                    rect,
                    clip: self.clip,
                    fill: c.fill,
                    stroke: c.stroke,
                    commands: cmd,
                    ..Default::default()
                });
            }
            Shape::LineSegment { points, stroke } => {
                self.polyline(&points, false, Color32::TRANSPARENT, stroke);
            }
            Shape::Path(p) => self.polyline(&p.points, p.closed, p.fill, p.stroke),
            Shape::Text(t) => self.galley(t.pos, t.galley, t.color),
        }
    }

    fn polyline(&self, points: &[Pos2], closed: bool, fill: Color32, stroke: Stroke) {
        let Some(first) = points.first() else {
            return;
        };
        let mut bb = Rect::from_min_max(*first, *first);
        for p in points {
            bb.extend_with(*p);
        }
        let pad = stroke.width.max(0.0) + 1.0;
        let rect = bb.expand(pad);
        let mut cmd = String::new();
        for (i, p) in points.iter().enumerate() {
            cmd.push_str(if i == 0 { "M " } else { "L " });
            num(&mut cmd, p.x - rect.min.x);
            num(&mut cmd, p.y - rect.min.y);
        }
        if closed {
            cmd.push('Z');
        }
        self.push(ShapeOut {
            kind: ShapeKind::Path,
            rect,
            clip: self.clip,
            fill,
            stroke,
            commands: cmd,
            ..Default::default()
        });
    }

    /// Lay out text on one line.
    pub fn layout_no_wrap(&self, text: String, font: FontId, color: Color32) -> Arc<Galley> {
        self.ctx.layout_no_wrap(text, font, color)
    }
    pub fn layout(&self, text: String, font: FontId, color: Color32, wrap: f32) -> Arc<Galley> {
        let size = self.ctx.measure(&text, &font, false, Some(wrap));
        Arc::new(Galley::new(text, font, color, size))
    }
    /// Paint a laid-out text with its top-left corner at `pos`.
    pub fn galley(&self, pos: Pos2, galley: Arc<Galley>, color: Color32) {
        let color = if color.a() == 0 { galley.color } else { color };
        let rect = galley.rect.translate(pos.to_vec2());
        let rect = if galley.wrapped {
            rect
        } else {
            Rect::from_min_size(rect.min, rect.size() + vec2(2.0, 0.0))
        };
        self.push(ShapeOut {
            kind: ShapeKind::Text,
            rect,
            clip: self.clip,
            fill: color,
            text: galley.text.clone(),
            font: galley.font.clone(),
            wrap: galley.wrapped,
            elided: galley.elided,
            align: galley.halign,
            ..Default::default()
        });
    }
    pub fn galley_with_override_text_color(&self, pos: Pos2, galley: Arc<Galley>, color: Color32) {
        self.galley(pos, galley, color);
    }
    /// Paint text anchored at `pos`; returns where it went.
    pub fn text(
        &self,
        pos: Pos2,
        anchor: Align2,
        text: impl ToString,
        font: FontId,
        color: Color32,
    ) -> Rect {
        let g = self.layout_no_wrap(text.to_string(), font, color);
        let rect = anchor.anchor_size(pos, g.size);
        self.galley(rect.min, g, color);
        rect
    }
    /// Paint a texture into `rect`.
    pub fn image(&self, texture: crate::image::TextureId, rect: Rect, _uv: Rect, _tint: Color32) {
        self.push(ShapeOut {
            kind: ShapeKind::Image,
            rect,
            clip: self.clip,
            image: Some(texture.0),
            ..Default::default()
        });
    }
    pub fn round_to_pixel(&self, v: f32) -> f32 {
        v.round()
    }
}

impl From<Vec<Shape>> for Shape {
    fn from(v: Vec<Shape>) -> Self {
        Shape::Vec(v)
    }
}

impl From<PathShape> for Shape {
    fn from(p: PathShape) -> Self {
        Shape::Path(p)
    }
}

impl From<RectShape> for Shape {
    fn from(r: RectShape) -> Self {
        Shape::Rect(r)
    }
}

impl From<CircleShape> for Shape {
    fn from(c: CircleShape) -> Self {
        Shape::Circle(c)
    }
}
