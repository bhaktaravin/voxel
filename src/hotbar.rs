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

/// The most quads a number needs: one behind it, and one for each pixel of its digits.
const NUMBER_QUADS: usize = 1 + MAX_DIGITS * 15;
const MAX_DIGITS: usize = 3;
/// Background, selection frame, and an icon and a number per block, at two triangles each.
pub const MAX_VERTEX_COUNT: usize = (2 + BLOCKS.len() * (1 + NUMBER_QUADS)) * 6;

/// The digits 0 to 9, 3 pixels wide and 5 high. Each row is three bits, from the top down.
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b001, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

/// How many of each block can be placed, or `None` if there is no limit.
pub type Counts = Option<[i32; BLOCKS.len()]>;

/// Marks a quad that is a plain colour.
const NO_TEXTURE: u32 = u32::MAX;

const BACKGROUND: [f32; 4] = [0.0, 0.0, 0.0, 0.5];
const WHITE: [f32; 4] = [1.0; 4];
/// For blocks the player has none of.
const DIMMED: [f32; 4] = [0.25, 0.25, 0.25, 1.0];
const BEHIND_NUMBER: [f32; 4] = [0.0, 0.0, 0.0, 0.7];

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
pub fn vertices(selected: usize, counts: Counts, screen: (u32, u32)) -> Vec<HotbarVertex> {
    let (width, height) = screen;
    let count = BLOCKS.len() as u32;
    // Grows with the window, but always fits across it. Whole pixels keep the edges sharp.
    let slot = (height / 14).clamp(32, 96).min(width / (count + 1));
    let margin = slot / 8;
    let left = (width - slot * count) / 2;
    let top = height.saturating_sub(slot + margin * 2);

    let mut vertices = Vec::new();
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
        let count = counts.map(|counts| counts[i]);
        let color = if count == Some(0) { DIMMED } else { WHITE };
        let slot_left = left + slot * i as u32;
        quad(slot_left + margin, top + margin, icon, icon, color, texture, part);

        let Some(count) = count.filter(|count| *count > 0 && slot >= 16) else { continue };
        // In the bottom right corner, with a gap of one pixel around each digit.
        let digits: Vec<_> = count.min(999).to_string().bytes().map(|digit| DIGITS[(digit - b'0') as usize]).collect();
        let pixel = (slot / 20).max(1);
        let (number_width, number_height) = ((digits.len() as u32 * 4 + 1) * pixel, 7 * pixel);
        let (x, y) = (slot_left + slot - number_width, top + slot - number_height);
        quad(x, y, number_width, number_height, BEHIND_NUMBER, NO_TEXTURE, WHOLE);
        for (n, rows) in digits.iter().enumerate() {
            for (row, bits) in rows.iter().enumerate() {
                for column in (0..3).filter(|column| bits >> (2 - column) & 1 == 1) {
                    let (dx, dy) = (1 + n as u32 * 4 + column, 1 + row as u32);
                    quad(x + dx * pixel, y + dy * pixel, pixel, pixel, WHITE, NO_TEXTURE, WHOLE);
                }
            }
        }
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
                let vertices = vertices(selected, Some([888; BLOCKS.len()]), screen);
                assert!(vertices.len() <= MAX_VERTEX_COUNT);
                for vertex in &vertices {
                    assert!(vertex.position.iter().all(|p| p.abs() <= 1.0), "{:?} at {screen:?}", vertex.position);
                }
            }
        }
    }

    #[test]
    fn only_shows_numbers_for_what_you_have() {
        let quads = |counts| vertices(0, counts, (800, 600)).len() / 6 - 2 - BLOCKS.len();
        let mut counts = [0; BLOCKS.len()];
        assert_eq!(quads(None), 0);
        assert_eq!(quads(Some(counts)), 0);
        counts[3] = 17;
        assert_eq!(quads(Some(counts)), 1 + 8 + 7); // the pixels in a 1 and a 7
    }

    #[test]
    fn every_slot_has_an_icon_and_a_key() {
        let icons: Vec<_> = vertices(0, None, (800, 600)).chunks(6).skip(2).map(|quad| quad[0].texture).collect();
        assert!(icons.iter().all(|texture| *texture != NO_TEXTURE));
        assert_eq!(slot_for_key(KeyCode::Digit1), Some(0));
        assert_eq!(slot_for_key(KeyCode::Digit0), Some(BLOCKS.len() - 1));
        assert_eq!(slot_for_key(KeyCode::KeyW), None);
    }
}
