//! The timeline of the player's edits, which can be played backwards and forwards.

use std::{collections::HashMap, ops::Range};

use glam::{IVec3, Vec3};

use crate::{
    chunk::Block,
    inventory::{Change, Inventory},
};

/// A tree falling over.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Fall {
    /// The block that was cut away under it.
    pub foot: IVec3,
    /// Where it falls, in degrees from east to south.
    pub heading: i32,
    /// How many edits take away its blocks.
    pub edits: usize,
}

/// Something that happened to the timeline. The save file is a list of these.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    /// The player turned the block at this position into another.
    Edit(IVec3, Block),
    /// A time bubble took the block at this position back to what it was before the last edit
    /// there that hasn't been taken back yet.
    Revert(IVec3, Block),
    /// The next edit is the first of an explosion, at its centre.
    Blast,
    /// The next few edits are the blocks of a tree that falls over.
    Fell(Fall),
    /// The next edit also changes how many of a block the player has. There can be several of
    /// these for one edit.
    Item(Block, i32),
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
    /// The falling tree it belongs to, and the index of that tree's first edit.
    fall: Option<(usize, Fall)>,
    /// The edit this position now looks as it did after: usually this one, but an earlier one
    /// for a revert. `None` means the original block.
    state: Option<usize>,
    /// What the player gained or used up by it.
    items: Vec<Change>,
}

/// One block for a time bubble to take back.
pub struct Reversal {
    pub pos: IVec3,
    /// The edit being taken back, and the block it put there.
    pub index: usize,
    pub block: Block,
    /// What was there before, where `None` means the original block.
    pub earlier: Option<Block>,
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
    /// The tree whose edits are being added.
    next_fall: Option<(usize, Fall)>,
    /// The `items` of the next edit.
    next_items: Vec<Change>,
    /// What the player has at the current point in time.
    inventory: Inventory,
}

impl History {
    pub fn from_events(events: &[Event]) -> Self {
        let mut history = Self::default();
        for event in events {
            match event {
                Event::Edit(pos, block) => history.edit(*pos, *block),
                Event::Revert(pos, block) => history.revert(*pos, *block),
                Event::Blast => history.blast(),
                Event::Fell(fall) => history.fell(*fall),
                Event::Item(block, change) => history.item(*block, *change),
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

    /// Announces that the next edits are the blocks of a falling tree.
    pub fn fell(&mut self, fall: Fall) {
        self.next_fall = Some((self.now, fall));
    }

    /// The falling tree that begins with edit number `index`.
    pub fn fall_at(&self, index: usize) -> Option<Fall> {
        self.edits.get(index)?.fall.filter(|(first, _)| *first == index).map(|(_, fall)| fall)
    }

    /// The edits of the falling tree that begins with edit number `first`.
    pub fn fall_edits(&self, first: usize) -> Range<usize> {
        let belongs = |edit: &&Edit| edit.fall.is_some_and(|(start, _)| start == first);
        first..first + self.edits[first..].iter().take_while(belongs).count()
    }

    /// The trees that fell just before edit number `index` with nothing in between, latest first,
    /// and the index of the first edit of each.
    pub fn falls_before(&self, mut index: usize) -> Vec<(usize, Fall)> {
        let mut falls = Vec::new();
        while let Some(fall) = index.checked_sub(1).and_then(|last| self.edits[last].fall) {
            falls.push(fall);
            index = fall.0;
        }
        falls
    }

    /// Announces that the next edit also changes how many of a block the player has.
    pub fn item(&mut self, block: Block, change: i32) {
        self.next_items.push((block, change));
    }

    /// What the player gained or used up by edit number `index`.
    pub fn items(&self, index: usize) -> &[Change] {
        &self.edits[index].items
    }

    pub fn inventory(&self) -> &Inventory {
        &self.inventory
    }

    /// Whether an explosion began with edit number `index`.
    pub fn is_blast(&self, index: usize) -> bool {
        self.edits[index].is_blast
    }

    /// Adds an edit. Changing the past replaces the old future.
    pub fn edit(&mut self, pos: IVec3, block: Block) {
        self.push(pos, block, Some(self.now));
    }

    /// Adds an edit that takes back the last one in this position that still stands. `block` is
    /// what was there before it. The player gets back what it used up, and loses what it gave.
    pub fn revert(&mut self, pos: IVec3, block: Block) {
        self.next_fall = None;
        if let Some(standing) = self.standing_edit(pos) {
            self.next_items = self.edits[standing].items.iter().map(|(item, change)| (*item, -change)).collect();
            self.push(pos, block, self.state_before(standing));
        }
    }

    /// The last edit in a position that hasn't been taken back by a revert.
    pub fn standing_edit(&self, pos: IVec3) -> Option<usize> {
        self.edits[*self.latest.get(&pos)?].state
    }

    /// Whether the last change here that still stands replaced the original block.
    pub fn is_first_change(&self, pos: IVec3) -> bool {
        self.standing_edit(pos).is_some_and(|index| self.state_before(index).is_none())
    }

    fn state_before(&self, index: usize) -> Option<usize> {
        self.edits[index].previous.and_then(|previous| self.edits[previous].state)
    }

    /// Everything that can be taken back within a sphere, latest first.
    pub fn reversals(&self, centre: Vec3, radius: f32) -> Vec<Reversal> {
        let mut reversals = Vec::new();
        for pos in self.latest.keys() {
            if (pos.as_vec3() + 0.5).distance(centre) > radius {
                continue;
            }
            let mut standing = self.standing_edit(*pos);
            while let Some(index) = standing {
                standing = self.state_before(index);
                let earlier = standing.map(|index| self.edits[index].block);
                reversals.push(Reversal { pos: *pos, index, block: self.edits[index].block, earlier });
            }
        }
        reversals.sort_by_key(|reversal| std::cmp::Reverse(reversal.index));
        reversals
    }

    fn push(&mut self, pos: IVec3, block: Block, state: Option<usize>) {
        self.edits.truncate(self.now);
        let previous = self.latest.insert(pos, self.now);
        let is_blast = std::mem::take(&mut self.blast_is_next);
        let fall = self.next_fall.filter(|(first, fall)| self.now < first + fall.edits);
        let items = std::mem::take(&mut self.next_items);
        for change in &items {
            self.inventory.add(*change);
        }
        self.edits.push(Edit { pos, block, previous, is_blast, fall, state, items });
        self.now += 1;
    }

    /// Goes back by one edit. Returns the position it changed and the block an earlier edit
    /// had put there, or `None` in its place if the block was still the original one.
    pub fn undo(&mut self) -> Option<(IVec3, Option<Block>)> {
        self.next_fall = None;
        self.now = self.now.checked_sub(1)?;
        let Edit { pos, previous, .. } = self.edits[self.now];
        for (item, change) in &self.edits[self.now].items {
            self.inventory.add((*item, -change));
        }
        match previous {
            Some(index) => self.latest.insert(pos, index),
            None => self.latest.remove(&pos),
        };
        Some((pos, previous.map(|index| self.edits[index].block)))
    }

    /// Goes forward by one edit and returns it.
    pub fn redo(&mut self) -> Option<(IVec3, Block)> {
        self.next_fall = None;
        let edit = self.edits.get(self.now)?;
        let Edit { pos, block, .. } = *edit;
        for change in &edit.items {
            self.inventory.add(*change);
        }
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
    fn the_edits_of_a_falling_tree_belong_together() {
        use Event::*;
        let fall = |edits| Fall { foot: A, heading: 90, edits };
        let air = |pos| Edit(pos, Block::Air);
        let events = [air(A), Fell(fall(2)), air(B), air(B + 1), Fell(fall(1)), air(B + 2), air(B + 3)];
        let mut history = History::from_events(&events);
        assert_eq!([0, 1, 2, 3, 4].map(|index| history.fall_at(index).is_some()), [false, true, false, true, false]);
        assert_eq!((history.fall_edits(1), history.fall_edits(3)), (1..3, 3..4));
        assert_eq!(history.falls_before(5), []);
        assert_eq!(history.falls_before(4), [(3, fall(1)), (1, fall(2))]);
        assert_eq!(history.falls_before(0), []);
        // They still do after going back and forth, but nothing new joins them.
        for _ in 0..4 {
            history.undo();
        }
        history.redo();
        assert_eq!(history.fall_edits(1), 1..3);
        history.edit(B, Block::Stone);
        assert_eq!(history.fall_edits(1), 1..2);
    }

    #[test]
    fn editing_the_past_replaces_the_future() {
        use Event::*;
        let events = [Edit(A, Block::Stone), Edit(B, Block::Dirt), Undo, Edit(B, Block::Wood), Redo];
        let history = History::from_events(&events);
        assert!(history.past().eq([(A, Block::Stone), (B, Block::Wood)]));
        assert!(!history.has_future());
    }

    /// Takes back up to `count` edits around A, and returns the blocks that reappeared.
    fn use_bubble(history: &mut History, count: usize) -> Vec<Option<Block>> {
        let reversals = history.reversals(A.as_vec3(), 2.0);
        let mut earlier = Vec::new();
        for reversal in reversals.into_iter().take(count) {
            assert_eq!(history.standing_edit(reversal.pos), Some(reversal.index));
            history.revert(reversal.pos, reversal.earlier.unwrap_or(Block::Grass));
            earlier.push(reversal.earlier);
        }
        earlier
    }

    #[test]
    fn bubbles_only_reach_nearby_edits_and_continue_where_they_stopped() {
        let mut history = History::default();
        for block in [Block::Stone, Block::Dirt, Block::Wood] {
            history.edit(A, block);
            history.edit(B, block); // too far away
        }
        assert_eq!(use_bubble(&mut history, 2), [Some(Block::Dirt), Some(Block::Stone)]);
        // A second bubble goes further back instead of undoing the first.
        assert_eq!(use_bubble(&mut history, 9), [None]);
        assert_eq!(use_bubble(&mut history, 9), []);
        assert_eq!(history.standing_edit(B), Some(5));
        // New edits can be taken back again, down to the same original.
        history.edit(A, Block::Leaves);
        assert_eq!(use_bubble(&mut history, 9), [None]);
    }

    #[test]
    fn the_inventory_follows_time() {
        use Event::*;
        let mined = [Item(Block::Gold, 1), Edit(A, Block::Air)];
        let placed = [Item(Block::Gold, -1), Edit(B, Block::Gold)];
        let mut history = History::from_events(&[mined, placed].concat());
        let gold = |history: &History| history.inventory().count(Block::Gold);
        assert_eq!(gold(&history), 0);
        history.undo();
        assert_eq!(gold(&history), 1);
        history.undo();
        assert_eq!(gold(&history), 0);
        history.redo();
        assert_eq!(gold(&history), 1);
        // Bubbles, and rewinding them.
        history.revert(A, Block::Gold);
        assert_eq!(gold(&history), 0);
        history.undo();
        assert_eq!(gold(&history), 1);
        // An edit without items, such as in unlimited mode, changes nothing.
        history.edit(B, Block::Gold);
        assert_eq!(gold(&history), 1);
    }

    #[test]
    fn rewinding_time_also_rewinds_bubbles() {
        use Event::*;
        let events = [Edit(A, Block::Stone), Edit(A, Block::Air), Revert(A, Block::Stone)];
        let mut history = History::from_events(&events);
        assert_eq!(history.standing_edit(A), Some(0));
        assert_eq!(history.undo(), Some((A, Some(Block::Air))));
        assert_eq!(history.standing_edit(A), Some(1));
        assert_eq!(history.redo(), Some((A, Block::Stone)));
        assert_eq!(history.standing_edit(A), Some(0));
        assert_eq!(use_bubble(&mut history, 9), [None]);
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
