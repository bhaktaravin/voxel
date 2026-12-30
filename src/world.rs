use std::collections::HashMap;

use glam::{IVec3, Vec3};

use crate::{
    chunk::{Block, Chunk, DEPTH, HEIGHT, WIDTH},
    terrain::Terrain,
};

/// A chunk's (x, z) position, counted in chunks rather than blocks.
pub type ChunkPos = (i32, i32);

/// The block a ray ran into.
#[derive(Debug, PartialEq)]
pub struct Hit {
    pub block: IVec3,
    /// Points out of the face that was hit, so `block + normal` is the empty spot in front of it.
    pub normal: IVec3,
}

/// All loaded chunks. Block positions here are world positions and may be negative.
pub struct World {
    chunks: HashMap<ChunkPos, Chunk>,
}

impl World {
    /// Generates a square of `2 * radius` by `2 * radius` chunks centred on the origin.
    pub fn generate(seed: u32, radius: i32) -> Self {
        let terrain = Terrain::new(seed);
        let mut chunks = HashMap::new();
        for cz in -radius..radius {
            for cx in -radius..radius {
                chunks.insert((cx, cz), Chunk::generate(&terrain, (cx, cz)));
            }
        }
        Self { chunks }
    }

    /// A 2x2 chunk world with nothing in it.
    #[cfg(test)]
    pub fn empty() -> Self {
        let positions = [(-1, -1), (0, -1), (-1, 0), (0, 0)];
        Self { chunks: positions.map(|pos| (pos, Chunk::new())).into() }
    }

    /// The y of the ground surface: just above the highest solid block, or 0 if there is none.
    pub fn surface(&self, x: i32, z: i32) -> i32 {
        (0..HEIGHT as i32).rev().find(|y| self.get(x, *y, z) != Block::Air).map_or(0, |y| y + 1)
    }

    pub fn chunks(&self) -> impl Iterator<Item = (ChunkPos, &Chunk)> {
        self.chunks.iter().map(|(pos, chunk)| (*pos, chunk))
    }

    /// The block at a world position. Anything outside the loaded chunks is air.
    pub fn get(&self, x: i32, y: i32, z: i32) -> Block {
        let (w, d) = (WIDTH as i32, DEPTH as i32);
        // Euclidean division rounds down, so x = -1 lands in chunk -1 at local x = 15.
        self.chunks
            .get(&(x.div_euclid(w), z.div_euclid(d)))
            .and_then(|chunk| chunk.try_get(x.rem_euclid(w), y, z.rem_euclid(d)))
            .unwrap_or(Block::Air)
    }

    pub fn chunk(&self, pos: ChunkPos) -> Option<&Chunk> {
        self.chunks.get(&pos)
    }

    /// Changes a block and returns the chunks whose mesh is now out of date: the block's own,
    /// plus any neighbour it touches. Outside the loaded world this does nothing.
    pub fn set(&mut self, pos: IVec3, block: Block) -> Vec<ChunkPos> {
        let (w, d) = (WIDTH as i32, DEPTH as i32);
        let (cx, cz) = (pos.x.div_euclid(w), pos.z.div_euclid(d));
        let (x, z) = (pos.x.rem_euclid(w), pos.z.rem_euclid(d));
        if !(0..HEIGHT as i32).contains(&pos.y) {
            return Vec::new();
        }
        let Some(chunk) = self.chunks.get_mut(&(cx, cz)) else { return Vec::new() };
        chunk.set(x as usize, pos.y as usize, z as usize, block);

        let mut dirty = vec![(cx, cz)];
        if x == 0 { dirty.push((cx - 1, cz)); }
        if x == w - 1 { dirty.push((cx + 1, cz)); }
        if z == 0 { dirty.push((cx, cz - 1)); }
        if z == d - 1 { dirty.push((cx, cz + 1)); }
        dirty.retain(|pos| self.chunks.contains_key(pos));
        dirty
    }

    /// Finds the first solid block along a ray by stepping from one block boundary to the next,
    /// so it can't skip over corners. `dir` must be a unit vector. The block containing
    /// `origin` is ignored.
    pub fn raycast(&self, origin: Vec3, dir: Vec3, max_distance: f32) -> Option<Hit> {
        let mut block = origin.floor().as_ivec3();
        let mut step = IVec3::ZERO;
        // Per axis: distance along the ray to the next boundary, and between boundaries.
        let mut next = Vec3::INFINITY;
        let mut delta = Vec3::INFINITY;
        for axis in 0..3 {
            if dir[axis] == 0.0 {
                continue; // never crosses a boundary on this axis
            }
            let within = origin[axis] - origin[axis].floor();
            let to_boundary = if dir[axis] > 0.0 { 1.0 - within } else { within };
            step[axis] = if dir[axis] > 0.0 { 1 } else { -1 };
            delta[axis] = 1.0 / dir[axis].abs();
            next[axis] = to_boundary * delta[axis];
        }
        loop {
            let axis = if next.x < next.y && next.x < next.z {
                0
            } else if next.y < next.z {
                1
            } else {
                2
            };
            // Written this way round so a NaN distance also ends the loop.
            if !(next[axis] <= max_distance) {
                return None;
            }
            block[axis] += step[axis];
            next[axis] += delta[axis];
            if self.get(block.x, block.y, block.z) != Block::Air {
                let mut normal = IVec3::ZERO;
                normal[axis] = -step[axis];
                return Some(Hit { block, normal });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_finds_blocks_at_negative_positions() {
        let mut chunk = Chunk::new();
        chunk.set(15, 3, 14, Block::Stone);
        let world = World { chunks: HashMap::from([((-1, -1), chunk)]) };
        assert_eq!(world.get(-1, 3, -2), Block::Stone);
        assert_eq!(world.get(-2, 3, -2), Block::Air);
        assert_eq!(world.get(-1, -1, -2), Block::Air); // below the world
        assert_eq!(world.get(15, 3, 14), Block::Air); // chunk not loaded
    }

    #[test]
    fn set_reports_every_chunk_to_remesh() {
        let mut world = World::empty();
        let mut dirty = |x, y, z| {
            let mut dirty = world.set(IVec3::new(x, y, z), Block::Stone);
            dirty.sort();
            dirty
        };
        assert_eq!(dirty(5, 5, 5), [(0, 0)]);
        assert_eq!(dirty(0, 5, 5), [(-1, 0), (0, 0)]);
        assert_eq!(dirty(-1, 5, -1), [(-1, -1), (-1, 0), (0, -1)]);
        assert_eq!(dirty(15, 5, 5), [(0, 0)]); // the neighbour isn't loaded
        assert_eq!(dirty(5, -1, 5), []);
        assert_eq!(dirty(5, HEIGHT as i32, 5), []);
        assert_eq!(dirty(100, 5, 5), []);
        assert_eq!(world.get(-1, 5, -1), Block::Stone);
    }

    #[test]
    fn raycast_hits_each_side_of_a_block() {
        let mut world = World::empty();
        let block = IVec3::new(-1, 5, 0);
        world.set(block, Block::Stone);
        let centre = block.as_vec3() + 0.5;
        for normal in [IVec3::X, IVec3::Y, IVec3::Z, -IVec3::X, -IVec3::Y, -IVec3::Z] {
            let out = normal.as_vec3();
            // The face is 2.5 away from the ray's start.
            let origin = centre + out * 3.0;
            assert_eq!(world.raycast(origin, -out, 3.0), Some(Hit { block, normal }));
            assert_eq!(world.raycast(origin, -out, 2.0), None);
            assert_eq!(world.raycast(origin, out, 100.0), None);
        }
    }

    #[test]
    fn raycast_works_diagonally() {
        let mut world = World::empty();
        let block = IVec3::new(3, 2, -4);
        world.set(block, Block::Dirt);
        let origin = Vec3::new(-2.3, 9.1, 3.7);
        // Aim just inside the top face.
        let dir = (Vec3::new(3.5, 3.0, -3.5) - origin).normalize();
        assert_eq!(world.raycast(origin, dir, 50.0), Some(Hit { block, normal: IVec3::Y }));
    }
}
