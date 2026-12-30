//! The row of blocks at the bottom of the screen.

use bytemuck::{Pod, Zeroable};
use winit::keyboard::KeyCode;

use crate::{
    chunk::{Block, Facing},
    mesh::face_texture,
    textures::Texture,
};

/// The blocks you can place, from left to right. Torches turn to suit where they are put.
pub const BLOCKS: [Block; 10] = [
    Block::Stone,
    Block::Dirt,
    Block::Grass,
    Block::Wood,
    Block::Leaves,
    Block::Torch(Facing::Up),
    Block::Crystal,
    Block::Coal,
    Block::Iron,
    Block::Gold,
];

/// Background, selection frame and one icon per block, at two triangles each.
pub const VERTEX_COUNT: usize = (2 + BLOCKS.len()) * 6;

/// Marks a quad that is a plain colour.
const NO_TEXTURE: u32 = u32::MAX;

const BACKGROUND: [f32; 4] = [0.0, 0.0, 0.0, 0.5];
const WHITE: [f32; 4] = [1.0; 4];

/// The part of a texture to show, as (left, top, size).
const WHOLE: (f32, f32, f32) = (0.0, 0.0, 1.0);
/// Zooms in on the torch, which is thin.
const TORCH_PART: (f32, f32, f32) = (2.5 / 16.0, 5.0 / 16.0, 11.0 / 16.0);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct HotbarVertex {
    /// In clip space: -1 to 1, with y pointing up.
    position: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
    texture: u32,
}

impl HotbarVertex {
    const ATTRIBS: [wgpu::VertexAttribute; 4] =
        wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Uint32];

    pub fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<HotbarVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBS,
        }
    }
}

/// The slot a number key selects.
pub fn slot_for_key(key: KeyCode) -> Option<usize> {
    let keys = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
        KeyCode::Digit0,
    ];
    keys.iter().position(|digit| *digit == key).filter(|slot| *slot < BLOCKS.len())
}

/// Builds the hotbar for a screen of this size in pixels.
pub fn vertices(selected: usize, screen: (u32, u32)) -> Vec<HotbarVertex> {
    let (width, height) = screen;
    let count = BLOCKS.len() as u32;
    // Grows with the window, but always fits across it. Whole pixels keep the edges sharp.
    let slot = (height / 14).clamp(32, 96).min(width / (count + 1));
    let margin = slot / 8;
    let left = (width - slot * count) / 2;
    let top = height.saturating_sub(slot + margin * 2);

    let mut vertices = Vec::with_capacity(VERTEX_COUNT);
    let mut quad = |x: u32, y: u32, w: u32, h: u32, color, texture, part: (f32, f32, f32)| {
        let corner = |u: u32, v: u32| HotbarVertex {
            position: [
                (x + w * u) as f32 / width as f32 * 2.0 - 1.0,
                1.0 - (y + h * v) as f32 / height as f32 * 2.0,
            ],
            uv: [part.0 + part.2 * u as f32, part.1 + part.2 * v as f32],
            color,
            texture,
        };
        for (u, v) in [(0, 0), (0, 1), (1, 1), (0, 0), (1, 1), (1, 0)] {
            vertices.push(corner(u, v));
        }
    };

    quad(left, top, slot * count, slot, BACKGROUND, NO_TEXTURE, WHOLE);
    // The icon covers the middle of this one, which leaves a frame.
    quad(left + slot * selected as u32, top, slot, slot, WHITE, NO_TEXTURE, WHOLE);
    for (i, block) in BLOCKS.into_iter().enumerate() {
        let (image, part) = match block {
            Block::Torch(_) => (Some(Texture::Torch), TORCH_PART),
            _ => (face_texture(block, [0, 0, 1]), WHOLE),
        };
        let texture = image.map_or(NO_TEXTURE, |texture| texture as u32);
        let icon = slot - margin * 2;
        quad(left + slot * i as u32 + margin, top + margin, icon, icon, WHITE, texture, part);
    }
    vertices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_on_screen_at_any_window_size() {
        for screen in [(1, 1), (100, 40), (300, 900), (800, 600), (1920, 1080), (3840, 2160)] {
            for selected in 0..BLOCKS.len() {
                let vertices = vertices(selected, screen);
                assert_eq!(vertices.len(), VERTEX_COUNT);
                for vertex in &vertices {
                    assert!(vertex.position.iter().all(|p| p.abs() <= 1.0), "{:?} at {screen:?}", vertex.position);
                }
            }
        }
    }

    #[test]
    fn every_slot_has_an_icon_and_a_key() {
        let icons: Vec<_> = vertices(0, (800, 600)).chunks(6).skip(2).map(|quad| quad[0].texture).collect();
        assert!(icons.iter().all(|texture| *texture != NO_TEXTURE));
        assert_eq!(slot_for_key(KeyCode::Digit1), Some(0));
        assert_eq!(slot_for_key(KeyCode::Digit0), Some(BLOCKS.len() - 1));
        assert_eq!(slot_for_key(KeyCode::KeyW), None);
    }
}
