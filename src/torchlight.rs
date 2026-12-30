//! The light of torches, which spreads through open space from block to block. It goes around
//! corners, but not through walls.

use std::collections::VecDeque;

use glam::{IVec3, Vec3};

use crate::{
    chunk::{Chunk, DEPTH, HEIGHT, WIDTH},
    world::{ChunkPos, World},
};

/// The light level of a torch. It drops by one with every block, so this is also how far it
/// reaches. Must be less than a chunk's size, because only neighbouring chunks are searched.
pub const LEVEL: i32 = 14;
/// Three chunks across: the one being lit and its neighbours.
const SIZE: IVec3 = IVec3::new(3 * WIDTH as i32, HEIGHT as i32, 3 * DEPTH as i32);
/// Marks a block light can't enter.
const BLOCKED: u8 = u8::MAX;

/// The torch light in and right next to one chunk.
pub struct TorchLight {
    /// The level at every position, or empty if there are no torches nearby.
    levels: Vec<u8>,
    /// The height `levels` starts at. It covers no more than the torches can reach.
    bottom: i32,
}

impl TorchLight {
    /// The neighbouring chunks should be loaded; without them, their torches are missing.
    pub fn new(world: &World, (cx, cz): ChunkPos, chunk: &Chunk) -> Self {
        let (width, depth) = (WIDTH as i32, DEPTH as i32);
        let chunks: Vec<_> = (0..9)
            .map(|i| match i {
                4 => Some(chunk),
                _ => world.chunk((cx + i % 3 - 1, cz + i / 3 - 1)),
            })
            .collect();
        // Positions here count from the corner of the first neighbour.
        let torches: Vec<_> = (0..9)
            .flat_map(|i| {
                let corner = IVec3::new(i % 3 * width, 0, i / 3 * depth);
                chunks[i as usize].into_iter().flat_map(|chunk| chunk.torches()).map(move |pos| corner + *pos)
            })
            .collect();
        let Some(lowest) = torches.iter().map(|pos| pos.y).min() else {
            return Self { levels: Vec::new(), bottom: 0 };
        };
        let highest = torches.iter().map(|pos| pos.y).max().unwrap_or(lowest);
        let bottom = (lowest - LEVEL).max(0);
        let top = (highest + LEVEL).min(SIZE.y - 1);

        let mut light = Self { levels: vec![0; (SIZE.x * SIZE.z * (top - bottom + 1)) as usize], bottom };
        let mut queue = VecDeque::new();
        for pos in torches {
            if let Some(i) = light.index(pos) {
                light.levels[i] = LEVEL as u8;
                queue.push_back((pos, LEVEL as u8));
            }
        }
        // Everything is reached in order of brightness, so the first visit is the brightest.
        while let Some((pos, level)) = queue.pop_front() {
            for step in [IVec3::X, IVec3::Y, IVec3::Z, -IVec3::X, -IVec3::Y, -IVec3::Z] {
                let next = pos + step;
                let Some(i) = light.index(next).filter(|i| light.levels[*i] == 0) else { continue };
                let block = chunks[(next.x / width + next.z / depth * 3) as usize]
                    .and_then(|chunk| chunk.try_get(next.x % width, next.y, next.z % depth));
                if block.is_none_or(|block| block.blocks_light()) {
                    light.levels[i] = BLOCKED;
                } else {
                    light.levels[i] = level - 1;
                    if level > 2 {
                        queue.push_back((next, level - 1));
                    }
                }
            }
        }
        light
    }

    fn index(&self, pos: IVec3) -> Option<usize> {
        let pos = pos - IVec3::Y * self.bottom;
        let is_inside = pos.cmpge(IVec3::ZERO).all() && pos.x < SIZE.x && pos.z < SIZE.z;
        let i = pos.x + SIZE.x * (pos.z + SIZE.z * pos.y);
        (is_inside && (i as usize) < self.levels.len()).then_some(i as usize)
    }

    /// The level at a position in the chunk or next to it, or `None` in a wall.
    fn level(&self, pos: IVec3) -> Option<u8> {
        let level = self.index(pos + IVec3::new(WIDTH as i32, 0, DEPTH as i32)).map_or(0, |i| self.levels[i]);
        (level != BLOCKED).then_some(level)
    }

    /// The light from 0 to 1 at one corner of a face. `open` is the position the face looks at
    /// and `corner` points from the middle of the face to the corner. Averages the up to four
    /// open positions that meet there, which makes the light smooth.
    pub fn at_corner(&self, open: IVec3, corner: Vec3) -> f32 {
        if self.levels.is_empty() {
            return 0.0;
        }
        let mut sides = [IVec3::X, IVec3::Y, IVec3::Z]
            .into_iter()
            .enumerate()
            .filter(|(axis, _)| corner[*axis] != 0.0)
            .map(|(axis, side)| side * corner[axis].signum() as i32);
        let (a, b) = (sides.next().unwrap_or(IVec3::ZERO), sides.next().unwrap_or(IVec3::ZERO));
        let (side_a, side_b) = (self.level(open + a), self.level(open + b));
        // Between two walls, the position behind them doesn't matter.
        let beyond = side_a.or(side_b).and_then(|_| self.level(open + a + b));
        let levels = [self.level(open), side_a, side_b, beyond];
        let (sum, count) =
            levels.iter().flatten().fold((0, 0), |(sum, count), level| (sum + *level as i32, count + 1));
        sum as f32 / (count.max(1) * LEVEL) as f32
    }
}

/// Roughly the light at any position, from 0 to 1. Ignores walls.
pub fn torch_light_near(world: &World, pos: IVec3) -> f32 {
    world.nearest_torch(pos).map_or(0.0, |distance| (1.0 - distance as f32 / LEVEL as f32).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::{Block, Facing};

    fn light_at(world: &World, pos: ChunkPos, at: IVec3) -> Option<u8> {
        TorchLight::new(world, pos, world.chunk(pos).unwrap()).level(at)
    }

    #[test]
    fn fades_with_distance_and_across_chunk_borders() {
        let mut world = World::empty();
        world.set(IVec3::new(-2, 50, 5), Block::Torch(Facing::Up));
        assert_eq!(light_at(&world, (-1, 0), IVec3::new(14, 50, 5)), Some(14));
        assert_eq!(light_at(&world, (0, 0), IVec3::new(0, 50, 5)), Some(12));
        assert_eq!(light_at(&world, (0, 0), IVec3::new(3, 53, 6)), Some(5));
        assert_eq!(light_at(&world, (0, 0), IVec3::new(12, 50, 5)), Some(0));
        assert_eq!(light_at(&world, (0, 0), IVec3::new(0, 90, 5)), Some(0));
        // Both chunks agree where they meet.
        assert_eq!(light_at(&world, (-1, 0), IVec3::new(16, 50, 5)), Some(12));
    }

    #[test]
    fn goes_around_walls_but_not_through_them() {
        let mut world = World::empty();
        world.set(IVec3::new(5, 50, 5), Block::Torch(Facing::Up));
        // A wall that can only be passed at z = 7 or beyond, or over the top.
        for y in 40..=60 {
            for z in -10..7 {
                world.set(IVec3::new(7, y, z), Block::Stone);
            }
        }
        assert_eq!(light_at(&world, (0, 0), IVec3::new(6, 50, 5)), Some(13));
        assert_eq!(light_at(&world, (0, 0), IVec3::new(7, 50, 5)), None);
        assert_eq!(light_at(&world, (0, 0), IVec3::new(8, 50, 5)), Some(7)); // 3 + 2 + 2 steps
    }

    #[test]
    fn corners_blend_the_open_positions_around_them() {
        let mut world = World::empty();
        world.set(IVec3::new(5, 50, 5), Block::Torch(Facing::Up));
        let light = TorchLight::new(&world, (0, 0), world.chunk((0, 0)).unwrap());
        let corner = light.at_corner(IVec3::new(5, 50, 5), Vec3::new(0.5, 0.0, 0.5));
        assert_eq!(corner, (14 + 13 + 13 + 12) as f32 / (4 * LEVEL) as f32);
        // The same corner seen from a neighbouring face, so there is no visible edge.
        assert_eq!(corner, light.at_corner(IVec3::new(6, 50, 6), Vec3::new(-0.5, 0.0, -0.5)));
    }
}
