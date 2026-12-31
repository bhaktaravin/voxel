use glam::{Mat4, Vec3};

/// Radians to turn for each pixel the mouse moves, at the usual sensitivity.
const USUAL_SENSITIVITY: f32 = 0.002;

/// A first-person camera. `main` keeps its position at the player's eyes.
pub struct Camera {
    pub position: Vec3,
    /// Rotation around the Y axis, in radians. 0 = looking down -Z.
    pub yaw: f32,
    /// Up/down rotation, in radians. Clamped so you can't flip over.
    pub pitch: f32,
    pub aspect: f32,
    pub fov_y: f32,
    /// Compared to the usual.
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
            sensitivity: 1.0,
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

    /// Unit vector to the right of where the camera is looking, always level.
    pub fn right(&self) -> Vec3 {
        Vec3::new(self.yaw.cos(), 0.0, self.yaw.sin())
    }

    /// Projection * view. Uses the right-handed, 0..1 depth convention wgpu expects.
    pub fn view_proj(&self) -> Mat4 {
        self.projection() * glam::camera::rh::view::look_to_mat4(self.position, self.forward(), Vec3::Y)
    }

    /// Turns a point on the screen (in clip space) into the direction the camera sees there.
    pub fn screen_to_direction(&self) -> Mat4 {
        let view = glam::camera::rh::view::look_to_mat4(Vec3::ZERO, self.forward(), Vec3::Y);
        (self.projection() * view).inverse()
    }

    fn projection(&self) -> Mat4 {
        // "directx" = 0..1 depth range, which is what WebGPU uses too.
        glam::camera::rh::proj::directx::perspective(self.fov_y, self.aspect, 0.1, 1000.0)
    }

    pub fn on_mouse_move(&mut self, dx: f64, dy: f64) {
        let speed = USUAL_SENSITIVITY * self.sensitivity;
        self.turn_to(self.yaw + dx as f32 * speed, self.pitch - dy as f32 * speed);
    }

    pub fn turn_to(&mut self, yaw: f32, pitch: f32) {
        let limit = 89f32.to_radians();
        self.yaw = yaw;
        self.pitch = pitch.clamp(-limit, limit);
    }
}
