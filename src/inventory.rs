//! What the player has collected.

use crate::chunk::{Block, Facing};

/// How many torches one coal makes.
pub const TORCHES_PER_COAL: i32 = 4;

/// An item and by how much its number changes.
pub type Change = (Block, i32);

/// How many the player has of each block.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Inventory(Vec<Change>);

/// The item a block turns into when it is collected: torches lose their direction.
pub fn item(block: Block) -> Block {
    match block {
        Block::Torch(_) => Block::Torch(Facing::Up),
        block => block,
    }
}

impl Inventory {
    pub fn count(&self, block: Block) -> i32 {
        self.0.iter().find(|(kind, _)| *kind == item(block)).map_or(0, |(_, count)| *count)
    }

    pub fn add(&mut self, (block, change): Change) {
        match self.0.iter_mut().find(|(kind, _)| *kind == item(block)) {
            Some((_, count)) => *count += change,
            None => self.0.push((item(block), change)),
        }
    }

    /// Reverses some changes, unless that takes away something the player no longer has.
    /// Returns whether it did.
    pub fn take_back(&mut self, changes: &[Change]) -> bool {
        let mut result = self.clone();
        for (block, change) in changes {
            result.add((*block, -change));
        }
        let is_possible = changes.iter().all(|(block, change)| *change <= 0 || result.count(*block) >= 0);
        if is_possible {
            *self = result;
        }
        is_possible
    }

    /// How many of a block could be placed, including torches still to be made from coal.
    pub fn available(&self, block: Block) -> i32 {
        let from_coal = if block.is_torch() { self.count(Block::Coal).max(0) * TORCHES_PER_COAL } else { 0 };
        self.count(block).max(0) + from_coal
    }

    /// What placing a block costs, or `None` if the player has none.
    pub fn cost(&self, block: Block) -> Option<Vec<Change>> {
        if self.count(block) > 0 {
            Some(vec![(item(block), -1)])
        } else if self.available(block) > 0 {
            Some(vec![(Block::Coal, -1), (item(block), TORCHES_PER_COAL - 1)])
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coal_turns_into_torches_when_there_are_none() {
        let torch = Block::Torch(Facing::East);
        let mut inventory = Inventory::default();
        assert_eq!(inventory.cost(torch), None);
        inventory.add((Block::Coal, 2));
        for left in (0..8).rev() {
            for change in inventory.cost(torch).unwrap() {
                inventory.add(change);
            }
            assert_eq!(inventory.available(torch), left);
        }
        assert_eq!(inventory.count(Block::Coal), 0);
        assert_eq!(inventory.cost(torch), None);
    }

    #[test]
    fn nothing_is_taken_back_that_is_already_gone() {
        let mut inventory = Inventory::default();
        inventory.add((Block::Gold, 1));
        assert!(!inventory.take_back(&[(Block::Gold, 2)]));
        assert_eq!(inventory.count(Block::Gold), 1);
        assert!(inventory.take_back(&[(Block::Gold, 1)]));
        assert!(!inventory.take_back(&[(Block::Gold, 1)]));
        // Giving back what was used always works.
        assert!(inventory.take_back(&[(Block::Gold, -1)]));
        assert_eq!(inventory.count(Block::Gold), 1);
    }
}
