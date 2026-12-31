//! What the player has collected.

use crate::{
    chunk::{Block, Facing},
    door::Door,
};

/// What a block is made from when there are none left, as the material, how many of it that takes,
/// and how many it makes.
fn recipe(block: Block) -> Option<(Block, i32, i32)> {
    match block {
        Block::Torch(_) => Some((Block::Coal, 1, 4)),
        Block::Glass => Some((Block::Stone, 1, 1)),
        Block::Door(_) => Some((Block::Wood, 2, 1)),
        _ => None,
    }
}

/// An item and by how much its number changes.
pub type Change = (Block, i32);

/// How many the player has of each block.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Inventory(Vec<Change>);

/// The item a block turns into when it is collected: torches and doors lose their direction.
pub fn item(block: Block) -> Block {
    match block {
        Block::Torch(_) => Block::Torch(Facing::Up),
        Block::Door(_) => Block::Door(Door::ITEM),
        block => block,
    }
}

/// What the player gets for breaking a block. A door has two halves but is one item.
pub fn loot(block: Block) -> Vec<Change> {
    match block {
        Block::Door(door) if !door.is_upper => Vec::new(),
        block => vec![(item(block), 1)],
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

    /// How many of a block could be placed, including those still to be made.
    pub fn available(&self, block: Block) -> i32 {
        let still_to_be_made =
            recipe(block).map_or(0, |(material, takes, makes)| self.count(material).max(0) / takes * makes);
        self.count(block).max(0) + still_to_be_made
    }

    /// What placing a block costs, or `None` if the player has none.
    pub fn cost(&self, block: Block) -> Option<Vec<Change>> {
        if self.count(block) > 0 {
            return Some(vec![(item(block), -1)]);
        }
        let (material, takes, makes) = recipe(block).filter(|_| self.available(block) > 0)?;
        let mut changes = vec![(material, -takes), (item(block), makes - 1)];
        changes.retain(|(_, change)| *change != 0);
        Some(changes)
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
    fn doors_take_two_wood_and_come_back_whole() {
        let door = Block::Door(Door { is_open: true, ..Door::ITEM });
        let mut inventory = Inventory::default();
        inventory.add((Block::Wood, 1));
        assert_eq!((inventory.available(door), inventory.cost(door)), (0, None));
        inventory.add((Block::Wood, 2));
        assert_eq!((inventory.available(door), inventory.cost(door)), (1, Some(vec![(Block::Wood, -2)])));
        let halves = [Door::ITEM, Door::ITEM.other_half()].map(|half| loot(Block::Door(half)));
        assert_eq!(halves.concat(), [(Block::Door(Door::ITEM), 1)]);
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
