//! Remembers the player's edits between runs. The terrain itself isn't stored, since the seed
//! recreates it.
//!
//! The file has one line per event, oldest first: `x y z block` for an edit, the same
//! with `revert` in front for one taken back by a time bubble, `blast` before the first edit
//! of an explosion, `fell x y z heading count` before the `count` edits that take away a falling
//! tree, `grew count` before those that put one in the place of a sapling, `item block change` before an edit that gives the player blocks or uses them
//! up, or `undo` or `redo` for a step through time. Lines are only ever added to the end, so a
//! crash can't damage earlier ones.

use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use glam::IVec3;

use crate::{
    chunk::{Block, Facing},
    door::Door,
    history::{Event, Fall},
};

pub struct Save {
    file: File,
}

impl Save {
    /// Opens a save, creating it if needed, and returns the events in it in the order they
    /// happened. Lines that make no sense are skipped but stay in the file.
    pub fn open(path: &Path) -> io::Result<(Self, Vec<Event>)> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut file = OpenOptions::new().read(true).append(true).create(true).open(path)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        if bytes.last().is_some_and(|byte| *byte != b'\n') {
            file.write_all(b"\n")?; // cut off mid-line: keep the next edit separate
        }

        let mut events = Vec::new();
        for (i, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
            match parse_event(line) {
                Some(event) => events.push(event),
                None => log::warn!("{}:{}: skipping unreadable line {line:?}", path.display(), i + 1),
            }
        }
        Ok((Self { file }, events))
    }

    pub fn record(&mut self, event: Event) -> io::Result<()> {
        let line = match event {
            Event::Edit(pos, block) => format!("{} {} {} {}\n", pos.x, pos.y, pos.z, block_name(block)),
            Event::Revert(pos, block) => {
                format!("revert {} {} {} {}\n", pos.x, pos.y, pos.z, block_name(block))
            }
            Event::Blast => "blast\n".to_string(),
            Event::Fell(Fall { foot, heading, edits }) => {
                format!("fell {} {} {} {heading} {edits}\n", foot.x, foot.y, foot.z)
            }
            Event::Grew(edits) => format!("grew {edits}\n"),
            Event::Item(block, change) => format!("item {} {change}\n", block_name(block)),
            Event::Undo => "undo\n".to_string(),
            Event::Redo => "redo\n".to_string(),
        };
        self.file.write_all(line.as_bytes())
    }
}

/// Where everything is stored: `~/.local/share/voxel` on Linux, `%APPDATA%\voxel` on Windows,
/// or `saves` in the current folder if there is no home folder to be found.
pub fn folder() -> PathBuf {
    let absolute = |name| env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let data = if cfg!(windows) {
        absolute("APPDATA")
    } else {
        absolute("XDG_DATA_HOME").or_else(|| absolute("HOME").map(|home| home.join(".local/share")))
    };
    data.map_or_else(|| PathBuf::from("saves"), |data| data.join("voxel"))
}

/// Where the save for a seed lives.
pub fn path_for_seed(seed: u32) -> PathBuf {
    folder().join(format!("seed-{seed}.txt"))
}

/// Writes a whole file. Goes through a second one, so that a crash halfway leaves the old one
/// intact.
pub fn replace_file(path: &Path, text: &str) -> io::Result<()> {
    let unfinished = path.with_extension("tmp");
    fs::write(&unfinished, text)?;
    fs::rename(&unfinished, path)
}

fn parse_event(line: &str) -> Option<Event> {
    match line.trim() {
        "blast" => return Some(Event::Blast),
        "undo" => return Some(Event::Undo),
        "redo" => return Some(Event::Redo),
        _ => {}
    }
    let line = line.trim();
    if let Some(item) = line.strip_prefix("item ") {
        let (block, change) = item.split_once(' ')?;
        return Some(Event::Item(block_from_name(block)?, change.trim().parse().ok()?));
    }
    if let Some(edits) = line.strip_prefix("grew ") {
        return Some(Event::Grew(edits.trim().parse().ok()?));
    }
    if let Some(fall) = line.strip_prefix("fell ") {
        let numbers: Vec<i32> = fall.split_whitespace().map(|word| word.parse().ok()).collect::<Option<_>>()?;
        let [x, y, z, heading, edits] = numbers[..] else { return None };
        return Some(Event::Fell(Fall { foot: IVec3::new(x, y, z), heading, edits: edits.try_into().ok()? }));
    }
    let reverted = line.strip_prefix("revert ");
    let mut words = reverted.unwrap_or(line).split_whitespace();
    let mut number = || words.next()?.parse().ok();
    let pos = IVec3::new(number()?, number()?, number()?);
    let block = block_from_name(words.next()?)?;
    let event = if reverted.is_some() { Event::Revert(pos, block) } else { Event::Edit(pos, block) };
    words.next().is_none().then_some(event)
}

// These names are in people's save files, so don't change them. A new block needs a line in
// both functions.
fn block_name(block: Block) -> String {
    let name = match block {
        Block::Air => "air",
        Block::Stone => "stone",
        Block::Dirt => "dirt",
        Block::Grass => "grass",
        Block::Wood => "wood",
        Block::Leaves => "leaves",
        Block::Coal => "coal",
        Block::Iron => "iron",
        Block::Gold => "gold",
        Block::Crystal => "crystal",
        Block::Water => "water",
        Block::Sapling => "sapling",
        Block::Torch(Facing::Up) => "torch",
        Block::Torch(Facing::East) => "torch-east",
        Block::Torch(Facing::West) => "torch-west",
        Block::Torch(Facing::South) => "torch-south",
        Block::Torch(Facing::North) => "torch-north",
        Block::Glass => "glass",
        // Such as `door-east` or `door-east-open-top`.
        Block::Door(Door { facing, is_open, is_upper }) => {
            let facing = DOOR_FACINGS.iter().find(|(_, other)| *other == facing).map_or("north", |(name, _)| name);
            let (open, top) = (if is_open { "-open" } else { "" }, if is_upper { "-top" } else { "" });
            return format!("door-{facing}{open}{top}");
        }
    };
    name.to_string()
}

const DOOR_FACINGS: [(&str, Facing); 4] =
    [("east", Facing::East), ("west", Facing::West), ("south", Facing::South), ("north", Facing::North)];

fn door_from_name(name: &str) -> Option<Door> {
    let rest = name.strip_prefix("door-")?;
    let (rest, is_upper) = rest.strip_suffix("-top").map_or((rest, false), |rest| (rest, true));
    let (rest, is_open) = rest.strip_suffix("-open").map_or((rest, false), |rest| (rest, true));
    let (_, facing) = DOOR_FACINGS.iter().find(|(name, _)| *name == rest)?;
    Some(Door { facing: *facing, is_open, is_upper })
}

fn block_from_name(name: &str) -> Option<Block> {
    match name {
        "air" => Some(Block::Air),
        "stone" => Some(Block::Stone),
        "dirt" => Some(Block::Dirt),
        "grass" => Some(Block::Grass),
        "wood" => Some(Block::Wood),
        "leaves" => Some(Block::Leaves),
        "coal" => Some(Block::Coal),
        "iron" => Some(Block::Iron),
        "gold" => Some(Block::Gold),
        "crystal" => Some(Block::Crystal),
        "water" => Some(Block::Water),
        "sapling" => Some(Block::Sapling),
        "torch" => Some(Block::Torch(Facing::Up)),
        "torch-east" => Some(Block::Torch(Facing::East)),
        "torch-west" => Some(Block::Torch(Facing::West)),
        "torch-south" => Some(Block::Torch(Facing::South)),
        "torch-north" => Some(Block::Torch(Facing::North)),
        "glass" => Some(Block::Glass),
        _ => door_from_name(name).map(Block::Door),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder for one test, removed again afterwards.
    struct TempFolder(PathBuf);

    impl TempFolder {
        fn new(name: &str) -> Self {
            let folder = env::temp_dir().join(format!("voxel-test-{}-{name}", std::process::id()));
            fs::create_dir(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn every_block_name_can_be_read_back() {
        let ores = [Block::Coal, Block::Iron, Block::Gold, Block::Crystal, Block::Water, Block::Sapling, Block::Glass];
        let blocks = [Block::Air, Block::Stone, Block::Dirt, Block::Grass, Block::Wood, Block::Leaves];
        for block in blocks.into_iter().chain(ores).chain(Facing::ALL.map(Block::Torch)).chain(Door::all().map(Block::Door)) {
            assert_eq!(block_from_name(&block_name(block)), Some(block));
        }
        assert_eq!(block_name(Block::Door(Door::ITEM)), "door-north");
        assert_eq!(block_from_name("door-up"), None);
    }

    #[test]
    fn events_survive_reopening() {
        let folder = TempFolder::new("reopen");
        let path = folder.0.join("new/folder/save.txt");
        let events = [
            Event::Edit(IVec3::new(1, 2, 3), Block::Stone),
            Event::Edit(IVec3::new(-40, 255, -1), Block::Dirt),
            Event::Undo,
            Event::Redo,
            Event::Edit(IVec3::new(0, 0, 0), Block::Grass),
            Event::Blast,
            Event::Fell(Fall { foot: IVec3::new(1, 70, -3), heading: -135, edits: 1 }),
            Event::Grew(48),
            Event::Item(Block::Torch(Facing::Up), -3),
            Event::Item(Block::Coal, 1),
            Event::Edit(IVec3::new(1, 2, 3), Block::Air),
            Event::Revert(IVec3::new(1, 2, 3), Block::Stone),
        ];
        // Two sessions, to check that the second one adds to the first.
        for (i, session) in events.chunks(3).enumerate() {
            let (mut save, loaded) = Save::open(&path).unwrap();
            assert_eq!(loaded, events[..i * 3]);
            for event in session {
                save.record(*event).unwrap();
            }
        }
        assert_eq!(Save::open(&path).unwrap().1, events);
    }

    #[test]
    fn damaged_lines_do_not_affect_the_rest() {
        let folder = TempFolder::new("damaged");
        let path = folder.0.join("save.txt");
        fs::write(&path, b"1 2 3 stone\n4 5 dirt\n\xff\xfe\n7 8 9 cheese\n1 1 1 dirt extra\nitem gold\nitem cheese 1\nfell 1 2 3 4\nfell 1 2 3 4 -5\ngrew -1\n6 6 6 grass\n4 5 6 sto").unwrap();
        let (mut save, loaded) = Save::open(&path).unwrap();
        let expected =
            [Event::Edit(IVec3::new(1, 2, 3), Block::Stone), Event::Edit(IVec3::splat(6), Block::Grass)];
        assert_eq!(loaded, expected);
        // The half-written last line must not swallow the next edit.
        let next = Event::Edit(IVec3::splat(7), Block::Dirt);
        save.record(next).unwrap();
        assert_eq!(Save::open(&path).unwrap().1.last(), Some(&next));
    }
}
