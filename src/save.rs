//! Remembers the player's edits between runs. The terrain itself isn't stored, since the seed
//! recreates it.
//!
//! The file has one `x y z block` line per edit, oldest first. New edits are only ever added
//! to the end, so a crash can't damage earlier ones.

use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use glam::IVec3;

use crate::chunk::Block;

pub struct Save {
    file: File,
}

impl Save {
    /// Opens a save, creating it if needed, and returns the edits in it in the order they
    /// were made. Lines that make no sense are skipped but stay in the file.
    pub fn open(path: &Path) -> io::Result<(Self, Vec<(IVec3, Block)>)> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut file = OpenOptions::new().read(true).append(true).create(true).open(path)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        if bytes.last().is_some_and(|byte| *byte != b'\n') {
            file.write_all(b"\n")?; // cut off mid-line: keep the next edit separate
        }

        let mut edits = Vec::new();
        for (i, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
            match parse_edit(line) {
                Some(edit) => edits.push(edit),
                None => log::warn!("{}:{}: skipping unreadable edit {line:?}", path.display(), i + 1),
            }
        }
        Ok((Self { file }, edits))
    }

    pub fn record(&mut self, pos: IVec3, block: Block) -> io::Result<()> {
        let line = format!("{} {} {} {}\n", pos.x, pos.y, pos.z, block_name(block));
        self.file.write_all(line.as_bytes())
    }
}

/// Where the save for a seed lives: `~/.local/share/voxel` on Linux, or `saves` in the
/// current folder if there is no home folder to be found.
pub fn path_for_seed(seed: u32) -> PathBuf {
    let absolute = |name| env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let folder = absolute("XDG_DATA_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/share")))
        .map_or_else(|| PathBuf::from("saves"), |data| data.join("voxel"));
    folder.join(format!("seed-{seed}.txt"))
}

fn parse_edit(line: &str) -> Option<(IVec3, Block)> {
    let mut words = line.split_whitespace();
    let mut number = || words.next()?.parse().ok();
    let pos = IVec3::new(number()?, number()?, number()?);
    let block = block_from_name(words.next()?)?;
    words.next().is_none().then_some((pos, block))
}

// These names are in people's save files, so don't change them. A new block needs a line in
// both functions.
fn block_name(block: Block) -> &'static str {
    match block {
        Block::Air => "air",
        Block::Stone => "stone",
        Block::Dirt => "dirt",
        Block::Grass => "grass",
        Block::Wood => "wood",
        Block::Leaves => "leaves",
    }
}

fn block_from_name(name: &str) -> Option<Block> {
    match name {
        "air" => Some(Block::Air),
        "stone" => Some(Block::Stone),
        "dirt" => Some(Block::Dirt),
        "grass" => Some(Block::Grass),
        "wood" => Some(Block::Wood),
        "leaves" => Some(Block::Leaves),
        _ => None,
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
        for block in [Block::Air, Block::Stone, Block::Dirt, Block::Grass, Block::Wood, Block::Leaves] {
            assert_eq!(block_from_name(block_name(block)), Some(block));
        }
    }

    #[test]
    fn edits_survive_reopening() {
        let folder = TempFolder::new("reopen");
        let path = folder.0.join("new/folder/save.txt");
        let edits = [
            (IVec3::new(1, 2, 3), Block::Stone),
            (IVec3::new(-40, 255, -1), Block::Dirt),
            (IVec3::new(0, 0, 0), Block::Grass),
            (IVec3::new(1, 2, 3), Block::Air),
        ];
        // Two sessions, to check that the second one adds to the first.
        for (i, session) in edits.chunks(2).enumerate() {
            let (mut save, loaded) = Save::open(&path).unwrap();
            assert_eq!(loaded, edits[..i * 2]);
            for (pos, block) in session {
                save.record(*pos, *block).unwrap();
            }
        }
        assert_eq!(Save::open(&path).unwrap().1, edits);
    }

    #[test]
    fn damaged_lines_do_not_affect_the_rest() {
        let folder = TempFolder::new("damaged");
        let path = folder.0.join("save.txt");
        fs::write(&path, b"1 2 3 stone\n4 5 dirt\n\xff\xfe\n7 8 9 cheese\n1 1 1 dirt extra\n6 6 6 grass\n4 5 6 sto").unwrap();
        let (mut save, loaded) = Save::open(&path).unwrap();
        let expected = [(IVec3::new(1, 2, 3), Block::Stone), (IVec3::splat(6), Block::Grass)];
        assert_eq!(loaded, expected);
        // The half-written last line must not swallow the next edit.
        save.record(IVec3::splat(7), Block::Dirt).unwrap();
        assert_eq!(Save::open(&path).unwrap().1.last(), Some(&(IVec3::splat(7), Block::Dirt)));
    }
}
