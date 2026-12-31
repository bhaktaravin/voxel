//! What the player can change in the menu. Kept in a file of its own, for all worlds.

use std::{fs, io, ops::RangeInclusive, path::Path};

use crate::save::replace_file;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    /// In percent of the usual speed.
    pub sensitivity: i32,
    /// How many chunks you can see in every direction.
    pub view_distance: i32,
    /// In percent.
    pub volume: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { sensitivity: 100, view_distance: 10, volume: 100 }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Setting {
    Sensitivity,
    ViewDistance,
    Volume,
}

impl Setting {
    pub const ALL: [Self; 3] = [Self::Sensitivity, Self::ViewDistance, Self::Volume];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sensitivity => "Mouse sensitivity",
            Self::ViewDistance => "View distance",
            Self::Volume => "Volume",
        }
    }

    pub fn range(self) -> RangeInclusive<i32> {
        match self {
            Self::Sensitivity => 10..=300,
            Self::ViewDistance => 4..=20,
            Self::Volume => 0..=100,
        }
    }

    /// The smallest change.
    pub fn step(self) -> i32 {
        match self {
            Self::Sensitivity => 10,
            Self::ViewDistance => 1,
            Self::Volume => 5,
        }
    }

    /// Its name in the file.
    fn key(self) -> &'static str {
        match self {
            Self::Sensitivity => "sensitivity",
            Self::ViewDistance => "view-distance",
            Self::Volume => "volume",
        }
    }
}

impl Settings {
    pub fn get(&self, setting: Setting) -> i32 {
        match setting {
            Setting::Sensitivity => self.sensitivity,
            Setting::ViewDistance => self.view_distance,
            Setting::Volume => self.volume,
        }
    }

    /// Keeps the value within what is possible.
    pub fn set(&mut self, setting: Setting, value: i32) {
        let value = value.clamp(*setting.range().start(), *setting.range().end());
        match setting {
            Setting::Sensitivity => self.sensitivity = value,
            Setting::ViewDistance => self.view_distance = value,
            Setting::Volume => self.volume = value,
        }
    }

    /// The value as the menu shows it.
    pub fn describe(&self, setting: Setting) -> String {
        match setting {
            Setting::ViewDistance => format!("{} chunks", self.view_distance),
            _ => format!("{}%", self.get(setting)),
        }
    }

    pub fn load(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    log::warn!("Using the usual settings, couldn't read {}: {error}", path.display());
                }
                Self::default()
            }
        }
    }

    pub fn store(&self, path: &Path) -> io::Result<()> {
        replace_file(path, &self.to_text())
    }

    fn to_text(self) -> String {
        Setting::ALL.map(|setting| format!("{} {}\n", setting.key(), self.get(setting))).concat()
    }

    /// Whatever is missing or makes no sense stays as usual.
    fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.trim().split_once(' ')) {
            let setting = Setting::ALL.into_iter().find(|setting| setting.key() == key);
            if let (Some(setting), Ok(value)) = (setting, value.trim().parse()) {
                settings.set(setting, value);
            }
        }
        settings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn come_back_as_stored() {
        let settings = Settings { sensitivity: 250, view_distance: 7, volume: 0 };
        assert_eq!(Settings::parse(&settings.to_text()), settings);
    }

    #[test]
    fn damaged_lines_do_not_affect_the_rest() {
        let settings = Settings::parse("sensitivity lots\n\nview-distance 5000\nshoe-size 44\nvolume 30");
        assert_eq!(settings, Settings { view_distance: 20, volume: 30, ..Settings::default() });
        assert_eq!(Settings::parse(""), Settings::default());
    }
}
