//! Pixel arithmetic for layout. The workspace denies float arithmetic so that money
//! is never a float; screen geometry is the one place floats are the right type.
//! All of it lives here, and none of it touches amounts.
#![allow(clippy::float_arithmetic)]

/// Height left for a list after reserving `reserve` points below it, at least `min`.
pub fn remaining(available: f32, reserve: f32, min: f32) -> f32 {
    (available - reserve).max(min)
}

/// Indentation for a tree depth.
pub fn indent(depth: u64, step: f32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let d = depth.min(64) as f32;
    d * step
}

/// Minimum list height of `rows` rows.
pub fn rows(row_height: f32, rows: f32) -> f32 {
    row_height * rows
}

/// The space a fixed-width column takes including item spacing.
pub fn column(width: f32, spacing: f32) -> f32 {
    width + spacing
}
