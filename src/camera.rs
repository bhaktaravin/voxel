use glam::{Mat4, Vec3};
use std::collections::HashSet;
use winit::keyboard::KeyCode;

/// A free-flying first-person camera.
pub struct Camera {
    pub position: Vec3,
    /// Rotation around the Y axis, in radians. 0 = looking down -Z.
    pub yaw: f32,
    /// Up/down rotation, in radians. Clamped so you can't flip over.
    pub pitch: f32,
    pub aspect: f32,
    pub fov_y: f32,
    pub speed: f32,
    pub sensitivity: f32,
}

impl Camera {
    pub fn new(position: Vec3, aspect: f32) -> Self {
        Self {
            position,
            yaw: 0.0,
            pitch: 0.0,
            aspect,
            fov_y: 70f32.to_radians(),
            speed: 5.0,
            sensitivity: 0.002,
        }
    }

    /// Unit vector the camera is looking along.
    pub fn forward(&self) -> Vec3 {
        Vec3::new(
            self.yaw.sin() * self.pitch.cos(),
            self.pitch.sin(),
            -self.yaw.cos() * self.pitch.cos(),
        )
    }

    /// Projection * view. Uses the right-handed, 0..1 depth convention wgpu expects.
    pub fn view_proj(&self) -> Mat4 {
        let view = glam::camera::rh::view::look_to_mat4(self.position, self.forward(), Vec3::Y);
        // "directx" = 0..1 depth range, which is what WebGPU uses too.
        let proj = glam::camera::rh::proj::directx::perspective(self.fov_y, self.aspect, 0.1, 1000.0);
        proj * view
    }

    pub fn on_mouse_move(&mut self, dx: f64, dy: f64) {
        self.yaw += dx as f32 * self.sensitivity;
        self.pitch -= dy as f32 * self.sensitivity;
        let limit = 89f32.to_radians();
        self.pitch = self.pitch.clamp(-limit, limit);
    }

    /// Minecraft-creative-style movement: WASD moves on the horizontal plane
    /// (looking up doesn't make W fly upward), Space/Shift move straight up/down.
    pub fn update(&mut self, keys: &HashSet<KeyCode>, dt: f32) {
        let flat_forward = Vec3::new(self.yaw.sin(), 0.0, -self.yaw.cos());
        let right = flat_forward.cross(Vec3::Y);

        let mut dir = Vec3::ZERO;
        if keys.contains(&KeyCode::KeyW) { dir += flat_forward; }
        if keys.contains(&KeyCode::KeyS) { dir -= flat_forward; }
        if keys.contains(&KeyCode::KeyD) { dir += right; }
        if keys.contains(&KeyCode::KeyA) { dir -= right; }
        if keys.contains(&KeyCode::Space) { dir += Vec3::Y; }
        if keys.contains(&KeyCode::ShiftLeft) { dir -= Vec3::Y; }

        let sprint = if keys.contains(&KeyCode::ControlLeft) { 3.0 } else { 1.0 };
        self.position += dir.normalize_or_zero() * self.speed * sprint * dt;
    }
}
