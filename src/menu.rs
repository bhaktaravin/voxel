//! The menu that pauses the game: settings, and a list of the controls.

use winit::keyboard::KeyCode;

use crate::{
    font,
    settings::{Setting, Settings},
    ui::{Canvas, Color, Rect, UiVertex, WHITE},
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
const BUTTON_WIDTH: i32 = 132;
const BUTTON_HEIGHT: i32 = 17;

const CONTROLS_TOP: i32 = 119;
const CONTROLS_SPACING: i32 = 10;
const ACTION_LEFT: i32 = 90;

const CONTROLS: [(&str, &str); 16] = [
    ("Mouse", "Look around"),
    ("W A S D", "Move"),
    ("Space", "Jump, swim up or fly up"),
    ("Left Shift", "Swim down or fly down"),
    ("Left Ctrl", "Move faster"),
    ("Left click", "Break a block"),
    ("Right click", "Place a block"),
    ("1 - 9, 0", "Choose a block"),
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
const TRACK: Color = [0.09, 0.1, 0.13, 1.0];
const BUTTON: Color = [0.07, 0.08, 0.11, 1.0];
const ACCENT: Color = [0.09, 0.4, 0.75, 1.0];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Item {
    Slider(Setting),
    Resume,
    Quit,
}

const ITEMS: [Item; 5] = [
    Item::Slider(Setting::ALL[0]),
    Item::Slider(Setting::ALL[1]),
    Item::Slider(Setting::ALL[2]),
    Item::Resume,
    Item::Quit,
];

/// What the player wants the game to do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Resume,
    Quit,
}

pub struct Menu {
    /// What the mouse is over, or the arrow keys have moved to.
    focus: Option<Item>,
    /// The slider being dragged.
    dragging: Option<Setting>,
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
            Item::Quit => Rect::new(WIDTH - MARGIN - BUTTON_WIDTH, BUTTON_TOP, BUTTON_WIDTH, BUTTON_HEIGHT),
        })
    }

    fn item_at(&self, (x, y): (i32, i32)) -> Option<Item> {
        ITEMS.into_iter().find(|item| self.area(*item).contains(x, y))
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

fn slider_top(setting: Setting) -> i32 {
    SLIDERS_TOP + setting as i32 * SLIDER_SPACING
}

impl Menu {
    pub fn new() -> Self {
        Self { focus: None, dragging: None }
    }

    /// Whether a slider is being dragged, so its value may still change a lot.
    pub fn is_dragging(&self) -> bool {
        self.dragging.is_some()
    }

    pub fn mouse_moved(&mut self, cursor: (i32, i32), screen: (u32, u32), settings: &mut Settings) {
        let layout = Layout::new(screen);
        match self.dragging {
            Some(setting) => settings.set(setting, layout.value_at(setting, cursor.0)),
            None => self.focus = layout.item_at(cursor),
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
        self.activate()
    }

    pub fn mouse_released(&mut self) {
        self.dragging = None;
    }

    pub fn key_pressed(&mut self, key: KeyCode, settings: &mut Settings) -> Option<Action> {
        let index = self.focus.and_then(|focus| ITEMS.iter().position(|item| *item == focus));
        let last = ITEMS.len() - 1;
        let change = match key {
            KeyCode::Escape => return Some(Action::Resume),
            KeyCode::Enter | KeyCode::NumpadEnter => return self.activate(),
            KeyCode::ArrowDown => {
                self.focus = Some(ITEMS[index.map_or(0, |index| (index + 1).min(last))]);
                return None;
            }
            KeyCode::ArrowUp => {
                self.focus = Some(ITEMS[index.map_or(last, |index| index.saturating_sub(1))]);
                return None;
            }
            KeyCode::ArrowLeft => -1,
            KeyCode::ArrowRight => 1,
            _ => return None,
        };
        match self.focus {
            Some(Item::Slider(setting)) => settings.set(setting, settings.get(setting) + change * setting.step()),
            // The buttons are next to each other.
            Some(Item::Resume) if change > 0 => self.focus = Some(Item::Quit),
            Some(Item::Quit) if change < 0 => self.focus = Some(Item::Resume),
            _ => {}
        }
        None
    }

    fn activate(&self) -> Option<Action> {
        match self.focus? {
            Item::Resume => Some(Action::Resume),
            Item::Quit => Some(Action::Quit),
            Item::Slider(_) => None,
        }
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
        let title = "Paused";
        let place = layout.place(Rect::new((WIDTH - font::width(title) * 2) / 2, MARGIN, 0, 0));
        canvas.text(place.x, place.y, layout.pixel * 2, WHITE, title);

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

        for (item, label) in [(Item::Resume, "Back to the game"), (Item::Quit, "Quit")] {
            let area = layout.area(item);
            canvas.rect(area, if self.focus == Some(item) { ACCENT } else { BUTTON });
            let x = area.x + (area.w - font::width(label) * layout.pixel) / 2;
            canvas.text(x, area.y + 5 * layout.pixel, layout.pixel, WHITE, label);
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
            for vertex in Menu::new().vertices(&Settings::default(), screen) {
                assert!(vertex.position.iter().all(|p| p.abs() <= 1.0), "{:?} at {screen:?}", vertex.position);
            }
        }
        Menu::new().vertices(&Settings::default(), (1, 1)); // too small, but no reason to crash
    }

    #[test]
    fn sliders_follow_the_mouse() {
        for screen in SCREENS {
            for setting in Setting::ALL {
                let (mut menu, mut settings) = (Menu::new(), Settings::default());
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
        let (mut menu, mut settings) = (Menu::new(), Settings::default());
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
        for _ in 0..9 {
            menu.key_pressed(KeyCode::ArrowDown, &mut settings);
        }
        assert_eq!(menu.key_pressed(KeyCode::Enter, &mut settings), Some(Action::Quit));
        menu.key_pressed(KeyCode::ArrowLeft, &mut settings);
        assert_eq!(menu.key_pressed(KeyCode::Enter, &mut settings), Some(Action::Resume));
        assert_eq!(menu.key_pressed(KeyCode::Escape, &mut settings), Some(Action::Resume));
    }
}
