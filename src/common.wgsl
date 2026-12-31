// Shared by shader.wgsl and sky.wgsl; the renderer puts this in front of both.

// Uploaded every frame from the CPU. Matches `CameraUniform` in renderer.rs.
struct Camera {
    view_proj: mat4x4<f32>,
    screen_to_direction: mat4x4<f32>, // from clip space to the direction seen there
    eye: vec3<f32>,
    fog_start: f32, // distances in blocks
    flash_pos: vec3<f32>,
    flash: f32, // brightness of an explosion's light
    sun: vec3<f32>, // direction
    stars: f32,
    light: vec3<f32>,
    greyness: f32, // 0 = full colour, 1 = black and white
    zenith: vec3<f32>,
    fog_end: f32,
    horizon: vec3<f32>,
    eye_daylight: f32, // how much daylight there is around the player, from 0 to 1
    glow: vec3<f32>, // colour around the sun at sunrise and sunset
    glow_strength: f32,
    bubble_pos: vec3<f32>,
    bubble_radius: f32, // 0 if there is no time bubble
    water_time: f32, // seconds, for the ripples; runs backwards with time
    under_water: f32, // 1 if the player's eyes are
    clouds: f32, // how much of the sky they cover, from 0 to 1
};
@group(0) @binding(0) var<uniform> camera: Camera;

// The sky in some direction, without sun, moon and stars. Fog uses this too, so distant land
// fades into exactly the colour behind it.
fn sky_color(direction: vec3<f32>) -> vec3<f32> {
    let height = max(direction.y, 0.0);
    let base = mix(camera.horizon, camera.zenith, sqrt(height));
    let towards_sun = max(dot(direction, camera.sun), 0.0);
    let glow = camera.glow_strength * pow(towards_sun, 4.0) * pow(1.0 - height, 3.0);
    return mix(base, camera.glow, glow);
}

// What everything fades into under water.
fn murk_color() -> vec3<f32> {
    let daylight = camera.eye_daylight * camera.eye_daylight;
    return vec3<f32>(0.02, 0.13, 0.20) * (camera.light * daylight + 0.03);
}

fn drain_color(color: vec3<f32>) -> vec3<f32> {
    let grey = vec3<f32>(dot(color, vec3<f32>(0.2126, 0.7152, 0.0722)));
    return mix(color, grey, camera.greyness);
}
