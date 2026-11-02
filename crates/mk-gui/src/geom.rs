//! Screen geometry in logical points: positions, sizes, rectangles, alignment.

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

/// A position on screen, in points.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pos2 {
    pub x: f32,
    pub y: f32,
}

/// A size or offset, in points.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

pub const fn pos2(x: f32, y: f32) -> Pos2 {
    Pos2 { x, y }
}

pub const fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

impl Pos2 {
    pub const ZERO: Pos2 = pos2(0.0, 0.0);
    pub const fn new(x: f32, y: f32) -> Self {
        pos2(x, y)
    }
    pub fn to_vec2(self) -> Vec2 {
        vec2(self.x, self.y)
    }
    pub fn distance(self, other: Pos2) -> f32 {
        (self - other).length()
    }
    pub fn round(self) -> Self {
        pos2(self.x.round(), self.y.round())
    }
    pub fn floor(self) -> Self {
        pos2(self.x.floor(), self.y.floor())
    }
    pub fn min(self, o: Pos2) -> Self {
        pos2(self.x.min(o.x), self.y.min(o.y))
    }
    pub fn max(self, o: Pos2) -> Self {
        pos2(self.x.max(o.x), self.y.max(o.y))
    }
    pub fn clamp(self, lo: Pos2, hi: Pos2) -> Self {
        pos2(
            self.x.clamp(lo.x, hi.x.max(lo.x)),
            self.y.clamp(lo.y, hi.y.max(lo.y)),
        )
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

impl Vec2 {
    pub const ZERO: Vec2 = vec2(0.0, 0.0);
    pub const INFINITY: Vec2 = vec2(f32::INFINITY, f32::INFINITY);
    pub const X: Vec2 = vec2(1.0, 0.0);
    pub const Y: Vec2 = vec2(0.0, 1.0);
    pub const fn new(x: f32, y: f32) -> Self {
        vec2(x, y)
    }
    pub const fn splat(v: f32) -> Self {
        vec2(v, v)
    }
    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }
    pub fn min(self, o: Vec2) -> Self {
        vec2(self.x.min(o.x), self.y.min(o.y))
    }
    pub fn max(self, o: Vec2) -> Self {
        vec2(self.x.max(o.x), self.y.max(o.y))
    }
    pub fn max_elem(self) -> f32 {
        self.x.max(self.y)
    }
    pub fn min_elem(self) -> f32 {
        self.x.min(self.y)
    }
    pub fn round(self) -> Self {
        vec2(self.x.round(), self.y.round())
    }
    pub fn ceil(self) -> Self {
        vec2(self.x.ceil(), self.y.ceil())
    }
    pub fn floor(self) -> Self {
        vec2(self.x.floor(), self.y.floor())
    }
    pub fn to_pos2(self) -> Pos2 {
        pos2(self.x, self.y)
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
    pub fn normalized(self) -> Self {
        let l = self.length();
        if l > 0.0 { self / l } else { self }
    }
    pub fn rot90(self) -> Self {
        vec2(self.y, -self.x)
    }
    pub fn angle(self) -> f32 {
        self.y.atan2(self.x)
    }
    pub fn angled(a: f32) -> Self {
        vec2(a.cos(), a.sin())
    }
}

impl From<[f32; 2]> for Vec2 {
    fn from(v: [f32; 2]) -> Self {
        vec2(v[0], v[1])
    }
}

impl From<(f32, f32)> for Vec2 {
    fn from(v: (f32, f32)) -> Self {
        vec2(v.0, v.1)
    }
}

impl From<[f32; 2]> for Pos2 {
    fn from(v: [f32; 2]) -> Self {
        pos2(v[0], v[1])
    }
}

impl Add<Vec2> for Pos2 {
    type Output = Pos2;
    fn add(self, v: Vec2) -> Pos2 {
        pos2(self.x + v.x, self.y + v.y)
    }
}
impl AddAssign<Vec2> for Pos2 {
    fn add_assign(&mut self, v: Vec2) {
        self.x += v.x;
        self.y += v.y;
    }
}
impl Sub<Vec2> for Pos2 {
    type Output = Pos2;
    fn sub(self, v: Vec2) -> Pos2 {
        pos2(self.x - v.x, self.y - v.y)
    }
}
impl SubAssign<Vec2> for Pos2 {
    fn sub_assign(&mut self, v: Vec2) {
        self.x -= v.x;
        self.y -= v.y;
    }
}
impl Sub for Pos2 {
    type Output = Vec2;
    fn sub(self, o: Pos2) -> Vec2 {
        vec2(self.x - o.x, self.y - o.y)
    }
}
impl Add for Vec2 {
    type Output = Vec2;
    fn add(self, o: Vec2) -> Vec2 {
        vec2(self.x + o.x, self.y + o.y)
    }
}
impl AddAssign for Vec2 {
    fn add_assign(&mut self, o: Vec2) {
        self.x += o.x;
        self.y += o.y;
    }
}
impl Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, o: Vec2) -> Vec2 {
        vec2(self.x - o.x, self.y - o.y)
    }
}
impl SubAssign for Vec2 {
    fn sub_assign(&mut self, o: Vec2) {
        self.x -= o.x;
        self.y -= o.y;
    }
}
impl Neg for Vec2 {
    type Output = Vec2;
    fn neg(self) -> Vec2 {
        vec2(-self.x, -self.y)
    }
}
impl Mul<f32> for Vec2 {
    type Output = Vec2;
    fn mul(self, f: f32) -> Vec2 {
        vec2(self.x * f, self.y * f)
    }
}
impl Mul<Vec2> for f32 {
    type Output = Vec2;
    fn mul(self, v: Vec2) -> Vec2 {
        vec2(self * v.x, self * v.y)
    }
}
impl Mul for Vec2 {
    type Output = Vec2;
    fn mul(self, o: Vec2) -> Vec2 {
        vec2(self.x * o.x, self.y * o.y)
    }
}
impl Div<f32> for Vec2 {
    type Output = Vec2;
    fn div(self, f: f32) -> Vec2 {
        vec2(self.x / f, self.y / f)
    }
}

/// An axis-aligned rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub min: Pos2,
    pub max: Pos2,
}

impl Default for Rect {
    fn default() -> Self {
        Rect::NOTHING
    }
}

impl Rect {
    pub const EVERYTHING: Rect = Rect {
        min: pos2(-f32::INFINITY, -f32::INFINITY),
        max: pos2(f32::INFINITY, f32::INFINITY),
    };
    pub const NOTHING: Rect = Rect {
        min: pos2(f32::INFINITY, f32::INFINITY),
        max: pos2(-f32::INFINITY, -f32::INFINITY),
    };
    pub const ZERO: Rect = Rect {
        min: Pos2::ZERO,
        max: Pos2::ZERO,
    };
    pub const fn from_min_max(min: Pos2, max: Pos2) -> Self {
        Rect { min, max }
    }
    pub fn from_min_size(min: Pos2, size: Vec2) -> Self {
        Rect {
            min,
            max: min + size,
        }
    }
    pub fn from_center_size(c: Pos2, size: Vec2) -> Self {
        Rect {
            min: c - size * 0.5,
            max: c + size * 0.5,
        }
    }
    pub fn from_x_y_ranges(
        x: std::ops::RangeInclusive<f32>,
        y: std::ops::RangeInclusive<f32>,
    ) -> Self {
        Rect {
            min: pos2(*x.start(), *y.start()),
            max: pos2(*x.end(), *y.end()),
        }
    }
    pub fn from_two_pos(a: Pos2, b: Pos2) -> Self {
        Rect {
            min: a.min(b),
            max: a.max(b),
        }
    }
    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }
    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }
    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }
    pub fn area(&self) -> f32 {
        self.width() * self.height()
    }
    pub fn left(&self) -> f32 {
        self.min.x
    }
    pub fn right(&self) -> f32 {
        self.max.x
    }
    pub fn top(&self) -> f32 {
        self.min.y
    }
    pub fn bottom(&self) -> f32 {
        self.max.y
    }
    pub fn center(&self) -> Pos2 {
        pos2(
            (self.min.x + self.max.x) / 2.0,
            (self.min.y + self.max.y) / 2.0,
        )
    }
    pub fn left_top(&self) -> Pos2 {
        self.min
    }
    pub fn right_top(&self) -> Pos2 {
        pos2(self.max.x, self.min.y)
    }
    pub fn left_bottom(&self) -> Pos2 {
        pos2(self.min.x, self.max.y)
    }
    pub fn right_bottom(&self) -> Pos2 {
        self.max
    }
    pub fn center_top(&self) -> Pos2 {
        pos2(self.center().x, self.min.y)
    }
    pub fn center_bottom(&self) -> Pos2 {
        pos2(self.center().x, self.max.y)
    }
    pub fn left_center(&self) -> Pos2 {
        pos2(self.min.x, self.center().y)
    }
    pub fn right_center(&self) -> Pos2 {
        pos2(self.max.x, self.center().y)
    }
    pub fn x_range(&self) -> std::ops::RangeInclusive<f32> {
        self.min.x..=self.max.x
    }
    pub fn y_range(&self) -> std::ops::RangeInclusive<f32> {
        self.min.y..=self.max.y
    }
    pub fn is_positive(&self) -> bool {
        self.width() > 0.0 && self.height() > 0.0
    }
    pub fn is_finite(&self) -> bool {
        self.min.is_finite() && self.max.is_finite()
    }
    pub fn contains(&self, p: Pos2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }
    pub fn contains_rect(&self, o: Rect) -> bool {
        self.contains(o.min) && self.contains(o.max)
    }
    pub fn intersects(&self, o: Rect) -> bool {
        self.min.x <= o.max.x
            && o.min.x <= self.max.x
            && self.min.y <= o.max.y
            && o.min.y <= self.max.y
    }
    pub fn intersect(self, o: Rect) -> Rect {
        Rect {
            min: self.min.max(o.min),
            max: self.max.min(o.max),
        }
    }
    pub fn union(self, o: Rect) -> Rect {
        Rect {
            min: self.min.min(o.min),
            max: self.max.max(o.max),
        }
    }
    pub fn shrink(self, m: f32) -> Rect {
        self.shrink2(vec2(m, m))
    }
    pub fn shrink2(self, m: Vec2) -> Rect {
        Rect {
            min: self.min + m,
            max: self.max - m,
        }
    }
    pub fn expand(self, m: f32) -> Rect {
        self.expand2(vec2(m, m))
    }
    pub fn expand2(self, m: Vec2) -> Rect {
        Rect {
            min: self.min - m,
            max: self.max + m,
        }
    }
    pub fn translate(self, v: Vec2) -> Rect {
        Rect {
            min: self.min + v,
            max: self.max + v,
        }
    }
    pub fn set_width(&mut self, w: f32) {
        self.max.x = self.min.x + w;
    }
    pub fn set_height(&mut self, h: f32) {
        self.max.y = self.min.y + h;
    }
    pub fn set_top(&mut self, v: f32) {
        self.min.y = v;
    }
    pub fn set_bottom(&mut self, v: f32) {
        self.max.y = v;
    }
    pub fn set_left(&mut self, v: f32) {
        self.min.x = v;
    }
    pub fn set_right(&mut self, v: f32) {
        self.max.x = v;
    }
    pub fn set_center(&mut self, c: Pos2) {
        *self = Rect::from_center_size(c, self.size());
    }
    pub fn with_min_x(mut self, v: f32) -> Rect {
        self.min.x = v;
        self
    }
    pub fn with_max_x(mut self, v: f32) -> Rect {
        self.max.x = v;
        self
    }
    pub fn with_min_y(mut self, v: f32) -> Rect {
        self.min.y = v;
        self
    }
    pub fn with_max_y(mut self, v: f32) -> Rect {
        self.max.y = v;
        self
    }
    pub fn extend_with(&mut self, p: Pos2) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
    }
    pub fn round_to_pixels(self, _ppp: f32) -> Rect {
        self
    }
    pub fn split_left_right_at_fraction(&self, t: f32) -> (Rect, Rect) {
        let x = self.min.x + self.width() * t;
        (
            Rect::from_min_max(self.min, pos2(x, self.max.y)),
            Rect::from_min_max(pos2(x, self.min.y), self.max),
        )
    }
    pub fn split_top_bottom_at_fraction(&self, t: f32) -> (Rect, Rect) {
        let y = self.min.y + self.height() * t;
        (
            Rect::from_min_max(self.min, pos2(self.max.x, y)),
            Rect::from_min_max(pos2(self.min.x, y), self.max),
        )
    }
    pub fn lerp_inside(&self, t: Vec2) -> Pos2 {
        pos2(
            self.min.x + self.width() * t.x,
            self.min.y + self.height() * t.y,
        )
    }
}

/// Alignment along one axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Min,
    Center,
    Max,
}

impl Align {
    pub const LEFT: Align = Align::Min;
    pub const RIGHT: Align = Align::Max;
    pub const TOP: Align = Align::Min;
    pub const BOTTOM: Align = Align::Max;
    /// Where a span of `size` starts inside `[min, max]`.
    pub fn place(self, min: f32, max: f32, size: f32) -> f32 {
        match self {
            Align::Min => min,
            Align::Center => min + ((max - min) - size) / 2.0,
            Align::Max => max - size,
        }
    }
    pub fn to_factor(self) -> f32 {
        match self {
            Align::Min => 0.0,
            Align::Center => 0.5,
            Align::Max => 1.0,
        }
    }
}

/// Alignment along both axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Align2(pub [Align; 2]);

impl Align2 {
    pub const LEFT_TOP: Align2 = Align2([Align::Min, Align::Min]);
    pub const LEFT_CENTER: Align2 = Align2([Align::Min, Align::Center]);
    pub const LEFT_BOTTOM: Align2 = Align2([Align::Min, Align::Max]);
    pub const CENTER_TOP: Align2 = Align2([Align::Center, Align::Min]);
    pub const CENTER_CENTER: Align2 = Align2([Align::Center, Align::Center]);
    pub const CENTER_BOTTOM: Align2 = Align2([Align::Center, Align::Max]);
    pub const RIGHT_TOP: Align2 = Align2([Align::Max, Align::Min]);
    pub const RIGHT_CENTER: Align2 = Align2([Align::Max, Align::Center]);
    pub const RIGHT_BOTTOM: Align2 = Align2([Align::Max, Align::Max]);
    pub fn x(self) -> Align {
        self.0[0]
    }
    pub fn y(self) -> Align {
        self.0[1]
    }
    /// The rectangle of `size` anchored at `pos` with this alignment.
    pub fn anchor_size(self, pos: Pos2, size: Vec2) -> Rect {
        let x = pos.x - size.x * self.x().to_factor();
        let y = pos.y - size.y * self.y().to_factor();
        Rect::from_min_size(pos2(x, y), size)
    }
    /// The rectangle of `size` aligned inside `frame`.
    pub fn align_size_within_rect(self, size: Vec2, frame: Rect) -> Rect {
        let x = self.x().place(frame.left(), frame.right(), size.x);
        let y = self.y().place(frame.top(), frame.bottom(), size.y);
        Rect::from_min_size(pos2(x, y), size)
    }
}

/// Main direction of a layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    LeftToRight,
    RightToLeft,
    TopDown,
    BottomUp,
}

/// Space inside or around a frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Margin {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

impl Margin {
    pub const ZERO: Margin = Margin {
        left: 0.0,
        right: 0.0,
        top: 0.0,
        bottom: 0.0,
    };
    pub fn same(m: i8) -> Self {
        let m = f32::from(m);
        Margin {
            left: m,
            right: m,
            top: m,
            bottom: m,
        }
    }
    pub fn symmetric(x: i8, y: i8) -> Self {
        let (x, y) = (f32::from(x), f32::from(y));
        Margin {
            left: x,
            right: x,
            top: y,
            bottom: y,
        }
    }
    pub fn leftf(&self) -> f32 {
        self.left
    }
    pub fn rightf(&self) -> f32 {
        self.right
    }
    pub fn topf(&self) -> f32 {
        self.top
    }
    pub fn bottomf(&self) -> f32 {
        self.bottom
    }
    pub fn sum(&self) -> Vec2 {
        vec2(self.left + self.right, self.top + self.bottom)
    }
    pub fn left_top(&self) -> Vec2 {
        vec2(self.left, self.top)
    }
}

impl From<f32> for Margin {
    fn from(m: f32) -> Self {
        Margin {
            left: m,
            right: m,
            top: m,
            bottom: m,
        }
    }
}

impl From<i8> for Margin {
    fn from(m: i8) -> Self {
        Margin::same(m)
    }
}

impl From<Vec2> for Margin {
    fn from(v: Vec2) -> Self {
        Margin {
            left: v.x,
            right: v.x,
            top: v.y,
            bottom: v.y,
        }
    }
}

/// Corner rounding (one radius for every corner).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CornerRadius(pub f32);

impl CornerRadius {
    pub const ZERO: CornerRadius = CornerRadius(0.0);
    pub fn same(r: u8) -> Self {
        CornerRadius(f32::from(r))
    }
}

impl From<f32> for CornerRadius {
    fn from(r: f32) -> Self {
        CornerRadius(r)
    }
}

impl From<u8> for CornerRadius {
    fn from(r: u8) -> Self {
        CornerRadius(f32::from(r))
    }
}

impl From<i32> for CornerRadius {
    #[allow(clippy::cast_precision_loss)]
    fn from(r: i32) -> Self {
        CornerRadius(r as f32)
    }
}

/// Clamp `v` into `lo..=hi` even when `hi < lo` (then `lo` wins).
pub fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    v.min(hi).max(lo)
}

/// Linear interpolation.
pub fn lerp(range: std::ops::RangeInclusive<f32>, t: f32) -> f32 {
    range.start() + (range.end() - range.start()) * t
}

/// Map `x` from one range to another.
pub fn remap(
    x: f32,
    from: std::ops::RangeInclusive<f32>,
    to: std::ops::RangeInclusive<f32>,
) -> f32 {
    let span = from.end() - from.start();
    if span == 0.0 {
        return *to.start();
    }
    let t = (x - from.start()) / span;
    lerp(to, t)
}

/// [`remap`] clamped to the target range.
pub fn remap_clamp(
    x: f32,
    from: std::ops::RangeInclusive<f32>,
    to: std::ops::RangeInclusive<f32>,
) -> f32 {
    let (lo, hi) = (to.start().min(*to.end()), to.start().max(*to.end()));
    remap(x, from, to).clamp(lo, hi)
}
