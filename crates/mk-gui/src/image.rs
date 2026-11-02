//! Raster images and textures.

use crate::context::Context;
use crate::geom::{Vec2, vec2};

/// An RGBA image in memory (straight alpha).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ColorImage {
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

impl ColorImage {
    pub fn from_rgba_unmultiplied(size: [usize; 2], rgba: &[u8]) -> Self {
        ColorImage {
            size,
            rgba: rgba.to_vec(),
        }
    }
    pub fn from_rgba_premultiplied(size: [usize; 2], rgba: &[u8]) -> Self {
        ColorImage::from_rgba_unmultiplied(size, rgba)
    }
    pub fn from_rgb(size: [usize; 2], rgb: &[u8]) -> Self {
        let mut rgba = Vec::with_capacity(rgb.len() / 3 * 4);
        for px in rgb.chunks_exact(3) {
            rgba.extend_from_slice(px);
            rgba.push(255);
        }
        ColorImage { size, rgba }
    }
    pub fn new(size: [usize; 2], color: crate::style::Color32) -> Self {
        let n = size[0].saturating_mul(size[1]);
        let mut rgba = Vec::with_capacity(n.saturating_mul(4));
        for _ in 0..n {
            rgba.extend_from_slice(&color.to_array());
        }
        ColorImage { size, rgba }
    }
    pub fn width(&self) -> usize {
        self.size[0]
    }
    pub fn height(&self) -> usize {
        self.size[1]
    }
}

/// How a texture is sampled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextureOptions {
    pub smooth: bool,
}

impl TextureOptions {
    pub const LINEAR: TextureOptions = TextureOptions { smooth: true };
    pub const NEAREST: TextureOptions = TextureOptions { smooth: false };
}

/// An image registered with the context.
#[derive(Clone)]
pub struct TextureHandle {
    pub(crate) ctx: Context,
    pub(crate) id: u64,
    pub(crate) size: [usize; 2],
}

impl std::fmt::Debug for TextureHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TextureHandle({}, {:?})", self.id, self.size)
    }
}

impl PartialEq for TextureHandle {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
    }
}

impl TextureHandle {
    pub fn id(&self) -> TextureId {
        TextureId(self.id)
    }
    pub fn size(&self) -> [usize; 2] {
        self.size
    }
    #[allow(clippy::cast_precision_loss)]
    pub fn size_vec2(&self) -> Vec2 {
        vec2(self.size[0] as f32, self.size[1] as f32)
    }
    /// Replace the pixels.
    pub fn set(&mut self, image: impl Into<ColorImage>, _options: TextureOptions) {
        let image = image.into();
        self.size = image.size;
        self.ctx.set_texture(self.id, image);
    }
}

/// A texture by id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct TextureId(pub u64);

impl From<&TextureHandle> for TextureId {
    fn from(t: &TextureHandle) -> Self {
        t.id()
    }
}

/// What an [`crate::Image`] shows.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageSource {
    pub(crate) texture: u64,
    pub(crate) size: Vec2,
}

impl From<&TextureHandle> for ImageSource {
    fn from(t: &TextureHandle) -> Self {
        ImageSource {
            texture: t.id,
            size: t.size_vec2(),
        }
    }
}

impl From<(TextureId, Vec2)> for ImageSource {
    fn from((id, size): (TextureId, Vec2)) -> Self {
        ImageSource {
            texture: id.0,
            size,
        }
    }
}

/// A sized texture (egui-style).
#[derive(Debug, Clone, PartialEq)]
pub struct SizedTexture {
    pub id: TextureId,
    pub size: Vec2,
}

impl SizedTexture {
    pub fn from_handle(t: &TextureHandle) -> Self {
        SizedTexture {
            id: t.id(),
            size: t.size_vec2(),
        }
    }
    pub fn new(id: impl Into<TextureId>, size: impl Into<Vec2>) -> Self {
        SizedTexture {
            id: id.into(),
            size: size.into(),
        }
    }
}

impl From<SizedTexture> for ImageSource {
    fn from(s: SizedTexture) -> Self {
        ImageSource {
            texture: s.id.0,
            size: s.size,
        }
    }
}
