//! Your past self. While time runs backwards, a see-through figure walks back along your path.
//! Once you let go it does again what you did the first time, as you stand by and watch.

use std::collections::{HashMap, VecDeque};

use glam::{IVec3, Quat, Vec3};

use crate::{
    chunk::Block,
    door::add_door,
    mesh::{self, Mesh, add_box, add_cube},
    sheep::angle_between,
    textures::Texture,
    world::World,
};

/// Seconds that are remembered, not counting the time you stood still.
const MEMORY: f32 = 300.0;
/// Seconds between remembered moments. What is in between is filled in smoothly.
const MEMORY_STEP: f32 = 0.05;
/// How much faster than you it moves during time travel at first.
const TRAVEL_SPEED: f32 = 3.0;
/// Further apart than this, two moments aren't joined by a path.
const LONGEST_STEP: f32 = 5.0;
/// Only shows again what took at least this many seconds.
const SHORTEST_REPLAY: f32 = 1.0;
/// Seconds to appear and to vanish.
const FADE_IN: f32 = 0.3;
const FADE_OUT: f32 = 1.2;
/// Seconds an arm takes to come down again.
const REACH_TIME: f32 = 0.35;

/// Everything about you that can be seen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    pub feet: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    /// What you hold.
    pub block: Block,
    /// Where the legs are in their swing, in radians, and how far they swing.
    stride: f32,
    swing: f32,
    /// How far an arm is stretched out, from 0 to 1.
    reach: f32,
}

impl Pose {
    pub fn new(feet: Vec3, yaw: f32, pitch: f32, block: Block) -> Self {
        Self { feet, yaw, pitch, block, stride: 0.0, swing: 0.0, reach: 0.0 }
    }

    fn blend(self, other: Self, t: f32) -> Self {
        if self.feet.distance(other.feet) > LONGEST_STEP {
            return if t < 0.5 { self } else { other };
        }
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            feet: self.feet.lerp(other.feet, t),
            yaw: self.yaw + angle_between(self.yaw, other.yaw) * t,
            pitch: mix(self.pitch, other.pitch),
            block: if t < 0.5 { self.block } else { other.block },
            stride: mix(self.stride, other.stride),
            swing: mix(self.swing, other.swing),
            reach: mix(self.reach, other.reach),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Memory {
    pose: Pose,
    /// How many edits had been made by then.
    edits: usize,
    /// Seconds since the moment before this one.
    step: f32,
}

/// Your past self doing again what was undone.
struct Replay {
    /// What is still to come.
    path: VecDeque<Memory>,
    before: Memory,
    /// Seconds since `before`.
    age: f32,
    /// The undone edits that are still to come, and the number of the first.
    edits: VecDeque<(IVec3, Block)>,
    next_edit: usize,
    /// The blocks it has placed again. They aren't really there.
    blocks: HashMap<IVec3, Block>,
}

#[derive(Default)]
pub struct Ghost {
    /// Up to the current point in time, latest last.
    past: VecDeque<Memory>,
    /// What was gone back over, soonest last.
    future: Vec<Memory>,
    /// How many seconds `past` covers.
    past_length: f32,
    /// Seconds since the last memory while living, or gone beyond it during time travel.
    pending: f32,
    /// How you move at the moment.
    stride: f32,
    swing: f32,
    reach: f32,
    last_feet: Option<Vec3>,
    is_travelling: bool,
    replay: Option<Replay>,
    /// What can be seen, and how well, from 0 to 1.
    shown: Option<Pose>,
    opacity: f32,
}

impl Ghost {
    /// Whether it can go back or forward any further.
    pub fn has_past(&self) -> bool {
        self.past.len() > 1
    }

    pub fn has_future(&self) -> bool {
        !self.future.is_empty()
    }

    /// You break or place something.
    pub fn reach_out(&mut self) {
        self.reach = 1.0;
    }

    /// Lets time pass normally for you, being in this pose. `edits` is how many edits have been
    /// made, and `undone` are those that were taken back.
    pub fn live(&mut self, dt: f32, mut pose: Pose, on_ground: bool, edits: usize, undone: impl Iterator<Item = (IVec3, Block)>) {
        if std::mem::take(&mut self.is_travelling) {
            self.pending = 0.0;
            self.last_feet = None;
            self.start_replay(edits, undone);
        }
        let moved = self.last_feet.map_or(0.0, |last| (pose.feet - last).with_y(0.0).length());
        self.last_feet = Some(pose.feet);
        if moved < LONGEST_STEP {
            self.stride += moved * 2.4;
            let speed = if on_ground { (moved / dt.max(1e-4) / 4.5).min(1.2) } else { 0.15 };
            self.swing += (speed - self.swing) * (1.0 - (-10.0 * dt).exp());
        }
        self.reach = (self.reach - dt / REACH_TIME).max(0.0);
        (pose.stride, pose.swing, pose.reach) = (self.stride, self.swing, self.reach);
        self.remember(dt, pose, edits);
        self.play(dt);
    }

    fn remember(&mut self, dt: f32, pose: Pose, edits: usize) {
        if let Some(last) = self.past.back() {
            if edits != last.edits {
                self.future.clear(); // changing the past replaces the old future
            }
            self.pending += dt;
            let looks_same = pose.feet.distance(last.pose.feet) < 0.01
                && (pose.yaw - last.pose.yaw).abs() + (pose.pitch - last.pose.pitch).abs() < 0.01
                && pose.reach == last.pose.reach;
            if edits == last.edits && (looks_same || self.pending < MEMORY_STEP) {
                self.pending = self.pending.min(MEMORY_STEP);
                return;
            }
        }
        let step = std::mem::take(&mut self.pending);
        self.past_length += step;
        self.past.push_back(Memory { pose, edits, step });
        while self.past_length > MEMORY && self.past.len() > 1 {
            self.past.pop_front();
            self.past_length -= self.past[0].step;
        }
    }

    /// Goes back in time. `edits` is how many edits are left, to keep it in step with the blocks,
    /// and `time` how long this has been going on.
    pub fn rewind(&mut self, dt: f32, edits: usize, time: f32) {
        self.start_travel();
        // It hurries if edits from before this moment have been undone already.
        let late: f32 = self.past.iter().rev().take_while(|memory| memory.edits > edits).map(|memory| memory.step).sum();
        self.pending += (TRAVEL_SPEED + time + 5.0 * late) * dt;
        while let [.., before, last] = self.past.make_contiguous() {
            // It waits if the last edit that is left was made at this moment.
            if self.pending < last.step || (before.edits < edits && last.edits >= edits && before.edits != last.edits) {
                break;
            }
            self.pending -= last.step;
            self.step_back();
        }
        let last = self.past.len().checked_sub(1).map(|last| self.past[last]);
        let before = self.past.len().checked_sub(2).map(|before| self.past[before]);
        self.shown = match (before, last) {
            (Some(before), Some(last)) => {
                self.pending = self.pending.min(last.step);
                Some(last.pose.blend(before.pose, if last.step > 0.0 { self.pending / last.step } else { 0.0 }))
            }
            _ => {
                self.pending = 0.0;
                last.map(|last| last.pose)
            }
        };
        self.appear(dt, self.has_past());
    }

    /// The same for going forward again.
    pub fn advance(&mut self, dt: f32, edits: usize, time: f32) {
        self.start_travel();
        let late: f32 = self.future.iter().rev().take_while(|memory| memory.edits <= edits).map(|memory| memory.step).sum();
        let is_behind = self.past.back().is_some_and(|last| last.edits < edits);
        self.pending += (TRAVEL_SPEED + time + if is_behind { 5.0 * late } else { 0.0 }) * dt;
        while let Some(next) = self.future.last() {
            if self.pending < next.step || next.edits > edits {
                break;
            }
            self.pending -= next.step;
            self.step_forward();
        }
        let last = self.past.back().map(|last| last.pose);
        self.shown = match (last, self.future.last()) {
            (Some(last), Some(next)) => {
                self.pending = self.pending.min(next.step);
                Some(last.blend(next.pose, if next.step > 0.0 { self.pending / next.step } else { 0.0 }))
            }
            _ => {
                self.pending = 0.0;
                last
            }
        };
        self.appear(dt, self.has_future());
    }

    fn start_travel(&mut self) {
        if !std::mem::replace(&mut self.is_travelling, true) {
            self.pending = 0.0;
            self.replay = None;
        }
    }

    fn step_back(&mut self) {
        if let Some(memory) = self.past.pop_back() {
            self.past_length -= memory.step;
            self.future.push(memory);
        }
    }

    fn step_forward(&mut self) {
        if let Some(memory) = self.future.pop() {
            self.past_length += memory.step;
            self.past.push_back(memory);
        }
    }

    fn start_replay(&mut self, edits: usize, undone: impl Iterator<Item = (IVec3, Block)>) {
        // Exactly to where the blocks are, however short the key was held.
        while self.past.len() > 1 && self.past.back().is_some_and(|last| last.edits > edits) {
            self.step_back();
        }
        while self.future.last().is_some_and(|next| next.edits <= edits && self.past.back().is_some_and(|last| last.edits < edits)) {
            self.step_forward();
        }
        let (Some(before), Some(end)) = (self.past.back(), self.future.first()) else { return };
        if self.future.iter().map(|memory| memory.step).sum::<f32>() < SHORTEST_REPLAY {
            return;
        }
        self.replay = Some(Replay {
            before: *before,
            path: self.future.iter().rev().copied().collect(),
            age: 0.0,
            edits: undone.take(end.edits.saturating_sub(edits)).collect(),
            next_edit: edits,
            blocks: HashMap::new(),
        });
    }

    /// Goes on with the replay, or lets it vanish.
    fn play(&mut self, dt: f32) {
        let Some(replay) = &mut self.replay else { return self.appear(dt, false) };
        self.shown = Some(replay.advance(dt));
        let goes_on = !replay.path.is_empty();
        self.appear(dt, goes_on);
        if self.opacity <= 0.0 {
            self.replay = None;
        }
    }

    fn appear(&mut self, dt: f32, is_active: bool) {
        let change = if is_active { dt / FADE_IN } else { -dt / FADE_OUT };
        self.opacity = (self.opacity + change).clamp(0.0, 1.0);
    }

    /// Its vertices have their opacity and brightness in the place of glow.
    pub fn mesh(&self, world: &World) -> Mesh {
        let mut mesh = Mesh::default();
        let Some(pose) = self.shown.filter(|_| self.opacity > 0.0) else { return mesh };
        draw(&mut mesh, &pose, self.opacity);
        for (pos, block) in self.replay.iter().flat_map(|replay| &replay.blocks) {
            let real = world.get(pos.x, pos.y, pos.z);
            if real.is_solid() || real == *block {
                continue; // something real is there
            }
            let light = (1.0, [self.opacity * 0.8, 0.8]);
            if let Block::Door(door) = block {
                add_door(&mut mesh, pos.as_vec3(), *door, light);
                continue;
            }
            let size = if block.is_solid() { 0.94 } else { 0.35 };
            let centre = pos.as_vec3() + Vec3::new(0.5, size / 2.0 + if block.is_solid() { 0.03 } else { 0.0 }, 0.5);
            let texture = |normal| mesh::face_texture(*block, normal);
            add_cube(&mut mesh.0, &mut mesh.1, centre, size, light, texture);
        }
        mesh
    }
}

impl Replay {
    fn advance(&mut self, dt: f32) -> Pose {
        self.age += dt;
        while let Some(next) = self.path.front().filter(|next| self.age >= next.step) {
            self.age -= next.step;
            self.before = *next;
            self.path.pop_front();
            while self.next_edit < self.before.edits {
                self.next_edit += 1;
                match self.edits.pop_front() {
                    Some((pos, Block::Air | Block::Water)) => _ = self.blocks.remove(&pos),
                    Some((pos, block)) => _ = self.blocks.insert(pos, block),
                    None => {}
                }
            }
        }
        let Some(next) = self.path.front() else { return self.before.pose };
        self.before.pose.blend(next.pose, self.age / next.step)
    }
}

/// Puts a person together from boxes.
fn draw(mesh: &mut Mesh, pose: &Pose, opacity: f32) {
    // At yaw 0 it faces north, towards negative z.
    let turn = Quat::from_rotation_y(-pose.yaw);
    let mut part = |low: [f32; 3], high: [f32; 3], joint: [f32; 3], tilt: f32, brightness: f32, skin: &dyn Fn([i32; 3]) -> Option<Texture>| {
        let bend = Quat::from_rotation_x(tilt);
        let place = |point: Vec3| pose.feet + turn * (Vec3::from(joint) + bend * point);
        add_box(mesh, Vec3::from(low), Vec3::from(high), place, turn * bend, (1.0, [opacity, brightness]), skin);
    };
    let plain = |_| Some(Texture::Snow);
    let head = |normal| Some(if normal == [0, 0, -1] { Texture::GhostFace } else { Texture::Snow });
    part([-0.22, 0.0, -0.22], [0.22, 0.44, 0.22], [0.0, 1.36, 0.0], pose.pitch, 1.0, &head);
    part([-0.24, 0.0, -0.13], [0.24, 0.66, 0.13], [0.0, 0.7, 0.0], 0.0, 0.7, &plain);
    let step = pose.swing * 0.75 * pose.stride.sin();
    for (x, tilt) in [(-0.12, step), (0.12, -step)] {
        part([-0.11, -0.7, -0.11], [0.11, 0.0, 0.11], [x, 0.7, 0.0], tilt, 0.5, &plain);
    }
    part([-0.09, -0.62, -0.09], [0.09, 0.04, 0.09], [-0.33, 1.3, 0.0], -step, 0.9, &plain);
    // The right arm holds the block, and stretches out in the direction of the eyes.
    let up = 0.35 + step * 0.5;
    let arm = up + (1.57 + pose.pitch - up) * pose.reach;
    part([-0.09, -0.62, -0.09], [0.09, 0.04, 0.09], [0.33, 1.3, 0.0], arm, 0.9, &plain);
    let held = |normal| mesh::face_texture(pose.block, normal);
    part([-0.11, -0.8, -0.2], [0.11, -0.58, 0.02], [0.33, 1.3, 0.0], arm, 1.0, &held);
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn at(x: f32) -> Pose {
        Pose::new(Vec3::new(x, 10.0, 0.0), 0.0, 0.0, Block::Stone)
    }

    /// Walks east for ten seconds at one block per second, placing a block above each of them.
    fn walker() -> (Ghost, Vec<(IVec3, Block)>) {
        let mut ghost = Ghost::default();
        let mut edits = Vec::new();
        for i in 0..600 {
            if i % 60 == 30 {
                edits.push((IVec3::new(i / 60, 14, 0), Block::Stone));
                ghost.reach_out();
            }
            ghost.live(DT, at(i as f32 * DT), true, edits.len(), [].into_iter());
        }
        (ghost, edits)
    }

    fn x(ghost: &Ghost) -> f32 {
        ghost.shown.unwrap().feet.x
    }

    #[test]
    fn it_retraces_your_steps_in_step_with_the_blocks() {
        let (mut ghost, _) = walker();
        assert_eq!(ghost.opacity, 0.0);
        let mut before = 10.0;
        // Nothing is undone yet, so it goes no further than the last block.
        for i in 0..120 {
            ghost.rewind(DT, 10, i as f32 * DT);
            assert!(x(&ghost) <= before + 1e-3);
            before = x(&ghost);
        }
        assert!((9.4..9.6).contains(&before), "{before}");
        assert_eq!(ghost.opacity, 1.0);
        for i in 0..60 {
            ghost.rewind(DT, 4, i as f32 * DT);
        }
        assert!((3.4..3.8).contains(&x(&ghost)), "{}", x(&ghost));
        for i in 0..300 {
            ghost.rewind(DT, 0, i as f32 * DT);
        }
        assert!(x(&ghost) < 0.1 && !ghost.has_past() && ghost.opacity == 0.0);
        // And forward again.
        for i in 0..120 {
            ghost.advance(DT, 6, i as f32 * DT);
        }
        assert!((5.4..6.6).contains(&x(&ghost)), "{}", x(&ghost));
        for i in 0..300 {
            ghost.advance(DT, 10, i as f32 * DT);
        }
        assert!(x(&ghost) > 9.9 && !ghost.has_future());
        assert!((ghost.past_length - ghost.past.iter().map(|memory| memory.step).sum::<f32>()).abs() < 0.01);
    }

    #[test]
    fn afterwards_it_does_everything_again_at_the_usual_speed() {
        let (mut ghost, edits) = walker();
        for i in 0..200 {
            ghost.rewind(DT, 4, i as f32 * DT);
        }
        let start = x(&ghost);
        let you = Pose::new(Vec3::new(50.0, 10.0, 0.0), 0.0, 0.0, Block::Dirt);
        let world = World::empty();
        for i in 0..180 {
            // Changing something in the meantime doesn't stop it.
            ghost.live(DT, you, true, if i < 60 { 4 } else { 5 }, edits[4..].iter().copied());
        }
        assert!((x(&ghost) - 3.5 - 3.0).abs() < 0.2, "from {start} to {}", x(&ghost));
        let mut blocks: Vec<_> = ghost.replay.as_ref().unwrap().blocks.keys().map(|pos| pos.x).collect();
        blocks.sort();
        assert!(blocks == [4, 5] || blocks == [4, 5, 6], "{blocks:?}");
        assert!(!ghost.has_future() && !ghost.mesh(&world).1.is_empty());
        for _ in 0..360 {
            ghost.live(DT, you, true, 5, [].into_iter());
        }
        assert!(ghost.replay.is_none() && ghost.mesh(&world).1.is_empty());
    }

    #[test]
    fn short_taps_and_standing_still_leave_no_ghost() {
        let (mut ghost, edits) = walker();
        ghost.rewind(DT, 10, DT);
        ghost.live(DT, at(10.0), true, 10, [].into_iter());
        assert!(ghost.replay.is_none());
        let (count, length) = (ghost.past.len(), ghost.past_length);
        for _ in 0..6000 {
            ghost.live(DT, at(10.0), true, edits.len(), [].into_iter());
        }
        assert!(ghost.past.len() < count + 20 && ghost.past_length < length + 1.0);
    }

    #[test]
    fn it_forgets_what_is_long_ago() {
        let mut ghost = Ghost::default();
        for i in 0..60 * 400 {
            ghost.live(DT, at(i as f32 * DT), true, 0, [].into_iter());
        }
        assert!((MEMORY - 1.0..=MEMORY).contains(&ghost.past_length));
        assert!(ghost.past.len() < 6100);
    }
}
