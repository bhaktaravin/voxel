// Block textures (one per layer) + sampler (group 1).
@group(1) @binding(0) var block_tex: texture_2d_array<f32>;
@group(1) @binding(1) var block_sampler: sampler;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) texture: u32,
    @location(3) shade: f32, // per-face brightness so the faces are distinguishable without lighting
    @location(4) daylight: f32,
    @location(5) glow: vec2<f32>, // from torches and from crystals
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) texture: u32,
    @location(2) shade: f32,
    @location(3) world_pos: vec3<f32>,
    @location(4) daylight: f32,
    @location(5) glow: vec2<f32>,
};

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip_pos = camera.view_proj * vec4<f32>(in.position, 1.0);
    out.uv = in.uv;
    out.texture = in.texture;
    out.shade = in.shade;
    out.daylight = in.daylight;
    out.glow = in.glow;
    out.world_pos = in.position;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(block_tex, block_sampler, in.uv, in.texture);
    // Horizontal distance only: chunks load in a circle around you, and the ground should stay
    // clear when you look down from high up.
    let away = length(in.world_pos.xz - camera.eye.xz);
    let fog = smoothstep(camera.fog_start, camera.fog_end, away);
    let nearness = saturate(1.0 - length(in.world_pos - camera.flash_pos) / 30.0);
    let light = vec3<f32>(3.0, 2.2, 1.2) * camera.flash * nearness * nearness;
    let from_sky = camera.light * in.daylight * in.daylight;
    let glow = in.glow * in.glow;
    let from_blocks = vec3<f32>(1.0, 0.74, 0.44) * 1.4 * glow.x + vec3<f32>(0.30, 0.78, 1.0) * 1.2 * glow.y;
    // The player carries a lantern, which only shows where it is dark.
    let lantern_reach = saturate(1.0 - distance(in.world_pos, camera.eye) / 22.0);
    let lantern = vec3<f32>(1.0, 0.80, 0.55) * 1.1 * lantern_reach * lantern_reach * saturate(1.0 - 1.5 * max(from_sky.g, from_blocks.g));
    // Never completely black.
    let ambient = vec3<f32>(0.012, 0.013, 0.018);
    var color = texel.rgb * (in.shade * (max(from_sky, from_blocks) + lantern + ambient) + light);
    if camera.bubble_radius > 0.0 {
        // Grey inside the time bubble, with a bright line where its edge meets the world.
        let outside = distance(in.world_pos, camera.bubble_pos) - camera.bubble_radius;
        let grey = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
        color = mix(color, grey * vec3<f32>(0.85, 0.97, 1.2), 1.0 - smoothstep(-0.4, 0.1, outside));
        color += vec3<f32>(0.15, 0.75, 1.0) * (1.0 - smoothstep(0.0, 0.25, abs(outside)));
    }
    // Underground, the distance fades into darkness instead of the sky.
    let sky = sky_color(normalize(in.world_pos - camera.eye)) * max(in.daylight, camera.eye_daylight);
    return vec4<f32>(drain_color(mix(color, sky, fog)), 1.0);
}
