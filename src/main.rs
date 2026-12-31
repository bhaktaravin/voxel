// The download for Windows shouldn't open a black text window beside the game.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod blocklight;
mod camera;
mod caves;
mod mesh;
mod noises;
mod player;
mod daylight;
mod door;
mod debris;
mod explosion;
mod font;
mod garden;
mod ghost;
mod history;
mod hotbar;
mod inventory;
mod loader;
mod menu;
mod ores;
mod renderer;
mod skylight;
mod save;
mod session;
mod settings;
mod sheep;
mod sound;
mod terrain;
mod textures;
mod timber;
mod trees;
mod trouble;
mod ui;
mod chunk; 
mod water;
mod weather;
mod world;
mod worlds;


use std::{collections::HashSet, path::PathBuf, process::ExitCode, sync::Arc, time::{Duration, Instant}};

use blocklight::light_near;
use camera::Camera;
use chunk::{Block, Facing};
use glam::{IVec2, IVec3, Vec3};
use daylight::{DAY_LENGTH, Sky};
use debris::Debris;
use door::{Door, door_at};
use explosion::Explosion;
use garden::{Garden, Passing};
use ghost::{Ghost, Pose};
use history::{Event, Fall, History, Reversal};
use inventory::{Change, loot};
use loader::{ChunkLoader, Step};
use menu::{Action, Menu};
use noises::Footsteps;
use player::Player;
use renderer::{Renderer, View};
use save::Save;
use session::Session;
use settings::Settings;
use sheep::Flock;
use skylight::daylight_at;
use sound::{Effect, Sound};
use terrain::hash;
use timber::{Crash, Timber};
use trees::Tree;
use trouble::{Trouble, because};
use weather::Weather;
use world::{ChunkPos, World, chunk_at, is_valid_height};
use winit::{
    application::ApplicationHandler,
    event::{DeviceEvent, DeviceId, ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{CursorGrabMode, Window, WindowId},
};

/// Time to spend on loading chunks each frame. Once it is used up, the rest waits.
const LOADING_BUDGET: Duration = Duration::from_millis(4);

/// How far away blocks can be broken and placed.
const REACH: f32 = 8.0;

/// How far away explosions can be set off.
const BLAST_RANGE: f32 = 120.0;

/// How far away a blast can throw you, and how fast at its centre.
const SHOCKWAVE_RANGE: f32 = 14.0;
const SHOCKWAVE_SPEED: f32 = 24.0;

/// Seconds the light of an explosion takes to fade.
const FLASH_TIME: f32 = 0.35;

/// Seconds between the sounds of blocks changing during time travel.
const TRAVEL_SOUND_INTERVAL: f32 = 0.05;

/// The most edits per second to undo or redo while a time travel key is held.
const MAX_TRAVEL_SPEED: f32 = 400.0;

/// Where in the day the game starts, from one sunrise (0) to the next (1).
const START_TIME: f32 = 0.08;

/// How much faster the sun moves during time travel or while N is held.
const FAST_SUN: f32 = 40.0;

/// Blocks from the centre of a time bubble to its edge. Enough to hold a whole crater.
const BUBBLE_RADIUS: f32 = 12.0;

/// Seconds for a time bubble to grow or shrink.
const BUBBLE_GROWTH: f32 = 0.3;

/// Holes per second that water pours into.
const POURING_SPEED: f32 = 400.0;

/// How much faster the ripples on water move during time travel.
const FAST_WATER: f32 = 3.0;

/// How much faster saplings grow in the heaviest rain, and how much less far you see.
const RAIN_GROWTH: f32 = 0.5;
const RAIN_HAZE: f32 = 0.35;

/// Seconds between looking for water that can be heard.
const WATER_SEARCH_INTERVAL: f32 = 0.2;

/// Seconds between the splashes of water that pours into holes.
const POUR_INTERVAL: f32 = 0.12;

/// Seconds for the world to lose its colour when time travel starts.
const GREY_FADE: f32 = 0.25;

/// Seconds between storing where the player is. It is also stored when the game closes.
const SESSION_INTERVAL: f32 = 5.0;

/// Falling below this height (by digging through the bottom of the world) puts you back at the start.
const VOID_Y: f32 = -30.0;

/// A sphere in which time runs backwards while the player holds B.
struct Bubble {
    /// What to take back, in order, and the blocks that will reappear.
    plan: Vec<(Reversal, Block)>,
    /// How many of those are done.
    done: usize,
    /// How many of them debris and sounds are already on their way for, and the `age` at which
    /// the next one after that will be taken back.
    announced: usize,
    next_at: f32,
    /// Seconds since it was opened.
    age: f32,
    /// Edits due to be taken back, counting fractions.
    pending_edits: f32,
    next_sound: f32,
}

/// Everything that exists once the window is open.
struct State {
    /// Decides the landscape, and which files belong to this world.
    seed: u32,
    /// The world to go to before the next frame.
    next_world: Option<u32>,
    window: Arc<Window>,
    renderer: Renderer,
    camera: Camera,
    player: Player,
    world: World,
    loader: ChunkLoader,
    /// `None` if the save file couldn't be opened.
    save: Option<Save>,
    history: History,
    explosions: Vec<Explosion>,
    /// Holes that water is about to pour into, the next one last.
    pouring: Vec<IVec3>,
    /// How many of those are due, counting fractions.
    pending_water: f32,
    water_time: f32,
    debris: Debris,
    timber: Timber,
    garden: Garden,
    weather: Weather,
    flock: Flock,
    ghost: Ghost,
    sound: Sound,
    footsteps: Footsteps,
    /// Seconds until the next look for water nearby, and what was found.
    water_search: f32,
    water_near: (f32, Vec3),
    /// Seconds until pouring water may be heard again.
    next_pour: f32,
    /// Where the last explosion was, and the seconds of light left from it.
    flash: (Vec3, f32),
    /// Seconds spent in the current stretch of time travel.
    travel_time: f32,
    /// Edits due to be undone or redone, counting fractions.
    pending_edits: f32,
    /// The `travel_time` from which the next block sound may play.
    next_travel_sound: f32,
    /// Going back, debris has to set off before the edit it belongs to is undone. This is
    /// the number of edits it hasn't been sent for yet, and the `travel_time` at which the
    /// next of those will be undone.
    debris_queue: Option<(usize, f32)>,
    greyness: f32,
    /// How much daylight there is around the player. Follows the real value with a delay, like
    /// eyes getting used to the dark.
    eye_daylight: f32,
    bubble: Option<Bubble>,
    /// Where the last bubble was and how far it is open, from 0 to 1.
    bubble_shape: (Vec3, f32),
    /// Seconds since a sunrise.
    time_of_day: f32,
    /// The hotbar slot whose block the right mouse button places.
    selected: usize,
    /// How far the mouse wheel has turned, in notches, until it counts as one.
    scrolled: f32,
    /// Whether blocks can be placed without having any, and aren't collected either.
    unlimited: bool,
    /// What was last stored, and the seconds since.
    stored_session: Option<Session>,
    session_age: f32,
    settings: Settings,
    /// What is in the file.
    stored_settings: Settings,
    /// While it is open, the game is paused.
    menu: Option<Menu>,
    /// Where the mouse is in the window, in pixels.
    cursor: (i32, i32),
    keys_down: HashSet<KeyCode>,
    mouse_grabbed: bool,
    last_frame: Instant,
}

#[derive(Default)]
struct App {
    state: Option<State>,
    /// Why the game couldn't start.
    trouble: Option<Trouble>,
}

impl ApplicationHandler for App {
    // winit 0.30 creates windows in `resumed`, not before the event loop starts.
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        match start(event_loop) {
            Ok(state) => self.state = Some(state),
            Err(trouble) => {
                self.trouble = Some(trouble);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(state) = self.state.as_mut() else { return };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                state.renderer.resize(size.width, size.height);
                state.camera.aspect = state.renderer.aspect();
            }
            WindowEvent::KeyboardInput {
                event: KeyEvent { physical_key: PhysicalKey::Code(code), state: key_state, repeat, .. },
                ..
            } => match key_state {
                ElementState::Pressed => {
                    if state.menu.is_some() {
                        // Holding Esc shouldn't open and close it over and over.
                        if !(repeat && code == KeyCode::Escape) {
                            use_menu(state, event_loop, |menu, settings| menu.key_pressed(code, settings));
                        }
                        return;
                    }
                    match code {
                        KeyCode::Escape if !repeat => return open_menu(state),
                        KeyCode::KeyE if !repeat => explode(state),
                        KeyCode::KeyC if !repeat => state.unlimited = !state.unlimited,
                        KeyCode::KeyF if !repeat => state.player.toggle_flying(),
                        _ => {
                            if let Some(slot) = hotbar::slot_for_key(code) {
                                state.selected = slot;
                            }
                        }
                    }
                    state.keys_down.insert(code);
                }
                ElementState::Released => {
                    state.keys_down.remove(&code);
                }
            },
            WindowEvent::CursorMoved { position, .. } => {
                state.cursor = (position.x as i32, position.y as i32);
                let (cursor, screen) = (state.cursor, state.renderer.screen());
                use_menu(state, event_loop, |menu, settings| {
                    menu.mouse_moved(cursor, screen, settings);
                    None
                });
            }
            WindowEvent::MouseInput { state: button_state, button, .. } if state.menu.is_some() => {
                let (cursor, screen) = (state.cursor, state.renderer.screen());
                if button == MouseButton::Left {
                    use_menu(state, event_loop, |menu, settings| match button_state {
                        ElementState::Pressed => menu.mouse_pressed(cursor, screen, settings),
                        ElementState::Released => {
                            menu.mouse_released();
                            None
                        }
                    });
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => match button {
                // The first click only grabs the mouse.
                MouseButton::Left if !state.mouse_grabbed => set_mouse_grab(state, true),
                MouseButton::Left => break_block(state),
                MouseButton::Right if state.mouse_grabbed => place_block(state),
                _ => {}
            },
            WindowEvent::MouseWheel { delta, .. } if state.menu.is_none() => {
                state.scrolled -= match delta {
                    MouseScrollDelta::LineDelta(_, lines) => lines,
                    MouseScrollDelta::PixelDelta(distance) => distance.y as f32 / 40.0,
                };
                state.selected = hotbar::slot_beside(state.selected, state.scrolled.trunc() as i32);
                state.scrolled = state.scrolled.fract();
            }
            WindowEvent::Focused(false) => {
                state.keys_down.clear();
                if state.mouse_grabbed {
                    open_menu(state);
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                // Capped so a hitch doesn't turn into one huge step.
                let dt = (now - state.last_frame).as_secs_f32().min(0.1);
                state.last_frame = now;

                // The menu stops the world, but not the loading of it.
                if state.menu.is_none() {
                    live(state, dt);
                }
                load_chunks(state);
                state.camera.position = state.player.eye();
                let daylight = daylight_at(&state.world, state.camera.position.floor().as_ivec3());
                state.eye_daylight += (daylight - state.eye_daylight) * (1.0 - (-4.0 * dt).exp());
                let menu = state.menu.as_ref().map(|menu| menu.vertices(&state.settings, state.renderer.screen()));
                state.renderer.render(&View {
                    menu: menu.as_deref().unwrap_or_default(),
                    camera: &state.camera,
                    sky: weather::behind_clouds(Sky::at(state.time_of_day), state.weather.clouds()),
                    clouds: state.weather.clouds(),
                    fog_end: state.loader.loaded_radius() * (1.0 - RAIN_HAZE * state.weather.strength),
                    selected: state.selected,
                    counts: (!state.unlimited)
                        .then(|| hotbar::BLOCKS.map(|block| state.history.inventory().available(block))),
                    greyness: state.greyness,
                    eye_daylight: state.eye_daylight,
                    water_time: state.water_time,
                    under_water: state.world.is_under_water(state.camera.position),
                    flash: (state.flash.0, state.flash.1 / FLASH_TIME),
                    bubble: (state.bubble_shape.0, bubble_radius(state)),
                });
            }
            _ => {}
        }
    }

    // Raw mouse deltas: unlike CursorMoved these keep coming when the cursor is locked.
    fn device_event(&mut self, _el: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        let Some(state) = self.state.as_mut() else { return };
        if let DeviceEvent::MouseMotion { delta: (dx, dy) } = event {
            if state.mouse_grabbed {
                state.camera.on_mouse_move(dx, dy);
            }
        }
    }

    // However the game is closed, short of a crash.
    fn exiting(&mut self, _el: &ActiveEventLoop) {
        if let Some(state) = self.state.as_mut() {
            store_session(state);
            store_settings(state);
        }
    }

    // Render continuously: ask for the next frame as soon as this batch of events is done.
    fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
        if let Some(seed) = self.state.as_mut().and_then(|state| state.next_world.take()) {
            self.state = self.state.take().map(|state| change_world(state, seed));
        }
        if let Some(state) = &self.state {
            state.window.request_redraw();
        }
    }
}

/// Loads a world and puts the player where they left it, or at its start.
fn enter_world(seed: u32, window: Arc<Window>, renderer: Renderer, sound: Sound, settings: Settings) -> State {
    let (save, history) = open_save(seed);
    let mut world = World::new(seed, history.past().collect());
    let session = Session::load(&session::path_beside(&save::path_for_seed(seed)));
    let player = match &session {
        Some(session) => return_player(&mut world, session),
        None => Player::new(spawn_point(&mut world)),
    };
    let mut camera = Camera::new(player.eye(), renderer.aspect());
    if let Some(session) = &session {
        camera.turn_to(session.yaw, session.pitch);
    }
    let garden = Garden::new(&world, session.as_ref().map_or(&[], |session| &session.saplings));
    let mut state = State {
        seed,
        next_world: None,
        window,
        renderer,
        camera,
        player,
        world,
        loader: ChunkLoader::new(settings.view_distance),
        save,
        history,
        explosions: Vec::new(),
        pouring: Vec::new(),
        pending_water: 0.0,
        water_time: 0.0,
        debris: Debris::default(),
        timber: Timber::default(),
        garden,
        weather: Weather::new(seed, session.as_ref().map_or(0.0, |session| session.weather_time)),
        flock: Flock::default(),
        ghost: Ghost::default(),
        sound,
        footsteps: Footsteps::default(),
        water_search: 0.0,
        water_near: (0.0, Vec3::ZERO),
        next_pour: 0.0,
        flash: (Vec3::ZERO, 0.0),
        travel_time: 0.0,
        pending_edits: 1.0,
        next_travel_sound: 0.0,
        debris_queue: None,
        greyness: 0.0,
        eye_daylight: 1.0,
        bubble: None,
        bubble_shape: (Vec3::ZERO, 0.0),
        time_of_day: session
            .as_ref()
            .map_or(START_TIME * DAY_LENGTH, |session| session.time_of_day.rem_euclid(DAY_LENGTH)),
        selected: session.as_ref().map_or(0, |session| session.slot.min(hotbar::BLOCKS.len() - 1)),
        scrolled: 0.0,
        unlimited: session.as_ref().is_some_and(|session| session.unlimited),
        stored_session: session,
        session_age: 0.0,
        settings,
        stored_settings: settings,
        menu: None,
        cursor: (0, 0),
        keys_down: HashSet::new(),
        mouse_grabbed: false,
        last_frame: Instant::now(),
    };
    apply_settings(&mut state);
    if state.save.is_some() {
        if let Err(error) = worlds::store_last_played(&save::folder(), seed) {
            log::error!("Couldn't store which world you are in: {error}");
        }
    }
    state
}

/// Leaves the current world for another one. Everything about it is made anew, so that nothing
/// is left of the old one.
fn change_world(mut state: State, seed: u32) -> State {
    store_session(&mut state);
    store_settings(&mut state);
    let State { window, mut renderer, sound, settings, .. } = state;
    renderer.keep_chunks(|_| false);
    renderer.set_moving_mesh(&Default::default());
    renderer.set_ghost_mesh(&Default::default());
    sound.clear();
    let mut state = enter_world(seed, window, renderer, sound, settings);
    close_menu(&mut state); // straight into the game
    state
}

/// Everything that happens in the world in one frame, except drawing it.
fn live(state: &mut State, dt: f32) {
    state.player.update(&state.world, &state.keys_down, state.camera.yaw, dt);
    if state.player.feet.y < VOID_Y {
        state.player = Player::new(spawn_point(&mut state.world));
    }
    let backwards = travel_in_time(state, dt);
    update_bubble(state, dt);
    update_explosions(state, dt);
    pour_water(state, dt);
    let edits = state.history.past().len();
    // Also when nothing can go back any further, or they would start and stop.
    if state.keys_down.contains(&KeyCode::KeyR) && !state.keys_down.contains(&KeyCode::KeyT) {
        state.flock.rewind(&state.world, dt, edits);
    } else {
        let bubble = state.bubble.is_some().then(|| (state.bubble_shape.0, bubble_radius(state)));
        state.flock.live(&state.world, dt, edits, bubble);
    }
    match (state.keys_down.contains(&KeyCode::KeyR), state.keys_down.contains(&KeyCode::KeyT)) {
        (true, false) => state.ghost.rewind(dt, edits, state.travel_time),
        (false, true) => state.ghost.advance(dt, edits, state.travel_time),
        _ => {
            let held = hotbar::BLOCKS[state.selected];
            let pose = Pose::new(state.player.feet, state.camera.yaw, state.camera.pitch, held);
            state.ghost.live(dt, pose, state.player.on_ground, edits, state.history.future());
        }
    }
    state.debris.update(if backwards { -dt } else { dt });
    state.sound.set_backwards(backwards);
    for crash in state.timber.update(dt, backwards.then_some(state.travel_time)) {
        state.sound.play(Effect::Crash, crash.centre, &state.camera, 0.0);
        scatter_leaves(state, &crash, 0.0);
    }
    make_noises(state, dt);
    let travelling = state.travel_time > 0.0;
    let sun_speed = match backwards {
        true => -FAST_SUN,
        false if travelling || state.keys_down.contains(&KeyCode::KeyN) => FAST_SUN,
        false => 1.0,
    };
    let flowing = dt
        * match backwards {
            true => -FAST_WATER,
            false if travelling => FAST_WATER,
            false => 1.0,
        };
    state.water_time += flowing;
    state.weather.update(state.seed, sun_speed * dt, flowing, state.bubble_shape.1 > 0.0);
    grow_saplings(state, dt, sun_speed * dt * (1.0 + RAIN_GROWTH * state.weather.strength));
    // Kept within one day, so it stays precise however long the game runs.
    state.time_of_day = (state.time_of_day + sun_speed * dt).rem_euclid(DAY_LENGTH);
    state.session_age += dt;
    if state.session_age >= SESSION_INTERVAL {
        store_session(state);
    }
    // `dark` works out the daylight where the sky isn't right above.
    let light = |pos: Vec3, dark: fn(&World, IVec3) -> f32| {
        let block = pos.floor().as_ivec3();
        let height = state.world.height(block.x, block.z);
        let under_the_sky = height.is_none_or(|height| block.y >= height as i32);
        let daylight = if under_the_sky { 1.0 } else { dark(&state.world, block) };
        (daylight, light_near(&state.world, block))
    };
    let mut moving = state.debris.mesh(|pos| light(pos, |_, _| 0.3)); // there can be a lot of it
    state.flock.mesh(&mut moving, |pos| light(pos, daylight_at));
    state.timber.mesh(&mut moving, |pos| light(pos, |_, _| 0.5));
    state.garden.mesh(&state.world, &mut moving, |pos| light(pos, daylight_at));
    state.weather.mesh(&mut moving, &state.world, state.camera.position, (state.bubble_shape.0, bubble_radius(state)));
    state.renderer.set_moving_mesh(&moving);
    state.renderer.set_ghost_mesh(&state.ghost.mesh(&state.world));
    state.flash.1 = (state.flash.1 - dt).max(0.0);
}

/// The sounds of the surroundings, the sheep and the player's own steps.
fn make_noises(state: &mut State, dt: f32) {
    let ear = state.player.eye();
    for noise in state.flock.noises.drain(..) {
        state.sound.play_sheep(&noise, &state.camera);
    }
    let speed = ear.distance(state.camera.position) / dt.max(1e-4); // the camera follows after this
    if let Some((effect, loudness)) = state.footsteps.update(&state.world, &state.player, dt) {
        state.sound.play_softly(effect, loudness, state.player.feet, &state.camera);
    }
    state.water_search -= dt;
    if state.water_search <= 0.0 {
        state.water_search = WATER_SEARCH_INTERVAL;
        state.water_near = noises::water_near(&state.world, ear);
        state.water_near.0 *= 0.2 + 0.8 * state.eye_daylight; // rock is in the way in caves
    }
    let wind = noises::wind_at(ear.y, state.eye_daylight, speed);
    let rain = state.weather.loudness(&state.world, ear, state.eye_daylight);
    state.sound.surround(wind, state.water_near, rain, &state.camera, state.world.is_under_water(ear));
}

/// Opens the menu, which pauses the game.
fn open_menu(state: &mut State) {
    set_mouse_grab(state, false);
    state.keys_down.clear(); // they may be released before the game goes on
    state.sound.set_paused(true);
    let mut worlds = worlds::list(&save::folder());
    if !worlds.contains(&state.seed) {
        worlds.push(state.seed); // it couldn't be saved
    }
    state.menu = Some(Menu::new(worlds, state.seed));
    store_session(state);
}

fn close_menu(state: &mut State) {
    state.menu = None;
    state.sound.set_paused(false);
    set_mouse_grab(state, true);
    store_settings(state);
}

/// Passes input on to the menu and does what the player chose there.
fn use_menu(state: &mut State, event_loop: &ActiveEventLoop, input: impl FnOnce(&mut Menu, &mut Settings) -> Option<Action>) {
    let Some(menu) = &mut state.menu else { return };
    let volume = state.settings.volume;
    let action = input(menu, &mut state.settings);
    apply_settings(state);
    if state.settings.volume != volume {
        state.sound.play_sample();
    }
    match action {
        Some(Action::Resume) => close_menu(state),
        Some(Action::Quit) => event_loop.exit(),
        Some(Action::Play(seed)) if seed == state.seed => close_menu(state),
        Some(Action::Play(seed)) => state.next_world = Some(seed),
        Some(Action::NewWorld) => state.next_world = Some(worlds::new_seed(&worlds::list(&save::folder()))),
        None => {}
    }
}

fn apply_settings(state: &mut State) {
    state.camera.sensitivity = state.settings.sensitivity as f32 / 100.0;
    state.sound.set_volume(state.settings.volume);
    // Not before the slider is let go, or passing a small value would throw everything away.
    let is_dragging = state.menu.as_ref().is_some_and(Menu::is_dragging);
    if !is_dragging && state.loader.view_distance() != state.settings.view_distance {
        state.loader.set_view_distance(&mut state.world, state.settings.view_distance);
        drop_distant(state);
    }
}

/// Stores the settings, if they have changed.
fn store_settings(state: &mut State) {
    if state.stored_settings == state.settings {
        return;
    }
    let path = settings_path();
    match state.settings.store(&path) {
        Ok(()) => state.stored_settings = state.settings,
        Err(error) => log::error!("Couldn't store the settings in {}: {error}", path.display()),
    }
}

/// Next to the saves.
fn settings_path() -> PathBuf {
    save::folder().join("settings.txt")
}

/// Opens the save file and returns the history of earlier runs.
fn open_save(seed: u32) -> (Option<Save>, History) {
    let path = save::path_for_seed(seed);
    match Save::open(&path) {
        Ok((save, events)) => {
            let history = History::from_events(&events);
            log::info!("Loaded {} edits from {}", history.past().len(), path.display());
            (Some(save), history)
        }
        Err(error) => {
            log::error!("Edits won't be saved, couldn't open {}: {error}", path.display());
            (None, History::default())
        }
    }
}

/// Loads the world around the player, spending only a little time on it each frame.
fn load_chunks(state: &mut State) {
    let start = Instant::now();
    let feet = state.player.feet.floor().as_ivec3();
    if state.loader.move_to(&mut state.world, chunk_at(feet.x, feet.z)) {
        drop_distant(state);
    }
    while start.elapsed() < LOADING_BUDGET {
        match state.loader.step(&mut state.world) {
            Step::Loaded => {}
            Step::Draw(pos) => {
                upload_chunk(&mut state.renderer, &state.world, pos);
                state.flock.populate(&state.world, state.seed, pos);
            }
            Step::Done => break,
        }
    }
}

/// Forgets what is in chunks that are no longer loaded.
fn drop_distant(state: &mut State) {
    state.renderer.keep_chunks(|pos| state.loader.is_drawn(pos));
    state.flock.drop_unloaded(&state.world);
}

/// On the ground in the middle of the world, or on the nearest dry land in one direction if
/// that is a lake.
fn spawn_point(world: &mut World) -> Vec3 {
    let mut x = 0;
    loop {
        world.load(chunk_at(x, 0));
        let ground = world.surface(x, 0);
        if world.get(x, ground, 0) != Block::Water {
            return Vec3::new(x as f32 + 0.5, ground as f32, 0.5);
        }
        x += 1;
    }
}

/// Puts the player back where they were.
fn return_player(world: &mut World, session: &Session) -> Player {
    let feet = session.feet.floor().as_ivec3();
    let (cx, cz) = chunk_at(feet.x, feet.z);
    for i in 0..9 {
        world.load((cx + i % 3 - 1, cz + i / 3 - 1)); // or they would fall through the ground
    }
    let mut player = Player::new(session.feet);
    player.flying = session.flying;
    player.escape_blocks(world); // in case the land has changed
    player
}

/// Stores where the player is and what they are doing, if that has changed.
fn store_session(state: &mut State) {
    state.session_age = 0.0;
    let session = Session {
        feet: state.player.feet,
        yaw: state.camera.yaw,
        pitch: state.camera.pitch,
        flying: state.player.flying,
        slot: state.selected,
        unlimited: state.unlimited,
        time_of_day: state.time_of_day,
        weather_time: state.weather.time,
        saplings: state.garden.ages(&state.world),
    };
    // Without a save file there is no folder to put it in either.
    if state.save.is_none() || state.stored_session.as_ref() == Some(&session) {
        return;
    }
    let path = session::path_beside(&save::path_for_seed(state.seed));
    match session.store(&path) {
        Ok(()) => state.stored_session = Some(session),
        Err(error) => log::error!("Couldn't store your position in {}: {error}", path.display()),
    }
}

/// Rebuilds one chunk's mesh and sends it to the GPU.
fn upload_chunk(renderer: &mut Renderer, world: &World, pos: ChunkPos) {
    if let Some(chunk) = world.chunk(pos) {
        renderer.set_chunk_mesh(pos, &mesh::chunk_mesh(world, pos, chunk));
    }
}

/// Opens the window and the world you were in last.
fn start(event_loop: &ActiveEventLoop) -> Result<State, Trouble> {
    let attributes = Window::default_attributes().with_title("voxel");
    let window = Arc::new(event_loop.create_window(attributes).map_err(because(Trouble::NoWindow))?);
    let renderer = pollster::block_on(Renderer::new(window.clone(), event_loop.owned_display_handle()))?;
    if renderer.is_slow {
        trouble::warn_slow();
    }
    let settings = Settings::load(&settings_path());
    let seed = worlds::last_played(&save::folder());
    Ok(enter_world(seed, window, renderer, Sound::new(), settings))
}

/// What goes along with the blocks at these positions when they are taken away: torches and doors
/// they hold, and the other halves of doors. Not those that are among the positions.
fn attached_to(world: &World, positions: &[IVec3]) -> Vec<IVec3> {
    let mut found = Vec::new();
    for pos in positions {
        let other_half = |pos: IVec3| door_at(world, pos).map(|door| pos + door.step());
        for thing in world.things_on(*pos) {
            found.extend([Some(thing), other_half(thing)].into_iter().flatten());
        }
        found.extend(other_half(*pos).filter(|other| door_at(world, *other).is_some()));
    }
    let mut seen = HashSet::new();
    found.retain(|pos| !positions.contains(pos) && seen.insert(*pos));
    found
}

/// Changes blocks on behalf of the player. Torches and doors whose block is taken away fall off. `items`
/// says what the player gains or uses up by replacing a block.
fn set_blocks(state: &mut State, positions: &[IVec3], block: Block, items: impl Fn(Block) -> Vec<Change>) {
    let mut changed = HashSet::new(); // each chunk is redrawn once, however many edits it had
    let mut positions = positions.to_vec();
    if block == Block::Air {
        // Torches go first, so that going back in time they return after what holds them.
        let torches = attached_to(&state.world, &positions);
        for torch in &torches {
            let look = state.world.get(torch.x, torch.y, torch.z);
            state.debris.shatter(*torch, look, Vec3::Y * 2.0, 3, 0.0);
        }
        positions.splice(0..0, torches);
    }
    for pos in positions.iter().filter(|pos| is_valid_height(pos.y)) {
        for (item, change) in items(state.world.get(pos.x, pos.y, pos.z)) {
            state.history.item(item, change);
            record(state, Event::Item(item, change));
        }
        changed.extend(state.world.set(*pos, block));
        state.history.edit(*pos, block);
        record(state, Event::Edit(*pos, block));
    }
    redraw_chunks(state, changed);
}

/// How many saplings a tree leaves behind when the player cuts it: often one, sometimes none or
/// two. `edits` is how much has happened in this world, which makes it differ every time.
fn saplings_from(foot: IVec3, edits: usize) -> i32 {
    [0, 1, 1, 2][hash(edits as u32 ^ foot.y as u32, IVec2::new(foot.x, foot.z)) as usize / 7 % 4]
}

/// Whether a tree could stand where its sapling is.
fn has_room(world: &World, player: &Player, flock: &Flock, tree: &Tree) -> bool {
    tree.blocks().into_iter().all(|(pos, part)| {
        let block = world.get(pos.x, pos.y, pos.z);
        let is_free = pos == tree.base() || matches!(block, Block::Air | Block::Leaves);
        let is_in_the_way = player.overlaps(pos) || flock.is_in_the_way(pos);
        is_valid_height(pos.y)
            && world.chunk(chunk_at(pos.x, pos.z)).is_some()
            // Leaves only grow where there is nothing.
            && if part == Block::Wood { is_free && !is_in_the_way } else { block != Block::Air || !is_in_the_way }
    })
}

/// Lets time pass for the saplings, and puts trees in the place of those that are done growing.
fn grow_saplings(state: &mut State, dt: f32, sun: f32) {
    let passing = Passing {
        dt,
        sun,
        bubble: state.bubble.is_some().then(|| (state.bubble_shape.0, bubble_radius(state))),
        // A new tree would take the place of the future that the player can still go to.
        may_ripen: !state.history.has_future() && state.travel_time == 0.0,
    };
    let room = |tree: &Tree| has_room(&state.world, &state.player, &state.flock, tree);
    for tree in state.garden.update(&state.world, passing, room) {
        let mut blocks = tree.blocks(); // the lowest of the trunk first, which is the sapling's place
        blocks.retain(|(pos, block)| *block == Block::Wood || state.world.get(pos.x, pos.y, pos.z) == Block::Air);
        state.history.grew(blocks.len());
        record(state, Event::Grew(blocks.len()));
        let mut changed = HashSet::new();
        for (pos, block) in blocks {
            changed.extend(state.world.set(pos, block));
            state.history.edit(pos, block);
            record(state, Event::Edit(pos, block));
        }
        redraw_chunks(state, changed);
        state.sound.play(Effect::Place, tree.base().as_vec3() + 0.5, &state.camera, 0.0);
    }
}

/// Lets trees fall whose trunk was just cut in one of these places. `away` is where from.
fn fell_trees(state: &mut State, cuts: &[IVec3], away: Vec3, collects: bool) {
    for tree in timber::cut_trees(&state.world, &state.history, cuts) {
        let Some((foot, mut blocks)) = timber::loose_part(&mut state.world, &state.history, &tree) else { continue };
        // Torches on it fall off. They go first, so that going back in time they return last.
        let positions: Vec<_> = blocks.iter().map(|(pos, _)| *pos).collect();
        let torches: Vec<_> = attached_to(&state.world, &positions)
            .into_iter()
            .map(|pos| (pos, state.world.get(pos.x, pos.y, pos.z)))
            .collect();
        for (pos, torch) in &torches {
            state.debris.shatter(*pos, *torch, Vec3::Y * 2.0, 3, 0.0);
        }
        blocks.splice(0..0, torches);
        blocks.retain(|(pos, _)| is_valid_height(pos.y));
        let direction = foot.as_vec3() + 0.5 - away;
        let fall = Fall { foot, heading: timber::heading(direction), edits: blocks.len() };
        let id = state.history.past().len();
        state.history.fell(fall);
        record(state, Event::Fell(fall));
        let positions: Vec<_> = blocks.iter().map(|(pos, _)| *pos).collect();
        let saplings = if collects { saplings_from(foot, id) } else { 0 };
        if saplings > 0 {
            state.history.item(Block::Sapling, saplings);
            record(state, Event::Item(Block::Sapling, saplings));
        }
        set_blocks(state, &positions, Block::Air, |block| match block {
            Block::Wood | Block::Torch(_) | Block::Sapling | Block::Door(_) if collects => loot(block),
            _ => Vec::new(),
        });
        drop_tree(state, id, fall, blocks, 0.0);
    }
    state.world.forget_originals();
}

/// Shows a tree that began to fall this many seconds ago.
fn drop_tree(state: &mut State, id: usize, fall: Fall, mut blocks: Vec<(IVec3, Block)>, age: f32) -> Option<Crash> {
    blocks.retain(|(_, block)| matches!(block, Block::Wood | Block::Leaves));
    (!blocks.is_empty()).then(|| state.timber.add(id, fall, blocks, &state.world, age))
}

/// Leaves flying up where a tree hit the ground this many seconds ago.
fn scatter_leaves(state: &mut State, crash: &Crash, age: f32) {
    for pos in crash.leaves.iter().step_by(2) {
        state.debris.shatter(*pos, Block::Leaves, Vec3::Y * 4.0, 1, age);
    }
}

/// Gets trees ready to stand up that have long been gone.
fn raise_trees(state: &mut State, falls: &[(usize, Fall)]) {
    for (id, fall) in falls {
        if state.timber.age(*id).is_some() {
            continue;
        }
        let blocks = state.history.fall_edits(*id).map(|index| {
            let (pos, _, previous) = state.history.edit_at(index);
            (pos, previous.unwrap_or_else(|| state.world.original(pos)))
        });
        let blocks = blocks.collect();
        if let Some(crash) = drop_tree(state, *id, *fall, blocks, timber::LIFE) {
            // Its noise and leaves come first, to be over when it leaves the ground.
            let time_left = timber::rise_time(state.travel_time, timber::LIFE - timber::FALL_TIME);
            state.sound.play(Effect::Crash, crash.centre, &state.camera, time_left);
            scatter_leaves(state, &crash, time_left);
        }
    }
}

/// Starts an explosion where the player is looking.
fn explode(state: &mut State) {
    if let Some(hit) = state.world.raycast(state.camera.position, state.camera.forward(), BLAST_RANGE) {
        state.ghost.reach_out();
        let explosion = Explosion::new(&state.world, hit.block);
        state.player.knock_back(explosion.centre, SHOCKWAVE_RANGE, SHOCKWAVE_SPEED);
        state.flock.knock_back(explosion.centre, SHOCKWAVE_RANGE, SHOCKWAVE_SPEED);
        show_blast(state, explosion.centre);
        state.explosions.push(explosion);
        // The centre goes right away, to mark the explosion on the timeline.
        state.history.blast();
        record(state, Event::Blast);
        set_blocks(state, &[hit.block], Block::Air, |_| Vec::new());
    }
}

/// The fire, light and noise of an explosion.
fn show_blast(state: &mut State, centre: Vec3) {
    state.debris.fireball(centre);
    state.flash = (centre, FLASH_TIME);
    state.sound.play(Effect::Boom, centre, &state.camera, 0.0);
}

fn update_explosions(state: &mut State, dt: f32) {
    let mut destroyed = Vec::new();
    let mut craters = Vec::new();
    for explosion in &mut state.explosions {
        for pos in explosion.advance(dt) {
            // Another explosion or the player may have got to it first.
            let block = state.world.get(pos.x, pos.y, pos.z);
            if !block.is_empty() && !destroyed.contains(&pos) {
                let outwards = (pos.as_vec3() + 0.5 - explosion.centre).normalize_or(Vec3::Y);
                state.debris.shatter(pos, block, outwards * 9.0 + Vec3::Y * 6.0, 1, 0.0);
                destroyed.push(pos);
                explosion.crater.push(pos);
            }
        }
    }
    for explosion in state.explosions.extract_if(.., |explosion| explosion.is_over()) {
        let mut crater = explosion.crater;
        crater.push(explosion.centre.floor().as_ivec3());
        craters.push((explosion.centre, crater));
    }
    set_blocks(state, &destroyed, Block::Air, |_| Vec::new()); // blown to bits, so nothing to collect
    for (centre, crater) in &craters {
        fell_trees(state, crater, *centre, false);
    }
    let_water_in(state, &craters.into_iter().flat_map(|(_, crater)| crater).collect::<Vec<_>>());
}

/// Has water pour into those of these holes that it can get to.
fn let_water_in(state: &mut State, holes: &[IVec3]) {
    let mut filling = water::holes_to_fill(&state.world, holes);
    filling.reverse();
    filling.append(&mut state.pouring); // what was going on already comes first
    state.pouring = filling;
}

fn pour_water(state: &mut State, dt: f32) {
    state.next_pour -= dt;
    if state.pouring.is_empty() {
        state.pending_water = 1.0; // so that a single hole fills at once
        return;
    }
    state.pending_water += POURING_SPEED * dt;
    let count = (state.pending_water as usize).min(state.pouring.len());
    state.pending_water -= count as f32;
    let mut holes = state.pouring.split_off(state.pouring.len() - count);
    holes.reverse();
    // The player may have put something there in the meantime.
    holes.retain(|pos| state.world.get(pos.x, pos.y, pos.z) == Block::Air);
    if let Some(hole) = holes.first().filter(|_| state.next_pour <= 0.0) {
        state.next_pour = POUR_INTERVAL;
        state.sound.play_softly(Effect::Splash, 0.6, hole.as_vec3() + 0.5, &state.camera);
    }
    set_blocks(state, &holes, Block::Water, |_| Vec::new());
}

fn redraw_chunks(state: &mut State, chunks: impl IntoIterator<Item = ChunkPos>) {
    for chunk in chunks {
        // Any that aren't drawn yet will include the change once they are.
        if state.loader.is_drawn(chunk) {
            upload_chunk(&mut state.renderer, &state.world, chunk);
        }
    }
}

fn record(state: &mut State, event: Event) {
    if let Some(save) = &mut state.save {
        if let Err(error) = save.record(event) {
            log::error!("Couldn't save: {error}");
        }
    }
}

/// How far the time bubble is open. Grows quickly at first, then settles.
fn bubble_radius(state: &State) -> f32 {
    BUBBLE_RADIUS * (1.0 - (1.0 - state.bubble_shape.1).powi(3))
}

/// Opens a time bubble where the player is looking.
fn open_bubble(state: &mut State) -> Option<Bubble> {
    let hit = state.world.raycast(state.camera.position, state.camera.forward(), BLAST_RANGE)?;
    let centre = hit.block.as_vec3() + 0.5;
    state.bubble_shape = (centre, 0.0);
    // Whatever explosions in there were still going to do now never happens.
    state.explosions.retain(|explosion| explosion.centre.distance(centre) > BUBBLE_RADIUS);
    state.pouring.retain(|pos| (pos.as_vec3() + 0.5).distance(centre) > BUBBLE_RADIUS);
    let plan = state.history.reversals(centre, BUBBLE_RADIUS);
    // What the player has already used elsewhere can't go back to where it came from, and
    // neither can anything that was there before it.
    let mut inventory = state.history.inventory().clone();
    let mut stuck = HashSet::new();
    let plan = plan
        .into_iter()
        .filter(|reversal| {
            let is_possible = !stuck.contains(&reversal.pos) && inventory.take_back(state.history.items(reversal.index));
            if !is_possible {
                stuck.insert(reversal.pos);
                if let Some(Block::Door(door)) = reversal.earlier {
                    stuck.insert(reversal.pos + door.step());
                }
            }
            is_possible
        })
        .map(|reversal| {
            let returning = reversal.earlier.unwrap_or_else(|| state.world.original(reversal.pos));
            (reversal, returning)
        })
        .collect();
    state.world.forget_originals();
    Some(Bubble { plan, done: 0, announced: 0, next_at: 0.0, age: 0.0, pending_edits: 1.0, next_sound: 0.0 })
}

/// While B is held, runs time backwards in a sphere, while everything outside stays in the
/// present. What it takes back is added to the timeline as new edits.
fn update_bubble(state: &mut State, dt: f32) {
    let holds = |key| state.keys_down.contains(&key);
    let is_open = holds(KeyCode::KeyB) && !holds(KeyCode::KeyR) && !holds(KeyCode::KeyT);
    let bubble = match state.bubble.take() {
        Some(bubble) if is_open => Some(bubble),
        Some(_) => {
            state.debris.end_bubble();
            state.sound.end_bubble();
            None
        }
        None if is_open => open_bubble(state),
        None => None,
    };
    let growth = if bubble.is_some() { dt } else { -dt } / BUBBLE_GROWTH;
    state.bubble_shape.1 = (state.bubble_shape.1 + growth).clamp(0.0, 1.0);
    let Some(mut bubble) = bubble else { return };

    // Debris and booms set off early, to arrive at the moment their block reappears.
    while bubble.announced < bubble.plan.len() && bubble.next_at < bubble.age + debris::LIFE {
        let (reversal, returning) = &bubble.plan[bubble.announced];
        let time_left = (bubble.next_at - bubble.age).max(0.0);
        if reversal.block == Block::Air {
            state.debris.gather(reversal.pos, *returning, time_left);
        }
        if state.history.is_blast(reversal.index) {
            let source = reversal.pos.as_vec3() + 0.5;
            state.sound.play_in_bubble(Effect::Boom, source, &state.camera, time_left);
        }
        bubble.announced += 1;
        bubble.next_at += 1.0 / travel_speed(bubble.next_at);
    }

    bubble.age += dt;
    bubble.pending_edits += travel_speed(bubble.age) * dt;
    let mut changed = HashSet::new();
    while bubble.pending_edits >= 1.0 && bubble.done < bubble.plan.len() {
        bubble.pending_edits -= 1.0;
        let (reversal, returning) = &bubble.plan[bubble.done];
        bubble.done += 1;
        // The player may have changed something or used something up in the meantime.
        if state.history.standing_edit(reversal.pos) != Some(reversal.index)
            || !state.history.inventory().clone().take_back(state.history.items(reversal.index))
        {
            continue;
        }
        if bubble.age >= bubble.next_sound {
            bubble.next_sound = bubble.age + TRAVEL_SOUND_INTERVAL;
            let effect = change_sound(reversal.block, *returning);
            let source = reversal.pos.as_vec3() + 0.5;
            state.sound.play_in_bubble(effect, source, &state.camera, f32::INFINITY);
        }
        changed.extend(state.world.set(reversal.pos, *returning));
        state.history.revert(reversal.pos, *returning);
        record(state, Event::Revert(reversal.pos, *returning));
    }
    if !changed.is_empty() {
        redraw_chunks(state, changed);
        state.player.escape_blocks(&state.world);
    }
    state.bubble = Some(bubble);
}

/// What it sounds like when a block turns into another.
fn change_sound(block: Block, before: Block) -> Effect {
    match (block, before) {
        (Block::Air, Block::Glass) => Effect::Shatter,
        (Block::Air, _) => Effect::Break,
        (Block::Water, _) => Effect::Splash,
        (Block::Door(_), Block::Door(_)) => Effect::Door,
        _ => Effect::Place,
    }
}

/// Edits per second after holding a time travel key for this long. Slow enough at first to
/// undo a single block, but quick to get through a crater.
fn travel_speed(seconds: f32) -> f32 {
    (8.0 + 20.0 * seconds + 100.0 * seconds * seconds).min(MAX_TRAVEL_SPEED)
}

/// Launches debris towards the blocks that are about to reappear, and starts the sound of
/// explosions that are about to be undone, all timed to arrive at that moment.
fn send_debris_home(state: &mut State) {
    let (mut left, mut undone_at) = state.debris_queue.unwrap_or((state.history.past().len(), 0.0));
    while left > 0 && undone_at < state.travel_time + debris::LIFE {
        // Trees first take their time to stand up.
        let falls = state.history.falls_before(left);
        if let Some((first, _)) = falls.last() {
            for (id, _) in &falls {
                let upright_at = match state.timber.age(*id) {
                    Some(age) => state.travel_time + timber::rise_time(state.travel_time, age),
                    None => undone_at + timber::rise_time(undone_at, timber::LIFE),
                };
                undone_at = undone_at.max(upright_at);
            }
            left = *first;
            continue;
        }
        if let Some(growth) = state.history.growth_before(left) {
            left = growth.start; // the whole tree becomes a sapling at once
            undone_at += 1.0 / travel_speed(undone_at);
            continue;
        }
        left -= 1;
        let (pos, block, previous) = state.history.edit_at(left);
        let time_left = (undone_at - state.travel_time).max(0.0);
        if block == Block::Air {
            let returning = previous.unwrap_or_else(|| state.world.original(pos));
            let velocity = state.debris.burst_velocity();
            state.debris.shatter(pos, returning, velocity, 1, time_left);
        }
        if state.history.is_blast(left) {
            state.sound.play(Effect::Boom, pos.as_vec3() + 0.5, &state.camera, time_left);
        }
        undone_at += 1.0 / travel_speed(undone_at);
    }
    state.debris_queue = Some((left, undone_at));
}

/// While R or T is held, plays the player's edits backwards or forwards, faster and faster.
/// Returns whether time is running backwards.
fn travel_in_time(state: &mut State, dt: f32) -> bool {
    let back = state.keys_down.contains(&KeyCode::KeyR);
    let forward = state.keys_down.contains(&KeyCode::KeyT);
    let travelling = match (back, forward) {
        (true, false) => state.history.has_past() || state.flock.has_past() || state.ghost.has_past(),
        (false, true) => state.history.has_future() || state.ghost.has_future(),
        _ => false,
    };

    let fade = if travelling { dt } else { -dt } / GREY_FADE;
    state.greyness = (state.greyness + fade).clamp(0.0, 1.0);
    if !travelling {
        state.travel_time = 0.0;
        state.world.forget_originals();
        state.debris_queue = None;
        state.next_travel_sound = 0.0;
        state.pending_edits = 1.0; // so that a short tap moves by one edit
        return false;
    }

    state.explosions.clear(); // whatever they were still going to do now never happens
    state.pouring.clear();
    // Before starting any sounds, because it decides which way they play.
    state.sound.set_backwards(back);
    if back {
        send_debris_home(state);
    }
    state.travel_time += dt;
    state.pending_edits += travel_speed(state.travel_time) * dt;
    let mut changed = HashSet::new();
    while state.pending_edits >= 1.0 {
        let now = state.history.past().len();
        if back {
            let falls = state.history.falls_before(now);
            raise_trees(state, &falls);
            if let Some((id, _)) = falls.first() {
                if state.timber.age(*id).is_some_and(|age| age > 0.0) {
                    state.pending_edits = 1.0; // goes on once the tree is upright
                    break;
                }
                for _ in state.history.fall_edits(*id) {
                    if let Some((pos, block)) = state.history.undo() {
                        let block = block.unwrap_or_else(|| state.world.original(pos));
                        changed.extend(state.world.set(pos, block));
                        record(state, Event::Undo);
                    }
                }
                state.timber.remove(*id);
                state.pending_edits -= 1.0;
                continue;
            }
            if let Some(growth) = state.history.growth_before(now) {
                let (sapling, ..) = state.history.edit_at(growth.start);
                for _ in growth {
                    if let Some((pos, block)) = state.history.undo() {
                        let block = block.unwrap_or_else(|| state.world.original(pos));
                        changed.extend(state.world.set(pos, block));
                        record(state, Event::Undo);
                    }
                }
                state.garden.shrink(&state.world, sapling);
                state.pending_edits -= 1.0;
                continue;
            }
        } else if let Some(growth) = state.history.growth_at(now) {
            let (sapling, ..) = state.history.edit_at(now);
            if !state.garden.hurry(&state.world, sapling) {
                state.pending_edits = 1.0; // goes on once it is as large as its tree
                break;
            }
            for _ in growth {
                if let Some((pos, block)) = state.history.redo() {
                    changed.extend(state.world.set(pos, block));
                    record(state, Event::Redo);
                }
            }
            state.pending_edits -= 1.0;
            continue;
        } else if let Some(fall) = state.history.fall_at(now) {
            let mut blocks = Vec::new();
            for _ in state.history.fall_edits(now) {
                if let Some((pos, block)) = state.history.redo() {
                    blocks.push((pos, state.world.get(pos.x, pos.y, pos.z)));
                    changed.extend(state.world.set(pos, block));
                    record(state, Event::Redo);
                }
            }
            drop_tree(state, now, fall, blocks, 0.0);
            state.pending_edits -= 1.0;
            continue;
        }
        state.pending_edits -= 1.0;
        let step = if back {
            state.history.undo().map(|(pos, block)| {
                (pos, block.unwrap_or_else(|| state.world.original(pos)), Event::Undo)
            })
        } else {
            state.history.redo().map(|(pos, block)| (pos, block, Event::Redo))
        };
        let Some((pos, block, event)) = step else {
            state.pending_edits = 0.0; // only the sheep and the ghost still have somewhere to go
            break;
        };
        // Undoing leaves the index just past the present, redoing just before it.
        let index = state.history.past().len() - forward as usize;
        if forward && state.history.is_blast(index) {
            show_blast(state, pos.as_vec3() + 0.5);
        }
        if state.travel_time >= state.next_travel_sound {
            state.next_travel_sound = state.travel_time + TRAVEL_SOUND_INTERVAL;
            let (_, to, from) = state.history.edit_at(index);
            let effect = change_sound(to, from.unwrap_or(Block::Air));
            // Backwards, it starts from its end.
            let age = if back { f32::INFINITY } else { 0.0 };
            state.sound.play(effect, pos.as_vec3() + 0.5, &state.camera, age);
        }
        if event == Event::Redo && block == Block::Air {
            let broken = state.world.get(pos.x, pos.y, pos.z);
            let velocity = state.debris.burst_velocity();
            state.debris.shatter(pos, broken, velocity, 1, 0.0);
        }
        changed.extend(state.world.set(pos, block));
        record(state, event);
        // The halves of a door move together.
        let now = state.history.past().len();
        let next = if back { now.checked_sub(1) } else { state.history.has_future().then_some(now) };
        let next_pos = next.map(|index| state.history.edit_at(index).0);
        if next_pos.is_some_and(|next| (next - pos).abs() == IVec3::Y) && door::is_halved(&state.world, pos) {
            state.pending_edits += 1.0;
        }
    }
    redraw_chunks(state, changed);
    state.player.escape_blocks(&state.world);
    back
}

fn break_block(state: &mut State) {
    if let Some(hit) = state.world.raycast(state.camera.position, state.camera.forward(), REACH) {
        let block = state.world.get(hit.block.x, hit.block.y, hit.block.z);
        state.ghost.reach_out();
        state.debris.shatter(hit.block, block, Vec3::Y * 2.0, 6, 0.0);
        state.sound.play(change_sound(Block::Air, block), hit.block.as_vec3() + 0.5, &state.camera, 0.0);
        let collects = !state.unlimited;
        let mut positions = vec![hit.block];
        if let Block::Door(door) = block {
            positions.push(hit.block + door.step());
            positions.retain(|pos| door_at(&state.world, *pos).is_some());
            positions.sort_by_key(|pos| pos.y);
        }
        set_blocks(state, &positions, Block::Air, |broken| match collects {
            true => loot(broken),
            false => Vec::new(),
        });
        fell_trees(state, &[hit.block], state.player.feet, collects);
        let_water_in(state, &[hit.block]);
    }
}

/// Whether the player or a sheep is where this block would go.
fn is_occupied(state: &State, pos: IVec3, block: Block) -> bool {
    block.body().is_some_and(|(low, high)| {
        let (low, high) = (pos.as_vec3() + low, pos.as_vec3() + high);
        state.player.touches(low, high) || state.flock.touches(low, high)
    })
}

/// Opens or closes the door at a position, unless someone is in the way.
fn use_door(state: &mut State, pos: IVec3, door: Door) {
    let halves = [(pos, door), (pos + door.step(), door.other_half())];
    let mut halves: Vec<_> = halves
        .into_iter()
        .filter(|(pos, _)| door_at(&state.world, *pos).is_some())
        .map(|(pos, half)| (pos, Block::Door(Door { is_open: !door.is_open, ..half })))
        .collect();
    if halves.iter().any(|(pos, half)| is_occupied(state, *pos, *half)) {
        return;
    }
    halves.sort_by_key(|(pos, _)| pos.y);
    state.ghost.reach_out();
    state.sound.play(Effect::Door, pos.as_vec3() + 0.5, &state.camera, 0.0);
    for (pos, half) in halves {
        set_blocks(state, &[pos], half, |_| Vec::new());
    }
}

fn place_block(state: &mut State) {
    if let Some(hit) = state.world.raycast(state.camera.position, state.camera.forward(), REACH) {
        if let Some(door) = door_at(&state.world, hit.block) {
            return use_door(state, hit.block, door);
        }
        let target = hit.block + hit.normal;
        let holder = state.world.get(hit.block.x, hit.block.y, hit.block.z);
        let replaced = state.world.get(target.x, target.y, target.z);
        if !holder.is_solid() || !replaced.is_empty() {
            return; // nothing goes on a torch, or in its place
        }
        let block = match hotbar::BLOCKS[state.selected] {
            Block::Torch(_) | Block::Sapling | Block::Door(_) if replaced == Block::Water => return,
            // It needs a floor, and room for both halves.
            Block::Door(_) => {
                let above = target + IVec3::Y;
                let has_room = is_valid_height(above.y) && state.world.get(above.x, above.y, above.z) == Block::Air;
                if hit.normal != IVec3::Y || !has_room {
                    return;
                }
                Block::Door(Door { facing: door::facing_from_yaw(state.camera.yaw), ..Door::ITEM })
            }
            Block::Sapling if hit.normal != IVec3::Y || !matches!(holder, Block::Grass | Block::Dirt) => return,
            Block::Torch(_) => match Facing::from_direction(hit.normal) {
                Some(facing) => Block::Torch(facing),
                None => return,
            },
            block => block,
        };
        let cost = if state.unlimited { Some(Vec::new()) } else { state.history.inventory().cost(block) };
        let Some(cost) = cost else { return };
        // Don't place blocks inside the player or a sheep. Torches and saplings aren't in the way.
        let halves = match block {
            Block::Door(door) => vec![(target, block), (target + IVec3::Y, Block::Door(door.other_half()))],
            _ => vec![(target, block)],
        };
        if !halves.iter().any(|(pos, half)| is_occupied(state, *pos, *half)) {
            state.ghost.reach_out();
            state.sound.play(Effect::Place, target.as_vec3() + 0.5, &state.camera, 0.0);
            let last = halves.len() - 1; // which is what it costs something for
            for (i, (pos, half)) in halves.into_iter().enumerate() {
                set_blocks(state, &[pos], half, |_| if i == last { cost.clone() } else { Vec::new() });
            }
        }
    }
}

fn set_mouse_grab(state: &mut State, grab: bool) {
    let window = &state.window;
    if grab {
        // Wayland supports Locked; X11 only Confined. Try one, then the other.
        let ok = window
            .set_cursor_grab(CursorGrabMode::Locked)
            .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined))
            .is_ok();
        window.set_cursor_visible(!ok);
        state.mouse_grabbed = ok;
    } else {
        let _ = window.set_cursor_grab(CursorGrabMode::None);
        window.set_cursor_visible(true);
        state.mouse_grabbed = false;
    }
}

fn main() -> ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,voxel=info")).init();
    let result = trouble::catch(play);
    let Err(trouble) = result else { return ExitCode::SUCCESS };
    trouble.print();
    trouble.show();
    ExitCode::FAILURE
}

fn play() -> Result<(), Trouble> {
    let event_loop = EventLoop::new().map_err(|error| trouble::from_words(Trouble::NoScreen, error.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App::default();
    event_loop.run_app(&mut app).map_err(because(Trouble::LostScreen))?;
    // The sound library reports it as an error when the connection is closed on purpose.
    log::set_max_level(log::LevelFilter::Off);
    app.trouble.take().map_or(Ok(()), Err)
}
