use std::collections::HashSet;

use glam::{IVec3, Vec3};
use winit::keyboard::KeyCode;

use crate::{chunk::Block, world::World};

const HALF_WIDTH: f32 = 0.3;
const HEIGHT: f32 = 1.8;
const EYE_HEIGHT: f32 = 1.62;

const WALK_SPEED: f32 = 4.5;
const WALK_SPRINT: f32 = 1.6;
const FLY_SPEED: f32 = 8.0;
const FLY_SPRINT: f32 = 3.0;

const GRAVITY: f32 = 28.0;
const JUMP_SPEED: f32 = 8.4; // about 1.25 blocks high
const MAX_FALL_SPEED: f32 = 60.0;

const SWIM_SPEED: f32 = 4.5; // up and down
const SINK_SPEED: f32 = 1.5;
/// How much slower than walking.
const SWIM_SLOWDOWN: f32 = 0.7;
/// How quickly water brings you to those speeds.
const WATER_DRAG: f32 = 6.0;
/// The part of the body that has to be under water to swim. The head stays above it.
const CHEST_HEIGHT: f32 = 0.9;

/// How quickly being thrown sideways wears off, on the ground and in the air.
const GROUND_DRAG: f32 = 8.0;
const AIR_DRAG: f32 = 1.0;

/// Slack for float rounding, so a body resting against a block doesn't count as inside it.
const EPSILON: f32 = 1e-3;

/// A walking (or flying) body: an upright box that can't pass through blocks.
pub struct Player {
    /// Centre of the bottom of the box.
    pub feet: Vec3,
    pub flying: bool,
    fall_velocity: f32, // positive = up
    /// Sideways speed from being thrown, on top of walking or flying.
    push: Vec3,
    pub on_ground: bool,
    /// Whether something was in the way, sideways, in the last step.
    against_wall: bool,
}

impl Player {
    pub fn new(feet: Vec3) -> Self {
        Self { feet, flying: false, fall_velocity: 0.0, push: Vec3::ZERO, on_ground: false, against_wall: false }
    }

    pub fn eye(&self) -> Vec3 {
        self.feet + Vec3::Y * EYE_HEIGHT
    }

    pub fn toggle_flying(&mut self) {
        self.flying = !self.flying;
        self.fall_velocity = 0.0;
        self.on_ground = false;
    }

    /// Whether the body occupies any part of this block.
    pub fn overlaps(&self, block: IVec3) -> bool {
        self.touches(block.as_vec3(), block.as_vec3() + 1.0)
    }

    /// The same for a box with these opposite corners.
    pub fn touches(&self, low: Vec3, high: Vec3) -> bool {
        let (min, max) = self.bounds();
        (min + EPSILON).cmplt(high).all() && (max - EPSILON).cmpgt(low).all()
    }

    /// Throws the body away from a blast, harder the closer it is, up to `range` blocks away.
    pub fn knock_back(&mut self, blast: Vec3, range: f32, speed: f32) {
        let away = self.feet + Vec3::Y * HEIGHT / 2.0 - blast;
        let strength = speed * (1.0 - away.length() / range).max(0.0);
        let velocity = away.normalize_or(Vec3::Y) * strength;
        self.push += velocity.with_y(0.0);
        if !self.flying {
            // Some extra lift, or the ground would stop most of it.
            self.fall_velocity += velocity.y.max(0.0) * 0.5 + strength * 0.4;
            self.on_ground = false;
        }
    }

    /// If blocks have appeared where the body is, lifts it to the first free spot above. A door
    /// only pushes it aside.
    pub fn escape_blocks(&mut self, world: &World) {
        if let Some(step) = way_out_of_door(world, self.bounds()) {
            self.feet += step;
        }
        while is_inside_blocks(world, self.bounds()) {
            self.feet.y = (self.feet.y + EPSILON).floor() + 1.0;
            self.fall_velocity = 0.0;
        }
    }

    /// WASD moves horizontally relative to `yaw`. Space jumps; when flying, Space/Shift move
    /// straight up/down, and so they do in water. Ctrl sprints.
    pub fn update(&mut self, world: &World, keys: &HashSet<KeyCode>, yaw: f32, dt: f32) {
        let axis = |plus, minus| keys.contains(&plus) as i32 as f32 - keys.contains(&minus) as i32 as f32;
        let forward = Vec3::new(yaw.sin(), 0.0, -yaw.cos());
        let right = forward.cross(Vec3::Y);
        let walk = forward * axis(KeyCode::KeyW, KeyCode::KeyS) + right * axis(KeyCode::KeyD, KeyCode::KeyA);
        let sprinting = keys.contains(&KeyCode::ControlLeft);

        let mut motion = if self.flying {
            let dir = walk + Vec3::Y * axis(KeyCode::Space, KeyCode::ShiftLeft);
            dir.normalize_or_zero() * FLY_SPEED * if sprinting { FLY_SPRINT } else { 1.0 } * dt
        } else {
            let feet_in_water = world.is_under_water(self.feet + Vec3::Y * 0.1);
            let swimming = world.is_under_water(self.feet + Vec3::Y * CHEST_HEIGHT);
            let rising = keys.contains(&KeyCode::Space);
            // Pushing against the shore gets you out of the water.
            let climbs_out = feet_in_water
                && self.against_wall
                && self.fall_velocity <= SWIM_SPEED
                && !world.is_under_water(self.eye());
            if rising && ((self.on_ground && !swimming) || climbs_out) {
                self.fall_velocity = JUMP_SPEED;
            }
            let before = self.fall_velocity;
            self.fall_velocity = if feet_in_water && before <= SWIM_SPEED {
                let target = match rising {
                    // Slows down towards the surface, to float there.
                    true => {
                        let surface = world.water_surface(self.feet).unwrap_or(self.feet.y);
                        ((surface - CHEST_HEIGHT - self.feet.y) * 3.0).clamp(-SINK_SPEED, SWIM_SPEED)
                    }
                    false if keys.contains(&KeyCode::ShiftLeft) => -SWIM_SPEED,
                    false => -SINK_SPEED,
                };
                target + (before - target) * (-WATER_DRAG * dt).exp()
            } else {
                (before - GRAVITY * dt).max(-MAX_FALL_SPEED)
            };
            // Averaging the two speeds keeps the jump height the same at any frame rate.
            let vertical = (before + self.fall_velocity) / 2.0;
            let speed = WALK_SPEED
                * if sprinting { WALK_SPRINT } else { 1.0 }
                * if swimming { SWIM_SLOWDOWN } else { 1.0 };
            (walk.normalize_or_zero() * speed + Vec3::Y * vertical) * dt
        };

        // The exact distance covered while slowing down, so frame rate doesn't matter.
        let drag = if self.on_ground { GROUND_DRAG } else { AIR_DRAG };
        let slowdown = (-drag * dt).exp();
        motion += self.push * (1.0 - slowdown) / drag;
        self.push *= slowdown;

        // One axis at a time, so walking into a wall at an angle slides along it.
        let vertical = sweep(world, self.bounds(), 1, motion.y);
        self.feet.y += vertical;
        self.against_wall = false;
        for axis in [0, 2] {
            let moved = sweep(world, self.bounds(), axis, motion[axis]);
            self.feet[axis] += moved;
            if moved != motion[axis] {
                self.push[axis] = 0.0; // hit a wall
                self.against_wall = true;
            }
        }

        let blocked = vertical != motion.y;
        self.on_ground = blocked && motion.y < 0.0;
        if blocked {
            self.fall_velocity = 0.0; // landed, or bumped into a ceiling
        }
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        let half = Vec3::new(HALF_WIDTH, 0.0, HALF_WIDTH);
        (self.feet - half, self.feet + half + Vec3::Y * HEIGHT)
    }
}

/// Whether a body with these bounds overlaps any block it can't walk through.
pub fn is_inside_blocks(world: &World, bounds: (Vec3, Vec3)) -> bool {
    overlaps_any(world, bounds, |_| true)
}

fn overlaps_any(world: &World, (min, max): (Vec3, Vec3), matters: impl Fn(Block) -> bool) -> bool {
    let (min, max) = (min + EPSILON, max - EPSILON);
    let (first, last) = (min.floor().as_ivec3(), max.floor().as_ivec3());
    (first.x..=last.x).any(|x| {
        (first.y..=last.y).any(|y| {
            (first.z..=last.z).any(|z| {
                let block = world.get(x, y, z);
                let corner = Vec3::new(x as f32, y as f32, z as f32);
                matters(block)
                    && block.body().is_some_and(|(low, high)| {
                        min.cmplt(corner + high).all() && max.cmpgt(corner + low).all()
                    })
            })
        })
    })
}

/// How far to step sideways to get out of a door that closed on a body with these bounds, if
/// that is all that is in the way.
pub fn way_out_of_door(world: &World, (min, max): (Vec3, Vec3)) -> Option<Vec3> {
    if overlaps_any(world, (min, max), Block::is_solid) || !is_inside_blocks(world, (min, max)) {
        return None;
    }
    let steps = (1..=12).flat_map(|n| [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].map(|side| side * n as f32 * 0.1));
    steps.into_iter().find(|step| !is_inside_blocks(world, (min + *step, max + *step)))
}

/// How much of `amount` a body with these bounds can move along `axis` before touching a block.
/// Checks every layer of blocks on the way, so no speed is fast enough to skip through one.
pub fn sweep(world: &World, (min, max): (Vec3, Vec3), axis: usize, amount: f32) -> f32 {
    // Blocks the body spans; `last` is inclusive.
    let first = (min + EPSILON).floor().as_ivec3();
    let last = (max - EPSILON).floor().as_ivec3();
    // The nearest side in a layer that the body would run into, along the axis.
    let nearest_in = |layer: i32| {
        let (mut from, mut to) = (first, last);
        from[axis] = layer;
        to[axis] = layer;
        let mut nearest: Option<f32> = None;
        for x in from.x..=to.x {
            for y in from.y..=to.y {
                for z in from.z..=to.z {
                    let Some((low, high)) = world.get(x, y, z).body() else { continue };
                    let corner = Vec3::new(x as f32, y as f32, z as f32);
                    let (low, high) = (corner + low, corner + high);
                    let is_beside = |other: usize| {
                        other != axis && (min[other] + EPSILON >= high[other] || max[other] - EPSILON <= low[other])
                    };
                    let is_behind = match amount > 0.0 {
                        true => low[axis] < max[axis] - EPSILON,
                        false => high[axis] > min[axis] + EPSILON,
                    };
                    if is_behind || (0..3).any(is_beside) {
                        continue;
                    }
                    nearest = Some(match (nearest, amount > 0.0) {
                        (None, true) => low[axis],
                        (None, false) => high[axis],
                        (Some(other), true) => other.min(low[axis]),
                        (Some(other), false) => other.max(high[axis]),
                    });
                }
            }
        }
        nearest
    };

    // Starts with the layer the body is in, which can have a door in front of it.
    if amount > 0.0 {
        let mut layer = last[axis];
        while (layer as f32) < max[axis] + amount {
            if let Some(side) = nearest_in(layer) {
                return amount.min((side - max[axis]).max(0.0));
            }
            layer += 1;
        }
    } else if amount < 0.0 {
        let mut layer = first[axis];
        while (layer + 1) as f32 > min[axis] + amount {
            if let Some(side) = nearest_in(layer) {
                return amount.max((side - min[axis]).min(0.0));
            }
            layer -= 1;
        }
    }
    amount
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::door::Door;

    const DT: f32 = 1.0 / 60.0;

    /// A floor whose surface is at y = 10, reaching from -16 to 16.
    fn floor() -> World {
        let mut world = World::empty();
        for x in -16..16 {
            for z in -16..16 {
                world.set(IVec3::new(x, 9, z), Block::Stone);
            }
        }
        world
    }

    fn run(player: &mut Player, world: &World, keys: &[KeyCode], dt: f32, seconds: f32) {
        let keys = keys.iter().copied().collect();
        for _ in 0..(seconds / dt).round() as usize {
            player.update(world, &keys, 0.0, dt);
        }
    }

    fn assert_near(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 0.01, "{actual} is not close to {expected}");
    }

    #[test]
    fn falls_and_lands_on_the_floor() {
        let world = floor();
        for dt in [0.1, DT, 1.0 / 1000.0] {
            let mut player = Player::new(Vec3::new(-0.5, 60.0, 0.5));
            run(&mut player, &world, &[], dt, 5.0);
            assert_near(player.feet.y, 10.0);
            assert!(player.on_ground);
        }
    }

    #[test]
    fn walls_stop_you_but_let_you_slide() {
        let mut world = floor();
        for x in -16..16 {
            world.set(IVec3::new(x, 11, -5), Block::Stone); // at head height
        }
        let mut player = Player::new(Vec3::new(0.0, 10.0, 0.0));
        // Forward is -z, right is +x.
        run(&mut player, &world, &[KeyCode::KeyW, KeyCode::KeyD], DT, 3.0);
        assert_near(player.feet.z, -4.0 + HALF_WIDTH);
        assert_near(player.feet.x, 3.0 * WALK_SPEED / 2f32.sqrt());
    }

    #[test]
    fn doors_let_you_through_only_while_open() {
        for is_open in [false, true] {
            let mut world = floor();
            let door = Door { is_open, ..Door::ITEM }; // faces north, so its closed side is at z = -4
            for x in -16..16 {
                for y in 10..12 {
                    world.set(IVec3::new(x, y, -5), Block::Stone);
                }
            }
            world.set(IVec3::new(0, 10, -5), Block::Door(door));
            world.set(IVec3::new(0, 11, -5), Block::Door(door.other_half()));
            let mut player = Player::new(Vec3::new(0.6, 10.0, 0.0));
            run(&mut player, &world, &[KeyCode::KeyW], DT, 2.0);
            assert_near(player.feet.z, if is_open { -2.0 * WALK_SPEED } else { -4.0 + HALF_WIDTH });
            // From the other side, and from within the doorway up to the thin door.
            let mut player = Player::new(Vec3::new(0.6, 10.0, -8.0));
            run(&mut player, &world, &[KeyCode::KeyS], DT, 1.5);
            assert_near(player.feet.z, if is_open { -8.0 + 1.5 * WALK_SPEED } else { -4.0 - 3.0 / 16.0 - HALF_WIDTH });
        }
    }

    #[test]
    fn a_closing_door_pushes_you_aside_and_not_onto_the_roof() {
        let mut world = floor();
        world.set(IVec3::new(0, 10, 0), Block::Door(Door::ITEM));
        world.set(IVec3::new(0, 11, 0), Block::Door(Door::ITEM.other_half()));
        let mut player = Player::new(Vec3::new(0.5, 10.0, 0.9));
        player.escape_blocks(&world);
        assert_eq!(player.feet.y, 10.0);
        let feet = player.feet;
        player.escape_blocks(&world); // nothing is in the way any more
        assert_eq!(player.feet, feet);
        assert!(!is_inside_blocks(&world, player.bounds()) && player.feet.distance(Vec3::new(0.5, 10.0, 0.9)) < 0.6);
    }

    #[test]
    fn jumps_onto_one_block_but_not_two() {
        for (height, climbs) in [(1, true), (2, false)] {
            let mut world = floor();
            for z in -16..-2 {
                for y in 10..10 + height {
                    for x in -2..2 {
                        world.set(IVec3::new(x, y, z), Block::Stone);
                    }
                }
            }
            let mut player = Player::new(Vec3::new(0.0, 10.0, 0.0));
            run(&mut player, &world, &[KeyCode::KeyW, KeyCode::Space], DT, 2.0);
            assert_eq!(player.feet.z < -3.0, climbs);
        }
    }

    #[test]
    fn jump_height_does_not_depend_on_frame_rate() {
        let world = floor();
        for dt in [1.0 / 30.0, DT, 1.0 / 240.0] {
            let mut player = Player::new(Vec3::new(0.5, 10.0, 0.5));
            run(&mut player, &world, &[], dt, 0.2);
            let keys = HashSet::from([KeyCode::Space]);
            let mut top = 0f32;
            for _ in 0..(0.5 / dt) as usize {
                player.update(&world, &keys, 0.0, dt);
                top = top.max(player.feet.y);
            }
            assert!((11.24..11.27).contains(&top), "reached {top} with dt {dt}");
        }
    }

    /// A basin with its floor at y = 10, water up to y = 14 and land at z < -4, one block higher.
    fn lake() -> World {
        let mut world = floor();
        for x in -16..16 {
            for z in -16..16 {
                for y in 10..=14 {
                    let block = if z < -4 { Block::Stone } else { Block::Water };
                    world.set(IVec3::new(x, y, z), block);
                }
            }
        }
        world
    }

    #[test]
    fn sinks_slowly_and_floats_with_the_head_above_water() {
        let world = lake();
        for dt in [DT, 1.0 / 20.0] {
            let mut player = Player::new(Vec3::new(0.5, 30.0, 0.5));
            run(&mut player, &world, &[], dt, 1.3);
            assert!(player.feet.y > 10.5, "fell straight to the bottom: {}", player.feet.y);
            run(&mut player, &world, &[], dt, 5.0);
            assert_near(player.feet.y, 10.0);
            run(&mut player, &world, &[KeyCode::Space], dt, 4.0);
            assert!(!world.is_under_water(player.eye()));
            assert!(world.is_under_water(player.feet + Vec3::Y * 0.5), "{}", player.feet.y);
            run(&mut player, &world, &[KeyCode::ShiftLeft], dt, 2.0);
            assert_near(player.feet.y, 10.0);
        }
    }

    #[test]
    fn climbs_out_of_water_onto_the_shore() {
        let world = lake();
        for dt in [DT, 1.0 / 144.0, 1.0 / 20.0] {
            let mut player = Player::new(Vec3::new(0.5, 10.0, 0.5));
            for _ in 0..(6.0 / dt) as u32 {
                if player.feet.z > -6.0 {
                    run(&mut player, &world, &[KeyCode::Space, KeyCode::KeyW], dt, dt);
                }
            }
            run(&mut player, &world, &[], dt, 1.0);
            assert_near(player.feet.y, 15.0);
            assert!(player.feet.z < -4.0);
        }
    }

    #[test]
    fn low_ceilings_stop_jumps() {
        let mut world = floor();
        world.set(IVec3::new(0, 12, 0), Block::Stone);
        let mut player = Player::new(Vec3::new(0.5, 10.0, 0.5));
        let keys = HashSet::from([KeyCode::Space]);
        for _ in 0..120 {
            player.update(&world, &keys, 0.0, DT);
            assert!(player.feet.y + HEIGHT <= 12.0 + EPSILON);
        }
    }

    #[test]
    fn flying_hovers_and_still_collides() {
        let world = floor();
        let mut player = Player::new(Vec3::new(0.5, 20.0, 0.5));
        player.toggle_flying();
        run(&mut player, &world, &[], DT, 1.0);
        assert_eq!(player.feet.y, 20.0);
        run(&mut player, &world, &[KeyCode::ShiftLeft, KeyCode::ControlLeft], 0.1, 2.0);
        assert_near(player.feet.y, 10.0);
    }

    #[test]
    fn blasts_throw_you_away_but_not_through_walls() {
        let mut world = floor();
        let throw = |world: &World, blast: Vec3| {
            let mut player = Player::new(Vec3::new(0.5, 10.0, 0.5));
            run(&mut player, world, &[], DT, 0.1);
            player.knock_back(blast, 14.0, 24.0);
            let mut top = 0f32;
            for _ in 0..240 {
                player.update(world, &HashSet::new(), 0.0, DT);
                top = top.max(player.feet.y);
            }
            (player, top)
        };
        let (player, top) = throw(&world, Vec3::new(-2.5, 10.0, 0.5));
        assert!(player.feet.x > 5.0 && player.feet.x < 15.0, "thrown to {}", player.feet.x);
        assert!(top > 11.0 && player.on_ground && player.push.length() < 0.01);
        assert_near(throw(&world, Vec3::new(-14.0, 10.0, 0.5)).0.feet.x, 0.5); // out of range

        for y in 10..30 {
            for z in -16..16 {
                world.set(IVec3::new(3, y, z), Block::Stone);
            }
        }
        let (player, _) = throw(&world, Vec3::new(-2.5, 10.0, 0.5));
        assert_near(player.feet.x, 3.0 - HALF_WIDTH);
    }

    #[test]
    fn escapes_upwards_when_buried() {
        let mut world = floor();
        let mut player = Player::new(Vec3::new(0.5, 10.0, 0.5));
        player.escape_blocks(&world);
        assert_eq!(player.feet.y, 10.0); // standing on the floor is fine
        // Buried, with a gap too low to stand in at y = 13.
        for y in [10, 11, 12, 14] {
            world.set(IVec3::new(0, y, 0), Block::Dirt);
        }
        player.escape_blocks(&world);
        assert_eq!(player.feet.y, 15.0);
    }

    #[test]
    fn overlaps_only_the_blocks_it_occupies() {
        let player = Player::new(Vec3::new(0.5, 10.0, 0.5));
        for (y, expected) in [(9, false), (10, true), (11, true), (12, false)] {
            assert_eq!(player.overlaps(IVec3::new(0, y, 0)), expected);
        }
        assert!(!player.overlaps(IVec3::new(1, 10, 0)));
    }
}
