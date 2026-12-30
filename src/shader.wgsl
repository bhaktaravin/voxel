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
    let color = texel.rgb * (in.shade * camera.light + light);
    let sky = sky_color(normalize(in.world_pos - camera.eye));
    return vec4<f32>(drain_color(mix(color, sky, fog)), 1.0);
}
