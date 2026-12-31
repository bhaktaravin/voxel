//! Water stands still, except that it pours into holes the player makes next to it.

use std::collections::HashSet;

use glam::IVec3;

use crate::{chunk::Block, world::World};

/// How high the surface of water is within its block.
pub const SURFACE: f32 = 0.875;

const SIDES: [IVec3; 4] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];

/// Which of these holes water pours into, lowest first. It flows down and sideways from hole to
/// hole, but not beyond them, so opening up a cave doesn't drain a lake into it.
pub fn holes_to_fill(world: &World, holes: &[IVec3]) -> Vec<IVec3> {
    let block = |pos: IVec3| world.get(pos.x, pos.y, pos.z);
    let mut dry: HashSet<IVec3> = holes.iter().copied().filter(|pos| block(*pos) == Block::Air).collect();
    let touches_water =
        |pos: IVec3| SIDES.iter().chain(&[IVec3::Y]).any(|step| block(pos + *step) == Block::Water);
    let mut wet: Vec<_> = dry.iter().copied().filter(|pos| touches_water(*pos)).collect();
    for pos in &wet {
        dry.remove(pos);
    }
    let mut next = 0;
    while let Some(pos) = wet.get(next).copied() {
        next += 1;
        for step in SIDES.iter().chain(&[IVec3::NEG_Y]) {
            if dry.remove(&(pos + *step)) {
                wet.push(pos + *step);
            }
        }
    }
    wet.sort_by_key(|pos| (pos.y, pos.x, pos.z));
    wet
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::WATER_LEVEL;

    #[test]
    fn pours_down_and_sideways_but_not_up_or_beyond_the_holes() {
        let mut world = World::empty();
        for x in -8..8 {
            for y in 0..10 {
                for z in -8..8 {
                    world.set(IVec3::new(x, y, z), Block::Stone);
                }
            }
        }
        world.set(IVec3::new(0, 8, 0), Block::Water);
        // A trench beside the water, with a shaft down and one up, that opens a cave.
        let holes = [(1, 8), (2, 8), (3, 8), (3, 7), (3, 6), (2, 9)].map(|(x, y)| IVec3::new(x, y, 0));
        for pos in holes.into_iter().chain([IVec3::new(4, 6, 0)]) {
            world.set(pos, Block::Air);
        }
        let expected = [(3, 6), (3, 7), (1, 8), (2, 8), (3, 8)].map(|(x, y)| IVec3::new(x, y, 0));
        assert_eq!(holes_to_fill(&world, &holes), expected);
        assert_eq!(holes_to_fill(&world, &[IVec3::new(4, 6, 0)]), []);
    }

    #[test]
    fn lakes_do_not_hang_over_or_beside_open_space() {
        const SIZE: i32 = 10; // in chunks
        for seed in 0..3 {
            let mut world = World::new(seed, Vec::new());
            for x in 0..SIZE {
                for z in 0..SIZE {
                    world.load((x, z));
                }
            }
            let mut count = 0;
            for x in 1..SIZE * 16 - 1 {
                for z in 1..SIZE * 16 - 1 {
                    for y in (0..=WATER_LEVEL as i32).rev().take_while(|y| world.get(x, *y, z) == Block::Water) {
                        count += 1;
                        for step in SIDES.iter().chain(&[IVec3::NEG_Y]) {
                            let pos = IVec3::new(x, y, z) + *step;
                            assert_ne!(world.get(pos.x, pos.y, pos.z), Block::Air, "seed {seed} at {pos}");
                        }
                    }
                }
            }
            assert!(count > 1000, "seed {seed} has little water: {count}");
        }
    }
}
