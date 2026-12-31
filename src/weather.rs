//! Rain and snow. When there are showers depends only on the seed and the time, and where each
//! drop is depends only on how far all of them have fallen, so both can run backwards.

use glam::{IVec2, Vec3};

use crate::{
    chunk::Block,
    daylight::Sky,
    mesh::{Mesh, Vertex},
    terrain::{WATER_LEVEL, hash, smoothstep},
    textures::Texture,
    water,
    world::World,
};

/// Time is divided into parts of this many seconds, with at most one shower in each.
const PART: f32 = 400.0;
const PARTS: u32 = 96;
/// After this long the weather repeats.
pub const CYCLE: f32 = PART * PARTS as f32;
/// How many of 100 parts have a shower.
const CHANCE: u32 = 50;
/// How long the shortest and the longest shower last, and how long they take to begin and end.
const SHORTEST: f32 = 110.0;
const LONGEST: f32 = 240.0;
const CHANGE: f32 = 30.0;

/// On land from this height up it snows instead.
const SNOW_LINE: f32 = 80.0;
/// How far around the player there are drops, and the height of the space they fall through before
/// they start again at the top.
const RADIUS: i32 = 13;
const SPAN: f32 = 18.0;
/// Most drops above one block.
const RAINDROPS: u32 = 4;
const SNOWFLAKES: u32 = 4;
/// Closer to the eye than this, drops would look huge.
const TOO_CLOSE: f32 = 1.5;
/// Blocks per second.
const RAIN_SPEED: f32 = 17.0;
const SNOW_SPEED: f32 = 2.2;

/// How hard it rains, from 0 to 1.
pub fn strength(seed: u32, time: f32) -> f32 {
    let time = time.rem_euclid(CYCLE);
    let part = (time / PART) as u32 % PARTS;
    let random = |n: i32| hash(seed ^ 0xC10D_0001, IVec2::new(part as i32, n));
    let fraction = |n| (random(n) % 1024) as f32 / 1023.0;
    // Every world begins with good weather, and sees its first shower soon after.
    if part == 0 || (part != 1 && random(0) % 100 >= CHANCE) {
        return 0.0;
    }
    let length = SHORTEST + (LONGEST - SHORTEST) * fraction(1);
    let since = time - part as f32 * PART - (PART - length) * fraction(2);
    let heaviness = 0.6 + 0.4 * fraction(3);
    heaviness * smoothstep(0.0, CHANGE, since) * smoothstep(0.0, CHANGE, length - since)
}

/// The same sky behind clouds.
pub fn behind_clouds(sky: Sky, clouds: f32) -> Sky {
    let grey = |color: Vec3, brightness: f32| {
        color.lerp(Vec3::new(0.93, 0.98, 1.08) * color.element_sum() / 3.0 * brightness, clouds)
    };
    Sky {
        light: grey(sky.light, 0.55),
        zenith: grey(sky.zenith, 0.6),
        horizon: grey(sky.horizon, 0.55),
        glow_strength: sky.glow_strength * (1.0 - 0.9 * clouds),
        stars: sky.stars * (1.0 - clouds),
        ..sky
    }
}

/// How far the drops have fallen.
#[derive(Clone, Copy, Default)]
struct Fallen {
    rain: f32,
    snow: f32,
}

impl Fallen {
    fn add(&mut self, seconds: f32) {
        // They are back where they were after the whole height.
        self.rain = (self.rain + RAIN_SPEED * seconds).rem_euclid(SPAN);
        self.snow = (self.snow + SNOW_SPEED * seconds).rem_euclid(SPAN);
    }
}

#[derive(Default)]
pub struct Weather {
    /// Seconds since this world began, up to `CYCLE`.
    pub time: f32,
    pub strength: f32,
    fallen: Fallen,
    /// The same for the inside of a time bubble.
    in_bubble: Fallen,
}

impl Weather {
    pub fn new(seed: u32, time: f32) -> Self {
        Self { time: time.rem_euclid(CYCLE), strength: strength(seed, time), ..Self::default() }
    }

    /// `sun` is how far the time of day has moved and `dt` how far the drops have, in seconds.
    /// Both are negative when time runs backwards.
    pub fn update(&mut self, seed: u32, sun: f32, dt: f32, is_bubble_open: bool) {
        self.time = (self.time + sun).rem_euclid(CYCLE);
        self.strength = strength(seed, self.time);
        self.fallen.add(dt);
        if is_bubble_open {
            self.in_bubble.add(-dt);
        } else {
            self.in_bubble = self.fallen;
        }
    }

    /// How much of the sky is covered, from 0 to 1: all of it already in a light shower.
    pub fn clouds(&self) -> f32 {
        (self.strength * 1.7).min(1.0)
    }

    /// How loud the rain is for someone here, from 0 to 1. Snow makes no sound.
    pub fn loudness(&self, world: &World, ear: Vec3, daylight: f32) -> f32 {
        let here = ear.floor().as_ivec3();
        let is_snow = surface(world, here.x, here.z).is_some_and(|height| height >= SNOW_LINE);
        // Still heard a little under a roof, but not deep in a cave.
        if is_snow { 0.0 } else { self.strength * (0.12 + 0.88 * daylight) * (daylight * 8.0).min(1.0) }
    }

    /// Adds the drops around the eye. `bubble` is the centre and size of a time bubble.
    pub fn mesh(&self, (vertices, indices): &mut Mesh, world: &World, eye: Vec3, bubble: (Vec3, f32)) {
        if self.strength <= 0.0 {
            return;
        }
        let here = IVec2::new(eye.x.floor() as i32, eye.z.floor() as i32);
        let lowest = eye.y - SPAN * 0.45;
        for x in -RADIUS..=RADIUS {
            for z in -RADIUS..=RADIUS {
                if x * x + z * z > RADIUS * RADIUS {
                    continue;
                }
                let column = here + IVec2::new(x, z);
                let Some(ground) = surface(world, column.x, column.y) else { continue };
                if ground > lowest + SPAN {
                    continue; // under a roof
                }
                let is_snow = ground >= SNOW_LINE;
                let count = if is_snow { SNOWFLAKES } else { RAINDROPS };
                for n in 0..count {
                    let random = |k: u32| (hash(n * 8 + k, column) % 4096) as f32 / 4096.0;
                    if random(0) >= self.strength {
                        continue; // a light shower has fewer
                    }
                    for (fallen, is_inside) in [(self.fallen, false), (self.in_bubble, true)] {
                        if is_inside && bubble.1 <= 0.0 {
                            continue;
                        }
                        let distance = if is_snow { fallen.snow } else { fallen.rain };
                        let y = lowest + (random(1) * SPAN - distance - lowest).rem_euclid(SPAN);
                        let mut at = Vec3::new(column.x as f32 + random(2), y, column.y as f32 + random(3));
                        if is_snow {
                            // Flakes sway, whichever way they go.
                            let sway = y * 1.1 + random(4) * 6.0;
                            at += Vec3::new(sway.sin(), 0.0, (sway * 0.8).cos()) * 0.3;
                        }
                        if y < ground || at.distance(eye) < TOO_CLOSE || is_inside != (at.distance(bubble.0) < bubble.1) {
                            continue;
                        }
                        let (width, height, texture) = match is_snow {
                            true => (0.07, 0.07, Texture::Snow),
                            false => (0.022, 0.55, Texture::Rain),
                        };
                        // Turned towards the eye.
                        let side = (at - eye).cross(Vec3::Y).normalize_or(Vec3::X) * width / 2.0;
                        let up = Vec3::Y * height;
                        let first = vertices.len() as u32;
                        for (corner, uv) in [(-side, [0.0, 1.0]), (side, [1.0, 1.0]), (side + up, [1.0, 0.0]), (up - side, [0.0, 0.0])] {
                            vertices.push(Vertex {
                                position: (at + corner).to_array(),
                                uv,
                                texture: texture as u32,
                                shade: 1.0,
                                daylight: 1.0,
                                glow: [0.0; 2],
                            });
                        }
                        indices.extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
                    }
                }
            }
        }
    }
}

/// How high up drops are stopped, by the ground, a roof, leaves or water. `None` where nothing is
/// loaded.
fn surface(world: &World, x: i32, z: i32) -> Option<f32> {
    /// No tree reaches higher than this above the ground.
    const TREE: i32 = 12;
    let ground = world.height(x, z)? as i32;
    let highest = (ground + TREE).max(WATER_LEVEL as i32);
    let covered = (ground..=highest).rev().find_map(|y| match world.get(x, y, z) {
        Block::Leaves => Some(y as f32 + 1.0),
        Block::Water => Some(y as f32 + water::SURFACE),
        _ => None,
    });
    Some(covered.unwrap_or(ground as f32))
}

#[cfg(test)]
mod tests {
    use glam::IVec3;

    use super::*;
    use crate::daylight::DAY_LENGTH;

    #[test]
    fn showers_come_and_go_smoothly() {
        let (mut wet, mut total) = (0, 0);
        for seed in 0..20 {
            assert_eq!(strength(seed, 5.0), 0.0);
            assert!((0..PART as i32).any(|t| strength(seed, PART + t as f32) > 0.5), "no first shower");
            let mut before = strength(seed, -1.0);
            for t in 0..CYCLE as i32 {
                let now = strength(seed, t as f32);
                assert!((0.0..=1.0).contains(&now) && (now - before).abs() < 0.06, "at {t}");
                wet += (now > 0.3) as i32;
                total += 1;
                before = now;
            }
        }
        let share = wet as f32 / total as f32;
        assert!((0.1..0.3).contains(&share), "{share}");
        assert_eq!(strength(3, 700.0), strength(3, 700.0 + CYCLE));
    }

    #[test]
    fn clouds_make_it_darker_but_not_black() {
        for seconds in 0..DAY_LENGTH as i32 {
            let sky = Sky::at(seconds as f32);
            let cloudy = behind_clouds(sky, 1.0);
            for (clear, covered) in [(sky.light, cloudy.light), (sky.zenith, cloudy.zenith), (sky.horizon, cloudy.horizon)] {
                let ratio = covered.element_sum() / clear.element_sum();
                assert!((0.4..0.8).contains(&ratio), "{ratio}");
            }
        }
    }

    fn rainy() -> Weather {
        Weather { strength: 1.0, ..Weather::default() }
    }

    fn drops(weather: &Weather, world: &World, eye: Vec3, bubble: (Vec3, f32)) -> Vec<[f32; 3]> {
        let mut mesh = Mesh::default();
        weather.mesh(&mut mesh, world, eye, bubble);
        mesh.0.chunks(4).map(|quad| quad[0].position).collect()
    }

    #[test]
    fn it_stays_dry_under_roofs() {
        let mut world = World::empty();
        for x in -3..=3 {
            for z in -3..=3 {
                world.set(IVec3::new(x, 20, z), Block::Wood);
            }
        }
        let eye = Vec3::new(0.5, 12.0, 0.5);
        let found = drops(&rainy(), &world, eye, (Vec3::ZERO, 0.0));
        assert!(found.len() > 500);
        let is_under = |drop: &&[f32; 3]| drop[0].abs() < 2.5 && drop[2].abs() < 2.5 && drop[1] < 20.0;
        assert_eq!(found.iter().filter(is_under).count(), 0);
        world.set(IVec3::new(9, 20, 9), Block::Leaves);
        assert_eq!(surface(&world, 9, 9), Some(21.0));
    }

    #[test]
    fn drops_rise_along_the_way_they_fell() {
        let world = World::empty();
        let eye = Vec3::new(0.5, 30.0, 0.5);
        let mut weather = rainy();
        let start = drops(&weather, &world, eye, (Vec3::ZERO, 0.0));
        weather.fallen.add(0.7);
        assert_ne!(drops(&weather, &world, eye, (Vec3::ZERO, 0.0)), start);
        weather.fallen.add(-0.7);
        for (a, b) in drops(&weather, &world, eye, (Vec3::ZERO, 0.0)).iter().zip(&start) {
            assert!(Vec3::from(*a).distance(Vec3::from(*b)) < 1e-3 || (a[1] - b[1]).abs() > SPAN - 0.01);
        }
        // In a bubble they go the other way.
        weather.in_bubble = weather.fallen;
        weather.fallen.add(0.01);
        weather.in_bubble.add(-0.01);
        let bubble = (eye, 5.0);
        let inside = |drops: Vec<[f32; 3]>| drops.into_iter().filter(|drop| Vec3::from(*drop).distance(eye) < 4.5).collect::<Vec<_>>();
        let before = inside(start);
        let risen = inside(drops(&weather, &world, eye, bubble));
        let moved = |by: f32| before.iter().filter(|a| risen.iter().any(|b| (a[0] - b[0]).abs() < 0.05 && (b[1] - a[1] - by).abs() < 1e-3)).count();
        assert!(moved(0.17) > before.len() * 3 / 4 && moved(-0.17) < before.len() / 10);
    }
}
