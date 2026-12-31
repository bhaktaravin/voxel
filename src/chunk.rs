use glam::{IVec2, IVec3, Vec3};

use crate::{
    blocklight::Light,
    caves::Caves,
    door::Door,
    ores,
    terrain::{Terrain, WATER_LEVEL},
    trees,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Block {
    Air, 
    Stone, 
    Dirt, 
    Grass,
    Wood,
    Leaves,
    Torch(Facing),
    Coal,
    Iron,
    Gold,
    Crystal,
    Water,
    Sapling,
    Glass,
    /// Half of one.
    Door(Door),
}

/// Which way a torch points, away from the block that holds it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Facing {
    Up,
    East,
    West,
    South,
    North,
}

impl Facing {
    pub const ALL: [Facing; 5] = [Facing::Up, Facing::East, Facing::West, Facing::South, Facing::North];

    pub fn direction(self) -> IVec3 {
        match self {
            Facing::Up => IVec3::Y,
            Facing::East => IVec3::X,
            Facing::West => -IVec3::X,
            Facing::South => IVec3::Z,
            Facing::North => -IVec3::Z,
        }
    }

    /// `None` for straight down, because torches don't hang from ceilings.
    pub fn from_direction(direction: IVec3) -> Option<Self> {
        Self::ALL.into_iter().find(|facing| facing.direction() == direction)
    }
}


pub const WIDTH: usize = 16; 
pub const HEIGHT: usize =256; 
pub const DEPTH: usize = 16;

pub struct Chunk {
    blocks: Vec<Block>,
    /// For every column, one above the highest block that keeps daylight out.
    heights: Vec<u16>,
    /// The same for blocks that keep rain out.
    covers: Vec<u16>,
    /// Where the blocks that give off light are, within the chunk.
    lights: Vec<IVec3>,
}

impl Block {
    /// Whether light can't pass.
    pub fn blocks_light(self) -> bool {
        !matches!(
            self,
            Block::Air | Block::Leaves | Block::Torch(_) | Block::Water | Block::Sapling | Block::Glass | Block::Door(_)
        )
    }

    /// Whether rain and snow can't pass.
    pub fn blocks_rain(self) -> bool {
        !matches!(self, Block::Air | Block::Torch(_) | Block::Sapling)
    }

    /// Whether the sides of its neighbours can't be seen through it.
    pub fn is_opaque(self) -> bool {
        self.is_solid() && self != Block::Glass
    }

    /// The part of its space that nobody can walk through, as two opposite corners.
    pub fn body(self) -> Option<(Vec3, Vec3)> {
        match self {
            Block::Door(door) => Some(door.bounds()),
            block => block.is_solid().then_some((Vec3::ZERO, Vec3::ONE)),
        }
    }

    /// Whether it fills its whole space, so you can stand on it and put things on it.
    pub fn is_solid(self) -> bool {
        !matches!(self, Block::Air | Block::Torch(_) | Block::Water | Block::Sapling | Block::Door(_))
    }

    /// Whether other blocks can be put in its place.
    pub fn is_empty(self) -> bool {
        matches!(self, Block::Air | Block::Water)
    }

    /// What kind of light it gives off.
    pub fn light(self) -> Option<Light> {
        match self {
            Block::Torch(_) => Some(Light::Torch),
            Block::Crystal => Some(Light::Crystal),
            _ => None,
        }
    }

    /// The part of its space that can be pointed at, as two opposite corners. A little larger
    /// than the block looks if it is thin.
    pub fn outline(self) -> Option<(Vec3, Vec3)> {
        match self {
            Block::Air | Block::Water => None,
            Block::Torch(facing) => {
                let lean = facing.direction().as_vec3() * Vec3::new(1.0, 0.0, 1.0);
                let height = if facing == Facing::Up { 0.0 } else { 0.2 };
                let centre = Vec3::new(0.5, height, 0.5) - lean * 0.3;
                Some((centre - Vec3::new(0.2, 0.0, 0.2), centre + Vec3::new(0.2, 0.7, 0.2)))
            }
            Block::Door(door) => Some(door.bounds()),
            Block::Sapling => Some((Vec3::new(0.2, 0.0, 0.2), Vec3::new(0.8, 0.8, 0.8))),
            _ => Some((Vec3::ZERO, Vec3::ONE)),
        }
    }
}

impl Chunk {
    pub fn new() -> Self {
        Self {
            blocks: vec![Block::Air; WIDTH * HEIGHT * DEPTH],
            heights: vec![0; WIDTH * DEPTH],
            covers: vec![0; WIDTH * DEPTH],
            lights: Vec::new(),
        }
    }

    /// Fills the chunk at chunk position (`cx`, `cz`) with terrain, lakes, caves, ores and trees.
    pub fn generate(terrain: &Terrain, (cx, cz): (i32, i32)) -> Self {
        let mut chunk = Self::new();
        let origin = IVec3::new(cx * WIDTH as i32, 0, cz * DEPTH as i32);
        let positions = || (0..DEPTH).flat_map(|z| (0..WIDTH).map(move |x| (x, z)));
        // Including a rim of one block around the chunk.
        const RIM: usize = WIDTH + 2;
        let area: Vec<_> = (0..RIM * (DEPTH + 2))
            .map(|i| terrain.column(origin.x + (i % RIM) as i32 - 1, origin.z + (i / RIM) as i32 - 1))
            .collect();
        let columns: Vec<_> = positions().map(|(x, z)| &area[x + 1 + (z + 1) * RIM]).collect();
        // The lowest lake bottom in or next to a column, if there is one.
        let lake_near = |x: usize, z: usize| {
            let around = (0..9).map(|i| area[x + i % 3 + (z + i / 3) * RIM].top);
            around.min().filter(|top| *top < WATER_LEVEL)
        };
        let highest = columns.iter().map(|column| column.top).max().unwrap_or(0) as i32;
        let last = origin + IVec3::new(WIDTH as i32 - 1, highest, DEPTH as i32 - 1);
        let caves = Caves::new(terrain.seed(), origin, last);
        for ((x, z), column) in positions().zip(&columns) {
            let lake = lake_near(x, z);
            for y in 0..=column.top.max(WATER_LEVEL) {
                let pos = origin + IVec3::new(x as i32, y as i32, z as i32);
                // Caves stay away from lakes, or there would be water standing next to air.
                let is_shore = lake.is_some_and(|bottom| y + 3 > bottom && y <= WATER_LEVEL);
                if y > column.top || is_shore || !caves.is_open(pos, column.top as i32) {
                    chunk.set(x, y, z, column.block(y));
                }
            }
        }

        ores::add_veins(&mut chunk, terrain.seed(), origin, highest);

        let corner = IVec2::new(origin.x, origin.z);
        let opposite = corner + IVec2::new(WIDTH as i32, DEPTH as i32) - 1;
        for tree in trees::trees_in(terrain, corner, opposite) {
            for (pos, block) in tree.blocks() {
                let pos = pos - origin;
                // Parts outside this chunk are placed by the neighbour.
                let fits = match chunk.try_get(pos.x, pos.y, pos.z) {
                    Some(Block::Air) => true,
                    Some(Block::Leaves) => block == Block::Wood,
                    _ => false,
                };
                if fits {
                    chunk.set(pos.x as usize, pos.y as usize, pos.z as usize, block);
                }
            }
        }
        chunk
    }

    /// Position of a block in the flat `blocks` array: x varies fastest, then z, then y.
    fn index(x: usize, y: usize, z: usize) -> usize {
        debug_assert!(x < WIDTH && y < HEIGHT && z < DEPTH, "block ({x}, {y}, {z}) is outside the chunk");
        x + z * WIDTH + y * WIDTH * DEPTH
    }

    pub fn get(&self, x: usize, y: usize, z: usize) -> Block {
        self.blocks[Self::index(x, y, z)]
    }

    /// Like `get`, but returns `None` for positions outside the chunk.
    pub fn try_get(&self, x: i32, y: i32, z: i32) -> Option<Block> {
        let inside = |v: i32, size: usize| usize::try_from(v).ok().filter(|v| *v < size);
        Some(self.get(inside(x, WIDTH)?, inside(y, HEIGHT)?, inside(z, DEPTH)?))
    }

    pub fn set(&mut self, x: usize, y: usize, z: usize, block: Block) {
        let old = std::mem::replace(&mut self.blocks[Self::index(x, y, z)], block);
        if old.light().is_some() != block.light().is_some() {
            let pos = IVec3::new(x as i32, y as i32, z as i32);
            if block.light().is_some() {
                self.lights.push(pos);
            } else {
                self.lights.retain(|light| *light != pos);
            }
        }
        let column = x + z * WIDTH;
        self.heights[column] = self.new_height(self.heights[column], (x, y, z), Block::blocks_light);
        self.covers[column] = self.new_height(self.covers[column], (x, y, z), Block::blocks_rain);
    }

    /// One above the highest block in a column that `counts`, after a change at this position.
    /// `height` is what it was before.
    fn new_height(&self, height: u16, (x, y, z): (usize, usize, usize), counts: fn(Block) -> bool) -> u16 {
        if counts(self.get(x, y, z)) {
            height.max(y as u16 + 1)
        } else if y as u16 + 1 == height {
            (0..y).rev().find(|y| counts(self.get(x, *y, z))).map_or(0, |y| y as u16 + 1)
        } else {
            height
        }
    }

    /// The blocks in here that give off light, and what kind it is.
    pub fn lights(&self) -> impl Iterator<Item = (IVec3, Light)> {
        self.lights.iter().filter_map(|pos| {
            let block = self.get(pos.x as usize, pos.y as usize, pos.z as usize);
            Some((*pos, block.light()?))
        })
    }

    /// One above the highest block in a column that keeps daylight out, or 0.
    pub fn height(&self, x: usize, z: usize) -> u16 {
        self.heights[x + z * WIDTH]
    }

    /// One above the highest block in a column that keeps rain out, or 0.
    pub fn cover(&self, x: usize, z: usize) -> u16 {
        self.covers[x + z * WIDTH]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_changes_only_the_target_block() {
        let mut chunk = Chunk::new();
        chunk.set(1, 2, 3, Block::Stone);
        assert_eq!(chunk.get(1, 2, 3), Block::Stone);
        assert_eq!(chunk.blocks.iter().filter(|b| **b != Block::Air).count(), 1);
    }

    #[test]
    fn heights_follow_the_highest_block_that_keeps_light_out() {
        let mut chunk = Chunk::new();
        assert_eq!(chunk.height(1, 2), 0);
        for (y, block, height) in [
            (5, Block::Stone, 6),
            (3, Block::Dirt, 6),
            (9, Block::Leaves, 6),
            (8, Block::Wood, 9),
            (8, Block::Air, 6),
            (3, Block::Air, 6),
            (5, Block::Leaves, 0),
            (7, Block::Torch(Facing::Up), 0),
        ] {
            chunk.set(1, y, 2, block);
            assert_eq!(chunk.height(1, 2), height, "after {block:?} at {y}");
        }
        // Glass lets light in, but no rain.
        chunk.set(1, 20, 2, Block::Glass);
        assert_eq!((chunk.height(1, 2), chunk.cover(1, 2)), (0, 21));
        chunk.set(1, 20, 2, Block::Air);
        assert_eq!(chunk.cover(1, 2), 10);
    }

    #[test]
    fn keeps_track_of_lights() {
        let mut chunk = Chunk::new();
        chunk.set(1, 2, 3, Block::Torch(Facing::Up));
        chunk.set(4, 5, 6, Block::Torch(Facing::East));
        chunk.set(4, 5, 6, Block::Torch(Facing::West));
        assert!(chunk.lights().eq([(IVec3::new(1, 2, 3), Light::Torch), (IVec3::new(4, 5, 6), Light::Torch)]));
        chunk.set(1, 2, 3, Block::Stone);
        chunk.set(4, 5, 6, Block::Crystal);
        assert!(chunk.lights().eq([(IVec3::new(4, 5, 6), Light::Crystal)]));
    }

    #[test]
    fn every_position_has_its_own_index() {
        let mut seen = vec![false; WIDTH * HEIGHT * DEPTH];
        for y in 0..HEIGHT {
            for z in 0..DEPTH {
                for x in 0..WIDTH {
                    let i = Chunk::index(x, y, z);
                    assert!(!seen[i]);
                    seen[i] = true;
                }
            }
        }
    }
}
