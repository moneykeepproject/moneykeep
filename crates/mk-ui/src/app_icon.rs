//! The app's window and taskbar icon (app-desktop.md revision 25): MoneyKeep's own
//! small calculator, the toolbar icon's design in colour, drawn into an RGBA image
//! with integer arithmetic (no artwork files).

/// The icon's side in pixels.
pub const APP_ICON_SIZE: u32 = 256;

const BODY: [u8; 3] = [0x26, 0x2E, 0x36];
const DISPLAY: [u8; 3] = [0xDF, 0xEE, 0xE8];
const KEY: [u8; 3] = [0x4F, 0xB3, 0xAE];
const EQUALS_KEY: [u8; 3] = [0xF2, 0xA6, 0x3B];

/// Subsamples per pixel side (4 × 4 per pixel) for smooth edges.
const SUB: i64 = 4;

/// A rounded rectangle in units of 1/32 of the icon side.
#[derive(Debug, Clone, Copy)]
struct Shape {
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    /// Corner radius in 1/64 of the side.
    radius: i64,
    color: [u8; 3],
}

impl Shape {
    /// Whether the subsample point (in 1/(side·SUB) units) lies inside.
    fn contains(&self, x: i64, y: i64, side: i64) -> bool {
        let scale = |v: i64| v * side * SUB / 32;
        let (x0, y0, x1, y1) = (
            scale(self.x0),
            scale(self.y0),
            scale(self.x1),
            scale(self.y1),
        );
        let r = self.radius * side * SUB / 64;
        if x < x0 || x >= x1 || y < y0 || y >= y1 {
            return false;
        }
        let cx = x.clamp(x0 + r, (x1 - r).max(x0 + r));
        let cy = y.clamp(y0 + r, (y1 - r).max(y0 + r));
        let (dx, dy) = (x - cx, y - cy);
        dx * dx + dy * dy <= r * r
    }
}

fn shapes() -> Vec<Shape> {
    let mut v = vec![
        Shape {
            x0: 6,
            y0: 2,
            x1: 26,
            y1: 30,
            radius: 14,
            color: BODY,
        },
        Shape {
            x0: 9,
            y0: 5,
            x1: 23,
            y1: 11,
            radius: 3,
            color: DISPLAY,
        },
    ];
    // Three rows of three keys, four units square with one unit between them; the
    // bottom right one (equals) in a second accent.
    for row in 0..3 {
        for col in 0..3 {
            let (x0, y0) = (9 + col * 5, 14 + row * 5);
            v.push(Shape {
                x0,
                y0,
                x1: x0 + 4,
                y1: y0 + 4,
                radius: 2,
                color: if row == 2 && col == 2 {
                    EQUALS_KEY
                } else {
                    KEY
                },
            });
        }
    }
    v
}

/// The icon as RGBA bytes, `side` × `side`, rows top to bottom.
pub fn app_icon_rgba(side: u32) -> Vec<u8> {
    let n = i64::from(side);
    let shapes = shapes();
    let mut out = Vec::with_capacity((side as usize) * (side as usize) * 4);
    for py in 0..n {
        for px in 0..n {
            // Sum the colour of the topmost shape at each subsample.
            let (mut r, mut g, mut b, mut hits) = (0_i64, 0_i64, 0_i64, 0_i64);
            for sy in 0..SUB {
                for sx in 0..SUB {
                    let (x, y) = (px * SUB + sx, py * SUB + sy);
                    if let Some(s) = shapes.iter().rev().find(|s| s.contains(x, y, n)) {
                        r += i64::from(s.color[0]);
                        g += i64::from(s.color[1]);
                        b += i64::from(s.color[2]);
                        hits += 1;
                    }
                }
            }
            if hits == 0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let byte = |v: i64| u8::try_from(v).unwrap_or(u8::MAX);
                out.extend_from_slice(&[
                    byte(r / hits),
                    byte(g / hits),
                    byte(b / hits),
                    byte(hits * 255 / (SUB * SUB)),
                ]);
            }
        }
    }
    out
}

/// The icon drawn `inner` × `inner` in the middle of an opaque `side` × `side`
/// square of `background` (phone home screens that show no transparency, and
/// "maskable" icons whose edges may be cut, mobile-capture.md revision 3).
pub fn app_icon_on(side: u32, inner: u32, background: [u8; 3]) -> Vec<u8> {
    let inner = inner.min(side);
    let src = app_icon_rgba(inner);
    let off = (side - inner) / 2;
    let mut out = Vec::with_capacity((side as usize) * (side as usize) * 4);
    for y in 0..side {
        for x in 0..side {
            let inside = x >= off && y >= off && x < off + inner && y < off + inner;
            let px = if inside {
                let i = (((y - off) * inner + (x - off)) * 4) as usize;
                src.get(i..i + 4)
            } else {
                None
            };
            let [r, g, b, a] = match px {
                Some(&[r, g, b, a]) => [r, g, b, a],
                _ => [0, 0, 0, 0],
            };
            let mix = |fg: u8, bg: u8| -> u8 {
                let v = (u32::from(fg) * u32::from(a) + u32::from(bg) * (255 - u32::from(a))) / 255;
                u8::try_from(v).unwrap_or(u8::MAX)
            };
            out.extend_from_slice(&[
                mix(r, background[0]),
                mix(g, background[1]),
                mix(b, background[2]),
                255,
            ]);
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn pixel(img: &[u8], side: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * side + x) * 4) as usize;
        [img[i], img[i + 1], img[i + 2], img[i + 3]]
    }

    #[test]
    fn draws_a_calculator() {
        let side = APP_ICON_SIZE;
        let img = app_icon_rgba(side);
        assert_eq!(img.len(), (side * side * 4) as usize);
        // Corners are transparent; the body is dark, the display light.
        assert_eq!(pixel(&img, side, 0, 0)[3], 0);
        assert_eq!(pixel(&img, side, side - 1, side - 1)[3], 0);
        let body = pixel(&img, side, side / 2, side * 37 / 64);
        assert_eq!(&body[..3], &BODY, "between the keys");
        let display = pixel(&img, side, side / 2, side / 4);
        assert_eq!(&display[..3], &DISPLAY);
        assert_eq!(display[3], 255);
        let key = pixel(&img, side, side / 2, side / 2);
        assert_eq!(&key[..3], &KEY);
    }
}
