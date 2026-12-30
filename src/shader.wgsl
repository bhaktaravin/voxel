// Camera and fog, uploaded every frame from the CPU (group 0).
struct Camera {
    view_proj: mat4x4<f32>,
    eye: vec3<f32>,
    fog_start: f32, // distances in blocks
    fog_color: vec3<f32>,
    fog_end: f32,
    greyness: f32, // 0 = full colour, 1 = black and white
    flash_pos: vec3<f32>,
    flash: f32, // brightness of an explosion's light
};
@group(0) @binding(0) var<uniform> camera: Camera;

// Block textures (one per layer) + sampler (group 1).
@group(1) @binding(0) var block_tex: texture_2d_array<f32>;
@group(1) @binding(1) var block_sampler: sampler;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) texture: u32,
    @location(3) shade: f32, // per-face brightness so the faces are distinguishable without lighting
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) texture: u32,
    @location(2) shade: f32,
    @location(3) world_pos: vec3<f32>,
};

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip_pos = camera.view_proj * vec4<f32>(in.position, 1.0);
    out.uv = in.uv;
    out.texture = in.texture;
    out.shade = in.shade;
    out.world_pos = in.position;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(block_tex, block_sampler, in.uv, in.texture);
    // Horizontal distance only: chunks load in a circle around you, and the ground should stay
    // clear when you look down from high up.
    let distance = length(in.world_pos.xz - camera.eye.xz);
    let fog = smoothstep(camera.fog_start, camera.fog_end, distance);
    let nearness = saturate(1.0 - length(in.world_pos - camera.flash_pos) / 30.0);
    let light = vec3<f32>(3.0, 2.2, 1.2) * camera.flash * nearness * nearness;
    let color = texel.rgb * (in.shade + light);
    let grey = vec3<f32>(dot(color, vec3<f32>(0.2126, 0.7152, 0.0722)));
    // fog_color has already lost its colour on the way here.
    return vec4<f32>(mix(mix(color, grey, camera.greyness), camera.fog_color, fog), 1.0);
}
