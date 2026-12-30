//! How much daylight reaches places that aren't under the open sky.

use glam::IVec3;

use crate::{
    chunk::{Chunk, DEPTH, HEIGHT, WIDTH},
    world::{ChunkPos, World},
};

/// Daylight reaches this many blocks sideways into caves and buildings.
pub const REACH: usize = 7;
/// One more than that, because faces on a chunk's border look at the next block over.
const MARGIN: usize = REACH + 1;
const SIZE: usize = WIDTH + 2 * MARGIN;

/// The daylight in and right next to one chunk.
pub struct SkyLight {
    /// `lowest[d]` holds, for every column, the height of the lowest column within `d` blocks.
    lowest: Vec<Vec<u16>>,
}

impl SkyLight {
    /// The neighbouring chunks should be loaded; without them, their side stays dark.
    pub fn new(world: &World, (cx, cz): ChunkPos, chunk: &Chunk) -> Self {
        let mut heights = vec![HEIGHT as u16 + 1; SIZE * SIZE];
        for z in 0..SIZE {
            for x in 0..SIZE {
                let (x_in, z_in) = (x as i32 - MARGIN as i32, z as i32 - MARGIN as i32);
                let inside = (0..WIDTH as i32).contains(&x_in) && (0..DEPTH as i32).contains(&z_in);
                let height = if inside {
                    Some(chunk.height(x_in as usize, z_in as usize))
                } else {
                    world.height(cx * WIDTH as i32 + x_in, cz * DEPTH as i32 + z_in)
                };
                if let Some(height) = height {
                    heights[x + z * SIZE] = height;
                }
            }
        }
        let mut lowest = vec![heights];
        for _ in 0..REACH {
            let widened = widen(lowest.last().unwrap());
            lowest.push(widened);
        }
        Self { lowest }
    }

    /// The light at a position in the chunk or right next to it: 1 under the open sky, less
    /// the further away that is, and 0 beyond `REACH`.
    pub fn at(&self, x: i32, y: i32, z: i32) -> f32 {
        let column = (x + MARGIN as i32) as usize + (z + MARGIN as i32) as usize * SIZE;
        let distance = self.lowest.iter().position(|lowest| y >= lowest[column] as i32);
        distance.map_or(0.0, |distance| 1.0 - distance as f32 / (REACH + 1) as f32)
    }
}

/// The same light for any single position in the world. Slower, if used for many of them.
pub fn daylight_at(world: &World, pos: IVec3) -> f32 {
    let reach = REACH as i32;
    let mut nearest = REACH as i32 + 1;
    for z in -reach..=reach {
        for x in -reach..=reach {
            let is_open = world.height(pos.x + x, pos.z + z).is_some_and(|height| pos.y >= height as i32);
            if is_open {
                nearest = nearest.min(x.abs().max(z.abs()));
            }
        }
    }
    1.0 - nearest as f32 / (REACH + 1) as f32
}

/// Replaces every value by the smallest one among itself and its eight neighbours.
fn widen(values: &[u16]) -> Vec<u16> {
    let smallest_of_three = |values: &[u16], step: usize| -> Vec<u16> {
        (0..values.len())
            .map(|i| {
                let place = i / step % SIZE;
                let mut smallest = values[i];
                if place > 0 {
                    smallest = smallest.min(values[i - step]);
                }
                if place < SIZE - 1 {
                    smallest = smallest.min(values[i + step]);
                }
                smallest
            })
            .collect()
    };
    smallest_of_three(&smallest_of_three(values, 1), SIZE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::Block;

    #[test]
    fn light_fades_under_a_roof_and_across_chunk_borders() {
        let mut world = World::empty();
        // A roof at y = 20 over everything except the columns with x < -3.
        for x in -3..16 {
            for z in -16..16 {
                world.set(IVec3::new(x, 20, z), Block::Stone);
            }
        }
        let light = |x: i32, y: i32| {
            let pos = if x < 0 { (-1, 0) } else { (0, 0) };
            let light = SkyLight::new(&world, pos, world.chunk(pos).unwrap()).at(x.rem_euclid(16), y, 5);
            assert_eq!(light, daylight_at(&world, IVec3::new(x, y, 5)));
            light
        };
        assert_eq!(light(5, 21), 1.0);
        assert_eq!(light(-4, 10), 1.0);
        assert_eq!(light(-3, 10), 7.0 / 8.0);
        assert_eq!(light(0, 10), 4.0 / 8.0);
        assert_eq!(light(3, 10), 1.0 / 8.0);
        assert_eq!(light(4, 10), 0.0);
        // Both chunks agree on the light where they meet.
        let from_left = SkyLight::new(&world, (-1, 0), world.chunk((-1, 0)).unwrap()).at(16, 10, 5);
        assert_eq!(from_left, light(0, 10));
    }
}
