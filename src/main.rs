mod camera;
mod mesh;
mod player;
mod loader;
mod renderer;
mod save;
mod terrain;
mod textures;
mod trees;
mod chunk; 
mod world;


use std::{collections::HashSet, sync::Arc, time::{Duration, Instant}};

use camera::Camera;
use chunk::Block;
use glam::{IVec3, Vec3};
use loader::{ChunkLoader, Step};
use player::Player;
use renderer::Renderer;
use save::Save;
use world::{ChunkPos, World, chunk_at};
use winit::{
    application::ApplicationHandler,
    event::{DeviceEvent, DeviceId, ElementState, KeyEvent, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{CursorGrabMode, Window, WindowId},
};

/// How many chunks you can see in every direction.
const VIEW_DISTANCE: i32 = 10;

/// Time to spend on loading chunks each frame. Once it is used up, the rest waits.
const LOADING_BUDGET: Duration = Duration::from_millis(4);

/// Change this for a different landscape.
const SEED: u32 = 1;

/// How far away blocks can be broken and placed.
const REACH: f32 = 8.0;

/// Falling below this height (by digging through the bottom of the world) puts you back at the start.
const VOID_Y: f32 = -30.0;

/// Everything that exists once the window is open.
struct State {
    window: Arc<Window>,
    renderer: Renderer,
    camera: Camera,
    player: Player,
    world: World,
    loader: ChunkLoader,
    /// `None` if the save file couldn't be opened.
    save: Option<Save>,
    /// What the right mouse button places.
    selected: Block,
    keys_down: HashSet<KeyCode>,
    mouse_grabbed: bool,
    last_frame: Instant,
}

#[derive(Default)]
struct App {
    state: Option<State>,
}

impl ApplicationHandler for App {
    // winit 0.30 creates windows in `resumed`, not before the event loop starts.
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let window = Arc::new(
            event_loop
                .create_window(Window::default_attributes().with_title("voxel - Stone"))
                .expect("create window"),
        );
        let renderer =
            pollster::block_on(Renderer::new(window.clone(), event_loop.owned_display_handle()));

        let (save, edits) = open_save();
        let mut world = World::new(SEED, edits);
        let player = Player::new(spawn_point(&mut world));
        let camera = Camera::new(player.eye(), renderer.aspect());
        self.state = Some(State {
            window,
            renderer,
            camera,
            player,
            world,
            loader: ChunkLoader::new(VIEW_DISTANCE),
            save,
            selected: Block::Stone,
            keys_down: HashSet::new(),
            mouse_grabbed: false,
            last_frame: Instant::now(),
        });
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
                    if code == KeyCode::Escape {
                        set_mouse_grab(state, false);
                    }
                    match code {
                        KeyCode::KeyF if !repeat => state.player.toggle_flying(),
                        KeyCode::Digit1 => select_block(state, Block::Stone),
                        KeyCode::Digit2 => select_block(state, Block::Dirt),
                        KeyCode::Digit3 => select_block(state, Block::Grass),
                        KeyCode::Digit4 => select_block(state, Block::Wood),
                        KeyCode::Digit5 => select_block(state, Block::Leaves),
                        _ => {}
                    }
                    state.keys_down.insert(code);
                }
                ElementState::Released => {
                    state.keys_down.remove(&code);
                }
            },
            WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => match button {
                // The first click only grabs the mouse.
                MouseButton::Left if !state.mouse_grabbed => set_mouse_grab(state, true),
                MouseButton::Left => break_block(state),
                MouseButton::Right if state.mouse_grabbed => place_block(state),
                _ => {}
            },
            WindowEvent::Focused(false) => {
                state.keys_down.clear();
                set_mouse_grab(state, false);
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                // Capped so a hitch doesn't turn into one huge step.
                let dt = (now - state.last_frame).as_secs_f32().min(0.1);
                state.last_frame = now;

                state.player.update(&state.world, &state.keys_down, state.camera.yaw, dt);
                if state.player.feet.y < VOID_Y {
                    state.player = Player::new(spawn_point(&mut state.world));
                }
                load_chunks(state);
                state.camera.position = state.player.eye();
                state.renderer.render(&state.camera, state.loader.loaded_radius());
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

    // Render continuously: ask for the next frame as soon as this batch of events is done.
    fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
        if let Some(state) = &self.state {
            state.window.request_redraw();
        }
    }
}

/// Opens the save file and returns the edits from earlier runs.
fn open_save() -> (Option<Save>, Vec<(IVec3, Block)>) {
    let path = save::path_for_seed(SEED);
    match Save::open(&path) {
        Ok((save, edits)) => {
            log::info!("Loaded {} edits from {}", edits.len(), path.display());
            (Some(save), edits)
        }
        Err(error) => {
            log::error!("Edits won't be saved, couldn't open {}: {error}", path.display());
            (None, Vec::new())
        }
    }
}

/// Loads the world around the player, spending only a little time on it each frame.
fn load_chunks(state: &mut State) {
    let start = Instant::now();
    let feet = state.player.feet.floor().as_ivec3();
    if state.loader.move_to(&mut state.world, chunk_at(feet.x, feet.z)) {
        state.renderer.keep_chunks(|pos| state.loader.is_drawn(pos));
    }
    while start.elapsed() < LOADING_BUDGET {
        match state.loader.step(&mut state.world) {
            Step::Loaded => {}
            Step::Draw(pos) => upload_chunk(&mut state.renderer, &state.world, pos),
            Step::Done => break,
        }
    }
}

/// On the ground in the middle of the world.
fn spawn_point(world: &mut World) -> Vec3 {
    world.load((0, 0));
    Vec3::new(0.5, world.surface(0, 0) as f32, 0.5)
}

/// Rebuilds one chunk's mesh and sends it to the GPU.
fn upload_chunk(renderer: &mut Renderer, world: &World, pos: ChunkPos) {
    if let Some(chunk) = world.chunk(pos) {
        let (vertices, indices) = mesh::chunk_mesh(world, pos, chunk);
        renderer.set_chunk_mesh(pos, &vertices, &indices);
    }
}

fn set_block(state: &mut State, pos: IVec3, block: Block) {
    let changed = state.world.set(pos, block);
    if changed.is_empty() {
        return; // too high or too low
    }
    for chunk in changed {
        // Any that aren't drawn yet will include the edit once they are.
        if state.loader.is_drawn(chunk) {
            upload_chunk(&mut state.renderer, &state.world, chunk);
        }
    }
    if let Some(save) = &mut state.save {
        if let Err(error) = save.record(pos, block) {
            log::error!("Couldn't save an edit: {error}");
        }
    }
}

fn break_block(state: &mut State) {
    if let Some(hit) = state.world.raycast(state.camera.position, state.camera.forward(), REACH) {
        set_block(state, hit.block, Block::Air);
    }
}

fn place_block(state: &mut State) {
    if let Some(hit) = state.world.raycast(state.camera.position, state.camera.forward(), REACH) {
        let target = hit.block + hit.normal;
        // Don't place blocks inside the player.
        if !state.player.overlaps(target) {
            set_block(state, target, state.selected);
        }
    }
}

fn select_block(state: &mut State, block: Block) {
    state.selected = block;
    state.window.set_title(&format!("voxel - {block:?}"));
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

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,voxel=info")).init();
    let event_loop = EventLoop::new().expect("create event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    event_loop.run_app(&mut App::default()).expect("run app");
}
