

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Block {
    Air, 
    Stone, 
    Dirt, 
    Grass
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

    /// Placeholder terrain: gentle hills of stone, topped with dirt and grass.
    /// Heights depend only on world position, so neighbouring chunks line up.
    pub fn hills((cx, cz): (i32, i32)) -> Self {
        let mut chunk = Self::new();
        for z in 0..DEPTH {
            for x in 0..WIDTH {
                let wx = (cx * WIDTH as i32 + x as i32) as f32;
                let wz = (cz * DEPTH as i32 + z as i32) as f32;
                // Broad hills (up to +-10 blocks) plus smaller bumps (up to +-3).
                let hills = 5.0 * ((wx * 0.05).sin() + (wz * 0.04).cos());
                let bumps = 1.5 * ((wx * 0.17 + wz * 0.11).sin() + (wz * 0.19 - wx * 0.07).cos());
                let top = (20.0 + hills + bumps) as usize;
                for y in 0..=top {
                    let block = match top - y {
                        0 => Block::Grass,
                        1..=3 => Block::Dirt,
                        _ => Block::Stone,
                    };
                    chunk.set(x, y, z, block);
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
