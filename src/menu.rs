//! The menu that pauses the game: settings, a list of the controls, and a page to choose a
//! world.

use winit::keyboard::KeyCode;

use crate::{
    font,
    settings::{Setting, Settings},
    ui::{Canvas, Color, Rect, UiVertex, WHITE},
    worlds,
};

/// The size of the menu in the font's pixels. Everything below is measured in those, from the
/// menu's top left corner.
const WIDTH: i32 = 300;
const HEIGHT: i32 = 288;
const MARGIN: i32 = 12;

const SLIDERS_TOP: i32 = 38;
const SLIDER_SPACING: i32 = 16;
const TRACK_LEFT: i32 = 120;
const TRACK_WIDTH: i32 = 108;
const VALUE_LEFT: i32 = 238;
const KNOB_WIDTH: i32 = 5;

const BUTTON_TOP: i32 = 90;
const BUTTON_WIDTH: i32 = 88;
const BUTTON_SPACING: i32 = 94;
const WIDE_BUTTON: i32 = 135;
const BUTTON_HEIGHT: i32 = 17;

const CONTROLS_TOP: i32 = 119;
const CONTROLS_SPACING: i32 = 10;
const ACTION_LEFT: i32 = 90;

/// How many worlds are shown at once, and where.
const WORLDS_SHOWN: usize = 10;
const WORLDS_TOP: i32 = 38;
const WORLD_SPACING: i32 = 18;
const WORLD_BUTTONS_TOP: i32 = 260;
/// Buttons to see other worlds, if there are too many.
const PAGE_BUTTONS_TOP: i32 = 239;

const CONTROLS: [(&str, &str); 16] = [
    ("Mouse", "Look around"),
    ("W A S D", "Move"),
    ("Space", "Jump, swim up or fly up"),
    ("Left Shift", "Swim down or fly down"),
    ("Left Ctrl", "Move faster"),
    ("Left click", "Break a block"),
    ("Right click", "Place a block, use a door"),
    ("Wheel, 1 - 0", "Choose a block"),
    ("F", "Fly or walk"),
    ("C", "Collect blocks or build freely"),
    ("E", "Explosion"),
    ("R (hold)", "Rewind time"),
    ("T (hold)", "Go forward in time again"),
    ("B (hold)", "Rewind only where you look"),
    ("N (hold)", "Make the day pass faster"),
    ("Esc", "This menu"),
];

const SHADE: Color = [0.0, 0.0, 0.0, 0.35];
const PANEL: Color = [0.012, 0.014, 0.02, 0.86];
const QUIET: Color = [0.42, 0.45, 0.5, 1.0];
/// Readable on every button.
const NOTE: Color = [0.6, 0.63, 0.68, 1.0];
const TRACK: Color = [0.09, 0.1, 0.13, 1.0];
const BUTTON: Color = [0.07, 0.08, 0.11, 1.0];
const ACCENT: Color = [0.09, 0.4, 0.75, 1.0];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Item {
    Slider(Setting),
    Resume,
    Worlds,
    Quit,
    /// The world in this row of the list.
    World(usize),
    Earlier,
    Later,
    NewWorld,
    Back,
}

/// What the player wants the game to do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Resume,
    Quit,
    /// Go to the world with this seed.
    Play(u32),
    NewWorld,
}

pub struct Menu {
    /// What the mouse is over, or the arrow keys have moved to.
    focus: Option<Item>,
    /// The slider being dragged.
    dragging: Option<Setting>,
    /// The seeds of all worlds, and of the one being played.
    worlds: Vec<u32>,
    current: u32,
    /// The first world in the list on the screen, or `None` on the main page.
    first_shown: Option<usize>,
}

/// Where the menu is on the screen.
#[derive(Clone, Copy)]
struct Layout {
    left: i32,
    top: i32,
    /// How large the font's pixels are.
    pixel: i32,
}

impl Layout {
    fn new((width, height): (u32, u32)) -> Self {
        let (width, height) = (width as i32, height as i32);
        // As large as fits, in whole pixels to keep the edges sharp.
        let pixel = (width / WIDTH).min(height / HEIGHT).max(1);
        Self { left: (width - WIDTH * pixel) / 2, top: (height - HEIGHT * pixel) / 2, pixel }
    }

    /// From the font's pixels to those of the screen.
    fn place(&self, rect: Rect) -> Rect {
        let Self { left, top, pixel } = *self;
        Rect::new(left + rect.x * pixel, top + rect.y * pixel, rect.w * pixel, rect.h * pixel)
    }

    /// Where an item reacts to the mouse.
    fn area(&self, item: Item) -> Rect {
        self.place(match item {
            Item::Slider(setting) => {
                Rect::new(TRACK_LEFT - 4, slider_top(setting) - 3, TRACK_WIDTH + 8, SLIDER_SPACING - 1)
            }
            Item::Resume => Rect::new(MARGIN, BUTTON_TOP, BUTTON_WIDTH, BUTTON_HEIGHT),
            Item::Worlds => Rect::new(MARGIN + BUTTON_SPACING, BUTTON_TOP, BUTTON_WIDTH, BUTTON_HEIGHT),
            Item::Quit => Rect::new(MARGIN + BUTTON_SPACING * 2, BUTTON_TOP, BUTTON_WIDTH, BUTTON_HEIGHT),
            Item::World(row) => {
                Rect::new(MARGIN, WORLDS_TOP + row as i32 * WORLD_SPACING, WIDTH - MARGIN * 2, WORLD_SPACING - 2)
            }
            Item::Earlier => Rect::new(MARGIN, PAGE_BUTTONS_TOP, WIDE_BUTTON, BUTTON_HEIGHT),
            Item::Later => Rect::new(WIDTH - MARGIN - WIDE_BUTTON, PAGE_BUTTONS_TOP, WIDE_BUTTON, BUTTON_HEIGHT),
            Item::NewWorld => Rect::new(MARGIN, WORLD_BUTTONS_TOP, WIDE_BUTTON, BUTTON_HEIGHT),
            Item::Back => Rect::new(WIDTH - MARGIN - WIDE_BUTTON, WORLD_BUTTONS_TOP, WIDE_BUTTON, BUTTON_HEIGHT),
        })
    }

    /// The value a slider has when its knob is dragged to this place.
    fn value_at(&self, setting: Setting, x: i32) -> i32 {
        let (start, end) = setting.range().into_inner();
        let track = self.place(Rect::new(TRACK_LEFT, 0, TRACK_WIDTH, 0));
        let steps = (end - start) / setting.step();
        let position = (x - track.x) as f32 / track.w as f32;
        start + (position * steps as f32).round().clamp(0.0, steps as f32) as i32 * setting.step()
    }
}

/// What is written behind a world's name.
fn note(seed: u32, current: u32) -> String {
    format!("{}seed {seed}", if seed == current { "here, " } else { "" })
}

fn slider_top(setting: Setting) -> i32 {
    SLIDERS_TOP + setting as i32 * SLIDER_SPACING
}

impl Menu {
    pub fn new(worlds: Vec<u32>, current: u32) -> Self {
        Self { focus: None, dragging: None, worlds, current, first_shown: None }
    }

    /// What can be clicked on this page, from top to bottom.
    fn items(&self) -> Vec<Item> {
        let Some(first) = self.first_shown else {
            let sliders = Setting::ALL.map(Item::Slider);
            return sliders.into_iter().chain([Item::Resume, Item::Worlds, Item::Quit]).collect();
        };
        let mut items: Vec<_> = (0..self.worlds.len().saturating_sub(first).min(WORLDS_SHOWN)).map(Item::World).collect();
        if first > 0 {
            items.push(Item::Earlier);
        }
        if first + WORLDS_SHOWN < self.worlds.len() {
            items.push(Item::Later);
        }
        items.extend([Item::NewWorld, Item::Back]);
        items
    }

    /// Whether a slider is being dragged, so its value may still change a lot.
    pub fn is_dragging(&self) -> bool {
        self.dragging.is_some()
    }

    pub fn mouse_moved(&mut self, cursor: (i32, i32), screen: (u32, u32), settings: &mut Settings) {
        let layout = Layout::new(screen);
        match self.dragging {
            Some(setting) => settings.set(setting, layout.value_at(setting, cursor.0)),
            None => self.focus = self.items().into_iter().find(|item| layout.area(*item).contains(cursor.0, cursor.1)),
        }
    }

    pub fn mouse_pressed(&mut self, cursor: (i32, i32), screen: (u32, u32), settings: &mut Settings) -> Option<Action> {
        self.dragging = None;
        self.mouse_moved(cursor, screen, settings);
        if let Some(Item::Slider(setting)) = self.focus {
            self.dragging = Some(setting);
            self.mouse_moved(cursor, screen, settings);
            return None;
        }
        let action = self.activate();
        if action.is_none() {
            self.mouse_moved(cursor, screen, settings); // there may be something else there now
        }
        action
    }

    pub fn mouse_released(&mut self) {
        self.dragging = None;
    }

    pub fn key_pressed(&mut self, key: KeyCode, settings: &mut Settings) -> Option<Action> {
        let items = self.items();
        let index = self.focus.and_then(|focus| items.iter().position(|item| *item == focus));
        let last = items.len() - 1;
        let change = match key {
            KeyCode::Escape if self.first_shown.is_some() => {
                self.focus = Some(Item::Back);
                return self.activate();
            }
            KeyCode::Escape => return Some(Action::Resume),
            KeyCode::Enter | KeyCode::NumpadEnter => return self.activate(),
            KeyCode::ArrowDown => {
                self.focus = Some(items[index.map_or(0, |index| (index + 1).min(last))]);
                return None;
            }
            KeyCode::ArrowUp => {
                self.focus = Some(items[index.map_or(last, |index| index.saturating_sub(1))]);
                return None;
            }
            KeyCode::ArrowLeft => -1,
            KeyCode::ArrowRight => 1,
            _ => return None,
        };
        match self.focus {
            Some(Item::Slider(setting)) => settings.set(setting, settings.get(setting) + change * setting.step()),
            Some(focus) => {
                // To the button next to it, if there is one.
                let layout = Layout { left: 0, top: 0, pixel: 1 };
                let next = index.and_then(|index| items.get(index.checked_add_signed(change as isize)?));
                self.focus = next.copied().filter(|next| layout.area(*next).y == layout.area(focus).y).or(self.focus);
            }
            None => {}
        }
        None
    }

    fn activate(&mut self) -> Option<Action> {
        let first = self.first_shown.unwrap_or(0);
        match self.focus? {
            Item::Resume => return Some(Action::Resume),
            Item::Quit => return Some(Action::Quit),
            Item::World(row) => return self.worlds.get(first + row).map(|seed| Action::Play(*seed)),
            Item::NewWorld => return Some(Action::NewWorld),
            Item::Slider(_) => {}
            Item::Worlds => {
                // Begins where the current world is.
                let index = self.worlds.iter().position(|seed| *seed == self.current).unwrap_or(0);
                self.first_shown = Some(index / WORLDS_SHOWN * WORLDS_SHOWN);
                self.focus = Some(Item::World(index % WORLDS_SHOWN));
            }
            Item::Earlier => self.turn_to(first.saturating_sub(WORLDS_SHOWN)),
            Item::Later => self.turn_to(first + WORLDS_SHOWN),
            Item::Back => {
                self.first_shown = None;
                self.focus = Some(Item::Worlds);
            }
        }
        None
    }

    fn turn_to(&mut self, first: usize) {
        self.first_shown = Some(first);
        // The button may be gone now.
        self.focus = self.focus.filter(|focus| self.items().contains(focus)).or(Some(Item::World(0)));
    }

    pub fn vertices(&self, settings: &Settings, screen: (u32, u32)) -> Vec<UiVertex> {
        let layout = Layout::new(screen);
        let mut canvas = Canvas::new(screen);
        canvas.rect(Rect::new(0, 0, screen.0 as i32, screen.1 as i32), SHADE);
        canvas.rect(layout.place(Rect::new(0, 0, WIDTH, HEIGHT)), PANEL);
        let write = |canvas: &mut Canvas, x: i32, y: i32, color: Color, text: &str| {
            let place = layout.place(Rect::new(x, y, 0, 0));
            canvas.text(place.x, place.y, layout.pixel, color, text);
        };

        // The title is twice as large as the rest.
        let title = if self.first_shown.is_some() { "Worlds" } else { "Paused" };
        let place = layout.place(Rect::new((WIDTH - font::width(title) * 2) / 2, MARGIN, 0, 0));
        canvas.text(place.x, place.y, layout.pixel * 2, WHITE, title);

        for (item, label) in [
            (Item::Resume, "Back to game"),
            (Item::Worlds, "Worlds"),
            (Item::Quit, "Quit"),
            (Item::Earlier, "Earlier worlds"),
            (Item::Later, "Later worlds"),
            (Item::NewWorld, "New world"),
            (Item::Back, "Back"),
        ] {
            if !self.items().contains(&item) {
                continue;
            }
            let area = layout.area(item);
            canvas.rect(area, if self.focus == Some(item) { ACCENT } else { BUTTON });
            let x = area.x + (area.w - font::width(label) * layout.pixel) / 2;
            canvas.text(x, area.y + 5 * layout.pixel, layout.pixel, WHITE, label);
        }

        if let Some(first) = self.first_shown {
            for (row, seed) in self.worlds.iter().skip(first).take(WORLDS_SHOWN).enumerate() {
                let area = layout.area(Item::World(row));
                let y = area.y + 5 * layout.pixel;
                canvas.rect(area, if self.focus == Some(Item::World(row)) { ACCENT } else { BUTTON });
                if *seed == self.current {
                    canvas.rect(Rect { w: 3 * layout.pixel, ..area }, WHITE);
                }
                canvas.text(area.x + 9 * layout.pixel, y, layout.pixel, WHITE, &worlds::name(*seed));
                let note = note(*seed, self.current);
                let x = area.x + area.w - (font::width(&note) + 6) * layout.pixel;
                canvas.text(x, y, layout.pixel, NOTE, &note);
            }
            return canvas.vertices;
        }

        for setting in Setting::ALL {
            let top = slider_top(setting);
            let has_focus = self.focus == Some(Item::Slider(setting));
            let (start, end) = setting.range().into_inner();
            let filled = (settings.get(setting) - start) * TRACK_WIDTH / (end - start);
            write(&mut canvas, MARGIN, top, if has_focus { WHITE } else { QUIET }, setting.label());
            canvas.rect(layout.place(Rect::new(TRACK_LEFT, top + 2, TRACK_WIDTH, 3)), TRACK);
            canvas.rect(layout.place(Rect::new(TRACK_LEFT, top + 2, filled, 3)), ACCENT);
            let knob = Rect::new(TRACK_LEFT + filled - KNOB_WIDTH / 2, top - 1, KNOB_WIDTH, 9);
            canvas.rect(layout.place(knob), if has_focus { WHITE } else { QUIET });
            write(&mut canvas, VALUE_LEFT, top, WHITE, &settings.describe(setting));
        }

        for (i, (input, action)) in CONTROLS.into_iter().enumerate() {
            let top = CONTROLS_TOP + i as i32 * CONTROLS_SPACING;
            write(&mut canvas, MARGIN, top, WHITE, input);
            write(&mut canvas, ACTION_LEFT, top, QUIET, action);
        }
        canvas.vertices
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREENS: [(u32, u32); 5] = [(800, 600), (1280, 720), (1920, 1080), (700, 1400), (3840, 2160)];

    fn menu() -> Menu {
        Menu::new(vec![1, 2, 3], 2)
    }

    #[test]
    fn everything_fits() {
        for text in CONTROLS.iter().flat_map(|(input, action)| [*input, *action]) {
            assert!(font::can_write(text), "{text}");
        }
        for (input, action) in CONTROLS {
            assert!(font::width(input) < ACTION_LEFT - MARGIN, "{input}");
            assert!(font::width(action) <= WIDTH - MARGIN - ACTION_LEFT, "{action}");
        }
        assert!(CONTROLS_TOP + CONTROLS.len() as i32 * CONTROLS_SPACING <= HEIGHT - MARGIN / 2);
        for setting in Setting::ALL {
            assert!(font::can_write(setting.label()));
            assert!(font::width(setting.label()) < TRACK_LEFT - MARGIN - 4);
            for value in setting.range() {
                let mut settings = Settings::default();
                settings.set(setting, value);
                let text = settings.describe(setting);
                assert!(font::can_write(&text) && font::width(&text) <= WIDTH - 4 - VALUE_LEFT, "{text}");
            }
        }
        for screen in SCREENS {
            for vertex in menu().vertices(&Settings::default(), screen) {
                assert!(vertex.position.iter().all(|p| p.abs() <= 1.0), "{:?} at {screen:?}", vertex.position);
            }
        }
        let mut menu = Menu::new((0..25).map(|n| u32::MAX - n).collect(), 1);
        menu.focus = Some(Item::Worlds);
        assert_eq!(menu.activate(), None);
        menu.turn_to(WORLDS_SHOWN); // with every button there can be
        for screen in SCREENS {
            for vertex in menu.vertices(&Settings::default(), screen) {
                assert!(vertex.position.iter().all(|p| p.abs() <= 1.0));
            }
            let areas: Vec<_> = menu.items().into_iter().map(|item| Layout::new(screen).area(item)).collect();
            for (i, a) in areas.iter().enumerate() {
                assert!(areas[..i].iter().all(|b| a.y >= b.y + b.h || a.x >= b.x + b.w), "{a:?} covers another");
            }
        }
        for seed in 0..2000 {
            let name = worlds::name(seed);
            let space = WIDTH - MARGIN * 2 - font::width(&note(u32::MAX, u32::MAX)) - 20;
            assert!(font::can_write(&name) && font::width(&name) < space, "{name}");
        }
        menu.vertices(&Settings::default(), (1, 1)); // too small, but no reason to crash
    }

    #[test]
    fn sliders_follow_the_mouse() {
        for screen in SCREENS {
            for setting in Setting::ALL {
                let (mut menu, mut settings) = (menu(), Settings::default());
                let area = Layout::new(screen).area(Item::Slider(setting));
                let y = area.y + area.h / 2;
                assert_eq!(menu.mouse_pressed((area.x, y), screen, &mut settings), None);
                assert_eq!(settings.get(setting), *setting.range().start());
                // Also when the mouse leaves the slider, and the screen.
                menu.mouse_moved((area.x + area.w, 0), screen, &mut settings);
                assert_eq!(settings.get(setting), *setting.range().end());
                menu.mouse_moved((-500, y), screen, &mut settings);
                assert_eq!(settings.get(setting), *setting.range().start());
                menu.mouse_released();
                let before = settings;
                menu.mouse_moved((area.x + area.w / 2, y), screen, &mut settings);
                assert_eq!(settings, before);
            }
        }
    }

    #[test]
    fn a_click_where_the_knob_is_changes_nothing() {
        for screen in SCREENS {
            let layout = Layout::new(screen);
            for setting in Setting::ALL {
                let (start, end) = setting.range().into_inner();
                for value in setting.range().step_by(setting.step() as usize) {
                    let filled = (value - start) * TRACK_WIDTH / (end - start);
                    let x = layout.place(Rect::new(TRACK_LEFT + filled, 0, 0, 0)).x;
                    assert_eq!(layout.value_at(setting, x), value);
                }
            }
        }
    }

    #[test]
    fn buttons_and_keys_work() {
        let (mut menu, mut settings) = (menu(), Settings::default());
        let screen = (800, 600);
        for (item, action) in [(Item::Resume, Action::Resume), (Item::Quit, Action::Quit)] {
            let area = Layout::new(screen).area(item);
            assert_eq!(menu.mouse_pressed((area.x + 1, area.y + 1), screen, &mut settings), Some(action));
        }
        assert_eq!(menu.mouse_pressed((0, 0), screen, &mut settings), None);

        assert_eq!(menu.key_pressed(KeyCode::Enter, &mut settings), None); // nothing chosen
        for key in [KeyCode::ArrowDown, KeyCode::ArrowDown, KeyCode::ArrowRight] {
            assert_eq!(menu.key_pressed(key, &mut settings), None);
        }
        assert_eq!(settings, Settings { view_distance: 11, ..Settings::default() });
        for _ in 0..12 {
            menu.key_pressed(KeyCode::ArrowDown, &mut settings);
        }
        assert_eq!(menu.key_pressed(KeyCode::Enter, &mut settings), Some(Action::Quit));
        for _ in 0..5 {
            menu.key_pressed(KeyCode::ArrowLeft, &mut settings);
        }
        assert_eq!(menu.key_pressed(KeyCode::Enter, &mut settings), Some(Action::Resume));
        assert_eq!(menu.key_pressed(KeyCode::Escape, &mut settings), Some(Action::Resume));
    }

    #[test]
    fn worlds_can_be_chosen_from_every_page() {
        let (screen, mut settings) = ((800, 600), Settings::default());
        let mut menu = Menu::new((100..125).collect(), 112);
        let click = |menu: &mut Menu, settings: &mut Settings, item| {
            assert!(menu.items().contains(&item), "{item:?}");
            let area = Layout::new(screen).area(item);
            menu.mouse_pressed((area.x + 2, area.y + 2), screen, settings)
        };
        assert_eq!(click(&mut menu, &mut settings, Item::Worlds), None);
        // The page with the current world comes first.
        assert_eq!(click(&mut menu, &mut settings, Item::World(2)), Some(Action::Play(112)));
        assert_eq!(click(&mut menu, &mut settings, Item::Later), None);
        assert!(!menu.items().contains(&Item::Later) && !menu.items().contains(&Item::World(5)));
        assert_eq!(click(&mut menu, &mut settings, Item::World(4)), Some(Action::Play(124)));
        assert_eq!(click(&mut menu, &mut settings, Item::Earlier), None);
        assert_eq!(click(&mut menu, &mut settings, Item::Earlier), None);
        assert_eq!(click(&mut menu, &mut settings, Item::World(0)), Some(Action::Play(100)));
        assert_eq!(click(&mut menu, &mut settings, Item::NewWorld), Some(Action::NewWorld));
        // Esc goes back one page at a time.
        assert_eq!(menu.key_pressed(KeyCode::Escape, &mut settings), None);
        assert!(menu.items().contains(&Item::Resume));
        assert_eq!(menu.key_pressed(KeyCode::Escape, &mut settings), Some(Action::Resume));
        assert_eq!(settings, Settings::default());
    }
}
