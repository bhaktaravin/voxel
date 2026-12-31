//! Drawing flat things over the world: rectangles, block textures and text.

use bytemuck::{Pod, Zeroable};

use crate::{font, textures::Texture};

/// Marks a quad that is a plain colour. The same as in ui.wgsl.
pub const NO_TEXTURE: u32 = u32::MAX;

pub type Color = [f32; 4];
pub const WHITE: Color = [1.0; 4];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct UiVertex {
    /// In clip space: -1 to 1, with y pointing up.
    pub position: [f32; 2],
    pub uv: [f32; 2],
    pub color: Color,
    pub texture: u32,
}

impl UiVertex {
    const ATTRIBS: [wgpu::VertexAttribute; 4] =
        wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Uint32];

    pub fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<UiVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBS,
        }
    }
}

/// Left, top, width and height in pixels, from the top left corner of the screen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

/// Collects what to draw, two triangles for each rectangle.
pub struct Canvas {
    screen: (u32, u32),
    pub vertices: Vec<UiVertex>,
}

impl Canvas {
    /// For a screen of this size in pixels.
    pub fn new(screen: (u32, u32)) -> Self {
        Self { screen, vertices: Vec::new() }
    }

    pub fn rect(&mut self, rect: Rect, color: Color) {
        self.quad(rect, color, NO_TEXTURE, (0.0, 0.0, 1.0));
    }

    /// `part` is the part of the texture to show, as (left, top, size).
    pub fn image(&mut self, rect: Rect, color: Color, texture: Texture, part: (f32, f32, f32)) {
        self.quad(rect, color, texture as u32, part);
    }

    /// Writes a line of text with its top left corner here. `pixel` is the size of the font's
    /// pixels.
    pub fn text(&mut self, mut x: i32, y: i32, pixel: i32, color: Color, text: &str) {
        for character in text.chars() {
            let (rows, width) = font::glyph(character);
            for (row, bits) in rows.iter().enumerate() {
                // One rectangle for each stretch of neighbouring pixels.
                let mut column = 0;
                while column < width {
                    let is_set = |column: i32| column < width && bits >> (font::WIDTH - 1 - column) & 1 == 1;
                    let start = column;
                    while is_set(column) {
                        column += 1;
                    }
                    if column > start {
                        let place = Rect::new(x + start * pixel, y + row as i32 * pixel, (column - start) * pixel, pixel);
                        self.rect(place, color);
                    }
                    column += 1;
                }
            }
            x += (width + 1) * pixel;
        }
    }

    fn quad(&mut self, Rect { x, y, w, h }: Rect, color: Color, texture: u32, part: (f32, f32, f32)) {
        let (width, height) = self.screen;
        for (u, v) in [(0, 0), (0, 1), (1, 1), (0, 0), (1, 1), (1, 0)] {
            self.vertices.push(UiVertex {
                position: [
                    (x + w * u) as f32 / width as f32 * 2.0 - 1.0,
                    1.0 - (y + h * v) as f32 / height as f32 * 2.0,
                ],
                uv: [part.0 + part.2 * u as f32, part.1 + part.2 * v as f32],
                color,
                texture,
            });
        }
    }
}
