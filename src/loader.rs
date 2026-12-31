//! Decides which chunks exist: those around the player are loaded, nearest first, and those
//! left behind are dropped.

use std::collections::HashSet;

use crate::{
    chunk::WIDTH,
    world::{ChunkPos, World},
};

/// How much further away than the view distance a chunk must be before it is dropped. A chunk
/// at the edge of view needs its neighbours, one further out; the rest is slack, so walking
/// back and forth over a chunk border doesn't keep reloading the same chunks.
const KEEP_MARGIN: i32 = 2;

/// A chunk and its eight neighbours, which its mesh depends on for hidden faces and light.
const AROUND: [ChunkPos; 9] =
    [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];

pub struct ChunkLoader {
    view_distance: i32,
    centre: ChunkPos,
    /// Everything in view relative to the centre, nearest first.
    offsets: Vec<ChunkPos>,
    /// Everything before this index in `offsets` is done.
    progress: usize,
    /// Chunks that have been handed out for drawing.
    drawn: HashSet<ChunkPos>,
}

/// The outcome of one small piece of loading work.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// Generated a chunk.
    Loaded,
    /// This chunk and its neighbours exist, so its mesh can now be built.
    Draw(ChunkPos),
    /// Everything in view is loaded.
    Done,
}

impl ChunkLoader {
    /// `view_distance` is in chunks.
    pub fn new(view_distance: i32) -> Self {
        Self { view_distance, centre: (0, 0), offsets: offsets(view_distance), progress: 0, drawn: HashSet::new() }
    }

    /// Call every frame with the chunk the player is in. Drops distant chunks, and makes sure
    /// the ones the player can touch exist. Returns whether the centre changed.
    pub fn move_to(&mut self, world: &mut World, centre: ChunkPos) -> bool {
        for z in -1..=1 {
            for x in -1..=1 {
                world.load((centre.0 + x, centre.1 + z)); // normally there already
            }
        }
        if centre == self.centre {
            return false;
        }
        self.centre = centre;
        self.start_over(world);
        true
    }

    /// Changes how far you can see. Drops chunks that are now too far away.
    pub fn set_view_distance(&mut self, world: &mut World, view_distance: i32) {
        self.view_distance = view_distance;
        self.offsets = offsets(view_distance);
        self.start_over(world);
    }

    pub fn view_distance(&self) -> i32 {
        self.view_distance
    }

    /// Keeps the chunks that are near enough, and looks for missing ones from the centre again.
    fn start_over(&mut self, world: &mut World) {
        self.progress = 0;
        let centre = self.centre;
        let keep = self.view_distance + KEEP_MARGIN;
        let is_near = |pos: &ChunkPos| distance_squared(centre, *pos) <= keep * keep;
        world.unload_except(is_near);
        self.drawn.retain(is_near);
    }

    /// Does the next piece of work.
    pub fn step(&mut self, world: &mut World) -> Step {
        while let Some((x, z)) = self.offsets.get(self.progress) {
            let pos = (self.centre.0 + x, self.centre.1 + z);
            if !self.drawn.contains(&pos) {
                // A mesh depends on the neighbours, so they have to be there first.
                for (dx, dz) in AROUND {
                    if world.load((pos.0 + dx, pos.1 + dz)) {
                        return Step::Loaded;
                    }
                }
                self.drawn.insert(pos);
                self.progress += 1;
                return Step::Draw(pos);
            }
            self.progress += 1;
        }
        Step::Done
    }

    /// How far the player can see, in blocks, without reaching a chunk outside the view
    /// distance, wherever they stand in their own chunk.
    pub fn loaded_radius(&self) -> f32 {
        // In the worst case, player and chunk face each other with their nearest corners,
        // which takes one chunk's diagonal off the distance.
        (self.view_distance as f32 - std::f32::consts::SQRT_2) * WIDTH as f32
    }

    pub fn is_drawn(&self, pos: ChunkPos) -> bool {
        self.drawn.contains(&pos)
    }
}

/// Everything in view relative to the centre, nearest first.
fn offsets(view_distance: i32) -> Vec<ChunkPos> {
    let mut offsets = Vec::new();
    for z in -view_distance..=view_distance {
        for x in -view_distance..=view_distance {
            if distance_squared((0, 0), (x, z)) <= view_distance * view_distance {
                offsets.push((x, z));
            }
        }
    }
    offsets.sort_by_key(|offset| distance_squared((0, 0), *offset));
    offsets
}

fn distance_squared(a: ChunkPos, b: ChunkPos) -> i32 {
    (a.0 - b.0).pow(2) + (a.1 - b.1).pow(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Works until everything is loaded and returns the chunks to draw, in order.
    fn finish(loader: &mut ChunkLoader, world: &mut World) -> Vec<ChunkPos> {
        let mut drawn = Vec::new();
        loop {
            match loader.step(world) {
                Step::Loaded => {}
                Step::Draw(pos) => {
                    for (dx, dz) in AROUND {
                        assert!(world.chunk((pos.0 + dx, pos.1 + dz)).is_some());
                    }
                    drawn.push(pos);
                }
                Step::Done => return drawn,
            }
        }
    }

    #[test]
    fn loads_everything_in_view_nearest_first() {
        let mut world = World::new(0, Vec::new());
        let mut loader = ChunkLoader::new(3);
        loader.move_to(&mut world, (-5, 2));
        let drawn = finish(&mut loader, &mut world);
        assert_eq!(drawn[0], (-5, 2));
        assert!(drawn.is_sorted_by_key(|pos| distance_squared((-5, 2), *pos)));
        assert_eq!(drawn.len(), 29); // grid points in a circle of radius 3
    }

    #[test]
    fn nothing_missing_is_within_the_loaded_radius() {
        for view_distance in 2..=20 {
            let loader = ChunkLoader::new(view_distance);
            let reach = view_distance + 2;
            for x in -reach..=reach {
                for z in -reach..=reach {
                    if !loader.offsets.contains(&(x, z)) {
                        // Gap between chunk (0, 0) and this one on each axis, in blocks.
                        let gap = |offset: i32| ((offset.abs() - 1).max(0) * WIDTH as i32) as f32;
                        assert!(gap(x).hypot(gap(z)) >= loader.loaded_radius());
                    }
                }
            }
        }
    }

    #[test]
    fn view_distance_can_change() {
        let mut world = World::new(0, Vec::new());
        let mut loader = ChunkLoader::new(3);
        loader.move_to(&mut world, (4, 0));
        finish(&mut loader, &mut world);
        loader.set_view_distance(&mut world, 5);
        assert_eq!(finish(&mut loader, &mut world).len(), 81 - 29); // only what is new
        loader.set_view_distance(&mut world, 2);
        assert_eq!(finish(&mut loader, &mut world), []);
        assert!(loader.is_drawn((4, 0)) && !loader.is_drawn((9, 0)));
        assert!(world.chunk((9, 0)).is_none());
    }

    #[test]
    fn walking_loads_only_what_is_new_and_drops_the_rest() {
        let mut world = World::new(0, Vec::new());
        let mut loader = ChunkLoader::new(3);
        loader.move_to(&mut world, (0, 0));
        finish(&mut loader, &mut world);

        assert!(loader.move_to(&mut world, (1, 0)));
        assert!(!loader.move_to(&mut world, (1, 0)));
        assert_eq!(finish(&mut loader, &mut world).len(), 7); // one new chunk per row
        loader.move_to(&mut world, (0, 0));
        assert_eq!(finish(&mut loader, &mut world), []); // still there

        loader.move_to(&mut world, (100, 0));
        assert!(!loader.is_drawn((0, 0)));
        assert!(world.chunk((0, 0)).is_none());
        assert_eq!(finish(&mut loader, &mut world).len(), 29);
    }
}
