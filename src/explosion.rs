//! Explosions, which eat outwards into the world over a fraction of a second.

use glam::{IVec2, IVec3, Vec3};

use crate::{terrain::hash, world::World};

/// Furthest a block can be from the centre and still be destroyed.
const RADIUS: f32 = 7.0;
/// How much closer than that some blocks survive, which makes the crater's edge rough.
const ROUGHNESS: f32 = 1.5;
/// Blocks per second.
const SPEED: f32 = 18.0;

pub struct Explosion {
    pub centre: Vec3,
    /// Blocks still to be destroyed and their distance from the centre, furthest first.
    remaining: Vec<(f32, IVec3)>,
    /// How far from the centre it has got.
    reach: f32,
    /// Everything it has destroyed so far.
    pub crater: Vec<IVec3>,
}

impl Explosion {
    pub fn new(world: &World, centre: IVec3) -> Self {
        let size = RADIUS as i32;
        let mut remaining = Vec::new();
        for x in -size..=size {
            for y in -size..=size {
                for z in -size..=size {
                    let offset = IVec3::new(x, y, z);
                    let pos = centre + offset;
                    let random = hash(hash(pos.y as u32, IVec2::new(pos.x, pos.z)), IVec2::ZERO) % 256;
                    let distance = offset.as_vec3().length();
                    if distance <= RADIUS - ROUGHNESS * random as f32 / 255.0
                        && !world.get(pos.x, pos.y, pos.z).is_empty()
                    {
                        remaining.push((distance, pos));
                    }
                }
            }
        }
        remaining.sort_by(|a, b| b.0.total_cmp(&a.0));
        Self { centre: centre.as_vec3() + 0.5, remaining, reach: 0.0, crater: Vec::new() }
    }

    /// Lets time pass and returns the blocks destroyed meanwhile, nearest first.
    pub fn advance(&mut self, dt: f32) -> Vec<IVec3> {
        self.reach += SPEED * dt;
        let first = self.remaining.partition_point(|(distance, _)| *distance > self.reach);
        self.remaining.drain(first..).rev().map(|(_, pos)| pos).collect()
    }

    pub fn is_over(&self) -> bool {
        self.remaining.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::Block;

    #[test]
    fn destroys_a_rough_ball_from_the_inside_out() {
        let mut world = World::new(1, Vec::new());
        for pos in [(-1, -1), (0, -1), (-1, 0), (0, 0)] {
            world.load(pos);
        }
        let centre = IVec3::new(0, 30, 0);
        for x in -8..=8 {
            for y in -8..=8 {
                for z in -8..=8 {
                    world.set(centre + IVec3::new(x, y, z), Block::Stone); // fill any caves
                }
            }
        }
        let distance = |pos: IVec3| (pos - centre).as_vec3().length();
        let mut explosion = Explosion::new(&world, centre);
        let mut destroyed = Vec::new();
        for _ in 0..100 {
            destroyed.extend(explosion.advance(0.01));
        }
        assert!(explosion.is_over());
        assert_eq!(destroyed[0], centre);
        assert!(destroyed.is_sorted_by(|a, b| distance(*a) <= distance(*b)));

        for x in -8..=8 {
            for y in -8..=8 {
                for z in -8..=8 {
                    let pos = centre + IVec3::new(x, y, z);
                    if distance(pos) <= RADIUS - ROUGHNESS {
                        assert!(destroyed.contains(&pos), "{pos} is left over");
                    } else if distance(pos) > RADIUS {
                        assert!(!destroyed.contains(&pos), "{pos} is too far away");
                    }
                }
            }
        }
    }
}
