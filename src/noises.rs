//! What the player hears of their own steps and of the wind and water around them.

use glam::{IVec3, Vec3};

use crate::{
    chunk::Block,
    player::Player,
    sound::Effect,
    terrain::WATER_LEVEL,
    world::World,
};

/// Blocks between two footsteps, and between two strokes when swimming.
const STRIDE: f32 = 2.1;
const STROKE: f32 = 2.6;
/// Falling faster than this makes a noise, in blocks per second.
const NOISY_FALL: f32 = 5.0;

/// How far away lapping water can be heard, and the distance between the places to look for it.
const WATER_RANGE: i32 = 24;
const WATER_SPACING: usize = 3;

/// Listens to how the player moves.
#[derive(Default)]
pub struct Footsteps {
    feet: Option<Vec3>,
    /// Since the last step or stroke.
    distance: f32,
    /// Upwards speed in the last frame.
    rising: f32,
    was_on_ground: bool,
    was_wet: bool,
}

impl Footsteps {
    /// Call every frame after the player has moved. Returns a sound to make and how loud it is.
    pub fn update(&mut self, world: &World, player: &Player, dt: f32) -> Option<(Effect, f32)> {
        let moved = player.feet - self.feet.replace(player.feet).unwrap_or(player.feet);
        let is_wet = world.is_under_water(player.feet + Vec3::Y * 0.4);
        let falling = -self.rising;
        let (was_wet, was_on_ground) = (self.was_wet, self.was_on_ground);
        self.rising = moved.y / dt.max(1e-4);
        self.was_wet = is_wet;
        self.was_on_ground = player.on_ground;
        if player.flying || moved.length() > 5.0 {
            self.distance = 0.0; // flying, or put somewhere else
            return None;
        }

        let loudness = (falling / 15.0).clamp(0.3, 1.0);
        if is_wet && !was_wet && falling > NOISY_FALL {
            self.distance = 0.0;
            return Some((Effect::Splash, loudness));
        }
        if player.on_ground && !was_on_ground && falling > NOISY_FALL {
            self.distance = 0.0;
            return Some((step_on(ground(world, player.feet)), loudness));
        }
        if !player.on_ground && !is_wet {
            return None;
        }
        self.distance += moved.with_y(0.0).length();
        if self.distance < if is_wet { STROKE } else { STRIDE } {
            return None;
        }
        self.distance = 0.0;
        match is_wet {
            true if world.is_under_water(player.eye()) => None, // nothing splashes down there
            true => Some((Effect::Splash, 0.2)),
            false => Some((step_on(ground(world, player.feet)), 0.45)),
        }
    }
}

/// The block someone stands on, also when only the edge of their feet is on it.
fn ground(world: &World, feet: Vec3) -> Block {
    [(0.0, 0.0), (-0.3, -0.3), (0.3, -0.3), (-0.3, 0.3), (0.3, 0.3)]
        .into_iter()
        .map(|(x, z)| (feet + Vec3::new(x, -0.1, z)).floor().as_ivec3())
        .map(|pos: IVec3| world.get(pos.x, pos.y, pos.z))
        .find(|block| block.body().is_some())
        .unwrap_or(Block::Dirt)
}

fn step_on(block: Block) -> Effect {
    match block {
        Block::Grass | Block::Dirt | Block::Leaves => Effect::StepSoft,
        Block::Wood | Block::Door(_) => Effect::StepWood,
        _ => Effect::StepHard,
    }
}

/// How loud lapping water is, from 0 to 1, and the direction it comes from. The direction is
/// shorter than 1 if there is water on several sides.
pub fn water_near(world: &World, ear: Vec3) -> (f32, Vec3) {
    let here = ear.floor().as_ivec3();
    let (mut loudest, mut direction, mut total) = (0f32, Vec3::ZERO, 0.0);
    for x in (-WATER_RANGE..=WATER_RANGE).step_by(WATER_SPACING) {
        for z in (-WATER_RANGE..=WATER_RANGE).step_by(WATER_SPACING) {
            // Water lies right on top of whatever keeps out the light.
            let (x, z) = (here.x + x, here.z + z);
            let Some(bottom) = world.height(x, z) else { continue };
            if world.get(x, bottom as i32, z) != Block::Water {
                continue;
            }
            let away = Vec3::new(x as f32 + 0.5, WATER_LEVEL as f32 + 1.0, z as f32 + 0.5) - ear;
            let loudness = (1.0 - away.length() / WATER_RANGE as f32).max(0.0).powi(2);
            loudest = loudest.max(loudness);
            direction += away.normalize_or_zero() * loudness;
            total += loudness;
        }
    }
    (loudest, if total > 0.0 { direction / total } else { Vec3::ZERO })
}

/// How loud the wind is, from 0 to 1, for someone at this height who sees this much daylight.
pub fn wind_at(height: f32, daylight: f32, speed: f32) -> f32 {
    let altitude = ((height - 60.0) / 60.0).clamp(0.0, 1.0);
    ((0.25 + 0.5 * altitude + (speed / 60.0).min(0.4)) * daylight).min(1.0)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use winit::keyboard::KeyCode;

    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// Everything heard while holding some keys for some seconds.
    fn listen(world: &World, player: &mut Player, keys: &[KeyCode], seconds: f32) -> Vec<(Effect, f32)> {
        let keys = HashSet::from_iter(keys.iter().copied());
        let mut footsteps = Footsteps::default();
        (0..(seconds / DT) as u32)
            .filter_map(|_| {
                player.update(world, &keys, 0.0, DT);
                footsteps.update(world, player, DT)
            })
            .collect()
    }

    fn floor(block: Block) -> World {
        let mut world = World::empty();
        for x in -3..3 {
            for z in -15..15 {
                world.set(IVec3::new(x, 9, z), block);
            }
        }
        world
    }

    #[test]
    fn steps_depend_on_the_ground_and_the_distance() {
        for (block, effect) in
            [(Block::Grass, Effect::StepSoft), (Block::Stone, Effect::StepHard), (Block::Wood, Effect::StepWood)]
        {
            let mut player = Player::new(Vec3::new(0.5, 10.0, 13.0));
            let heard = listen(&floor(block), &mut player, &[KeyCode::KeyW], 4.0); // 18 blocks
            assert!((7..=9).contains(&heard.len()), "{}", heard.len());
            assert!(heard.iter().all(|(heard, _)| *heard == effect));
        }
    }

    #[test]
    fn standing_and_flying_are_silent_but_landing_is_not() {
        let world = floor(Block::Grass);
        let mut player = Player::new(Vec3::new(0.5, 10.0, 13.0));
        assert_eq!(listen(&world, &mut player, &[], 1.0), []);
        player.flying = true;
        assert_eq!(listen(&world, &mut player, &[KeyCode::KeyW], 1.0), []);
        let mut player = Player::new(Vec3::new(0.5, 16.0, 0.5));
        let heard = listen(&world, &mut player, &[], 2.0);
        assert!(matches!(heard[..], [(Effect::StepSoft, loudness)] if loudness > 0.8), "{heard:?}");
    }

    #[test]
    fn falling_into_water_splashes_once() {
        let mut world = floor(Block::Dirt);
        for x in -3..3 {
            for z in -15..15 {
                for y in 10..14 {
                    world.set(IVec3::new(x, y, z), Block::Water);
                }
            }
        }
        let mut player = Player::new(Vec3::new(0.5, 18.0, 0.5));
        let heard = listen(&world, &mut player, &[KeyCode::Space], 4.0);
        assert!(matches!(heard[..], [(Effect::Splash, _)]), "{heard:?}");
    }

    #[test]
    fn water_is_loudest_up_close_and_comes_from_its_side() {
        let mut world = World::empty();
        for x in 0..12 {
            for z in -12..12 {
                world.set(IVec3::new(x, WATER_LEVEL as i32 - 1, z), Block::Dirt);
                world.set(IVec3::new(x, WATER_LEVEL as i32, z), Block::Water);
            }
        }
        let at = |x: f32| water_near(&world, Vec3::new(x, WATER_LEVEL as f32 + 2.6, 0.5));
        let (near, direction) = at(-2.5);
        let (far, _) = at(-12.5);
        assert!(near > 0.6 && far < near / 2.0 && far > 0.0, "{near} {far}");
        assert!(direction.x > 0.5);
        assert_eq!(at(-40.0).0, 0.0);
    }

    #[test]
    fn wind_is_stronger_up_high_and_silent_in_caves() {
        assert!(wind_at(120.0, 1.0, 0.0) > wind_at(62.0, 1.0, 0.0) * 2.0);
        assert_eq!(wind_at(120.0, 0.0, 20.0), 0.0);
    }
}
