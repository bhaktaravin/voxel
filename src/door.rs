//! Doors: two blocks high, thin, and able to swing open.

use std::f32::consts::FRAC_PI_2;

use glam::{IVec3, Quat, Vec3};

use crate::{
    blocklight::Glow,
    chunk::{Block, Facing},
    mesh::{Mesh, add_box},
    textures::Texture,
    world::World,
};

/// How thick a door is, in blocks.
const THICKNESS: f32 = 3.0 / 16.0;

/// One half of a door.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Door {
    /// Which way you look when you stand in front of it. Never `Up`. The hinge is on the left.
    pub facing: Facing,
    pub is_open: bool,
    pub is_upper: bool,
}

impl Door {
    /// What the item in the hotbar stands for.
    pub const ITEM: Door = Door { facing: Facing::North, is_open: false, is_upper: false };

    #[cfg(test)]
    pub fn all() -> impl Iterator<Item = Door> {
        (0..16).map(|i| Door { facing: Facing::ALL[1 + i % 4], is_open: i & 4 != 0, is_upper: i & 8 != 0 })
    }

    /// The other half of the same door.
    pub fn other_half(self) -> Self {
        Self { is_upper: !self.is_upper, ..self }
    }

    /// How to get from this half to the other.
    pub fn step(self) -> IVec3 {
        if self.is_upper { IVec3::NEG_Y } else { IVec3::Y }
    }

    /// How it is turned, compared to one that faces north.
    fn turn(self) -> Quat {
        let quarters = match self.facing {
            Facing::North | Facing::Up => 0.0,
            Facing::East => 1.0,
            Facing::South => 2.0,
            Facing::West => 3.0,
        };
        Quat::from_rotation_y(-FRAC_PI_2 * quarters)
    }

    /// The part of its block that it fills, as two opposite corners.
    pub fn bounds(self) -> (Vec3, Vec3) {
        let (low, high) = if self.is_open {
            (Vec3::ZERO, Vec3::new(THICKNESS, 1.0, 1.0))
        } else {
            (Vec3::new(0.0, 0.0, 1.0 - THICKNESS), Vec3::ONE)
        };
        let turned = |corner: Vec3| {
            let corner = self.turn() * (corner - 0.5) + 0.5;
            (corner * 16.0).round() / 16.0
        };
        let (a, b) = (turned(low), turned(high));
        (a.min(b), a.max(b))
    }
}

/// Which way someone with this yaw faces.
pub fn facing_from_yaw(yaw: f32) -> Facing {
    let facings = [Facing::North, Facing::East, Facing::South, Facing::West];
    facings[(yaw / FRAC_PI_2).round().rem_euclid(4.0) as usize % 4]
}

/// The door at a position, if there is one.
pub fn door_at(world: &World, pos: IVec3) -> Option<Door> {
    match world.get(pos.x, pos.y, pos.z) {
        Block::Door(door) => Some(door),
        _ => None,
    }
}

/// Whether half of a door is missing here, above or below, or its halves don't match.
pub fn is_halved(world: &World, pos: IVec3) -> bool {
    [pos, pos + IVec3::Y, pos - IVec3::Y].into_iter().any(|pos| {
        door_at(world, pos).is_some_and(|door| door_at(world, pos + door.step()) != Some(door.other_half()))
    })
}

/// Adds half a door. `corner` is the lowest corner of its block.
pub fn add_door(mesh: &mut Mesh, corner: Vec3, door: Door, light: (f32, Glow)) {
    let middle = Vec3::new(0.5, 0.0, 0.5);
    // The hinge, in the middle of the edge it turns around.
    let hinge = Vec3::new(THICKNESS / 2.0, 0.0, 1.0 - THICKNESS / 2.0);
    let swing = Quat::from_rotation_y(if door.is_open { FRAC_PI_2 } else { 0.0 });
    let place = |point: Vec3| corner + middle + door.turn() * (hinge + swing * (point - hinge) - middle);
    let texture = if door.is_upper { Texture::DoorTop } else { Texture::DoorBottom };
    let (low, high) = (Vec3::new(0.0, 0.0, 1.0 - THICKNESS), Vec3::ONE);
    add_box(mesh, low, high, place, door.turn() * swing, light, |_| Some(texture));
    // The far side comes last. Mirrored, or its handle would be next to the hinge.
    let far_side = mesh.0.len() - 4;
    for vertex in &mut mesh.0[far_side..] {
        vertex.uv[0] = 1.0 - vertex.uv[0];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_looks_as_large_as_it_is() {
        for door in Door::all() {
            let mut mesh = Mesh::default();
            add_door(&mut mesh, Vec3::ZERO, door, (1.0, [0.0; 2]));
            let points = || mesh.0.iter().map(|vertex| Vec3::from(vertex.position));
            let (low, high) = door.bounds();
            assert!(points().fold(Vec3::MAX, Vec3::min).distance(low) < 1e-5, "{door:?}");
            assert!(points().fold(Vec3::MIN, Vec3::max).distance(high) < 1e-5, "{door:?}");
        }
    }

    #[test]
    fn a_closed_door_is_on_your_side_and_opens_to_the_left() {
        for (quarter, facing) in [Facing::North, Facing::East, Facing::South, Facing::West].into_iter().enumerate() {
            let yaw = quarter as f32 * FRAC_PI_2;
            for turns in [-2.0, 0.0, 1.0] {
                assert_eq!(facing_from_yaw(yaw + 0.5 + turns * 4.0 * FRAC_PI_2), facing);
            }
            let forward = Vec3::new(yaw.sin(), 0.0, -yaw.cos());
            assert!(forward.distance(facing.direction().as_vec3()) < 1e-5);
            let centre = |is_open| {
                let (low, high) = Door { facing, is_open, is_upper: false }.bounds();
                (low + high) / 2.0 - 0.5
            };
            assert!(centre(false).dot(forward) < -0.4);
            assert!(centre(true).dot(forward.cross(Vec3::Y)) < -0.4);
        }
    }

    #[test]
    fn missing_halves_are_noticed() {
        let mut world = World::empty();
        let (pos, door) = (IVec3::new(1, 5, 1), Door::ITEM);
        world.set(pos, Block::Door(door));
        assert!(is_halved(&world, pos) && is_halved(&world, pos + IVec3::Y));
        world.set(pos + IVec3::Y, Block::Door(door.other_half()));
        assert!(!is_halved(&world, pos));
        world.set(pos, Block::Door(Door { is_open: true, ..door }));
        assert!(is_halved(&world, pos));
        world.set(pos, Block::Air);
        assert!(is_halved(&world, pos));
    }
}
