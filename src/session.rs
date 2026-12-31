//! Remembers where the player was and what they were doing, to carry on from there next time.
//! Unlike the timeline in `save`, only the latest state is kept, in a small file of its own.

use std::{
    fs, io,
    path::{Path, PathBuf},
    str::FromStr,
};

use glam::{IVec3, Vec3};

use crate::save::replace_file;

/// Positions further out than this can't be right.
const FURTHEST: f32 = 1e7;

#[derive(Clone, PartialEq, Debug)]
pub struct Session {
    pub feet: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub flying: bool,
    /// The selected hotbar slot, starting at 0.
    pub slot: usize,
    pub unlimited: bool,
    /// Seconds since a sunrise.
    pub time_of_day: f32,
    /// Seconds since the weather of this world began.
    pub weather_time: f32,
    /// Where the saplings are, and their ages in seconds.
    pub saplings: Vec<(IVec3, f32)>,
}

/// The file that goes with a save file: `seed-1.txt` has `seed-1-player.txt`.
pub fn path_beside(save: &Path) -> PathBuf {
    let name = save.file_stem().unwrap_or_default().to_string_lossy();
    save.with_file_name(format!("{name}-player.txt"))
}

impl Session {
    /// `None` if there is nothing stored yet.
    pub fn load(path: &Path) -> Option<Self> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) => {
                log::warn!("Starting from the beginning, couldn't read {}: {error}", path.display());
                return None;
            }
        };
        let session = Self::parse(&text);
        if session.is_none() {
            log::warn!("Starting from the beginning, {} makes no sense", path.display());
        }
        session
    }

    /// Replaces what was stored.
    pub fn store(&self, path: &Path) -> io::Result<()> {
        replace_file(path, &self.to_text())
    }

    fn to_text(&self) -> String {
        let Self { feet, yaw, pitch, flying, slot, unlimited, time_of_day, weather_time, saplings } = self;
        let mut text = format!(
            "position {} {} {}\nlook {yaw} {pitch}\nflying {flying}\nslot {slot}\n\
             unlimited {unlimited}\ntime {time_of_day}\nweather {weather_time}\n",
            feet.x, feet.y, feet.z
        );
        for (pos, age) in saplings {
            text += &format!("sapling {} {} {} {age}\n", pos.x, pos.y, pos.z);
        }
        text
    }

    fn parse(text: &str) -> Option<Self> {
        let [x, y, z] = values(text, "position")?;
        let [yaw, pitch] = values(text, "look")?;
        let [flying] = values(text, "flying")?;
        let [slot] = values(text, "slot")?;
        let [unlimited] = values(text, "unlimited")?;
        let [time_of_day] = values(text, "time")?;
        // Older files don't have this one.
        let [weather_time] = values(text, "weather").filter(|[time]: &[f32; 1]| time.is_finite()).unwrap_or([0.0]);
        let feet = Vec3::new(x, y, z);
        let is_sensible = feet.abs().cmple(Vec3::splat(FURTHEST)).all()
            && [yaw, pitch, time_of_day].iter().all(|number: &f32| number.is_finite());
        // Without its line, a sapling only starts from the beginning.
        let saplings = text.lines().filter_map(|line| {
            let mut words = line.strip_prefix("sapling ")?.split_whitespace();
            let mut number = || words.next()?.parse().ok();
            let pos = IVec3::new(number()?, number()?, number()?);
            let age: f32 = words.next()?.parse().ok()?;
            age.is_finite().then_some((pos, age))
        });
        let saplings = saplings.collect();
        is_sensible.then_some(Self { feet, yaw, pitch, flying, slot, unlimited, time_of_day, weather_time, saplings })
    }
}

/// The values on the line that starts with `name`.
fn values<T: FromStr, const N: usize>(text: &str, name: &str) -> Option<[T; N]> {
    let mut words = text.lines().map(str::split_whitespace).find_map(|mut words| {
        (words.next() == Some(name)).then_some(words)
    })?;
    let values: Vec<T> = words.by_ref().map(|word| word.parse().ok()).collect::<Option<_>>()?;
    values.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SESSION: Session = Session {
        feet: Vec3::new(-63.512_34, 42.000_1, 1_234.567_9),
        yaw: 2.345_678_9,
        pitch: -0.1,
        flying: true,
        slot: 6,
        unlimited: false,
        time_of_day: 123.456,
        weather_time: 4321.5,
        saplings: Vec::new(),
    };

    #[test]
    fn comes_back_exactly_as_stored() {
        let folder = std::env::temp_dir().join(format!("voxel-test-{}-session", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let path = path_beside(&folder.join("seed-7.txt"));
        assert!(path.ends_with("seed-7-player.txt"));
        let before = Session::load(&path);
        SESSION.store(&path).unwrap();
        let saplings = vec![(IVec3::new(-5, 66, 12), 45.678), (IVec3::new(0, 1, 2), 0.0)];
        let later = Session { slot: 2, saplings, ..SESSION };
        later.store(&path).unwrap();
        let after = Session::load(&path);
        let files = fs::read_dir(&folder).unwrap().count();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!((before, after, files), (None, Some(later), 1));
    }

    #[test]
    fn damaged_files_are_ignored() {
        let text = SESSION.to_text();
        assert_eq!(Session::parse(&text), Some(SESSION));
        for (from, to) in [("position -63", "position x"), ("1234.5679", ""), ("1234.5679", "NaN"), ("42", "inf"), ("slot 6", "slot -1"), ("time", "tim")] {
            let damaged = text.replacen(from, to, 1);
            assert_ne!(damaged, text);
            assert_eq!(Session::parse(&damaged), None, "{damaged}");
        }
        assert_eq!(Session::parse(""), None);
        let older = text.replace("weather 4321.5\n", "");
        assert_eq!(Session::parse(&older), Some(Session { weather_time: 0.0, ..SESSION }));
        let odd_saplings = text + "sapling 1 2\nsapling 1 2 3 NaN\nsapling 1 2 3 4.5\n";
        let expected = Session { saplings: vec![(IVec3::new(1, 2, 3), 4.5)], ..SESSION };
        assert_eq!(Session::parse(&odd_saplings), Some(expected));
    }
}
