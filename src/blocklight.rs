//! The light of torches and crystals, which spreads through open space from block to block. It
//! goes around corners, but not through walls.

use std::collections::VecDeque;

use glam::{IVec3, Vec3};

use crate::{
    chunk::{Block, Chunk, DEPTH, HEIGHT, WIDTH},
    world::{ChunkPos, World},
};

/// Kinds of light, which differ in colour. Each spreads on its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Light {
    Torch,
    Crystal,
}

impl Light {
    pub const ALL: [Light; 2] = [Light::Torch, Light::Crystal];

    /// The level where it comes from. It drops by one with every block, so this is also how
    /// far it reaches. Must be less than a chunk's size, because only neighbouring chunks are
    /// searched.
    pub const fn level(self) -> i32 {
        match self {
            Light::Torch => 14,
            Light::Crystal => 10,
        }
    }
}

/// How much of each kind of light there is, from 0 to 1, in the order of `Light::ALL`.
pub type Glow = [f32; Light::ALL.len()];

/// Three chunks across: the one being lit and its neighbours.
const SIZE: IVec3 = IVec3::new(3 * WIDTH as i32, HEIGHT as i32, 3 * DEPTH as i32);
/// Marks a block light can't enter.
const BLOCKED: u8 = u8::MAX;
const STEPS: [IVec3; 6] = [IVec3::X, IVec3::Y, IVec3::Z, IVec3::NEG_X, IVec3::NEG_Y, IVec3::NEG_Z];

/// A chunk and its neighbours. Positions count from the corner of the first neighbour.
struct Surroundings<'a>([Option<&'a Chunk>; 9]);

impl Surroundings<'_> {
    fn get(&self, pos: IVec3) -> Option<Block> {
        let (width, depth) = (WIDTH as i32, DEPTH as i32);
        if pos.x < 0 || pos.z < 0 || pos.x >= SIZE.x || pos.z >= SIZE.z {
            return None;
        }
        self.0[(pos.x / width + pos.z / depth * 3) as usize]?.try_get(pos.x % width, pos.y, pos.z % depth)
    }

    fn lets_light_in(&self, pos: IVec3) -> bool {
        self.get(pos).is_some_and(|block| !block.blocks_light())
    }

    /// The lights that can reach the chunk in the middle. Most crystals are buried in stone,
    /// so leaving those out saves a lot of work.
    fn lights(&self) -> Vec<(IVec3, Light)> {
        let (first, last) = (IVec3::new(WIDTH as i32, 0, DEPTH as i32) - 1, IVec3::new(2 * WIDTH as i32, 0, 2 * DEPTH as i32));
        (0..9)
            .flat_map(|i| {
                let corner = IVec3::new(i % 3 * WIDTH as i32, 0, i / 3 * DEPTH as i32);
                self.0[i as usize].into_iter().flat_map(|chunk| chunk.lights()).map(move |(pos, kind)| (corner + pos, kind))
            })
            .filter(|(pos, kind)| {
                let outside = (first - *pos).max(*pos - last).max(IVec3::ZERO);
                outside.x + outside.z < kind.level() && STEPS.iter().any(|step| self.lets_light_in(*pos + *step))
            })
            .collect()
    }
}

/// The light of torches and crystals in and right next to one chunk.
pub struct BlockLight([Spread; Light::ALL.len()]);

impl BlockLight {
    /// The neighbouring chunks should be loaded; without them, their lights are missing.
    pub fn new(world: &World, (cx, cz): ChunkPos, chunk: &Chunk) -> Self {
        let chunks = std::array::from_fn(|i| match i as i32 {
            4 => Some(chunk),
            i => world.chunk((cx + i % 3 - 1, cz + i / 3 - 1)),
        });
        let surroundings = Surroundings(chunks);
        let lights = surroundings.lights();
        Self(Light::ALL.map(|kind| {
            let sources: Vec<_> = lights.iter().filter(|light| light.1 == kind).map(|light| light.0).collect();
            Spread::new(&surroundings, &sources, kind.level())
        }))
    }

    /// The light at one corner of a face. `open` is the position the face looks at and
    /// `corner` points from the middle of the face to the corner.
    pub fn at_corner(&self, open: IVec3, corner: Vec3) -> Glow {
        self.0.each_ref().map(|spread| spread.at_corner(open, corner))
    }
}

/// How far one kind of light has spread.
struct Spread {
    /// The level at every position, or empty if there are no lights nearby.
    levels: Vec<u8>,
    /// The height `levels` starts at. It covers no more than the lights can reach.
    bottom: i32,
    /// The level right at a light.
    highest_level: i32,
}

impl Spread {
    fn new(surroundings: &Surroundings, sources: &[IVec3], highest_level: i32) -> Self {
        let heights = || sources.iter().map(|pos| pos.y);
        let (Some(lowest), Some(highest)) = (heights().min(), heights().max()) else {
            return Self { levels: Vec::new(), bottom: 0, highest_level };
        };
        let bottom = (lowest - highest_level).max(0);
        let top = (highest + highest_level).min(SIZE.y - 1);

        let levels = vec![0; (SIZE.x * SIZE.z * (top - bottom + 1)) as usize];
        let mut light = Self { levels, bottom, highest_level };
        let mut queue = VecDeque::new();
        for pos in sources {
            if let Some(i) = light.index(*pos) {
                let is_open = surroundings.lets_light_in(*pos);
                light.levels[i] = if is_open { highest_level as u8 } else { BLOCKED };
                queue.push_back((*pos, highest_level as u8));
            }
        }
        // Everything is reached in order of brightness, so the first visit is the brightest.
        while let Some((pos, level)) = queue.pop_front() {
            for step in STEPS {
                let next = pos + step;
                let Some(i) = light.index(next).filter(|i| light.levels[*i] == 0) else { continue };
                if !surroundings.lets_light_in(next) {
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

    /// Averages the up to four open positions that meet at a corner, which makes the light
    /// smooth.
    fn at_corner(&self, open: IVec3, corner: Vec3) -> f32 {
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
        sum as f32 / (count.max(1) * self.highest_level) as f32
    }
}

/// Roughly the light at any position. Ignores walls.
pub fn light_near(world: &World, pos: IVec3) -> Glow {
    let mut glow = Glow::default();
    for (light, kind) in world.lights_around(pos) {
        let distance = (light - pos).abs().element_sum();
        let strength = &mut glow[kind as usize];
        *strength = strength.max(1.0 - distance as f32 / kind.level() as f32);
    }
    glow
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::Facing;

    fn light_at(world: &World, pos: ChunkPos, at: IVec3) -> Option<u8> {
        BlockLight::new(world, pos, world.chunk(pos).unwrap()).0[Light::Torch as usize].level(at)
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
        let light = BlockLight::new(&world, (0, 0), world.chunk((0, 0)).unwrap());
        let [corner, crystal] = light.at_corner(IVec3::new(5, 50, 5), Vec3::new(0.5, 0.0, 0.5));
        assert_eq!(crystal, 0.0);
        assert_eq!(corner, (14 + 13 + 13 + 12) as f32 / (4 * 14) as f32);
        // The same corner seen from a neighbouring face, so there is no visible edge.
        assert_eq!(corner, light.at_corner(IVec3::new(6, 50, 6), Vec3::new(-0.5, 0.0, -0.5))[0]);
    }

    #[test]
    fn crystals_shine_out_of_the_wall_they_are_in() {
        let mut world = World::empty();
        let crystal = IVec3::new(5, 50, 5);
        world.set(crystal, Block::Crystal);
        let level = |world: &World, x| {
            BlockLight::new(world, (0, 0), world.chunk((0, 0)).unwrap()).0[Light::Crystal as usize]
                .level(IVec3::new(x, 50, 5))
        };
        assert_eq!([4, 5, 6, 10].map(|x| level(&world, x)), [Some(9), None, Some(9), Some(5)]);
        assert_eq!(light_near(&world, IVec3::new(10, 50, 5)), [0.0, 0.5]);
        // Buried but for one side.
        for step in &STEPS[1..] {
            world.set(crystal + *step, Block::Stone);
        }
        assert_eq!([4, 6, 10].map(|x| level(&world, x)), [None, Some(9), Some(5)]);
        world.set(crystal + IVec3::X, Block::Stone);
        assert_eq!(level(&world, 7), Some(0));
    }
}
