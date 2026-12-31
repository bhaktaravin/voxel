//! Which worlds there are. Each one belongs to a seed, and exists once it has a save file.

use std::{
    fs, io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use glam::IVec2;

use crate::{save::replace_file, terrain::hash};

/// The world everyone starts in.
pub const FIRST_SEED: u32 = 1;

/// The file that remembers which world was played last.
const LAST_WORLD: &str = "last-world.txt";

const FIRST_WORDS: [&str; 24] = [
    "Amber", "Quiet", "Misty", "Golden", "Hollow", "Silver", "Windy", "Mossy", "Hidden", "Crimson", "Sleepy",
    "Frosty", "Sunny", "Lonely", "Emerald", "Stormy", "Gentle", "Ancient", "Copper", "Wild", "Starry", "Dusty",
    "Bright", "Secret",
];
const SECOND_WORDS: [&str; 24] = [
    "Hills", "Valley", "Lakes", "Meadow", "Woods", "Shores", "Peaks", "Hollows", "Fields", "Ridge", "Springs",
    "Caverns", "Heights", "Grove", "Plains", "Cliffs", "Harbour", "Glade", "Moor", "Canyon", "Marsh", "Orchard",
    "Bay", "Downs",
];

/// A name to tell worlds apart. The same seed always has the same one.
pub fn name(seed: u32) -> String {
    let pick = |words: [&'static str; 24], n| words[hash(seed ^ 0x3A3E_0001, IVec2::new(n, 0)) as usize % words.len()];
    format!("{} {}", pick(FIRST_WORDS, 0), pick(SECOND_WORDS, 1))
}

/// The seeds of all worlds in the folder of the saves, oldest first.
pub fn list(folder: &Path) -> Vec<u32> {
    let mut worlds: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|file| {
            let seed = file.file_name().to_str()?.strip_prefix("seed-")?.strip_suffix(".txt")?.parse().ok()?;
            let details = file.metadata().ok()?;
            Some((details.created().or_else(|_| details.modified()).unwrap_or(UNIX_EPOCH), seed))
        })
        .collect();
    worlds.sort();
    worlds.into_iter().map(|(_, seed)| seed).collect()
}

/// A seed for a new world, whose name isn't taken.
pub fn new_seed(taken: &[u32]) -> u32 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let mut seed = hash(time.subsec_nanos(), IVec2::new(time.as_secs() as i32, 0));
    // There are more names than anyone needs, but don't look for a free one forever.
    for _ in 0..1000 {
        if taken.iter().all(|other| name(*other) != name(seed)) {
            break;
        }
        seed = hash(seed, IVec2::ONE);
    }
    while taken.contains(&seed) {
        seed = seed.wrapping_add(1);
    }
    seed
}

/// The world that was played last, or the first one.
pub fn last_played(folder: &Path) -> u32 {
    let text = fs::read_to_string(folder.join(LAST_WORLD)).unwrap_or_default();
    text.trim().parse().unwrap_or(FIRST_SEED)
}

pub fn store_last_played(folder: &Path, seed: u32) -> io::Result<()> {
    replace_file(&folder.join(LAST_WORLD), &format!("{seed}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_worlds_and_nothing_else() {
        let folder = std::env::temp_dir().join(format!("voxel-test-{}-worlds", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let empty = (list(&folder), last_played(&folder));
        let files =
            ["seed-7.txt", "seed-7-player.txt", "settings.txt", "seed-x.txt", "seed-4294967295.txt", "seed-5.tmp"];
        for file in files {
            fs::write(folder.join(file), "").unwrap();
        }
        store_last_played(&folder, 7).unwrap();
        let mut worlds = list(&folder);
        worlds.sort();
        let last = last_played(&folder);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(empty, (vec![], FIRST_SEED));
        assert_eq!((worlds, last), (vec![7, u32::MAX], 7));
        assert_eq!(list(&folder), []); // no folder at all
    }

    #[test]
    fn new_worlds_have_new_names() {
        let mut worlds = vec![FIRST_SEED];
        for _ in 0..100 {
            let seed = new_seed(&worlds);
            assert!(worlds.iter().all(|other| *other != seed && name(*other) != name(seed)));
            worlds.push(seed);
        }
    }
}
