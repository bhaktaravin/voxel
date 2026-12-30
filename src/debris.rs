//! Bits of broken blocks flying through the air, and the fire of explosions. Purely for show.

use std::f32::consts::TAU;

use glam::{IVec2, IVec3, Vec3};

use crate::{
    blocklight::Glow,
    chunk::Block,
    mesh::{Vertex, add_cube, face_texture},
    terrain::hash,
    textures::Texture,
};

/// Seconds a piece of debris stays around.
pub const LIFE: f32 = 1.0;
const FIRE_LIFE: f32 = 0.35;
const GRAVITY: f32 = 22.0;
/// Beyond this many particles, new ones are left out.
const MAX_PARTICLES: usize = 800;

/// Where a particle is depends only on its age, so when time runs backwards it returns along
/// exactly the path it came.
struct Particle {
    origin: Vec3,
    velocity: Vec3,
    look: Look,
    size: f32,
    age: f32,
    /// Whether it ages backwards while time runs forwards, because it is in a time bubble.
    reversed: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Block(Block),
    Fire,
}

impl Particle {
    fn life(&self) -> f32 {
        match self.look {
            Look::Block(_) => LIFE,
            Look::Fire => FIRE_LIFE,
        }
    }

    fn position(&self) -> Vec3 {
        let fall = match self.look {
            Look::Block(_) => GRAVITY * self.age * self.age / 2.0,
            Look::Fire => 0.0,
        };
        self.origin + self.velocity * self.age - Vec3::Y * fall
    }
}

#[derive(Default)]
pub struct Debris {
    particles: Vec<Particle>,
    random_state: u32,
}

impl Debris {
    /// Breaks a block into `pieces` that fly off with roughly the given velocity. `age` is how
    /// long ago that was: to have debris arrive at a block when time runs backwards, pass the
    /// time left until then.
    pub fn shatter(&mut self, block_pos: IVec3, block: Block, velocity: Vec3, pieces: u32, age: f32) {
        for _ in 0..pieces {
            let origin = block_pos.as_vec3() + 0.5 + self.random_direction() * 0.3;
            let velocity = velocity + self.random_direction() * (1.5 + velocity.length() * 0.4);
            let size = 0.12 + 0.25 * self.random() * if pieces == 1 { 1.5 } else { 0.5 };
            self.add(Particle { origin, velocity, look: Look::Block(block), size, age, reversed: false });
        }
    }

    /// Sends a piece of debris back to a block in a time bubble, to arrive in `time_left`.
    pub fn gather(&mut self, block_pos: IVec3, block: Block, time_left: f32) {
        let count = self.particles.len();
        let velocity = self.burst_velocity();
        self.shatter(block_pos, block, velocity, 1, time_left);
        for particle in &mut self.particles[count..] {
            particle.reversed = true;
        }
    }

    /// Lets go of debris on its way back, so it flies off again.
    pub fn end_bubble(&mut self) {
        for particle in &mut self.particles {
            particle.reversed = false;
        }
    }

    /// For when nothing says which way the pieces should fly: up and to a random side.
    pub fn burst_velocity(&mut self) -> Vec3 {
        let sideways = self.random_direction() * Vec3::new(6.0, 0.0, 6.0);
        sideways + Vec3::Y * (5.0 + 5.0 * self.random())
    }

    pub fn fireball(&mut self, centre: Vec3) {
        for _ in 0..60 {
            let velocity = self.random_direction() * (4.0 + 18.0 * self.random());
            let size = 0.6 + self.random();
            self.add(Particle { origin: centre, velocity, look: Look::Fire, size, age: 0.0, reversed: false });
        }
    }

    /// `dt` is negative when time runs backwards.
    pub fn update(&mut self, dt: f32) {
        self.particles.retain_mut(|particle| {
            particle.age += if particle.reversed { -dt } else { dt };
            (0.0..=particle.life()).contains(&particle.age)
        });
    }

    /// `light` returns the daylight and the light of torches and crystals at a position.
    pub fn mesh(&self, light: impl Fn(Vec3) -> (f32, Glow)) -> (Vec<Vertex>, Vec<u32>) {
        let (mut vertices, mut indices) = (Vec::new(), Vec::new());
        for particle in &self.particles {
            // Shrinks away towards the end instead of vanishing suddenly.
            let size = particle.size * (1.0 - (particle.age / particle.life()).powi(3));
            let position = particle.position();
            add_cube(&mut vertices, &mut indices, position, size, light(position), |normal| match particle.look {
                Look::Block(block) => face_texture(block, normal),
                Look::Fire => Some(Texture::Fire),
            });
        }
        (vertices, indices)
    }

    fn add(&mut self, particle: Particle) {
        if self.particles.len() < MAX_PARTICLES {
            self.particles.push(particle);
        }
    }

    /// From 0 to 1.
    fn random(&mut self) -> f32 {
        self.random_state = self.random_state.wrapping_add(1);
        hash(self.random_state, IVec2::ZERO) as f32 / u32::MAX as f32
    }

    /// A unit vector, with all directions equally likely.
    fn random_direction(&mut self) -> Vec3 {
        let y = self.random() * 2.0 - 1.0;
        let angle = self.random() * TAU;
        let across = (1.0 - y * y).max(0.0).sqrt();
        Vec3::new(angle.cos() * across, y, angle.sin() * across)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debris_returns_to_its_block_when_time_runs_backwards() {
        let mut debris = Debris::default();
        let block = IVec3::new(3, 40, -7);
        let centre = block.as_vec3() + 0.5;
        debris.shatter(block, Block::Stone, Vec3::new(8.0, 9.0, 0.0), 20, 0.0);
        debris.update(0.5);
        assert_eq!(debris.particles.len(), 20);
        assert!(debris.particles.iter().all(|p| p.position().distance(centre) > 0.5));
        debris.update(-0.499);
        assert_eq!(debris.particles.len(), 20);
        assert!(debris.particles.iter().all(|p| p.position().distance(centre) < 0.5));
        debris.update(-0.01);
        assert!(debris.particles.is_empty());
    }

    #[test]
    fn debris_disappears_and_is_limited() {
        let mut debris = Debris::default();
        for _ in 0..1000 {
            debris.shatter(IVec3::ZERO, Block::Dirt, Vec3::ZERO, 4, 0.0);
        }
        assert_eq!(debris.particles.len(), MAX_PARTICLES);
        let (vertices, indices) = debris.mesh(|_| (1.0, [0.0; 2]));
        assert_eq!((vertices.len(), indices.len()), (MAX_PARTICLES * 24, MAX_PARTICLES * 36));
        debris.update(LIFE + 0.01);
        assert!(debris.particles.is_empty());
    }
}
