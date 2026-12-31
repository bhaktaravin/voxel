//! Saplings the player has planted, which grow into trees. Until then, each looks like a small
//! model of its tree.

use std::collections::HashMap;

use glam::{IVec3, Quat, Vec3};

use crate::{
    blocklight::Glow,
    chunk::Block,
    mesh::{self, Mesh, face_texture},
    trees::Tree,
    world::{World, chunk_at},
};

/// How long a sapling takes to become a tree, in the time that the sun goes by: half a day.
pub const GROWING_TIME: f32 = 300.0;
/// How large a sapling is compared to its tree, when planted and just before it becomes one.
const YOUNG: f32 = 0.1;
const OLD: f32 = 0.25;
/// By how much of a tree's size it changes per second, usually and when time is played.
const GROWTH: f32 = 0.45;
const FAST_GROWTH: f32 = 1.5;

struct Plant {
    tree: Tree,
    /// From 0 to `GROWING_TIME`.
    age: f32,
    /// The size it is drawn at, where 1 is a whole tree.
    size: f32,
    /// Whether it shoots up because time is going forward again.
    is_hurried: bool,
    /// The blocks of the tree, and which of their sides can be seen.
    blocks: Vec<(IVec3, Block, Vec<[i32; 3]>)>,
}

impl Plant {
    fn new(tree: Tree, age: f32, size: f32) -> Self {
        let blocks = tree.blocks();
        let sides = [IVec3::X, IVec3::Y, IVec3::Z].map(|side| [side, -side]).concat();
        let is_seen = |pos: IVec3| !blocks.iter().any(|(other, _)| *other == pos);
        let blocks = blocks.iter().map(|(pos, block)| {
            (*pos, *block, sides.iter().filter(|side| is_seen(*pos + **side)).map(|side| side.to_array()).collect())
        });
        let blocks = blocks.collect();
        Self { tree, age, size, is_hurried: false, blocks }
    }

    /// The size of a sapling of this age.
    fn usual_size(&self) -> f32 {
        YOUNG + (OLD - YOUNG) * self.age / GROWING_TIME
    }
}

/// What time does to the plants during one frame.
pub struct Passing {
    /// Seconds for the player, and for the sun, which is negative when time runs backwards.
    pub dt: f32,
    pub sun: f32,
    /// The centre and size of a time bubble, in which time runs backwards.
    pub bubble: Option<(Vec3, f32)>,
    /// Whether saplings can become trees.
    pub may_ripen: bool,
}

#[derive(Default)]
pub struct Garden {
    plants: Vec<Plant>,
}

impl Garden {
    /// Takes over the saplings of a world. `ages` says how old they were when it was left.
    pub fn new(world: &World, ages: &[(IVec3, f32)]) -> Self {
        let ages: HashMap<_, _> = ages.iter().copied().collect();
        let plants = world.saplings().map(|pos| {
            let age = ages.get(&pos).map_or(0.0, |age| age.clamp(0.0, GROWING_TIME));
            let mut plant = Plant::new(world.planted_tree(pos, None), age, 0.0);
            plant.size = plant.usual_size();
            plant
        });
        Self { plants: plants.collect() }
    }

    /// Where the saplings are and how old, in a fixed order.
    pub fn ages(&self, world: &World) -> Vec<(IVec3, f32)> {
        let planted = self.plants.iter().filter(|plant| world.is_sapling(plant.tree.base()));
        let mut ages: Vec<_> = planted.map(|plant| (plant.tree.base(), plant.age)).collect();
        ages.sort_by_key(|(pos, _)| pos.to_array());
        ages
    }

    fn plant_at(&mut self, world: &World, pos: IVec3) -> &mut Plant {
        let index = self.plants.iter().position(|plant| plant.tree.base() == pos).unwrap_or_else(|| {
            self.plants.push(Plant::new(world.planted_tree(pos, None), 0.0, 0.0));
            self.plants.len() - 1
        });
        &mut self.plants[index]
    }

    /// Makes a sapling out of a tree again, as time runs backwards.
    pub fn shrink(&mut self, world: &World, pos: IVec3) {
        let plant = self.plant_at(world, pos);
        (plant.age, plant.size) = (GROWING_TIME, 1.0);
    }

    /// Has a sapling shoot up, as time goes forward again. Returns whether it is as large as its
    /// tree, which then takes its place.
    pub fn hurry(&mut self, world: &World, pos: IVec3) -> bool {
        let plant = self.plant_at(world, pos);
        plant.is_hurried = true;
        let is_done = plant.size >= 1.0;
        if is_done {
            self.remove(pos);
        }
        is_done
    }

    pub fn remove(&mut self, pos: IVec3) {
        self.plants.retain(|plant| plant.tree.base() != pos);
    }

    /// Lets time pass. `has_room` says whether a tree could stand where its sapling is. Returns
    /// the trees that are done growing, for the world to take over.
    pub fn update(&mut self, world: &World, passing: Passing, has_room: impl Fn(&Tree) -> bool) -> Vec<Tree> {
        let Passing { dt, sun, bubble, may_ripen } = passing;
        for pos in world.saplings() {
            self.plant_at(world, pos);
        }
        let mut grown = Vec::new();
        self.plants.retain_mut(|plant| {
            let pos = plant.tree.base();
            let is_planted = world.is_sapling(pos);
            let in_bubble = bubble.is_some_and(|(centre, radius)| (pos.as_vec3() + 0.5).distance(centre) <= radius);
            let passed = if in_bubble { -sun.abs().max(GROWING_TIME / 3.0 * dt) } else { sun };
            plant.age = (plant.age + passed).clamp(0.0, GROWING_TIME);
            let is_ripe = plant.age >= GROWING_TIME && may_ripen && is_planted && has_room(&plant.tree);
            let goal = match () {
                _ if plant.is_hurried || is_ripe => 1.0,
                _ if is_planted => plant.usual_size(),
                _ => 0.0, // back into the ground
            };
            let speed = if passed < 0.0 || plant.is_hurried || !is_planted { FAST_GROWTH } else { GROWTH };
            plant.size += (goal - plant.size).clamp(-speed * dt, speed * dt);
            plant.is_hurried = false;
            if is_ripe && plant.size >= 1.0 {
                grown.push(world.planted_tree(pos, None));
                return false;
            }
            is_planted || plant.size > 0.0
        });
        grown
    }

    /// `light` returns the daylight and the light of torches and crystals at a position.
    pub fn mesh(&self, world: &World, mesh: &mut Mesh, light: impl Fn(Vec3) -> (f32, Glow)) {
        for plant in &self.plants {
            let base = plant.tree.base();
            if world.chunk(chunk_at(base.x, base.z)).is_none() {
                continue; // too far away to be seen
            }
            let light = light(base.as_vec3() + 0.5);
            let foot = base.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
            let place = |point: Vec3| foot + (point - foot) * plant.size;
            for (pos, block, sides) in &plant.blocks {
                let corner = pos.as_vec3();
                mesh::add_box(mesh, corner, corner + 1.0, place, Quat::IDENTITY, light, |normal| {
                    if sides.contains(&normal) { face_texture(*block, normal) } else { None }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POS: IVec3 = IVec3::new(3, 10, 3);

    fn passing(sun: f32) -> Passing {
        Passing { dt: 0.1, sun, bubble: None, may_ripen: true }
    }

    fn planted() -> World {
        let mut world = World::empty();
        world.set(POS - IVec3::Y, Block::Grass);
        world.set(POS, Block::Sapling);
        world
    }

    #[test]
    fn saplings_become_trees_once_they_are_old_enough_and_have_room() {
        let world = planted();
        let mut garden = Garden::default();
        for _ in 0..99 {
            assert!(garden.update(&world, passing(GROWING_TIME / 100.0), |_| true).is_empty());
        }
        let size = garden.plants[0].size;
        assert!(size > 0.2 && size <= OLD, "{size}");
        for _ in 0..50 {
            assert!(garden.update(&world, passing(9.0), |_| false).is_empty());
            assert!(garden.update(&world, Passing { may_ripen: false, ..passing(9.0) }, |_| true).is_empty());
        }
        let grown: Vec<_> = (0..30).flat_map(|_| garden.update(&world, passing(0.1), |_| true)).collect();
        assert_eq!(grown[0].base(), POS);
    }

    #[test]
    fn time_makes_them_shrink_again() {
        let mut world = planted();
        let mut garden = Garden::default();
        garden.shrink(&world, POS);
        assert_eq!(garden.plants[0].size, 1.0);
        for _ in 0..10 {
            garden.update(&world, passing(-10.0), |_| true);
        }
        assert_eq!(garden.ages(&world), [(POS, GROWING_TIME - 100.0)]);
        assert!(garden.plants[0].size < OLD);
        // In a bubble as well, while the others go on.
        let bubble = Passing { bubble: Some((POS.as_vec3(), 2.0)), ..passing(0.1) };
        garden.update(&world, bubble, |_| true);
        assert!(garden.plants[0].age < GROWING_TIME - 100.0);
        // Once the planting is undone, it sinks into the ground.
        world.set(POS, Block::Air);
        assert_eq!(garden.ages(&world), []);
        for _ in 0..5 {
            garden.update(&world, passing(-1.0), |_| true);
        }
        assert!(garden.plants.is_empty());
    }

    #[test]
    fn ages_carry_over_to_the_next_time() {
        let world = planted();
        let garden = Garden::new(&world, &[(POS, 120.0), (POS + 1, 50.0)]);
        assert_eq!(garden.ages(&world), [(POS, 120.0)]);
        assert_eq!(garden.plants[0].size, garden.plants[0].usual_size());
    }

    #[test]
    fn going_forward_again_makes_them_shoot_up() {
        let world = planted();
        let mut garden = Garden::default();
        let mut frames = 0;
        while !garden.hurry(&world, POS) {
            garden.update(&world, Passing { may_ripen: false, ..passing(1.0) }, |_| true);
            frames += 1;
        }
        assert!((5..10).contains(&frames), "{frames}");
        assert!(garden.plants.is_empty());
    }
}
