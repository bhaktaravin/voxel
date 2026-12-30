//! Block textures, drawn in code so we don't need any image files yet.

/// Width and height of every texture in pixels.
pub const SIZE: u32 = 16;

/// All textures, in the order they are stored on the GPU.
pub const ALL: [Texture; 9] = [
    Texture::Stone,
    Texture::Dirt,
    Texture::GrassTop,
    Texture::GrassSide,
    Texture::WoodSide,
    Texture::WoodEnd,
    Texture::Leaves,
    Texture::Fire,
    Texture::Torch,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Texture {
    Stone,
    Dirt,
    GrassTop,
    GrassSide,
    WoodSide,
    WoodEnd,
    Leaves,
    Fire,
    /// A picture of a whole torch, standing on the bottom edge.
    Torch,
}

const STONE: [u8; 3] = [127, 127, 127];
const DIRT: [u8; 3] = [134, 97, 70];
const GRASS: [u8; 3] = [89, 170, 63];
const BARK: [u8; 3] = [104, 78, 48];
const WOOD: [u8; 3] = [186, 148, 92];
const LEAVES: [u8; 3] = [58, 122, 40];
const FLAME: [u8; 3] = [255, 140, 30];
const HOT_FLAME: [u8; 3] = [255, 235, 140];
const TORCH_BACKGROUND: [u8; 3] = [44, 46, 54];
const LEAVES_SHADOW: [u8; 3] = [36, 82, 26];

impl Texture {
    /// The sRGB colour of a pixel. Row 0 is the top of the block.
    fn pixel(self, x: u32, y: u32) -> [u8; 3] {
        let (color, brightness) = match self {
            // Stretched sideways into short streaks, so stone isn't just grey dirt.
            Texture::Stone => (STONE, noise(1, (x + y * 5) / 3 % SIZE, y)),
            Texture::Dirt => (DIRT, noise(2, x, y)),
            Texture::GrassTop => (GRASS, noise(3, x, y)),
            Texture::GrassSide => {
                // Grass hangs 2 to 4 pixels down over the dirt, uneven from column to column.
                let hang = 2 + (noise(4, x, 0) * 2.99) as u32;
                if y < hang { (GRASS, noise(3, x, y)) } else { (DIRT, noise(2, x, y)) }
            }
            // Mostly the same brightness down a column, which gives upright grooves.
            Texture::WoodSide => (BARK, 0.7 * noise(5, x, 0) + 0.3 * noise(6, x, y)),
            Texture::WoodEnd => {
                // Distance from the edge: a rim of bark, then alternating rings.
                let ring = x.min(y).min(SIZE - 1 - x).min(SIZE - 1 - y);
                match ring {
                    0 => (BARK, noise(6, x, y)),
                    _ => (WOOD, 0.7 * (ring % 2) as f32 + 0.3 * noise(6, x, y)),
                }
            }
            Texture::Leaves if noise(7, x, y) < 0.3 => (LEAVES_SHADOW, noise(8, x, y)),
            Texture::Leaves => (LEAVES, noise(8, x, y)),
            Texture::Fire if noise(9, x / 2, y / 2) < 0.5 => (HOT_FLAME, 1.0),
            Texture::Fire => (FLAME, noise(10, x, y)),
            // The background is only seen in the hotbar.
            Texture::Torch => match (x, y) {
                (7..=8, 6..=7) => (HOT_FLAME, 1.0),
                (7..=8, 8) => (FLAME, 1.0),
                (7..=8, 9..) => (WOOD, noise(6, x, y)),
                _ => (TORCH_BACKGROUND, 1.0),
            },
        };
        color.map(|channel| (channel as f32 * (0.75 + 0.25 * brightness)) as u8)
    }
}

/// The RGBA pixels of every texture in `ALL`, one after another.
pub fn pixels() -> Vec<u8> {
    let mut pixels = Vec::with_capacity(ALL.len() * (SIZE * SIZE * 4) as usize);
    for texture in ALL {
        for y in 0..SIZE {
            for x in 0..SIZE {
                let [r, g, b] = texture.pixel(x, y);
                pixels.extend_from_slice(&[r, g, b, 255]);
            }
        }
    }
    pixels
}

/// A random-looking value from 0 to 1 that is always the same for the same input.
fn noise(seed: u32, x: u32, y: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9E37_79B1) ^ x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0xff) as f32 / 255.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_in_the_order_meshes_refer_to_them() {
        for (i, texture) in ALL.into_iter().enumerate() {
            assert_eq!(texture as usize, i);
        }
        assert_eq!(pixels().len(), ALL.len() * 16 * 16 * 4);
    }

    #[test]
    fn grass_side_is_green_above_and_brown_below() {
        let is_green = |[r, g, _]: [u8; 3]| g > r;
        for x in 0..SIZE {
            assert!(is_green(Texture::GrassSide.pixel(x, 0)));
            assert!(!is_green(Texture::GrassSide.pixel(x, SIZE - 1)));
        }
    }
}
