//! Trees that fall over when their trunk is cut, and stand up again when time runs backwards.

use std::f32::consts::FRAC_PI_2;

use glam::{IVec2, IVec3, Quat, Vec3};

use crate::{
    blocklight::Glow,
    chunk::Block,
    history::{Fall, History, Origin},
    mesh::{self, Mesh, face_texture},
    trees::{REACH, Tree},
    world::{World, chunk_at},
};

/// Seconds until a tree hits the ground, until it starts to shrink, and until it is gone.
pub const FALL_TIME: f32 = 1.4;
const LIE_TIME: f32 = 1.7;
pub const LIFE: f32 = 2.1;
/// How far a tree can tip over when nothing is in its way, such as at the edge of a cliff.
const MAX_ANGLE: f32 = 2.1;

/// How fast trees stand up after going back in time for this long, and how much faster they get
/// each second.
const RISE_SPEED: f32 = 1.5;
const RISE_ACCELERATION: f32 = 2.0;

/// Seconds a tree of this age takes to stand up, after going back in time for `travel_time`.
pub fn rise_time(travel_time: f32, age: f32) -> f32 {
    let speed = RISE_SPEED + RISE_ACCELERATION * travel_time;
    ((speed * speed + 2.0 * RISE_ACCELERATION * age).sqrt() - speed) / RISE_ACCELERATION
}

/// The trees in an area, both those that came with the land and those that grew from saplings,
/// whether or not they still stand.
fn trees_in(world: &World, history: &History, min: IVec2, max: IVec2) -> Vec<Tree> {
    let mut trees = world.trees_in(min, max);
    let grown = history.growths(min - REACH, max + REACH);
    trees.extend(grown.map(|(id, sapling)| world.planted_tree(sapling, Some(id))));
    trees
}

/// The trees whose own trunk was cut in any of these places, which are empty by now.
pub fn cut_trees(world: &World, history: &History, cuts: &[IVec3]) -> Vec<Tree> {
    let columns = || cuts.iter().map(|pos| IVec2::new(pos.x, pos.z));
    let (Some(min), Some(max)) = (columns().reduce(IVec2::min), columns().reduce(IVec2::max)) else {
        return Vec::new();
    };
    let mut trees = trees_in(world, history, min, max);
    // Wood that the player put there isn't part of the tree any more.
    let was_its_own = |tree: &Tree, pos| history.earlier_origin(pos) == Some(tree.origin);
    trees.retain(|tree| tree.trunk().any(|pos| cuts.contains(&pos) && was_its_own(tree, pos)));
    trees
}

/// The place where a tree is cut, and everything above that is still as it grew.
pub fn loose_part(world: &mut World, history: &History, tree: &Tree) -> Option<(IVec3, Vec<(IVec3, Block)>)> {
    let foot = tree.trunk().find(|pos| world.get(pos.x, pos.y, pos.z).is_empty())?;
    let others: Vec<_> = trees_in(world, history, tree.min(), tree.max())
        .into_iter()
        .filter(|other| (other.base(), other.origin) != (tree.base(), tree.origin))
        .filter(|other| other.trunk().last().is_some_and(|top| history.origin(top) == other.origin))
        .flat_map(|other| other.blocks())
        .map(|(pos, _)| pos)
        .collect();
    let mut blocks = tree.blocks();
    blocks.retain(|(pos, block)| {
        let is_above = if *block == Block::Wood { pos.y > foot.y } else { pos.y >= foot.y };
        // Where trees touch, only one of them got to put its leaves, so it doesn't matter which.
        let is_grown = match history.origin(*pos) {
            Origin::Change => false,
            origin => *block == Block::Leaves || origin == tree.origin,
        };
        // Leaves that also belong to a tree that still stands stay with that one.
        is_above
            && is_grown
            && !others.contains(pos)
            && *block
                == match (world.chunk(chunk_at(pos.x, pos.z)), history.standing_edit(*pos)) {
                    (Some(_), _) => world.get(pos.x, pos.y, pos.z),
                    (None, Some(edit)) => history.edit_at(edit).1,
                    (None, None) => world.original(*pos),
                }
    });
    (!blocks.is_empty()).then_some((foot, blocks))
}

/// The heading of something that falls in this direction, in whole degrees.
pub fn heading(direction: Vec3) -> i32 {
    direction.z.atan2(direction.x).to_degrees().round() as i32
}

/// A tree on its way down, or back up. Like for debris, everything depends only on its age.
struct Falling {
    /// The number of its first edit.
    id: usize,
    age: f32,
    /// The block that was cut away under it.
    foot: IVec3,
    direction: Vec3,
    /// How far it can tip over.
    limit: f32,
    blocks: Vec<(IVec3, Block)>,
}

/// A tree hitting the ground.
pub struct Crash {
    pub centre: Vec3,
    /// Where some of its leaves are at that moment.
    pub leaves: Vec<IVec3>,
}

impl Falling {
    fn new(id: usize, fall: Fall, blocks: Vec<(IVec3, Block)>, world: &World, age: f32) -> Self {
        let angle = (fall.heading as f32).to_radians();
        let direction = Vec3::new(angle.cos(), 0.0, angle.sin());
        let mut tree = Self { id, age, foot: fall.foot, direction, limit: 0.0, blocks };
        // Tips over until the trunk meets something. Leaves give way.
        let length = tree.blocks.iter().filter(|(_, block)| *block == Block::Wood).count().max(1) as i32;
        let is_free = |tree: &Self, angle: f32| {
            (1..=length).all(|y| {
                let underside = (tree.foot + IVec3::Y * y).as_vec3() + 0.5 + direction * 0.4;
                let pos = tree.place(underside, angle).floor().as_ivec3();
                let block = world.get(pos.x, pos.y, pos.z);
                !block.is_solid() || block == Block::Leaves
            })
        };
        const STEP: f32 = 0.02;
        while tree.limit < MAX_ANGLE && is_free(&tree, tree.limit + STEP) {
            tree.limit += STEP;
        }
        tree
    }

    fn turn(&self, angle: f32) -> Quat {
        Quat::from_axis_angle(Vec3::Y.cross(self.direction), angle)
    }

    /// Where a point of the standing tree is once it has tipped over this far.
    fn place(&self, point: Vec3, angle: f32) -> Vec3 {
        let hinge = self.foot.as_vec3() + Vec3::new(0.5, 1.0, 0.5) + self.direction * 0.5;
        // Meanwhile it slides down into the gap where the trunk was cut.
        let drop = (angle / (FRAC_PI_2 / 2.0)).min(1.0);
        hinge - Vec3::Y * drop + self.turn(angle) * (point - hinge)
    }

    fn angle(&self) -> f32 {
        let progress = (self.age / FALL_TIME).min(1.0);
        self.limit * progress * progress * (0.25 + 0.75 * progress)
    }

    fn crash(&self) -> Crash {
        let landed = |pos: &IVec3| self.place(pos.as_vec3() + 0.5, self.limit);
        let centre = self.blocks.iter().map(|(pos, _)| landed(pos)).sum::<Vec3>() / self.blocks.len() as f32;
        let leaves = self.blocks.iter().filter(|(_, block)| *block == Block::Leaves);
        Crash { centre, leaves: leaves.map(|(pos, _)| landed(pos).floor().as_ivec3()).collect() }
    }
}

#[derive(Default)]
pub struct Timber {
    trees: Vec<Falling>,
}

impl Timber {
    /// Adds a tree that began to fall `age` seconds ago, once its blocks are gone from the world.
    /// `id` is the number of its first edit.
    pub fn add(&mut self, id: usize, fall: Fall, blocks: Vec<(IVec3, Block)>, world: &World, age: f32) -> Crash {
        self.remove(id);
        let tree = Falling::new(id, fall, blocks, world, age);
        let crash = tree.crash();
        self.trees.push(tree);
        crash
    }

    pub fn remove(&mut self, id: usize) {
        self.trees.retain(|tree| tree.id != id);
    }

    pub fn age(&self, id: usize) -> Option<f32> {
        self.trees.iter().find(|tree| tree.id == id).map(|tree| tree.age)
    }

    /// Lets trees fall or, given how long time has been running backwards, stand up. Those that
    /// are upright again wait there until they are removed. Returns those that hit the ground.
    pub fn update(&mut self, dt: f32, travel_time: Option<f32>) -> Vec<Crash> {
        let mut crashes = Vec::new();
        self.trees.retain_mut(|tree| {
            let was_up = tree.age < FALL_TIME;
            tree.age = match travel_time {
                Some(time) => (tree.age - (RISE_SPEED + RISE_ACCELERATION * time) * dt).max(0.0),
                None => tree.age + dt,
            };
            if was_up && tree.age >= FALL_TIME {
                crashes.push(tree.crash());
            }
            tree.age <= LIFE
        });
        crashes
    }

    /// `light` returns the daylight and the light of torches and crystals at a position.
    pub fn mesh(&self, mesh: &mut Mesh, light: impl Fn(Vec3) -> (f32, Glow)) {
        for tree in &self.trees {
            let angle = tree.angle();
            let turn = tree.turn(angle);
            let size = 1.0 - ((tree.age - LIE_TIME) / (LIFE - LIE_TIME)).clamp(0.0, 1.0);
            let middle = |pos: &IVec3| pos.as_vec3() + 0.5;
            let lights: Vec<_> = tree.blocks.iter().map(|(pos, _)| light(tree.place(middle(pos), angle))).collect();
            // Some leaves sink into the ground, where it is dark, so all get the same daylight.
            let daylight = lights.iter().fold(0f32, |brightest, (daylight, _)| brightest.max(*daylight));
            for ((pos, block), (_, glow)) in tree.blocks.iter().zip(&lights) {
                let centre = middle(pos);
                let light = (daylight, *glow);
                let place = |point: Vec3| tree.place(centre + point * size, angle);
                mesh::add_box(mesh, Vec3::splat(-0.5), Vec3::splat(0.5), place, turn, light, |normal| {
                    // Leaves out what other blocks hide, as long as they touch.
                    let neighbour = *pos + IVec3::from(normal);
                    let is_hidden = size == 1.0 && tree.blocks.iter().any(|(pos, _)| *pos == neighbour);
                    if is_hidden { None } else { face_texture(*block, normal) }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Event;

    /// A world with its nearest trees, and a history.
    fn forest(seed: u32) -> (World, History, Vec<Tree>) {
        let mut world = World::new(seed, Vec::new());
        for x in -5..5 {
            for z in -5..5 {
                world.load((x, z));
            }
        }
        let trees = world.trees_in(IVec2::splat(-60), IVec2::splat(60));
        assert!(trees.len() > 5);
        (world, History::default(), trees)
    }

    fn edit(world: &mut World, history: &mut History, pos: IVec3, block: Block) {
        world.set(pos, block);
        history.edit(pos, block);
    }

    #[test]
    fn a_cut_tree_leaves_nothing_in_the_air() {
        let (mut world, mut history, trees) = forest(1);
        for (n, tree) in trees.iter().enumerate() {
            // At any height below the leaves; higher up, the lowest leaves would stay on the trunk.
            let cut = tree.trunk().nth(n % 3).unwrap();
            edit(&mut world, &mut history, cut, Block::Air);
            assert_eq!(cut_trees(&world, &history, &[cut]).len(), 1);
            let (foot, blocks) = loose_part(&mut world, &history, tree).unwrap();
            assert_eq!(foot, cut);
            for (pos, _) in blocks {
                edit(&mut world, &mut history, pos, Block::Air);
            }
        }
        // Including the leaves that several trees shared, but not with one outside this area.
        for (pos, block) in trees.iter().flat_map(|tree| tree.blocks()) {
            if block == Block::Leaves && pos.x.abs() < 55 && pos.z.abs() < 55 {
                assert_ne!(world.get(pos.x, pos.y, pos.z), Block::Leaves, "{pos}");
            }
        }
    }

    #[test]
    fn what_the_player_built_stays_put() {
        let (mut world, mut history, trees) = forest(1);
        let tree = &trees[0];
        let trunk: Vec<_> = tree.trunk().collect();
        // Wood of the player's own in the trunk doesn't fall, and cutting it fells nothing.
        edit(&mut world, &mut history, trunk[2], Block::Air);
        edit(&mut world, &mut history, trunk[2], Block::Wood);
        edit(&mut world, &mut history, trunk[2], Block::Air);
        assert!(cut_trees(&world, &history, &[trunk[2]]).is_empty());
        edit(&mut world, &mut history, trunk[2], Block::Wood);
        edit(&mut world, &mut history, trunk[0], Block::Air);
        let (_, blocks) = loose_part(&mut world, &history, tree).unwrap();
        assert!(!blocks.iter().any(|(pos, _)| *pos == trunk[2]));
        assert!(blocks.iter().any(|(pos, _)| *pos == trunk[3]));
    }

    #[test]
    fn trees_that_grew_from_saplings_fall_as_well() {
        let (mut world, mut history, trees) = forest(1);
        // In the place of a tree, two blocks from the leaves of its neighbours or closer.
        for _ in 0..2 {
            let base = trees[0].base();
            edit(&mut world, &mut history, base, Block::Air);
            let felled = cut_trees(&world, &history, &[base]);
            assert_eq!(felled.len(), 1);
            for (pos, _) in loose_part(&mut world, &history, &felled[0]).unwrap().1 {
                edit(&mut world, &mut history, pos, Block::Air);
            }
            edit(&mut world, &mut history, base, Block::Sapling);
            let tree = world.planted_tree(base, None);
            let mut blocks = tree.blocks();
            blocks.retain(|(pos, block)| *block == Block::Wood || world.get(pos.x, pos.y, pos.z) == Block::Air);
            history.grew(blocks.len());
            for (pos, block) in &blocks {
                edit(&mut world, &mut history, *pos, *block);
            }
            assert_eq!(history.growths(tree.min(), tree.max()).last().unwrap().1, base);
            // Cutting a piece the player put in its trunk does nothing.
            let trunk: Vec<_> = tree.trunk().collect();
            for block in [Block::Air, Block::Wood, Block::Air] {
                edit(&mut world, &mut history, trunk[1], block);
            }
            assert!(cut_trees(&world, &history, &[trunk[1]]).is_empty());
        }
    }

    #[test]
    fn trees_lie_down_on_flat_ground_and_come_back_exactly() {
        let mut world = World::empty();
        for x in -12..12 {
            for z in -12..12 {
                world.set(IVec3::new(x, 9, z), Block::Dirt);
            }
        }
        let foot = IVec3::new(0, 10, 0);
        let blocks: Vec<_> = (1..=5).map(|y| (foot + IVec3::Y * y, Block::Wood)).collect();
        for degrees in [0, 45, 90, 200, -90] {
            let fall = Fall { foot, heading: degrees, edits: blocks.len() };
            let mut timber = Timber::default();
            timber.add(7, fall, blocks.clone(), &world, 0.0);
            assert!((1.5..1.75).contains(&timber.trees[0].limit), "{}", timber.trees[0].limit);
            assert_eq!(heading(timber.trees[0].direction).rem_euclid(360), degrees.rem_euclid(360));
            // The top ends up where it was meant to, one block lower than a hinge would put it.
            let top = timber.trees[0].place(Vec3::new(0.5, 15.5, 0.5), timber.trees[0].limit);
            assert!((top - foot.as_vec3()).dot(timber.trees[0].direction) > 4.0 && top.y < 11.0, "{top}");

            let mut crashes = 0;
            for _ in 0..80 {
                crashes += timber.update(0.02, None).len();
            }
            assert_eq!(crashes, 1);
            for _ in 0..200 {
                assert!(timber.update(0.02, Some(0.0)).is_empty());
            }
            assert_eq!(timber.age(7), Some(0.0));
            let point = Vec3::new(0.3, 14.0, 0.2);
            assert!(timber.trees[0].place(point, timber.trees[0].angle()).distance(point) < 1e-5);
            for _ in 0..110 {
                timber.update(0.02, None);
            }
            assert_eq!(timber.age(7), None);
        }
    }

    #[test]
    fn standing_up_takes_as_long_as_predicted() {
        for start in [0.0, 0.7, 3.0] {
            let mut timber = Timber::default();
            let fall = Fall { foot: IVec3::ZERO, heading: 0, edits: 1 };
            timber.add(0, fall, vec![(IVec3::Y, Block::Wood)], &World::empty(), LIFE);
            let mut time = start;
            while timber.age(0).unwrap() > 0.0 {
                time += 0.001;
                timber.update(0.001, Some(time));
            }
            assert!((time - start - rise_time(start, LIFE)).abs() < 0.01);
        }
    }

    #[test]
    fn a_felled_tree_is_the_same_after_loading() {
        let (mut world, mut history, trees) = forest(1);
        let cut = trees[0].trunk().next().unwrap();
        edit(&mut world, &mut history, cut, Block::Air);
        let (foot, blocks) = loose_part(&mut world, &history, &trees[0]).unwrap();
        let fall = Fall { foot, heading: 30, edits: blocks.len() };
        let mut events = vec![Event::Edit(cut, Block::Air), Event::Fell(fall)];
        events.extend(blocks.iter().map(|(pos, _)| Event::Edit(*pos, Block::Air)));
        let history = History::from_events(&events);
        assert_eq!(history.falls_before(history.past().len()), [(1, fall)]);
        assert_eq!(history.fall_edits(1), 1..blocks.len() + 1);
    }
}
