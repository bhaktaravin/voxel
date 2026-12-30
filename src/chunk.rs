use glam::{IVec2, IVec3};

use crate::{caves::Caves, terrain::Terrain, trees};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Block {
    Air, 
    Stone, 
    Dirt, 
    Grass,
    Wood,
    Leaves,
}


pub const WIDTH: usize = 16; 
pub const HEIGHT: usize =256; 
pub const DEPTH: usize = 16;

pub struct Chunk {
    blocks: Vec<Block>,
    /// For every column, one above the highest block that keeps daylight out.
    heights: Vec<u16>,
}

impl Block {
    pub fn blocks_daylight(self) -> bool {
        !matches!(self, Block::Air | Block::Leaves)
    }
}

impl Chunk {
    pub fn new() -> Self {
        Self {
            blocks: vec![Block::Air; WIDTH * HEIGHT * DEPTH],
            heights: vec![0; WIDTH * DEPTH],
        }
    }

    /// Fills the chunk at chunk position (`cx`, `cz`) with terrain, caves and trees.
    pub fn generate(terrain: &Terrain, (cx, cz): (i32, i32)) -> Self {
        let mut chunk = Self::new();
        let origin = IVec3::new(cx * WIDTH as i32, 0, cz * DEPTH as i32);
        let positions = || (0..DEPTH).flat_map(|z| (0..WIDTH).map(move |x| (x, z)));
        let columns: Vec<_> =
            positions().map(|(x, z)| terrain.column(origin.x + x as i32, origin.z + z as i32)).collect();
        let highest = columns.iter().map(|column| column.top).max().unwrap_or(0) as i32;
        let last = origin + IVec3::new(WIDTH as i32 - 1, highest, DEPTH as i32 - 1);
        let caves = Caves::new(terrain.seed(), origin, last);
        for ((x, z), column) in positions().zip(&columns) {
            for y in 0..=column.top {
                let pos = origin + IVec3::new(x as i32, y as i32, z as i32);
                if !caves.is_open(pos, column.top as i32) {
                    chunk.set(x, y, z, column.block(y));
                }
            }
        }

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
        self.blocks[Self::index(x, y, z)] = block;
        let height = self.height(x, z) as usize;
        if block.blocks_daylight() {
            self.heights[x + z * WIDTH] = height.max(y + 1) as u16;
        } else if y + 1 == height {
            let below = (0..y).rev().find(|y| self.get(x, *y, z).blocks_daylight());
            self.heights[x + z * WIDTH] = below.map_or(0, |y| y as u16 + 1);
        }
    }

    /// One above the highest block in a column that keeps daylight out, or 0.
    pub fn height(&self, x: usize, z: usize) -> u16 {
        self.heights[x + z * WIDTH]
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
        ] {
            chunk.set(1, y, 2, block);
            assert_eq!(chunk.height(1, 2), height, "after {block:?} at {y}");
        }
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
