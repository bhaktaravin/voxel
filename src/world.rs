use std::collections::{HashMap, HashSet};

use glam::{IVec2, IVec3, Vec3};

use crate::{
    blocklight::Light,
    chunk::{Block, Chunk, DEPTH, Facing, HEIGHT, WIDTH},
    skylight,
    terrain::Terrain,
    trees::{self, Tree},
    water,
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

/// The chunk containing a world position.
pub fn chunk_at(x: i32, z: i32) -> ChunkPos {
    // Euclidean division rounds down, so x = -1 lands in chunk -1.
    (x.div_euclid(WIDTH as i32), z.div_euclid(DEPTH as i32))
}

/// An endless world, of which only some chunks are loaded at any time. Block positions here
/// are world positions and may be negative.
pub struct World {
    terrain: Terrain,
    chunks: HashMap<ChunkPos, Chunk>,
    /// Every block the player has changed, including in chunks that aren't loaded.
    edits: HashMap<ChunkPos, HashMap<IVec3, Block>>,
    /// Where there are saplings, including in chunks that aren't loaded.
    saplings: HashSet<IVec3>,
    /// Chunks as they were generated, kept by `original` in case it is asked again.
    originals: HashMap<ChunkPos, Chunk>,
}

impl World {
    /// Starts with no chunks loaded. `edits` are applied in order as their chunks are loaded.
    pub fn new(seed: u32, edits: Vec<(IVec3, Block)>) -> Self {
        let mut world = Self {
            terrain: Terrain::new(seed),
            chunks: HashMap::new(),
            edits: HashMap::new(),
            saplings: HashSet::new(),
            originals: HashMap::new(),
        };
        for (pos, block) in edits {
            if is_valid_height(pos.y) {
                world.remember_edit(pos, block);
            }
        }
        world
    }

    fn remember_edit(&mut self, pos: IVec3, block: Block) {
        self.edits.entry(chunk_at(pos.x, pos.z)).or_default().insert(pos, block);
        if block == Block::Sapling {
            self.saplings.insert(pos);
        } else {
            self.saplings.remove(&pos);
        }
    }

    /// Generates a chunk, with the player's edits, unless it is already loaded. Returns
    /// whether there was anything to do.
    pub fn load(&mut self, pos: ChunkPos) -> bool {
        if self.chunks.contains_key(&pos) {
            return false;
        }
        let mut chunk = Chunk::generate(&self.terrain, pos);
        for (block_pos, block) in self.edits.get(&pos).into_iter().flatten() {
            let (x, z) = local(*block_pos);
            chunk.set(x, block_pos.y as usize, z, *block);
        }
        self.chunks.insert(pos, chunk);
        true
    }

    /// The block that was generated at a position, before any edits. The first time
    /// for each chunk is slow, because it has to be generated again.
    pub fn original(&mut self, pos: IVec3) -> Block {
        let (x, z) = local(pos);
        let chunk_pos = chunk_at(pos.x, pos.z);
        self.originals
            .entry(chunk_pos)
            .or_insert_with(|| Chunk::generate(&self.terrain, chunk_pos))
            .try_get(x as i32, pos.y, z as i32)
            .unwrap_or(Block::Air)
    }

    /// Frees the memory used by `original`.
    pub fn forget_originals(&mut self) {
        self.originals.clear();
    }

    /// The trees that grew in an area, whether or not they still stand.
    pub fn trees_in(&self, min: IVec2, max: IVec2) -> Vec<Tree> {
        trees::trees_in(&self.terrain, min, max)
    }

    /// The tree that a sapling becomes. `id` is as for `trees::planted`.
    pub fn planted_tree(&self, sapling: IVec3, id: Option<usize>) -> Tree {
        trees::planted(&self.terrain, sapling, id)
    }

    pub fn saplings(&self) -> impl Iterator<Item = IVec3> {
        self.saplings.iter().copied()
    }

    pub fn is_sapling(&self, pos: IVec3) -> bool {
        self.saplings.contains(&pos)
    }

    pub fn unload_except(&mut self, keep: impl Fn(&ChunkPos) -> bool) {
        self.chunks.retain(|pos, _| keep(pos));
    }

    /// A 2x2 chunk world with nothing in it.
    #[cfg(test)]
    pub fn empty() -> Self {
        let positions = [(-1, -1), (0, -1), (-1, 0), (0, 0)];
        Self { chunks: positions.map(|pos| (pos, Chunk::new())).into(), ..Self::new(0, Vec::new()) }
    }

    /// The y of the ground surface: just above the highest solid block, or 0 if there is none.
    pub fn surface(&self, x: i32, z: i32) -> i32 {
        (0..HEIGHT as i32).rev().find(|y| self.get(x, *y, z).is_solid()).map_or(0, |y| y + 1)
    }

    /// The block at a world position. Anything outside the loaded chunks is air.
    pub fn get(&self, x: i32, y: i32, z: i32) -> Block {
        let (w, d) = (WIDTH as i32, DEPTH as i32);
        self.chunks
            .get(&chunk_at(x, z))
            .and_then(|chunk| chunk.try_get(x.rem_euclid(w), y, z.rem_euclid(d)))
            .unwrap_or(Block::Air)
    }

    /// Whether a point is below the surface of water.
    pub fn is_under_water(&self, point: Vec3) -> bool {
        let pos = point.floor().as_ivec3();
        self.get(pos.x, pos.y, pos.z) == Block::Water
            && (point.y - pos.y as f32 <= water::SURFACE || self.get(pos.x, pos.y + 1, pos.z) == Block::Water)
    }

    /// The height of the water's surface above a point in it, looking up a few blocks at most.
    pub fn water_surface(&self, point: Vec3) -> Option<f32> {
        let pos = point.floor().as_ivec3();
        let highest = (pos.y..pos.y + 4).take_while(|y| self.get(pos.x, *y, pos.z) == Block::Water).last()?;
        Some(highest as f32 + water::SURFACE)
    }

    /// One above the highest block in a column that keeps daylight out, if its chunk is loaded.
    pub fn height(&self, x: i32, z: i32) -> Option<u16> {
        let (x_in, z_in) = local(IVec3::new(x, 0, z));
        Some(self.chunks.get(&chunk_at(x, z))?.height(x_in, z_in))
    }

    /// The same for blocks that keep rain out.
    pub fn cover(&self, x: i32, z: i32) -> Option<u16> {
        let (x_in, z_in) = local(IVec3::new(x, 0, z));
        Some(self.chunks.get(&chunk_at(x, z))?.cover(x_in, z_in))
    }

    pub fn chunk(&self, pos: ChunkPos) -> Option<&Chunk> {
        self.chunks.get(&pos)
    }

    /// Changes a block and returns the chunks whose mesh is now out of date: the block's own,
    /// plus any neighbour it touches or whose light it changes. In a chunk that isn't loaded,
    /// the change shows up once it is. Above and below the world this does nothing.
    pub fn set(&mut self, pos: IVec3, block: Block) -> Vec<ChunkPos> {
        let (cx, cz) = chunk_at(pos.x, pos.z);
        let (x, z) = local(pos);
        if !is_valid_height(pos.y) {
            return Vec::new();
        }
        self.remember_edit(pos, block);
        let old = self.get(pos.x, pos.y, pos.z);
        let affects_lights = old.light() != block.light() || old.blocks_light() != block.blocks_light();
        let reach_before = if affects_lights { self.light_reach(pos) } else { 0 };
        let Some(chunk) = self.chunks.get_mut(&(cx, cz)) else { return Vec::new() };
        let height = chunk.height(x, z);
        chunk.set(x, pos.y as usize, z, block);
        // How far from here the light may change, plus one for the faces that look at it.
        let mut reach = if chunk.height(x, z) != height { skylight::REACH as i32 + 1 } else { 0 };
        if affects_lights {
            reach = reach.max(reach_before).max(self.light_reach(pos));
        }
        if reach > 1 {
            let (first, last) = (chunk_at(pos.x - reach, pos.z - reach), chunk_at(pos.x + reach, pos.z + reach));
            let mut dirty: Vec<_> =
                (first.1..=last.1).flat_map(|z| (first.0..=last.0).map(move |x| (x, z))).collect();
            dirty.retain(|pos| self.chunks.contains_key(pos));
            return dirty;
        }

        let mut dirty = vec![(cx, cz)];
        if x == 0 { dirty.push((cx - 1, cz)); }
        if x == WIDTH - 1 { dirty.push((cx + 1, cz)); }
        if z == 0 { dirty.push((cx, cz - 1)); }
        if z == DEPTH - 1 { dirty.push((cx, cz + 1)); }
        dirty.retain(|pos| self.chunks.contains_key(pos));
        dirty
    }

    /// All torches and crystals in the chunks around a position.
    pub fn lights_around(&self, pos: IVec3) -> impl Iterator<Item = (IVec3, Light)> {
        let (cx, cz) = chunk_at(pos.x, pos.z);
        (0..9).map(move |i| (cx + i % 3 - 1, cz + i / 3 - 1)).flat_map(|(x, z)| {
            let corner = IVec3::new(x * WIDTH as i32, 0, z * DEPTH as i32);
            let lights = self.chunks.get(&(x, z)).into_iter().flat_map(|chunk| chunk.lights());
            lights.map(move |(light, kind)| (corner + light, kind))
        })
    }

    /// How far the light that arrives at a position may go on from there, plus one.
    fn light_reach(&self, pos: IVec3) -> i32 {
        let reach = |(light, kind): (IVec3, Light)| kind.level() - (light - pos).abs().element_sum() + 1;
        self.lights_around(pos).map(reach).max().unwrap_or(0)
    }

    /// The torches that are held by the block at a position, and the sapling or lower half of a
    /// door that stands on it.
    pub fn things_on(&self, pos: IVec3) -> impl Iterator<Item = IVec3> {
        Facing::ALL.into_iter().filter_map(move |facing| {
            let torch = pos + facing.direction();
            (self.get(torch.x, torch.y, torch.z) == Block::Torch(facing)).then_some(torch)
        }).chain(Some(pos + IVec3::Y).filter(|above| {
            self.is_sapling(*above) || matches!(self.get(above.x, above.y, above.z), Block::Door(door) if !door.is_upper)
        }))
    }

    /// Finds the first block along a ray by stepping from one block boundary to the next,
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
            let outline = self.get(block.x, block.y, block.z).outline();
            if outline.is_some_and(|(min, max)| {
                let corner = block.as_vec3();
                (min, max) == (Vec3::ZERO, Vec3::ONE) || ray_meets_box(origin, dir, corner + min, corner + max)
            }) {
                let mut normal = IVec3::ZERO;
                normal[axis] = -step[axis];
                return Some(Hit { block, normal });
            }
        }
    }
}

fn ray_meets_box(origin: Vec3, dir: Vec3, min: Vec3, max: Vec3) -> bool {
    let (mut enter, mut leave) = (0.0f32, f32::INFINITY);
    for axis in 0..3 {
        if dir[axis] == 0.0 {
            if origin[axis] < min[axis] || origin[axis] > max[axis] {
                return false;
            }
            continue;
        }
        let (a, b) = ((min[axis] - origin[axis]) / dir[axis], (max[axis] - origin[axis]) / dir[axis]);
        enter = enter.max(a.min(b));
        leave = leave.min(a.max(b));
    }
    enter <= leave
}

pub fn is_valid_height(y: i32) -> bool {
    (0..HEIGHT as i32).contains(&y)
}

/// A block's (x, z) position within its chunk.
fn local(pos: IVec3) -> (usize, usize) {
    (pos.x.rem_euclid(WIDTH as i32) as usize, pos.z.rem_euclid(DEPTH as i32) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_finds_blocks_at_negative_positions() {
        let mut chunk = Chunk::new();
        chunk.set(15, 3, 14, Block::Stone);
        let world = World { chunks: HashMap::from([((-1, -1), chunk)]), ..World::new(0, Vec::new()) };
        assert_eq!(world.get(-1, 3, -2), Block::Stone);
        assert_eq!(world.get(-2, 3, -2), Block::Air);
        assert_eq!(world.get(-1, -1, -2), Block::Air); // below the world
        assert_eq!(world.get(15, 3, 14), Block::Air); // chunk not loaded
    }

    #[test]
    fn edits_survive_unloading() {
        let (loaded, made) = (IVec3::new(-1, 200, -17), IVec3::new(-3, 0, -20));
        // An earlier edit in the same spot is overruled, and an impossible one is ignored.
        let edits = [(loaded, Block::Dirt), (loaded, Block::Grass), (IVec3::new(0, 999, 0), Block::Dirt)];
        let mut world = World::new(0, edits.into());
        let chunk = chunk_at(-1, -17);
        assert_eq!(chunk, (-1, -2));
        assert!(world.load(chunk));
        assert!(!world.load(chunk));
        assert!(!world.set(made, Block::Air).is_empty());

        world.unload_except(|_| false);
        assert_eq!(world.get(loaded.x, loaded.y, loaded.z), Block::Air);
        assert!(world.load(chunk) && world.load((0, 0)));
        assert_eq!(world.get(loaded.x, loaded.y, loaded.z), Block::Grass);
        assert_eq!(world.get(made.x, made.y, made.z), Block::Air);
        assert_eq!(world.get(made.x, made.y + 1, made.z), Block::Stone);
    }

    #[test]
    fn set_reports_every_chunk_to_remesh() {
        let mut world = World::empty();
        let mut change = |x, y, z, block| {
            let mut dirty = world.set(IVec3::new(x, y, z), block);
            dirty.sort();
            dirty
        };
        // Throws a shadow that reaches into the next chunks.
        assert_eq!(change(5, 50, 5, Block::Stone), [(-1, -1), (-1, 0), (0, -1), (0, 0)]);
        assert_eq!(change(8, 50, 8, Block::Stone), [(0, 0)]);
        // Leaves let light through, so only the blocks right next to them matter.
        let mut dirty = |x, y, z| change(x, y, z, Block::Leaves);
        assert_eq!(dirty(5, 5, 5), [(0, 0)]);
        assert_eq!(dirty(0, 5, 5), [(-1, 0), (0, 0)]);
        assert_eq!(dirty(-1, 5, -1), [(-1, -1), (-1, 0), (0, -1)]);
        assert_eq!(dirty(15, 5, 5), [(0, 0)]); // the neighbour isn't loaded
        assert_eq!(dirty(5, -1, 5), []);
        assert_eq!(dirty(5, HEIGHT as i32, 5), []);
        assert_eq!(dirty(100, 5, 5), []);
        assert_eq!(world.get(-1, 5, -1), Block::Leaves);
    }

    #[test]
    fn torches_reach_other_chunks_only_when_near_enough() {
        let mut world = World::empty();
        let mut change = |x, y, z, block| {
            let mut dirty = world.set(IVec3::new(x, y, z), block);
            dirty.sort();
            dirty
        };
        assert_eq!(change(8, 50, 15, Block::Torch(Facing::Up)), [(-1, 0), (0, 0)]);
        // Leaves don't change the light, and a stone does only near the torch. The stone is
        // under another one, so it doesn't change the daylight.
        assert_eq!(change(9, 60, 12, Block::Stone), [(0, 0)]);
        assert_eq!(change(9, 50, 12, Block::Leaves), [(0, 0)]);
        assert_eq!(change(9, 50, 12, Block::Stone), [(-1, 0), (0, 0)]);
        assert_eq!(change(9, 40, 12, Block::Stone), [(0, 0)]);
        assert_eq!(change(8, 50, 15, Block::Air), [(-1, 0), (0, 0)]);
    }

    #[test]
    fn rays_pass_beside_torches() {
        let mut world = World::empty();
        world.set(IVec3::new(0, 5, -3), Block::Torch(Facing::Up));
        world.set(IVec3::new(0, 5, -4), Block::Stone);
        let hit = |x, y| world.raycast(Vec3::new(x, y, 0.5), -Vec3::Z, 10.0).unwrap().block;
        assert_eq!(hit(0.5, 5.3), IVec3::new(0, 5, -3));
        assert_eq!(hit(0.1, 5.3), IVec3::new(0, 5, -4));
        assert_eq!(hit(0.5, 5.9), IVec3::new(0, 5, -4));
    }

    #[test]
    fn finds_the_torches_a_block_holds() {
        let mut world = World::empty();
        let block = IVec3::new(-1, 5, 0);
        world.set(block, Block::Stone);
        world.set(block + IVec3::Y, Block::Torch(Facing::Up));
        world.set(block + IVec3::X, Block::Torch(Facing::East));
        world.set(block + IVec3::Z, Block::Torch(Facing::West)); // held by something else
        assert!(world.things_on(block).eq([block + IVec3::Y, block + IVec3::X]));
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
