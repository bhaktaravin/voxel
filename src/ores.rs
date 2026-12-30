//! Veins of coal, iron, gold and glowing crystals in the stone.

use glam::{IVec2, IVec3, Vec3};

use crate::{
    chunk::{Block, Chunk, DEPTH, WIDTH},
    terrain::hash,
};

/// The world is divided into cubes of this size, with at most one vein in each. Must divide
/// the chunk size, so that no vein crosses into another chunk.
const CELL: i32 = 8;
/// Blocks from a vein's middle to its edge, at most. It has to fit in the cell.
const SMALLEST: f32 = 1.1;
const LARGEST: f32 = 2.2;

/// A kind of vein, found up to the height `highest` in `chance` out of 1000 cells.
struct Ore {
    block: Block,
    highest: i32,
    chance: u32,
}

const ORES: [Ore; 4] = [
    Ore { block: Block::Crystal, highest: 40, chance: 170 },
    Ore { block: Block::Gold, highest: 32, chance: 90 },
    Ore { block: Block::Iron, highest: 60, chance: 170 },
    Ore { block: Block::Coal, highest: 255, chance: 260 },
];

/// Turns some of the stone in a newly generated chunk into ores. `origin` is the chunk's
/// lowest corner and `top` the height of its highest block.
pub fn add_veins(chunk: &mut Chunk, seed: u32, origin: IVec3, top: i32) {
    for cell_y in 0..=top / CELL {
        for cell_z in 0..DEPTH as i32 / CELL {
            for cell_x in 0..WIDTH as i32 / CELL {
                let corner = IVec3::new(cell_x, cell_y, cell_z) * CELL;
                add_vein(chunk, seed, origin + corner, corner);
            }
        }
    }
}

/// Fills one cell. `corner` is its place in the chunk and `world_corner` in the world.
fn add_vein(chunk: &mut Chunk, seed: u32, world_corner: IVec3, corner: IVec3) {
    let column = hash(seed ^ 0x0AE5_0001, IVec2::new(world_corner.x, world_corner.z));
    let random = |n: i32| hash(column, IVec2::new(world_corner.y, n));
    let mut roll = random(0) % 1000;
    let ore = ORES.iter().filter(|ore| world_corner.y + CELL <= ore.highest + 1).find(|ore| {
        let found = roll < ore.chance;
        roll = roll.saturating_sub(ore.chance);
        found
    });
    let Some(ore) = ore else { return };

    // Far enough from the cell's sides for the largest vein.
    let middle = Vec3::from_array([1, 2, 3].map(|n| 2.7 + 2.6 * (random(n) % 256) as f32 / 255.0));
    let radius = SMALLEST + (LARGEST - SMALLEST) * (random(4) % 256) as f32 / 255.0;
    for i in 0..CELL.pow(3) {
        let within = IVec3::new(i % CELL, i / CELL % CELL, i / (CELL * CELL));
        let is_gap = random(5 + i) % 4 == 0;
        let IVec3 { x, y, z } = corner + within;
        let (x, y, z) = (x as usize, y as usize, z as usize);
        if (within.as_vec3() + 0.5).distance(middle) <= radius && !is_gap && chunk.get(x, y, z) == Block::Stone {
            chunk.set(x, y, z, ore.block);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ore_is_found_at_its_own_depth() {
        for seed in 0..3 {
            let mut counts = [0; ORES.len()];
            let (mut stone, size) = (0, 6);
            for cx in 0..size {
                for cz in 0..size {
                    let mut chunk = Chunk::new();
                    for i in 0..WIDTH * DEPTH * 100 {
                        chunk.set(i % WIDTH, i / (WIDTH * DEPTH), i / WIDTH % DEPTH, Block::Stone);
                    }
                    add_veins(&mut chunk, seed, IVec3::new(cx * 16, 0, cz * 16), 99);
                    for i in 0..WIDTH * DEPTH * 100 {
                        let y = i / (WIDTH * DEPTH);
                        let block = chunk.get(i % WIDTH, y, i / WIDTH % DEPTH);
                        match ORES.iter().position(|ore| ore.block == block) {
                            Some(n) => {
                                assert!(y as i32 <= ORES[n].highest, "{block:?} at {y}");
                                counts[n] += 1;
                            }
                            None => stone += 1,
                        }
                    }
                }
            }
            assert!(counts.iter().all(|count| *count > 200), "seed {seed}: {counts:?}");
            assert!(counts.iter().sum::<i32>() * 20 < stone, "seed {seed}: {counts:?}, {stone} stone");
        }
    }
}
