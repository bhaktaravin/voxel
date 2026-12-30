use glam::{IVec2, IVec3};

use crate::{terrain::Terrain, trees};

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
}

impl Chunk {
    pub fn new() -> Self {
        Self {
            blocks: vec![Block::Air; WIDTH * HEIGHT * DEPTH],
        }
    }

    /// Fills the chunk at chunk position (`cx`, `cz`) with terrain and trees.
    pub fn generate(terrain: &Terrain, (cx, cz): (i32, i32)) -> Self {
        let mut chunk = Self::new();
        for z in 0..DEPTH {
            for x in 0..WIDTH {
                let column = terrain.column(cx * WIDTH as i32 + x as i32, cz * DEPTH as i32 + z as i32);
                for y in 0..=column.top {
                    chunk.set(x, y, z, column.block(y));
                }
            }
        }

        let origin = IVec3::new(cx * WIDTH as i32, 0, cz * DEPTH as i32);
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
