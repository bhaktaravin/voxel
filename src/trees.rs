//! Where trees grow and what they look like. Like the terrain, this depends only on the seed
//! and the world position: a tree that crosses a chunk border is worked out separately by
//! each chunk, and both get the same tree.

use glam::{IVec2, IVec3, Vec2};

use crate::{
    caves::Caves,
    chunk::Block,
    history::Origin,
    terrain::{Terrain, fractal_noise, hash, smoothstep},
};

/// How far leaves reach sideways from the trunk.
pub const REACH: i32 = 2;
/// The land is divided into squares of this size with at most one tree in each.
const CELL: i32 = 7;
/// Keeps trees in neighbouring cells at least this far apart.
const SPACING: i32 = 3;
/// Chance of a tree per cell, in open country and in the middle of a forest.
const PLAINS_CHANCE: f32 = 0.04;
const FOREST_CHANCE: f32 = 0.8;
/// No trees this close to the start, so you never begin on top of one.
const CLEARING: i32 = 4;

pub struct Tree {
    /// The lowest block of the trunk.
    base: IVec3,
    trunk_height: i32,
    seed: u32,
    /// Whether it has been there from the start or grew from a sapling.
    pub origin: Origin,
}

/// The tree that a sapling in this position becomes. `id` is the number of its first edit once it
/// has grown.
pub fn planted(terrain: &Terrain, base: IVec3, id: Option<usize>) -> Tree {
    let seed = hash(terrain.seed() ^ 0x7EE_0007 ^ base.y as u32, IVec2::new(base.x, base.z));
    let origin = id.map_or(Origin::Change, Origin::Growth);
    Tree { base, trunk_height: 5 + (seed / 16 % 3) as i32, seed, origin }
}

/// All trees with any part inside the area from `min` to `max` (inclusive, as x and z).
pub fn trees_in(terrain: &Terrain, min: IVec2, max: IVec2) -> Vec<Tree> {
    let first = (min - REACH).div_euclid(IVec2::splat(CELL));
    let last = (max + REACH).div_euclid(IVec2::splat(CELL));
    let mut trees = Vec::new();
    for z in first.y..=last.y {
        for x in first.x..=last.x {
            trees.extend(tree_in_cell(terrain, IVec2::new(x, z)));
        }
    }
    trees
}

fn tree_in_cell(terrain: &Terrain, cell: IVec2) -> Option<Tree> {
    // A separate random number for every decision, each from 0 up to (not including) `below`.
    let random = |salt: u32, below: i32| (hash(terrain.seed() ^ salt, cell) % below as u32) as i32;
    let room = CELL - SPACING + 1;
    let pos = cell * CELL + IVec2::new(random(0x7EE_0001, room), random(0x7EE_0002, room));
    if pos.abs().max_element() <= CLEARING {
        return None;
    }

    let forest = fractal_noise(terrain.seed() ^ 0x7EE_0003, Vec2::new(pos.x as f32, pos.y as f32) / 70.0, 2);
    let chance = PLAINS_CHANCE + (FOREST_CHANCE - PLAINS_CHANCE) * smoothstep(0.0, 0.35, forest);
    if random(0x7EE_0004, 1000) as f32 >= chance * 1000.0 {
        return None;
    }

    let column = terrain.column(pos.x, pos.y);
    let ground = IVec3::new(pos.x, column.top as i32, pos.y);
    if column.block(column.top) != Block::Grass
        || Caves::new(terrain.seed(), ground, ground).is_open(ground, ground.y)
    {
        return None;
    }
    Some(Tree {
        base: IVec3::new(pos.x, column.top as i32 + 1, pos.y),
        // At least 5 leaves room to walk under the lowest leaves.
        trunk_height: 5 + random(0x7EE_0005, 3),
        seed: hash(terrain.seed() ^ 0x7EE_0006, cell),
        origin: Origin::Land,
    })
}

impl Tree {
    /// The lowest block of the trunk.
    pub fn base(&self) -> IVec3 {
        self.base
    }

    /// The blocks of the trunk, lowest first.
    pub fn trunk(&self) -> impl Iterator<Item = IVec3> {
        (0..self.trunk_height).map(|y| self.base + IVec3::Y * y)
    }

    /// The area the tree covers, as x and z.
    pub fn min(&self) -> IVec2 {
        IVec2::new(self.base.x, self.base.z) - REACH
    }

    pub fn max(&self) -> IVec2 {
        IVec2::new(self.base.x, self.base.z) + REACH
    }

    /// Every block of the tree. Leaves give way to anything already there, including the
    /// wood of other trees.
    pub fn blocks(&self) -> Vec<(IVec3, Block)> {
        let mut blocks: Vec<_> = self.trunk().map(|pos| (pos, Block::Wood)).collect();
        let crown = self.base + IVec3::Y * self.trunk_height; // just above the trunk
        // Two wide layers around the upper trunk, then two narrow ones.
        for (y, radius) in [(-3, REACH), (-2, REACH), (-1, 1), (0, 1)] {
            for z in -radius..=radius {
                for x in -radius..=radius {
                    let is_corner = x.abs() == radius && z.abs() == radius;
                    // The top is a plus shape; elsewhere about half the corners are missing.
                    let corner_is_missing = y == 0 || hash(self.seed ^ y as u32, IVec2::new(x, z)) % 2 == 0;
                    let is_trunk = y < 0 && x == 0 && z == 0;
                    if !is_trunk && !(is_corner && corner_is_missing) {
                        blocks.push((crown + IVec3::new(x, y, z), Block::Leaves));
                    }
                }
            }
        }
        blocks
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{World, chunk_at};

    #[test]
    fn trees_are_complete_across_chunk_borders() {
        let terrain = Terrain::new(1);
        let mut world = World::new(1, Vec::new());
        for x in -8..8 {
            for z in -8..8 {
                world.load((x, z));
            }
        }
        let mut crossing = 0;
        // A chunk's width inside the loaded area, so whole trees are loaded.
        for tree in trees_in(&terrain, IVec2::splat(-112), IVec2::splat(111)) {
            let home = chunk_at(tree.base.x, tree.base.z);
            let mut crosses = false;
            for (pos, block) in tree.blocks() {
                let actual = world.get(pos.x, pos.y, pos.z);
                match block {
                    Block::Wood => assert_eq!(actual, Block::Wood),
                    _ => assert_ne!(actual, Block::Air),
                }
                crosses |= chunk_at(pos.x, pos.z) != home;
            }
            crossing += crosses as u32;
            let below = tree.base - IVec3::Y;
            assert_eq!(world.get(below.x, below.y, below.z), Block::Grass);
        }
        assert!(crossing > 10, "only {crossing} trees cross a border");
    }

    #[test]
    fn there_are_forests_and_open_plains() {
        let terrain = Terrain::new(1);
        let mut counts = Vec::new();
        for x in -10..10 {
            for z in -10..10 {
                let min = IVec2::new(x, z) * 50;
                counts.push(trees_in(&terrain, min, min + 49).len());
            }
        }
        assert!(counts.iter().filter(|count| **count <= 5).count() > 40, "{counts:?}");
        assert!(counts.iter().filter(|count| **count >= 25).count() > 40, "{counts:?}");
    }

    #[test]
    fn the_start_is_clear_for_any_seed() {
        for seed in 0..200 {
            let mut world = World::new(seed, Vec::new());
            world.load((0, 0));
            assert_eq!(world.surface(0, 0), Terrain::new(seed).column(0, 0).top as i32 + 1);
        }
    }
}
