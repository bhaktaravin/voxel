//! Tells the player in plain words why the game can't go on, and what to do about it: in the
//! terminal, and in a small window for those who didn't start it from one.

use std::{
    env, fs,
    panic::{self, AssertUnwindSafe},
    process::{Command, Stdio},
    sync::Mutex,
    thread,
    time::Duration,
};

const ISSUES: &str = "https://github.com/bhaktaravin/voxel/issues";
/// The variable with the path of the player's home folder.
const HOME: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
/// Technical details longer than this are cut off.
const MAX_DETAILS: usize = 600;

/// Why the game can't go on. Each comes with the technical details.
#[derive(Debug)]
pub enum Trouble {
    /// There is no desktop to open a window on.
    NoScreen(String),
    /// Something that desktops usually come with isn't installed.
    MissingLibrary(String),
    NoWindow(String),
    /// Neither Vulkan nor OpenGL work.
    NoGraphics(String),
    /// There is a graphics driver, but it can't do everything the game needs.
    WeakGraphics(String),
    /// The desktop went away while the game was running.
    LostScreen(String),
    /// A mistake in the game itself.
    Crash(String),
}

/// Trouble from a message of the window library, which only says in words whether it is about a
/// missing library.
pub fn from_words(otherwise: fn(String) -> Trouble, details: String) -> Trouble {
    let is_missing = ["shared librar", "could not be loaded"].iter().any(|words| details.contains(words));
    if is_missing { Trouble::MissingLibrary(details) } else { otherwise(details) }
}

/// Makes any error into the details of some kind of trouble.
pub fn because<E: std::fmt::Display>(kind: fn(String) -> Trouble) -> impl Fn(E) -> Trouble {
    move |error| kind(error.to_string())
}

impl Trouble {
    fn explanation(&self) -> &'static str {
        match self {
            Self::NoGraphics(_) | Self::WeakGraphics(_) if cfg!(windows) => {
                "voxel can't start because it found no graphics driver that can do everything it needs.\n\
                 \n\
                 What you can try:\n\
                 - Open Windows Update, install all updates, and restart the computer.\n\
                 - Install the newest driver from the maker of your graphics card: NVIDIA, AMD or Intel.\n\
                 Very old graphics cards may not work at all."
            }
            Self::NoScreen(_) => {
                "voxel can't start because it found no desktop to open its window on.\n\
                 \n\
                 What you can try:\n\
                 - Start it from a terminal on your desktop, not over SSH or from a text console.\n\
                 - Don't start it with sudo or as another user."
            }
            Self::MissingLibrary(_) => {
                "voxel can't start because a library it needs isn't installed.\n\
                 \n\
                 What you can try:\n\
                 - Ubuntu or Debian: install the packages libx11-6, libx11-xcb1, libxcursor1, libxi6 and \
                 libxkbcommon-x11-0.\n\
                 - Fedora: install libX11, libX11-xcb, libXcursor, libXi and libxkbcommon-x11.\n\
                 - Arch: install libx11, libxcursor, libxi and libxkbcommon-x11."
            }
            Self::NoWindow(_) => {
                "voxel can't start because your desktop didn't let it open a window.\n\
                 \n\
                 What you can try:\n\
                 - Log out and back in, or restart the computer, and try again."
            }
            Self::NoGraphics(_) => {
                "voxel can't start because it found no working graphics driver.\n\
                 \n\
                 What you can try:\n\
                 - AMD or Intel graphics: install the package mesa-vulkan-drivers (on Ubuntu, Debian \
                 or Fedora), or vulkan-radeon or vulkan-intel (on Arch).\n\
                 - NVIDIA graphics: install NVIDIA's own driver, the way your system recommends.\n\
                 - If you just updated your system, restart the computer."
            }
            Self::WeakGraphics(_) => {
                "voxel can't start because your graphics driver can't do everything it needs.\n\
                 \n\
                 What you can try:\n\
                 - Install all updates for your system, then restart the computer.\n\
                 - If the computer has two graphics cards, start the game on the other one.\n\
                 Very old graphics cards may not work at all."
            }
            Self::LostScreen(_) => {
                "voxel had to stop because it lost the connection to your desktop.\n\
                 \n\
                 What you built is stored as you go, so it should be there when you start again."
            }
            Self::Crash(_) => {
                "Sorry, voxel had to stop because of a mistake in the game.\n\
                 \n\
                 What you built is stored as you go, so it should be there when you start again."
            }
        }
    }

    fn details(&self) -> &str {
        match self {
            Self::NoScreen(details)
            | Self::MissingLibrary(details)
            | Self::NoWindow(details)
            | Self::NoGraphics(details)
            | Self::WeakGraphics(details)
            | Self::LostScreen(details)
            | Self::Crash(details) => details,
        }
    }

    /// Everything there is to say about it.
    fn message(&self) -> String {
        let request = match self {
            Self::Crash(_) => "Please report it, with what you were doing and the lines below:",
            Self::LostScreen(_) => "If it happens again, please report it with the lines below:",
            _ => "If that doesn't help, please report it with the lines below:",
        };
        let all = without_home(self.details().trim());
        let mut details: String = all.chars().take(MAX_DETAILS).collect();
        if details.len() < all.len() {
            details.push_str("...");
        }
        format!("{}\n\n{request}\n{ISSUES}\n\n{}\n{details}\n", self.explanation(), system())
    }

    pub fn print(&self) {
        eprintln!("\n{}", self.message());
    }

    /// Opens a small window with the message, using whatever the desktop has for that. It stays
    /// when the game ends, which should be soon: until then, a crashed game's window stays too.
    pub fn show(&self) {
        if matches!(self, Self::NoScreen(_)) {
            return;
        }
        let message = self.message();
        #[cfg(windows)]
        message_box(&message);
        if cfg!(windows) {
            return;
        }
        let ways: [(&str, &[&str]); 3] = [
            ("zenity", &["--error", "--title=voxel", "--no-markup", "--width=600", "--text"]),
            ("kdialog", &["--title", "voxel", "--error"]),
            ("xmessage", &["-center", "-title", "voxel"]),
        ];
        for (program, arguments) in ways {
            let mut command = Command::new(program);
            command.args(arguments).arg(&message);
            command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            let Ok(mut window) = command.spawn() else { continue };
            // One that doesn't work ends right away, and not with the 0 or 1 of a closed one.
            thread::sleep(Duration::from_millis(300));
            match window.try_wait() {
                Ok(Some(status)) if !matches!(status.code(), Some(0 | 1)) => {}
                _ => return,
            }
        }
    }
}

/// Shows a message in a window of its own, and waits until it is closed.
#[cfg(windows)]
fn message_box(message: &str) {
    use std::{ffi::c_void, ptr::null_mut};

    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(owner: *mut c_void, text: *const u16, title: *const u16, kind: u32) -> i32;
    }
    const ERROR_IN_FRONT: u32 = 0x10 | 0x1_0000;
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(message), wide("voxel"));
    // SAFETY: both texts end with a zero and live until the window is closed.
    unsafe { MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), ERROR_IN_FRONT) };
}

/// Leaves out the path of the player's home folder, which usually contains their name.
fn without_home(text: &str) -> String {
    match env::var(HOME) {
        Ok(home) if home.len() > 1 => text.replace(&home, "~"),
        _ => text.to_string(),
    }
}

/// Warns the player that the game will be slow for lack of a graphics driver.
pub fn warn_slow() {
    let text = "It found no graphics driver, so the processor has to do all the drawing. Installing one will help.";
    log::warn!("voxel will be slow. {text}");
    let mut command = Command::new("notify-send");
    command.args(["--app-name=voxel", "voxel will be slow", text]);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let _ = command.spawn(); // the terminal has it as well
}

/// One line about the game and the computer, without anything personal.
fn system() -> String {
    if cfg!(windows) {
        return format!("voxel {}, Windows", env!("CARGO_PKG_VERSION"));
    }
    let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release.lines().find_map(|line| line.strip_prefix("PRETTY_NAME="));
    let name = name.map_or(env::consts::OS, |name| name.trim_matches('"'));
    let desktop = match (env::var_os("WAYLAND_DISPLAY"), env::var_os("DISPLAY")) {
        (Some(_), _) => "Wayland",
        (_, Some(_)) => "X11",
        _ => "no desktop",
    };
    format!("voxel {}, {name}, {desktop}", env!("CARGO_PKG_VERSION"))
}

/// Runs the game, and turns a crash into trouble like any other. The mouse is free again when
/// this returns, but the window only goes away with the program.
pub fn catch(game: impl FnOnce() -> Result<(), Trouble>) -> Result<(), Trouble> {
    static CRASH: Mutex<Option<String>> = Mutex::new(None);
    let main_thread = thread::current().id();
    let usual = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        if thread::current().id() != main_thread {
            return usual(info); // the game goes on without it
        }
        let text = info.payload_as_str().unwrap_or("unknown reason");
        // Only the file's name, because the folders before it may contain the player's.
        let place = info.location().map_or(String::new(), |location| {
            let file = location.file().rsplit(['/', '\\']).next().unwrap_or_default();
            format!(" ({file}, line {})", location.line())
        });
        if let Ok(mut crash) = CRASH.lock() {
            // What went wrong first is what matters.
            crash.get_or_insert(format!("{text}{place}"));
        }
        if env::var_os("RUST_BACKTRACE").is_some() {
            usual(info);
        }
    }));
    let result = panic::catch_unwind(AssertUnwindSafe(game));
    let _ = panic::take_hook(); // back to the usual one
    result.unwrap_or_else(|_| {
        let crash = CRASH.lock().ok().and_then(|mut crash| crash.take());
        Err(from_words(Trouble::Crash, crash.unwrap_or_default()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_say_what_to_do_and_include_the_details() {
        for kind in [Trouble::NoScreen, Trouble::MissingLibrary, Trouble::NoWindow, Trouble::NoGraphics, Trouble::WeakGraphics, Trouble::LostScreen, Trouble::Crash] {
            let message = kind("some détails".to_string()).message();
            for part in ["voxel", ISSUES, env!("CARGO_PKG_VERSION"), "some détails\n"] {
                assert!(message.contains(part), "{message}");
            }
            assert!(!message.contains("  "), "{message}");
            if let Ok(home) = env::var(HOME) {
                assert!(!kind(format!("error in {home}/voxel")).message().contains(&home));
            }
            assert!(kind("é".repeat(5000)).message().len() < 2500);
        }
    }

    #[test]
    fn crashes_are_caught() {
        assert!(catch(|| Ok(())).is_ok());
        assert!(matches!(catch(|| Err(Trouble::NoWindow(String::new()))), Err(Trouble::NoWindow(_))));
        let Err(Trouble::Crash(details)) = catch(|| panic!("the {} broke", "sky")) else { panic!("not caught") };
        assert!(details.starts_with("the sky broke (trouble.rs, line "), "{details}");
    }
}
