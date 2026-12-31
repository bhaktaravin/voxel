//! Block textures, drawn in code so we don't need any image files yet.

/// Width and height of every texture in pixels.
pub const SIZE: u32 = 16;

/// All textures, in the order they are stored on the GPU.
pub const ALL: [Texture; 25] = [
    Texture::Stone,
    Texture::Dirt,
    Texture::GrassTop,
    Texture::GrassSide,
    Texture::WoodSide,
    Texture::WoodEnd,
    Texture::Leaves,
    Texture::Fire,
    Texture::Torch,
    Texture::Coal,
    Texture::Iron,
    Texture::Gold,
    Texture::Crystal,
    Texture::Wool,
    Texture::SheepSkin,
    Texture::SheepFace,
    Texture::Sapling,
    Texture::Rain,
    Texture::Snow,
    Texture::GhostFace,
    Texture::Glass,
    Texture::DoorTop,
    Texture::DoorBottom,
    Texture::DoorIcon,
    Texture::GlassIcon,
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
    Coal,
    Iron,
    Gold,
    Crystal,
    Wool,
    SheepSkin,
    /// Only the top left corner is used, about 7 by 8 pixels.
    SheepFace,
    /// Only for the hotbar.
    Sapling,
    Rain,
    /// Plain white.
    Snow,
    /// Only the top left corner is used, 7 by 7 pixels.
    GhostFace,
    Glass,
    DoorTop,
    DoorBottom,
    /// A picture of a whole door, for the hotbar.
    DoorIcon,
    /// The same as `Glass` with something dark behind it.
    GlassIcon,
}

const STONE: [u8; 3] = [127, 127, 127];
const DIRT: [u8; 3] = [134, 97, 70];
const GRASS: [u8; 3] = [89, 170, 63];
const BARK: [u8; 3] = [104, 78, 48];
const WOOD: [u8; 3] = [186, 148, 92];
const LEAVES: [u8; 3] = [58, 122, 40];
const FLAME: [u8; 3] = [255, 140, 30];
const HOT_FLAME: [u8; 3] = [255, 235, 140];
const COAL: [u8; 3] = [38, 38, 42];
const IRON: [u8; 3] = [222, 170, 136];
const GOLD: [u8; 3] = [255, 214, 66];
const CRYSTAL: [u8; 3] = [120, 205, 245];
const CRYSTAL_EDGE: [u8; 3] = [235, 252, 255];
const WOOL: [u8; 3] = [238, 234, 224];
const SHEEP_SKIN: [u8; 3] = [186, 152, 130];
const EYE: [u8; 3] = [24, 22, 26];
const NOSE: [u8; 3] = [222, 150, 150];
const TORCH_BACKGROUND: [u8; 3] = [44, 46, 54];
const GLASS: [u8; 3] = [214, 236, 244];
const LEAVES_SHADOW: [u8; 3] = [36, 82, 26];

impl Texture {
    /// The sRGB colour of a pixel. Row 0 is the top of the block.
    fn pixel(self, x: u32, y: u32) -> [u8; 3] {
        let (color, brightness) = self.color(x, y);
        color.map(|channel| (channel as f32 * (0.75 + 0.25 * brightness)) as u8)
    }

    /// A pixel's colour at its brightest, and its brightness from 0 to 1.
    fn color(self, x: u32, y: u32) -> ([u8; 3], f32) {
        match self {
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
            Texture::Coal => ore(COAL, 11, x, y),
            Texture::Iron => ore(IRON, 12, x, y),
            Texture::Gold => ore(GOLD, 13, x, y),
            // Curls of two by two pixels.
            Texture::Wool => (WOOL, 0.6 * noise(15, (x + y / 2 % 2) / 2, y / 2) + 0.4 * noise(16, x, y)),
            Texture::SheepSkin => (SHEEP_SKIN, noise(17, x, y)),
            Texture::SheepFace => match (x, y) {
                (_, 0..=1) => Texture::Wool.color(x, y),
                (1 | 5, 3) => (EYE, 1.0),
                (3, 5..=6) => (NOSE, 1.0),
                _ => (SHEEP_SKIN, noise(17, x, y)),
            },
            // A little tree with a round crown.
            Texture::Sapling => {
                let (dx, dy) = (x as f32 - 7.5, y as f32 - 5.5);
                match (x, y) {
                    _ if dx * dx + dy * dy < 21.0 => Texture::Leaves.color(x, y),
                    (7..=8, 9..=14) => (BARK, 0.5 + 0.5 * noise(6, x, y)),
                    _ => (TORCH_BACKGROUND, 1.0),
                }
            }
            Texture::Rain => ([150, 178, 214], 1.0),
            Texture::Snow => ([244, 248, 255], 1.0),
            Texture::GhostFace => match (x, y) {
                (1 | 5, 2..=3) => (EYE, 1.0),
                (2..=4, 5) => (STONE, 1.0),
                _ => Texture::Snow.color(x, y),
            },
            Texture::Glass => (GLASS, if (x + y) % 16 == 15 { 1.0 } else { 0.7 }),
            Texture::DoorTop | Texture::DoorBottom => {
                let is_frame = matches!(x, 0..=2 | 13..=15) || (if self == Texture::DoorTop { y < 3 } else { y > 12 });
                let is_edge = matches!(x, 3 | 12) || matches!(y, 3 | 12);
                match (x, y) {
                    (12..=13, 1..=2) if self == Texture::DoorBottom => (IRON, 1.0),
                    _ if is_frame => (WOOD, 0.35 + 0.3 * noise(6, y, x)),
                    _ if is_edge => (BARK, 0.6),
                    _ => (WOOD, 0.5 + 0.5 * noise(5, x / 2, 0)),
                }
            }
            Texture::DoorIcon => match self.door_part(x, y) {
                Some((part, x, y)) if !part.is_clear(x, y) => part.color(x, y),
                _ => (TORCH_BACKGROUND, 1.0),
            },
            Texture::GlassIcon if Texture::Glass.is_clear(x, y) => (TORCH_BACKGROUND, 1.0),
            Texture::GlassIcon => Texture::Glass.color(x, y),
            // Slanted facets with bright edges between them.
            Texture::Crystal => match (x + y * 2) % 8 {
                0 => (CRYSTAL_EDGE, 1.0),
                step if (x + SIZE - y) % 7 == 0 && step > 2 => (CRYSTAL_EDGE, 0.6),
                _ => (CRYSTAL, noise(14, (x + y * 2) / 8, (x + SIZE - y) / 7)),
            },
        }
    }
}

impl Texture {
    /// Whether you can look through it at this pixel.
    fn is_clear(self, x: u32, y: u32) -> bool {
        match self {
            // A frame, and a few streaks of reflected light.
            Texture::Glass => {
                let is_frame = x == 0 || y == 0 || x == SIZE - 1 || y == SIZE - 1;
                let is_streak = matches!(x + y, 9 | 10) && (3..=7).contains(&x) || x + y == 21 && (9..=12).contains(&x);
                !is_frame && !is_streak
            }
            // Four panes.
            Texture::DoorTop => matches!(x, 4..=6 | 9..=11) && matches!(y, 4..=6 | 9..=11),
            _ => false,
        }
    }

    /// The part of a door at a pixel of its picture.
    fn door_part(self, x: u32, y: u32) -> Option<(Texture, u32, u32)> {
        let x = x.checked_sub(4).filter(|x| *x < 8)? * 2;
        Some(if y < 8 { (Texture::DoorTop, x, y * 2) } else { (Texture::DoorBottom, x, (y - 8) * 2) })
    }
}

/// Stone with lumps of something else in it.
fn ore(lump: [u8; 3], seed: u32, x: u32, y: u32) -> ([u8; 3], f32) {
    // Each quarter has a lump of its own, shifted a little so they don't line up.
    let (column, row) = (x / 8, y / 8);
    let shift = |n: u32| (noise(seed + n, column, row) * 2.99) as f32;
    let (dx, dy) = ((x % 8) as f32 - 2.5 - shift(20), (y % 8) as f32 - 2.5 - shift(40));
    if dx.abs() + dy.abs() * 1.3 < 2.2 + noise(seed, x, y) * 0.9 {
        (lump, noise(seed + 60, x, y))
    } else {
        (STONE, noise(1, (x + y * 5) / 3 % SIZE, y))
    }
}

/// The RGBA pixels of every texture in `ALL`, one after another.
pub fn pixels() -> Vec<u8> {
    let mut pixels = Vec::with_capacity(ALL.len() * (SIZE * SIZE * 4) as usize);
    for texture in ALL {
        for y in 0..SIZE {
            for x in 0..SIZE {
                let [r, g, b] = texture.pixel(x, y);
                pixels.extend_from_slice(&[r, g, b, if texture.is_clear(x, y) { 0 } else { 255 }]);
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
