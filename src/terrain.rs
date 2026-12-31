//! Decides the shape of the land. Everything here depends only on the seed and the world
//! position, so chunks can be generated in any order and still line up.

use glam::{IVec2, IVec3, Vec2, Vec3};

use crate::chunk::{Block, HEIGHT};

/// Average ground height.
const BASE_HEIGHT: f32 = 64.0;
/// How far the ground strays from the average in the flattest and the most rugged areas.
const PLAINS_RELIEF: f32 = 8.0;
const MOUNTAIN_RELIEF: f32 = 70.0;
/// The height of the highest water. Lower land is a lake.
pub const WATER_LEVEL: usize = 58;
/// Mountains are bare stone from about this height up.
const TREELESS_HEIGHT: f32 = 82.0;

pub struct Terrain {
    seed: u32,
}

/// What one column of the world is made of.
pub struct Column {
    /// The y of the highest solid block.
    pub top: usize,
    bare_stone: bool,
}

impl Terrain {
    pub fn new(seed: u32) -> Self {
        Self { seed }
    }

    pub fn seed(&self) -> u32 {
        self.seed
    }

    pub fn column(&self, x: i32, z: i32) -> Column {
        let pos = Vec2::new(x as f32, z as f32);
        // Each use of noise gets its own seed so the patterns are unrelated.
        let shape = fractal_noise(self.seed, pos / 90.0, 5);
        let ruggedness = smoothstep(-0.15, 0.35, fractal_noise(self.seed ^ 0xA5A5_0001, pos / 160.0, 2));
        let relief = PLAINS_RELIEF + (MOUNTAIN_RELIEF - PLAINS_RELIEF) * ruggedness;
        let height = (BASE_HEIGHT + shape * relief).clamp(1.0, (HEIGHT - 1) as f32);

        // Wobble the grass line so it isn't a perfectly level contour.
        let wobble = 5.0 * fractal_noise(self.seed ^ 0xA5A5_0002, pos / 12.0, 2);
        Column { top: height as usize, bare_stone: height > TREELESS_HEIGHT + wobble }
    }
}

impl Column {
    /// The block at height `y` in this column.
    pub fn block(&self, y: usize) -> Block {
        match self.top.checked_sub(y) {
            None if y <= WATER_LEVEL => Block::Water,
            None => Block::Air,
            Some(_) if self.bare_stone => Block::Stone,
            Some(0) if self.top < WATER_LEVEL => Block::Dirt, // the bottom of a lake
            Some(0) => Block::Grass,
            Some(1..=3) => Block::Dirt,
            Some(_) => Block::Stone,
        }
    }
}

/// Several layers of noise, each twice as fine and half as strong as the one before:
/// large shapes with small detail on top. Stays within -1..1.
pub fn fractal_noise(seed: u32, pos: Vec2, octaves: u32) -> f32 {
    let (mut sum, mut total, mut strength, mut scale) = (0.0, 0.0, 1.0, 1.0);
    for octave in 0..octaves {
        sum += strength * gradient_noise(seed.wrapping_add(octave), pos * scale);
        total += strength;
        strength *= 0.5;
        scale *= 2.0;
    }
    sum / total
}

/// 2D Perlin noise: every whole-numbered grid point gets a random slope, and positions in
/// between blend the slopes of the four points around them. Stays within -1..1.
fn gradient_noise(seed: u32, pos: Vec2) -> f32 {
    let cell = pos.floor();
    let within = pos - cell;
    let cell = cell.as_ivec2();
    let corner = |dx: i32, dz: i32| {
        let offset = IVec2::new(dx, dz);
        let angle = hash(seed, cell + offset) as f32 / u32::MAX as f32 * std::f32::consts::TAU;
        Vec2::from_angle(angle).dot(within - offset.as_vec2())
    };
    // Perlin's fade curve: flat at both ends, so there are no creases along grid lines.
    let fade = within * within * within * (within * (within * 6.0 - 15.0) + 10.0);
    let near = lerp(corner(0, 0), corner(1, 0), fade.x);
    let far = lerp(corner(0, 1), corner(1, 1), fade.x);
    lerp(near, far, fade.y) * std::f32::consts::SQRT_2
}

/// The same in three dimensions.
pub fn gradient_noise_3d(seed: u32, pos: Vec3) -> f32 {
    let cell = pos.floor();
    let within = pos - cell;
    let cell = cell.as_ivec3();
    let corner = |dx: i32, dy: i32, dz: i32| {
        let offset = IVec3::new(dx, dy, dz);
        let point = cell + offset;
        let random = hash(hash(seed, point.truncate()), IVec2::new(point.z, 0));
        // One of the twelve directions from the middle of a cube to its edges.
        let sign = |bit: u32| if random >> bit & 1 == 0 { 1.0 } else { -1.0 };
        let (a, b) = (sign(8), sign(9));
        let slope = match random >> 16 & 0xff {
            0..85 => Vec3::new(a, b, 0.0),
            85..170 => Vec3::new(a, 0.0, b),
            _ => Vec3::new(0.0, a, b),
        };
        slope.dot(within - offset.as_vec3())
    };
    let fade = within * within * within * (within * (within * 6.0 - 15.0) + 10.0);
    let row = |y, z| lerp(corner(0, y, z), corner(1, y, z), fade.x);
    let layer = |z| lerp(row(0, z), row(1, z), fade.y);
    lerp(layer(0), layer(1), fade.z)
}

/// Scrambles a grid position into an evenly spread random-looking number.
pub fn hash(seed: u32, pos: IVec2) -> u32 {
    let mut h = seed;
    for value in [pos.x as u32, pos.y as u32] {
        h = (h ^ value).wrapping_mul(0x9E37_79B1);
        h = (h ^ (h >> 15)).wrapping_mul(0x85EB_CA77);
        h ^= h >> 13;
    }
    h
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// 0 below `low`, 1 above `high`, and a smooth ramp in between.
pub fn smoothstep(low: f32, high: f32, value: f32) -> f32 {
    let t = ((value - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_smooth_and_in_range() {
        const STEP: f32 = 1.0 / 16.0;
        let (mut low, mut high) = (0f32, 0f32);
        // Steps of 1/16 cross many grid lines, on both sides of zero.
        for i in -200..200 {
            for j in -200..200 {
                let pos = Vec2::new(i as f32, j as f32) * STEP;
                let here = gradient_noise(7, pos);
                assert!((-1.0..=1.0).contains(&here));
                let next = gradient_noise(7, pos + Vec2::new(STEP, 0.0));
                assert!((here - next).abs() < 0.25, "jump at {pos}");
                low = low.min(here);
                high = high.max(here);
            }
        }
        assert!(low < -0.5 && high > 0.5, "too flat: {low}..{high}");
    }

    #[test]
    fn land_has_plains_and_mountains_for_any_seed() {
        for seed in 0..5 {
            let terrain = Terrain::new(seed);
            let mut tops = Vec::new();
            for x in (-1000..1000).step_by(20) {
                for z in (-1000..1000).step_by(20) {
                    tops.push(terrain.column(x, z).top);
                }
            }
            let (low, high) = (*tops.iter().min().unwrap(), *tops.iter().max().unwrap());
            // Clear of both limits, so nothing is cut off flat.
            assert!(low > 1 && high < HEIGHT - 1, "seed {seed}: {low}..{high}");
            assert!(high > 84, "seed {seed} has no mountains, highest is {high}");
            let level = tops.iter().filter(|top| top.abs_diff(BASE_HEIGHT as usize) <= 8).count();
            assert!(level > tops.len() / 3, "seed {seed} has little flat land");
        }
    }
}
