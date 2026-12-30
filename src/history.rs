//! The timeline of the player's edits, which can be played backwards and forwards.

use std::collections::HashMap;

use glam::IVec3;

use crate::chunk::Block;

/// Something that happened to the timeline. The save file is a list of these.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    /// The player turned the block at this position into another.
    Edit(IVec3, Block),
    /// The next edit is the first of an explosion, at its centre.
    Blast,
    /// Time went back by one edit.
    Undo,
    /// Time went forward again by one edit.
    Redo,
}

struct Edit {
    pos: IVec3,
    block: Block,
    /// Index of the edit before this one in the same position.
    previous: Option<usize>,
    /// Whether an explosion began with this edit.
    is_blast: bool,
}

#[derive(Default)]
pub struct History {
    edits: Vec<Edit>,
    /// How many of `edits` have happened at the current point in time. The rest are the
    /// future: they were undone, but can still be redone.
    now: usize,
    /// Index of the last edit in each position, at the current point in time.
    latest: HashMap<IVec3, usize>,
    /// Whether the next edit will be the first of an explosion.
    blast_is_next: bool,
}

impl History {
    pub fn from_events(events: &[Event]) -> Self {
        let mut history = Self::default();
        for event in events {
            match event {
                Event::Edit(pos, block) => history.edit(*pos, *block),
                Event::Blast => history.blast(),
                Event::Undo => _ = history.undo(),
                Event::Redo => _ = history.redo(),
            }
        }
        history
    }

    /// The edits that make up the present, oldest first.
    pub fn past(&self) -> impl ExactSizeIterator<Item = (IVec3, Block)> {
        self.edits[..self.now].iter().map(|edit| (edit.pos, edit.block))
    }

    /// Edit number `index` with the block it replaced, where `None` means the original one.
    pub fn edit_at(&self, index: usize) -> (IVec3, Block, Option<Block>) {
        let edit = &self.edits[index];
        (edit.pos, edit.block, edit.previous.map(|index| self.edits[index].block))
    }

    pub fn has_past(&self) -> bool {
        self.now > 0
    }

    pub fn has_future(&self) -> bool {
        self.now < self.edits.len()
    }

    /// Announces that the next edit is the first of an explosion.
    pub fn blast(&mut self) {
        self.blast_is_next = true;
    }

    /// Whether an explosion began with edit number `index`.
    pub fn is_blast(&self, index: usize) -> bool {
        self.edits[index].is_blast
    }

    /// Adds an edit. Changing the past replaces the old future.
    pub fn edit(&mut self, pos: IVec3, block: Block) {
        self.edits.truncate(self.now);
        let previous = self.latest.insert(pos, self.now);
        let is_blast = std::mem::take(&mut self.blast_is_next);
        self.edits.push(Edit { pos, block, previous, is_blast });
        self.now += 1;
    }

    /// Goes back by one edit. Returns the position it changed and the block an earlier edit
    /// had put there, or `None` in its place if the block was still the original one.
    pub fn undo(&mut self) -> Option<(IVec3, Option<Block>)> {
        self.now = self.now.checked_sub(1)?;
        let Edit { pos, previous, .. } = self.edits[self.now];
        match previous {
            Some(index) => self.latest.insert(pos, index),
            None => self.latest.remove(&pos),
        };
        Some((pos, previous.map(|index| self.edits[index].block)))
    }

    /// Goes forward by one edit and returns it.
    pub fn redo(&mut self) -> Option<(IVec3, Block)> {
        let Edit { pos, block, .. } = *self.edits.get(self.now)?;
        self.latest.insert(pos, self.now);
        self.now += 1;
        Some((pos, block))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{World, chunk_at};

    const A: IVec3 = IVec3::new(1, 2, 3);
    const B: IVec3 = IVec3::new(4, 5, 6);

    #[test]
    fn undo_reveals_the_earlier_edit_or_the_original() {
        let mut history = History::default();
        history.edit(A, Block::Stone);
        history.edit(B, Block::Dirt);
        history.edit(A, Block::Air);
        assert_eq!(history.undo(), Some((A, Some(Block::Stone))));
        assert_eq!(history.undo(), Some((B, None)));
        assert_eq!(history.redo(), Some((B, Block::Dirt)));
        assert_eq!(history.undo(), Some((B, None)));
        assert_eq!(history.undo(), Some((A, None)));
        assert_eq!(history.undo(), None);
        assert_eq!(history.redo(), Some((A, Block::Stone)));
    }

    #[test]
    fn only_the_first_edit_after_a_blast_is_marked() {
        use Event::*;
        let events = [Edit(A, Block::Stone), Blast, Edit(A, Block::Air), Edit(B, Block::Air), Undo, Redo];
        let history = History::from_events(&events);
        assert_eq!([0, 1, 2].map(|index| history.is_blast(index)), [false, true, false]);
    }

    #[test]
    fn editing_the_past_replaces_the_future() {
        use Event::*;
        let events = [Edit(A, Block::Stone), Edit(B, Block::Dirt), Undo, Edit(B, Block::Wood), Redo];
        let history = History::from_events(&events);
        assert!(history.past().eq([(A, Block::Stone), (B, Block::Wood)]));
        assert!(!history.has_future());
    }

    #[test]
    fn rewinding_restores_the_world_exactly() {
        let snapshot = |world: &World| {
            let mut blocks = Vec::new();
            for x in -8..8 {
                for z in -8..8 {
                    blocks.extend((50..80).map(|y| world.get(x, y, z)));
                }
            }
            blocks
        };
        let mut world = World::new(1, Vec::new());
        for pos in [(-1, -1), (0, -1), (-1, 0), (0, 0)] {
            world.load(pos);
        }
        let mut history = History::default();
        let mut snapshots = vec![snapshot(&world)];
        for i in 0..60i32 {
            // Scattered over the area, coming back to some spots several times.
            let pos = IVec3::new(i * 7 % 5 - 3, 62 + i % 4, i * 3 % 7 - 3);
            let block = [Block::Air, Block::Stone, Block::Wood][i as usize % 3];
            world.set(pos, block);
            history.edit(pos, block);
            snapshots.push(snapshot(&world));
        }
        let end = snapshots.len() - 1;
        for i in (0..end).rev() {
            if i == end / 2 {
                world.unload_except(|pos| *pos != chunk_at(0, 0)); // must work out of sight too
            }
            let (pos, block) = history.undo().unwrap();
            let block = block.unwrap_or_else(|| world.original(pos));
            world.set(pos, block);
            if i > end / 2 {
                assert!(snapshot(&world) == snapshots[i], "wrong after going back to edit {i}");
            }
        }
        world.load((0, 0));
        assert!(snapshot(&world) == snapshots[0]);
        while let Some((pos, block)) = history.redo() {
            world.set(pos, block);
        }
        assert!(snapshot(&world) == snapshots[end]);
    }
}
