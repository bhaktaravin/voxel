//! Sheep, which wander over the grass and retrace their steps when time runs backwards.

use std::{
    collections::VecDeque,
    f32::consts::{PI, TAU},
};

use glam::{IVec2, IVec3, Quat, Vec3};

use crate::{
    blocklight::Glow,
    chunk::{Block, WIDTH},
    mesh::{self, Mesh},
    player::{is_inside_blocks, sweep, way_out_of_door},
    sound::{BLEAT_TIME, Effect},
    terrain::hash,
    textures::Texture,
    world::{ChunkPos, World, chunk_at},
};

/// Chance in 1000 for a chunk to have a flock, and how many are in it.
const FLOCK_CHANCE: u32 = 70;
const FLOCK_SIZES: std::ops::RangeInclusive<u32> = 2..=5;

const HALF_WIDTH: f32 = 0.4;
const HEIGHT: f32 = 1.2;
const WALK_SPEED: f32 = 1.3;
const TURN_SPEED: f32 = 3.0; // radians per second
const JUMP_SPEED: f32 = 8.0; // just over one block high
const GRAVITY: f32 = 28.0;
/// How far a sheep's feet are below the water when it floats.
const FLOATING_DEPTH: f32 = 0.6;
/// The deepest drop they walk down, in blocks.
const DEEPEST_DROP: i32 = 2;

/// Seconds between bleats: at least this many, and up to so many more.
const QUIET_TIME: (f32, f32) = (9.0, 26.0);
/// Falling into water faster than this makes a splash.
const SPLASH_SPEED: f32 = 3.0;

/// Seconds that sheep can be taken back.
const MEMORY: f64 = 60.0;
/// Seconds between remembered moments. What is in between is filled in smoothly.
const MEMORY_STEP: f64 = 0.05;
/// How much faster than normal they go back in time, for the whole world and in a bubble.
const REWIND_SPEED: f64 = 3.0;
const BUBBLE_SPEED: f64 = 2.0;

/// Everything about a sheep that can be seen.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Pose {
    feet: Vec3,
    yaw: f32,
    /// Where the legs are in their swing, in radians, and how far they swing.
    stride: f32,
    swing: f32,
    /// How far the head is down to eat, from 0 to 1.
    grazing: f32,
}

impl Pose {
    fn blend(self, other: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            feet: self.feet.lerp(other.feet, t),
            yaw: self.yaw + angle_between(self.yaw, other.yaw) * t,
            stride: mix(self.stride, other.stride),
            swing: mix(self.swing, other.swing),
            grazing: mix(self.grazing, other.grazing),
        }
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        let half = Vec3::new(HALF_WIDTH, 0.0, HALF_WIDTH);
        (self.feet - half, self.feet + half + Vec3::Y * HEIGHT)
    }
}

/// The shortest way to turn from one direction to another.
pub fn angle_between(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

#[derive(Clone, Copy)]
struct Memory {
    time: f64,
    pose: Pose,
    /// The moment this really comes from: usually `time`, but an earlier one if a time bubble
    /// had taken the sheep back.
    source: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum Plan {
    Stand,
    Graze,
    /// Walk in this direction.
    Walk(f32),
}

struct Sheep {
    /// The chunk it appeared in.
    home: ChunkPos,
    pose: Pose,
    fall_velocity: f32,
    push: Vec3,
    on_ground: bool,
    against_wall: bool,
    plan: Plan,
    /// Seconds until it thinks of something else.
    plan_time: f32,
    random_state: u32,
    /// Which of the bleats is its own.
    voice: usize,
    /// Where it has been, oldest first. Never empty.
    trail: VecDeque<Memory>,
    /// In a time bubble, the moment it has been taken back to.
    bubble_time: Option<f64>,
    /// When it began to bleat, oldest first, and the seconds until it does so again.
    bleats: VecDeque<f64>,
    quiet_time: f32,
}

/// A sound a sheep makes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Noise {
    pub effect: Effect,
    /// Each sheep has its own.
    pub voice: usize,
    pub source: Vec3,
    /// Where in the sound to begin, in seconds. Infinite for its end, to play it backwards.
    pub age: f32,
    /// Whether it plays backwards while time runs forwards.
    pub in_bubble: bool,
}

/// All the sheep in the loaded part of the world.
#[derive(Default)]
pub struct Flock {
    sheep: Vec<Sheep>,
    /// Seconds. Goes backwards when time does.
    now: f64,
    /// When the player's edits were made, as the time and the number of edits from then on.
    edits: VecDeque<(f64, usize)>,
    /// What they can be heard doing. Taken out by whoever plays the sounds.
    pub noises: Vec<Noise>,
}

impl Flock {
    /// Adds the sheep that live in a chunk, unless they are still around.
    pub fn populate(&mut self, world: &World, seed: u32, home: ChunkPos) {
        if self.sheep.iter().any(|sheep| sheep.home == home) {
            return;
        }
        let chunk_seed = hash(seed ^ 0x5EE9_0001, IVec2::new(home.0, home.1));
        if chunk_seed % 1000 >= FLOCK_CHANCE {
            return;
        }
        let random = |n: i32| hash(chunk_seed, IVec2::new(n, 0));
        let count = FLOCK_SIZES.start() + random(0) % (FLOCK_SIZES.end() - FLOCK_SIZES.start() + 1);
        for n in 1..=count as i32 {
            let place = random(n);
            let x = home.0 * WIDTH as i32 + (place % WIDTH as u32) as i32;
            let z = home.1 * WIDTH as i32 + (place / 256 % WIDTH as u32) as i32;
            let y = world.surface(x, z);
            if world.get(x, y - 1, z) == Block::Grass && world.get(x, y, z) == Block::Air {
                let feet = Vec3::new(x as f32 + 0.5, y as f32, z as f32 + 0.5);
                self.sheep.push(Sheep::new(home, feet, place, self.now));
            }
        }
    }

    /// Drops the sheep in chunks that are no longer loaded.
    pub fn drop_unloaded(&mut self, world: &World) {
        self.sheep.retain(|sheep| {
            let pos = sheep.pose.feet.floor().as_ivec3();
            world.chunk(chunk_at(pos.x, pos.z)).is_some()
        });
    }

    /// Whether any sheep can be taken back further.
    pub fn has_past(&self) -> bool {
        self.sheep.iter().any(|sheep| sheep.trail[0].time < self.now)
    }

    /// Whether a sheep is where a block would go.
    pub fn is_in_the_way(&self, block: IVec3) -> bool {
        self.touches(block.as_vec3(), block.as_vec3() + 1.0)
    }

    /// The same for a box with these opposite corners.
    pub fn touches(&self, low: Vec3, high: Vec3) -> bool {
        self.sheep.iter().any(|sheep| {
            let (min, max) = sheep.pose.bounds();
            min.cmplt(high).all() && max.cmpgt(low).all()
        })
    }

    /// Throws sheep away from a blast, harder the closer they are, up to `range` blocks away.
    pub fn knock_back(&mut self, blast: Vec3, range: f32, speed: f32) {
        for sheep in &mut self.sheep {
            let away = sheep.pose.feet + Vec3::Y * HEIGHT / 2.0 - blast;
            let strength = speed * (1.0 - away.length() / range).max(0.0);
            let velocity = away.normalize_or(Vec3::Y) * strength;
            sheep.push += velocity.with_y(0.0);
            sheep.fall_velocity += velocity.y.max(0.0) * 0.5 + strength * 0.4;
            if strength > 1.0 {
                sheep.quiet_time = sheep.random() * 0.5; // complains
            }
        }
    }

    /// Lets time pass. `edits` is how many edits the player has made so far. In a `bubble`,
    /// given by its centre and radius, time runs backwards.
    pub fn live(&mut self, world: &World, dt: f32, edits: usize, bubble: Option<(Vec3, f32)>) {
        self.now += dt as f64;
        if self.edits.back().map(|(_, count)| *count) != Some(edits) {
            self.edits.push_back((self.now, edits));
        }
        while self.edits.front().is_some_and(|(time, _)| *time < self.now - MEMORY) {
            self.edits.pop_front();
        }
        for sheep in &mut self.sheep {
            let before = sheep.pose.feet;
            if bubble.is_some_and(|(centre, radius)| sheep.pose.feet.distance(centre) < radius) {
                let from = sheep.bubble_time.unwrap_or(self.now);
                sheep.go_back_in_bubble(dt);
                let to = sheep.bubble_time.unwrap_or(from);
                self.noises.extend(sheep.noises_backwards(world, before, dt, from, to, true));
            } else {
                sheep.bubble_time = None;
                sheep.live(world, dt);
                if sheep.bleats(self.now, dt) {
                    self.noises.push(sheep.noise(Effect::Bleat, 0.0, false));
                }
                if sheep.falls_in(world, before, sheep.pose.feet, dt) {
                    self.noises.push(sheep.noise(Effect::Splash, 0.0, false));
                }
            }
            sheep.escape_blocks(world);
            sheep.remember(self.now);
        }
        self.sheep.retain(|sheep| sheep.pose.feet.y > -30.0);
    }

    /// Lets time run backwards for all sheep. `edits` is how many of the player's edits are
    /// left, to keep sheep and blocks in step.
    pub fn rewind(&mut self, world: &World, dt: f32, edits: usize) {
        let from = self.now;
        // They hurry if edits from before this moment have been undone already, and wait if
        // the last one that is left was made at this moment.
        let next_edit = self.edits.iter().find(|(_, count)| *count > edits).map(|(time, _)| *time);
        let late = next_edit.map_or(0.0, |time| (self.now - time).max(0.0));
        let last_edit = self.edits.iter().skip(1).rev().find(|(_, count)| *count <= edits).map(|(time, _)| *time);
        let earliest = self.sheep.iter().map(|sheep| sheep.trail[0].time).fold(self.now, f64::min);
        let limit = if edits > 0 { last_edit.unwrap_or(earliest).max(earliest) } else { earliest };
        self.now = (self.now - (REWIND_SPEED + 2.0 * late) * dt as f64).max(limit);
        while self.edits.back().is_some_and(|(time, count)| *time > self.now && *count > edits) {
            self.edits.pop_back();
        }
        for sheep in &mut self.sheep {
            let before = sheep.pose.feet;
            sheep.go_back_to(self.now);
            self.noises.extend(sheep.noises_backwards(world, before, dt, from, self.now, false));
            while sheep.bleats.back().is_some_and(|time| *time > self.now) {
                sheep.bleats.pop_back();
            }
        }
    }

    /// `light` returns the daylight and the light of torches and crystals at a position.
    pub fn mesh(&self, mesh: &mut Mesh, light: impl Fn(Vec3) -> (f32, Glow)) {
        for sheep in &self.sheep {
            draw(mesh, &sheep.pose, light(sheep.pose.feet + Vec3::Y * 0.6));
        }
    }
}

impl Sheep {
    fn new(home: ChunkPos, feet: Vec3, random_state: u32, now: f64) -> Self {
        let yaw = (random_state >> 16) as f32 / 65536.0 * TAU;
        let pose = Pose { feet, yaw, stride: 0.0, swing: 0.0, grazing: 0.0 };
        Self {
            home,
            pose,
            fall_velocity: 0.0,
            push: Vec3::ZERO,
            on_ground: false,
            against_wall: false,
            plan: Plan::Stand,
            plan_time: 0.0,
            random_state,
            voice: (random_state >> 4) as usize % 64,
            trail: VecDeque::from([Memory { time: now, pose, source: now }]),
            bubble_time: None,
            bleats: VecDeque::new(),
            quiet_time: (random_state >> 8) as f32 / (1 << 24) as f32 * QUIET_TIME.1,
        }
    }

    /// From 0 to 1.
    fn random(&mut self) -> f32 {
        self.random_state = hash(self.random_state, IVec2::ONE);
        (self.random_state >> 8) as f32 / (1 << 24) as f32
    }

    /// Whether it begins to bleat now. Remembers when it does.
    fn bleats(&mut self, now: f64, dt: f32) -> bool {
        self.quiet_time -= dt;
        while self.bleats.front().is_some_and(|time| *time < now - MEMORY) {
            self.bleats.pop_front();
        }
        if self.quiet_time > 0.0 {
            return false;
        }
        self.quiet_time = QUIET_TIME.0 + QUIET_TIME.1 * self.random();
        self.bleats.push_back(now);
        true
    }

    /// Whether it falls into water between these two places.
    fn falls_in(&self, world: &World, above: Vec3, below: Vec3, dt: f32) -> bool {
        let is_wet = |feet: Vec3| world.is_under_water(feet + Vec3::Y * 0.2);
        above.y - below.y > SPLASH_SPEED * dt && !is_wet(above) && is_wet(below)
    }

    fn noise(&self, effect: Effect, age: f32, in_bubble: bool) -> Noise {
        Noise { effect, voice: self.voice, source: self.pose.feet + Vec3::Y, age, in_bubble }
    }

    /// The end of everything it did between two moments, the later one first.
    fn noises_backwards(&self, world: &World, before: Vec3, dt: f32, from: f64, to: f64, in_bubble: bool) -> Vec<Noise> {
        let ends = self.bleats.iter().map(|time| time + BLEAT_TIME as f64);
        let bleats = ends.filter(|end| (to..from).contains(end)).map(|_| Effect::Bleat);
        let splash = self.falls_in(world, self.pose.feet, before, dt).then_some(Effect::Splash);
        bleats.chain(splash).map(|effect| self.noise(effect, f32::INFINITY, in_bubble)).collect()
    }

    fn make_plan(&mut self) {
        let (choice, direction, time) = (self.random(), self.random() * TAU, self.random());
        (self.plan, self.plan_time) = match choice {
            0.0..0.45 => (Plan::Walk(direction), 2.0 + 4.0 * time),
            0.45..0.8 => (Plan::Graze, 3.0 + 4.0 * time),
            _ => (Plan::Stand, 1.0 + 2.0 * time),
        };
    }

    fn turn_around(&mut self) {
        let direction = self.pose.yaw + PI + (self.random() - 0.5) * 2.0;
        (self.plan, self.plan_time) = (Plan::Walk(direction), 1.5 + 2.0 * self.random());
    }

    fn live(&mut self, world: &World, dt: f32) {
        self.plan_time -= dt;
        if self.plan_time <= 0.0 {
            self.make_plan();
        }
        let feet = self.pose.feet;
        let floats = world.is_under_water(feet + Vec3::Y * 0.3);
        if floats && !matches!(self.plan, Plan::Walk(_)) {
            self.make_plan(); // no standing around in the water
        }

        let mut speed = 0.0;
        if let Plan::Walk(direction) = self.plan {
            let turn = angle_between(self.pose.yaw, direction);
            self.pose.yaw += turn.clamp(-TURN_SPEED * dt, TURN_SPEED * dt);
            if turn.abs() < 0.5 {
                speed = WALK_SPEED;
            }
        }
        let forward = Vec3::new(self.pose.yaw.sin(), 0.0, -self.pose.yaw.cos());
        if speed > 0.0 && self.on_ground && !floats {
            match look_ahead(world, feet, forward) {
                Ahead::Clear => {}
                Ahead::Step => self.fall_velocity = JUMP_SPEED,
                Ahead::Obstacle => {
                    self.turn_around();
                    speed = 0.0;
                }
            }
        }
        if floats && self.against_wall && self.fall_velocity < JUMP_SPEED / 2.0 {
            self.fall_velocity = JUMP_SPEED; // climbs out
        }

        let before = self.fall_velocity;
        self.fall_velocity = if floats && before < JUMP_SPEED / 2.0 {
            let surface = world.water_surface(feet).unwrap_or(feet.y);
            let target = ((surface - FLOATING_DEPTH - feet.y) * 3.0).clamp(-1.5, 3.0);
            target + (before - target) * (-6.0 * dt).exp()
        } else {
            (before - GRAVITY * dt).max(-60.0)
        };
        let drag = if self.on_ground { 8.0 } else { 1.0 };
        let slowdown = (-drag * dt).exp();
        let motion = forward * speed * dt
            + Vec3::Y * (before + self.fall_velocity) / 2.0 * dt
            + self.push * (1.0 - slowdown) / drag;
        self.push *= slowdown;

        let vertical = sweep(world, self.pose.bounds(), 1, motion.y);
        self.pose.feet.y += vertical;
        self.on_ground = vertical != motion.y && motion.y < 0.0;
        if vertical != motion.y {
            self.fall_velocity = 0.0;
        }
        self.against_wall = false;
        for axis in [0, 2] {
            let moved = sweep(world, self.pose.bounds(), axis, motion[axis]);
            self.pose.feet[axis] += moved;
            if moved != motion[axis] {
                self.push[axis] = 0.0;
                self.against_wall = true;
            }
        }

        self.pose.stride += speed * dt * 6.0;
        let ease = 1.0 - (-8.0 * dt).exp();
        self.pose.swing += ((speed / WALK_SPEED) - self.pose.swing) * ease;
        let grazing = if self.plan == Plan::Graze && self.on_ground { 1.0 } else { 0.0 };
        self.pose.grazing += (grazing - self.pose.grazing) * ease * 0.5;
    }

    /// If blocks have appeared where it is, lifts it to the first free spot above.
    fn escape_blocks(&mut self, world: &World) {
        if let Some(step) = way_out_of_door(world, self.pose.bounds()) {
            self.pose.feet += step;
        }
        while is_inside_blocks(world, self.pose.bounds()) {
            self.pose.feet.y = (self.pose.feet.y + 1e-3).floor() + 1.0;
            self.fall_velocity = 0.0;
        }
    }

    fn remember(&mut self, now: f64) {
        let last = self.trail[self.trail.len() - 1];
        if now - last.time >= MEMORY_STEP {
            self.trail.push_back(Memory { time: now, pose: self.pose, source: self.bubble_time.unwrap_or(now) });
        }
        while self.trail.len() > 1 && self.trail[1].time < now - MEMORY {
            self.trail.pop_front();
        }
    }

    /// Where it was at some moment. The oldest memory stands for everything before it.
    fn recall(&self, time: f64) -> Memory {
        let after = self.trail.partition_point(|memory| memory.time <= time);
        let (Some(before), next) = (after.checked_sub(1).map(|i| self.trail[i]), self.trail.get(after)) else {
            return self.trail[0];
        };
        let Some(next) = next else { return before };
        let t = (time - before.time) / (next.time - before.time);
        Memory {
            time,
            pose: before.pose.blend(next.pose, t as f32),
            source: before.source + (next.source - before.source) * t,
        }
    }

    /// Forgets everything after some moment and goes back to it.
    fn go_back_to(&mut self, time: f64) {
        let then = self.recall(time);
        while self.trail.len() > 1 && self.trail[self.trail.len() - 1].time >= time {
            self.trail.pop_back();
        }
        if self.trail[self.trail.len() - 1].time < time {
            self.trail.push_back(then);
        }
        self.settle(then.pose);
    }

    fn go_back_in_bubble(&mut self, dt: f32) {
        let time = self.bubble_time.unwrap_or(self.trail[self.trail.len() - 1].source);
        let then = self.recall((time - BUBBLE_SPEED * dt as f64).max(self.trail[0].time));
        // If an earlier bubble had already taken it back then, this one goes on from there.
        self.bubble_time = Some(then.source.min(then.time));
        self.settle(then.pose);
    }

    /// Takes on a pose from the past, at rest.
    fn settle(&mut self, pose: Pose) {
        self.pose = pose;
        self.fall_velocity = 0.0;
        self.push = Vec3::ZERO;
        (self.plan, self.plan_time) = (Plan::Stand, 0.5);
    }
}

enum Ahead {
    Clear,
    /// One block up.
    Step,
    /// A wall, water or a deep drop.
    Obstacle,
}

fn look_ahead(world: &World, feet: Vec3, forward: Vec3) -> Ahead {
    let pos = (feet + forward * (HALF_WIDTH + 0.5) + Vec3::Y * 0.1).floor().as_ivec3();
    let above_head = feet.floor().as_ivec3() + IVec3::Y * 2;
    let block = |pos: IVec3| world.get(pos.x, pos.y, pos.z);
    if matches!(block(pos), Block::Door(_)) {
        return Ahead::Obstacle;
    }
    if block(pos).is_solid() {
        let has_room = [pos + IVec3::Y, pos + IVec3::Y * 2, above_head].iter().all(|pos| !block(*pos).is_solid());
        return if has_room { Ahead::Step } else { Ahead::Obstacle };
    }
    // The first thing below that isn't air.
    let ground = (0..=DEEPEST_DROP + 1).map(|depth| block(pos - IVec3::Y * depth)).find(|block| !matches!(block, Block::Air | Block::Torch(_) | Block::Sapling));
    if ground.is_some_and(|block| block.is_solid()) { Ahead::Clear } else { Ahead::Obstacle }
}

/// Puts a sheep together from boxes.
fn draw(mesh: &mut Mesh, pose: &Pose, light: (f32, Glow)) {
    // At yaw 0 it faces north, towards negative z.
    let turn = Quat::from_rotation_y(-pose.yaw);
    let mut part = |low: [f32; 3], high: [f32; 3], joint: Vec3, tilt: f32, skin: fn([i32; 3]) -> Texture| {
        let bend = Quat::from_rotation_x(tilt);
        let place = |point: Vec3| pose.feet + turn * (joint + bend * point);
        mesh::add_box(mesh, Vec3::from(low), Vec3::from(high), place, turn * bend, light, |normal| Some(skin(normal)));
    };
    let head = |normal: [i32; 3]| match normal {
        [0, 0, -1] => Texture::SheepFace,
        [0, 1, 0] | [0, 0, 1] => Texture::Wool,
        _ => Texture::SheepSkin,
    };
    part([-0.34, 0.0, -0.55], [0.34, 0.62, 0.5], Vec3::new(0.0, 0.45, 0.0), 0.0, |_| Texture::Wool);
    // The head bends down and reaches for the grass.
    let nod = -0.9 * pose.grazing;
    let neck = Vec3::new(0.0, 0.95 - 0.45 * pose.grazing, -0.5 - 0.12 * pose.grazing);
    part([-0.22, -0.22, -0.42], [0.22, 0.26, 0.05], neck, nod, head);
    for (x, z, opposite) in [(-0.2, -0.38, 1.0), (0.2, -0.38, -1.0), (-0.2, 0.34, -1.0), (0.2, 0.34, 1.0)] {
        let tilt = opposite * pose.swing * 0.6 * pose.stride.sin();
        part([-0.09, -0.48, -0.09], [0.09, 0.05, 0.09], Vec3::new(x, 0.48, z), tilt, |_| Texture::SheepSkin);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// Grass at y = 9, with a pond, a pit and some steps and walls.
    fn meadow() -> World {
        let mut world = World::empty();
        for x in -16..16i32 {
            for z in -16..16i32 {
                world.set(IVec3::new(x, 9, z), Block::Grass);
                if x.abs() == 15 || z.abs() == 15 || (x == 5 && z > 4) {
                    world.set(IVec3::new(x, 10, z), Block::Stone);
                    world.set(IVec3::new(x, 11, z), Block::Stone);
                }
                if x < -8 && z < -8 {
                    world.set(IVec3::new(x, 9, z), Block::Water);
                    world.set(IVec3::new(x, 8, z), Block::Dirt);
                }
                if x > 8 && z < -8 {
                    world.set(IVec3::new(x, 9, z), Block::Air);
                }
                if x > 9 && z > 9 {
                    world.set(IVec3::new(x, 10, z), Block::Dirt);
                }
            }
        }
        world
    }

    fn flock(places: &[(f32, f32)]) -> Flock {
        let sheep = places.iter().enumerate().map(|(i, (x, z))| Sheep::new((0, 0), Vec3::new(*x, 10.0, *z), i as u32, 0.0));
        Flock { sheep: sheep.collect(), ..Flock::default() }
    }

    fn places(flock: &Flock) -> Vec<Vec3> {
        flock.sheep.iter().map(|sheep| sheep.pose.feet).collect()
    }

    #[test]
    fn wander_about_without_falling_or_getting_wet() {
        let world = meadow();
        for dt in [DT, 1.0 / 20.0] {
            let mut flock = flock(&[(0.5, 0.5), (3.5, 2.5), (-4.5, 6.5), (0.5, -5.5), (8.5, 8.5), (-6.5, -6.5)]);
            let start = places(&flock);
            let mut furthest = 0f32;
            for _ in 0..(180.0 / dt) as u32 {
                flock.live(&world, dt, 0, None);
                for (feet, start) in places(&flock).into_iter().zip(&start) {
                    assert!(feet.y >= 9.99, "fell to {feet}");
                    assert!(!world.is_under_water(feet));
                    furthest = furthest.max(feet.distance(*start));
                }
            }
            assert!(furthest > 8.0, "hardly moved: {furthest}");
        }
    }

    #[test]
    fn retrace_their_steps_when_time_runs_backwards() {
        let world = meadow();
        let mut flock = flock(&[(0.5, 0.5), (-4.5, 6.5)]);
        let mut seen = vec![(flock.now, places(&flock))];
        for i in 0..1200 {
            if i == 600 {
                flock.knock_back(Vec3::new(0.0, 9.0, 0.0), 14.0, 24.0);
            }
            flock.live(&world, DT, 0, None);
            seen.push((flock.now, places(&flock)));
        }
        let mut steps = 0;
        while flock.has_past() {
            flock.rewind(&world, DT, 0);
            let (_, then) = seen.iter().min_by(|a, b| (a.0 - flock.now).abs().total_cmp(&(b.0 - flock.now).abs())).unwrap();
            for (feet, then) in places(&flock).iter().zip(then) {
                assert!(feet.distance(*then) < 0.4, "{feet} instead of {then} at {}", flock.now);
            }
            steps += 1;
        }
        assert!((390..=410).contains(&steps), "{steps}"); // a third of the time it took
        assert_eq!(places(&flock), seen[0].1);
    }

    #[test]
    fn go_back_in_step_with_the_edits() {
        let world = meadow();
        let mut flock = flock(&[(0.5, 0.5)]);
        // One edit after five seconds, and ten more after ten.
        for i in 0..900 {
            let edits = if i < 300 { 1 } else if i < 600 { 2 } else { 12 };
            flock.live(&world, DT, edits, None);
        }
        // They don't go back beyond an edit that is still there.
        for _ in 0..600 {
            flock.rewind(&world, DT, 12);
        }
        assert!((flock.now - 10.0).abs() < 0.05, "{}", flock.now);
        // They catch up when all are undone at once.
        for _ in 0..90 {
            flock.rewind(&world, DT, 1);
        }
        assert!(flock.now < 5.1, "{}", flock.now);
        for _ in 0..200 {
            flock.rewind(&world, DT, 0);
        }
        assert!(!flock.has_past());
    }

    #[test]
    fn bubbles_take_back_only_the_sheep_inside_and_go_on_where_they_stopped() {
        let world = meadow();
        let mut flock = flock(&[(0.5, 0.5), (-4.5, 6.5)]);
        let start = places(&flock);
        for _ in 0..1200 {
            flock.live(&world, DT, 0, None);
        }
        let end = places(&flock);
        let bubble = |flock: &Flock| Some((flock.sheep[0].pose.feet, 0.1));
        let others_time = |flock: &Flock| flock.sheep[1].bubble_time;
        for round in 0..2 {
            // Five seconds in a bubble that follows the first sheep take it back ten.
            for _ in 0..300 {
                let bubble = bubble(&flock);
                flock.live(&world, DT, 0, bubble);
                assert_eq!(others_time(&flock), None);
            }
            let time = flock.sheep[0].bubble_time.unwrap();
            assert!((time - 10.0 * (1 - round) as f64).abs() < 0.3, "at {time} after bubble {round}");
            if round == 0 {
                flock.live(&world, DT, 0, None);
            }
        }
        assert!(flock.sheep[0].pose.feet.distance(start[0]) < 0.3);
        // Rewinding the whole world undoes the bubbles as well.
        while flock.now > 20.0 {
            flock.rewind(&world, DT, 0);
        }
        assert!(flock.sheep[0].pose.feet.distance(end[0]) < 0.4);
    }

    #[test]
    fn are_heard_again_backwards() {
        let world = meadow();
        let mut flock = flock(&[(0.5, 0.5), (-4.5, 6.5), (3.5, 2.5)]);
        for i in 0..2400 {
            if i == 1200 {
                flock.knock_back(Vec3::new(0.0, 9.0, 0.0), 14.0, 24.0);
            }
            flock.live(&world, DT, 0, None);
        }
        for _ in 0..60 {
            for sheep in &mut flock.sheep {
                sheep.quiet_time = 100.0; // so that everything has ended
            }
            flock.live(&world, DT, 0, None);
        }
        let mut heard = std::mem::take(&mut flock.noises);
        assert!((4..=16).contains(&heard.len()), "{}", heard.len());
        assert!(heard.iter().all(|noise| noise.age == 0.0));
        while flock.has_past() {
            flock.rewind(&world, DT, 0);
        }
        heard.reverse();
        let again = std::mem::take(&mut flock.noises);
        let summary = |noises: &[Noise]| noises.iter().map(|noise| (noise.effect, noise.voice)).collect::<Vec<_>>();
        assert_eq!(summary(&heard), summary(&again));
        assert!(again.iter().all(|noise| noise.age == f32::INFINITY && !noise.in_bubble));
        assert!(flock.sheep.iter().all(|sheep| sheep.bleats.is_empty()));
    }

    #[test]
    fn swim_ashore() {
        let mut world = meadow();
        for x in -15..15 {
            for z in -15..15 {
                for y in 10..=11 {
                    world.set(IVec3::new(x, y, z), if x > 4 { Block::Stone } else { Block::Water });
                }
            }
        }
        let mut flock = flock(&[(0.5, 0.5), (2.5, 5.5), (3.5, -3.5)]);
        let mut landed = 0;
        for _ in 0..(120.0 / DT) as u32 {
            flock.live(&world, DT, 0, None);
            assert!(places(&flock).iter().all(|feet| feet.y > 9.9));
            landed = landed.max(places(&flock).iter().filter(|feet| feet.y >= 12.0).count());
        }
        assert!(landed >= 1);
    }
}
