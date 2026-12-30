// Camera and fog, uploaded every frame from the CPU (group 0).
struct Camera {
    view_proj: mat4x4<f32>,
    eye: vec3<f32>,
    fog_start: f32, // distances in blocks
    fog_color: vec3<f32>,
    fog_end: f32,
};
@group(0) @binding(0) var<uniform> camera: Camera;

// Block texture + sampler (group 1).
@group(1) @binding(0) var block_tex: texture_2d<f32>;
@group(1) @binding(1) var block_sampler: sampler;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec3<f32>, // block tint * per-face brightness
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) world_pos: vec3<f32>,
};

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip_pos = camera.view_proj * vec4<f32>(in.position, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    out.world_pos = in.position;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(block_tex, block_sampler, in.uv);
    // Horizontal distance only: chunks load in a circle around you, and the ground should stay
    // clear when you look down from high up.
    let distance = length(in.world_pos.xz - camera.eye.xz);
    let fog = smoothstep(camera.fog_start, camera.fog_end, distance);
    return vec4<f32>(mix(texel.rgb * in.color, camera.fog_color, fog), 1.0);
}
