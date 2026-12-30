//! Tunnels and caverns under the ground.
//!
//! Two noise fields are each zero along winding surfaces. Where both are close to zero at
//! once, those surfaces cross, which happens along long winding lines: the tunnels.

use glam::{IVec3, Vec3};

use crate::terrain::{gradient_noise_3d, smoothstep};

/// Noise is computed on a grid this coarse and blended in between, which is much faster.
/// Must divide the chunk size, so that neighbouring chunks use the same grid.
const GRID: i32 = 4;
/// Size of the noise's features. Smaller vertically, so tunnels are mostly level.
const SCALE: Vec3 = Vec3::new(45.0, 30.0, 45.0);
/// How far from zero the noise may be, in narrow tunnels and in caverns.
const TUNNEL: f32 = 0.07;
const CAVERN: f32 = 0.17;
/// The lowest blocks stay solid.
const FLOOR: i32 = 4;
/// Tunnels get narrower this close to the surface, so there aren't too many entrances.
const ENTRANCE_DEPTH: i32 = 6;
/// No entrances this close to the start.
const CLEARING: i32 = 10;

/// The caves in a box of the world.
pub struct Caves {
    /// First grid point, and the number of grid points on each axis.
    first: IVec3,
    size: IVec3,
    /// The two tunnel fields and the cavern field at every grid point.
    samples: Vec<Vec3>,
}

impl Caves {
    /// `min` and `max` are the first and last block positions, inclusive.
    pub fn new(seed: u32, min: IVec3, max: IVec3) -> Self {
        let first = min.div_euclid(IVec3::splat(GRID));
        let size = max.div_euclid(IVec3::splat(GRID)) - first + 2;
        let mut samples = Vec::with_capacity(size.element_product() as usize);
        for y in 0..size.y {
            for z in 0..size.z {
                for x in 0..size.x {
                    let pos = ((first + IVec3::new(x, y, z)) * GRID).as_vec3();
                    samples.push(Vec3::new(
                        gradient_noise_3d(seed ^ 0xCA7E_0001, pos / SCALE),
                        gradient_noise_3d(seed ^ 0xCA7E_0002, pos / SCALE),
                        gradient_noise_3d(seed ^ 0xCA7E_0003, pos / 70.0),
                    ));
                }
            }
        }
        Self { first, size, samples }
    }

    /// Whether there is a cave at a position inside the box. `surface` is the height of the
    /// highest block of the land there.
    pub fn is_open(&self, pos: IVec3, surface: i32) -> bool {
        let depth = surface - pos.y;
        let near_start = pos.x.abs().max(pos.z.abs()) <= CLEARING;
        if pos.y < FLOOR || (near_start && depth < ENTRANCE_DEPTH) {
            return false;
        }
        let fields = self.blend(pos);
        let mut width = TUNNEL + (CAVERN - TUNNEL) * smoothstep(0.05, 0.4, fields.z);
        if depth < ENTRANCE_DEPTH {
            width *= 0.6;
        }
        fields.truncate().length_squared() < width * width
    }

    /// The fields at a position, blended from the eight grid points around it.
    fn blend(&self, pos: IVec3) -> Vec3 {
        let cell = pos.div_euclid(IVec3::splat(GRID)) - self.first;
        let within = pos.rem_euclid(IVec3::splat(GRID)).as_vec3() / GRID as f32;
        let sample = |x: i32, y: i32, z: i32| {
            let point = cell + IVec3::new(x, y, z);
            self.samples[(point.x + self.size.x * (point.z + self.size.z * point.y)) as usize]
        };
        let row = |y, z| sample(0, y, z).lerp(sample(1, y, z), within.x);
        let layer = |y| row(y, 0).lerp(row(y, 1), within.z);
        layer(0).lerp(layer(1), within.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_block_agrees_with_the_box_around_it() {
        let (min, max) = (IVec3::new(-16, 0, -32), IVec3::new(-1, 80, -17));
        let caves = Caves::new(3, min, max);
        for y in (0..=80).step_by(3) {
            for x in -16..0 {
                for z in (-32..-16).step_by(5) {
                    let pos = IVec3::new(x, y, z);
                    assert_eq!(caves.is_open(pos, 80), Caves::new(3, pos, pos).is_open(pos, 80));
                }
            }
        }
    }

    #[test]
    fn some_of_the_underground_is_hollow() {
        for seed in 0..4 {
            let caves = Caves::new(seed, IVec3::new(100, 0, 100), IVec3::new(227, 60, 227));
            let (mut open, mut total) = (0, 0);
            for x in (100..228).step_by(2) {
                for z in (100..228).step_by(2) {
                    for y in FLOOR..=54 {
                        total += 1;
                        open += caves.is_open(IVec3::new(x, y, z), 60) as u32;
                    }
                }
            }
            let share = open as f32 / total as f32;
            assert!((0.01..0.15).contains(&share), "seed {seed}: {share}");
        }
    }
}
