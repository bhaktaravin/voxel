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
    @builtin(position) @invariant clip_pos: vec4<f32>,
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

// The light that falls on a surface.
fn light_on(in: VertexOut) -> vec3<f32> {
    let nearness = saturate(1.0 - length(in.world_pos - camera.flash_pos) / 30.0);
    let flash = vec3<f32>(3.0, 2.2, 1.2) * camera.flash * nearness * nearness;
    let from_sky = camera.light * in.daylight * in.daylight;
    let glow = in.glow * in.glow;
    let from_blocks = vec3<f32>(1.0, 0.74, 0.44) * 1.4 * glow.x + vec3<f32>(0.30, 0.78, 1.0) * 1.2 * glow.y;
    // The player carries a lantern, which only shows where it is dark.
    let lantern_reach = saturate(1.0 - distance(in.world_pos, camera.eye) / 22.0);
    let lantern = vec3<f32>(1.0, 0.80, 0.55) * 1.1 * lantern_reach * lantern_reach * saturate(1.0 - 1.5 * max(from_sky.g, from_blocks.g));
    // Never completely black.
    let ambient = vec3<f32>(0.012, 0.013, 0.018);
    return in.shade * (max(from_sky, from_blocks) + lantern + ambient) + flash;
}

// How much of a surface is hidden by fog.
fn fog_at(world_pos: vec3<f32>) -> f32 {
    if camera.under_water > 0.0 {
        return 1.0 - exp(-0.07 * distance(world_pos, camera.eye));
    }
    // Horizontal distance only: chunks load in a circle around you, and the ground should stay
    // clear when you look down from high up.
    return smoothstep(camera.fog_start, camera.fog_end, length(world_pos.xz - camera.eye.xz));
}

// Adds everything between a surface and the eye.
fn seen_from_eye(surface: vec3<f32>, in: VertexOut) -> vec3<f32> {
    var color = surface;
    if camera.bubble_radius > 0.0 {
        // Grey inside the time bubble, with a bright line where its edge meets the world.
        let outside = distance(in.world_pos, camera.bubble_pos) - camera.bubble_radius;
        let grey = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
        color = mix(color, grey * vec3<f32>(0.85, 0.97, 1.2), 1.0 - smoothstep(-0.4, 0.1, outside));
        color += vec3<f32>(0.15, 0.75, 1.0) * (1.0 - smoothstep(0.0, 0.25, abs(outside)));
    }
    // Underground, the distance fades into darkness instead of the sky.
    var far_away = sky_color(normalize(in.world_pos - camera.eye)) * max(in.daylight, camera.eye_daylight);
    if camera.under_water > 0.0 {
        far_away = murk_color();
    }
    return drain_color(mix(color, far_away, fog_at(in.world_pos)));
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(block_tex, block_sampler, in.uv, in.texture);
    if texel.a < 0.5 {
        discard; // windows
    }
    return vec4<f32>(seen_from_eye(texel.rgb * light_on(in), in), 1.0);
}

// How much a wave going in some direction tilts the surface.
fn wave(spot: vec2<f32>, direction: vec2<f32>, speed: f32) -> vec2<f32> {
    // Bent a little, so the crests aren't straight lines.
    let bend = 1.3 * sin(dot(spot, direction.yx * vec2<f32>(0.23, -0.31)) + speed);
    return normalize(direction) * sin(dot(spot, direction) + bend + camera.water_time * speed);
}

@fragment
fn fs_water(in: VertexOut) -> @location(0) vec4<f32> {
    let body = vec3<f32>(0.03, 0.17, 0.26) * light_on(in);
    if camera.under_water > 0.0 {
        return vec4<f32>(seen_from_eye(body * 2.0, in), 0.5);
    }
    // Waves in several directions, in pixels of the same size as those of the blocks. They
    // calm down in the distance, where they would only flicker.
    let spot = floor(in.world_pos.xz * 16.0) / 16.0;
    let calm = 1.0 + distance(in.world_pos, camera.eye) / 30.0;
    let slope = (wave(spot, vec2<f32>(0.9, 0.35), 1.1) + wave(spot, vec2<f32>(-0.55, 1.3), 1.5)
        + wave(spot, vec2<f32>(1.9, -1.2), 1.9) + wave(spot, vec2<f32>(0.6, 2.9), 2.3)
        + wave(spot, vec2<f32>(-3.7, -1.4), 2.9)) * 0.03 / calm;
    let normal = normalize(vec3<f32>(slope.x, 1.0, slope.y));
    let view = normalize(in.world_pos - camera.eye);
    // The flatter you look at it, the more it is a mirror.
    let mirror = 0.03 + 0.85 * pow(1.0 - saturate(-dot(view, normal)), 5.0);
    var reflected = reflect(view, normal);
    reflected.y = abs(reflected.y);
    let daylight = in.daylight * in.daylight;
    let sparkle = pow(max(dot(reflected, camera.sun), 0.0), 400.0) * camera.light * 2.0 * (1.0 - camera.clouds);
    let color = mix(body, sky_color(reflected) * daylight, mirror) + sparkle * daylight;
    let opacity = mix(0.65, 1.0, max(mirror, fog_at(in.world_pos)));
    return vec4<f32>(seen_from_eye(color, in), opacity);
}

// Your past self, and the blocks it places. It shines by itself and keeps its colour when the
// world turns grey.
@fragment
fn fs_ghost(in: VertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(block_tex, block_sampler, in.uv, in.texture).rgb;
    let grey = dot(texel, vec3<f32>(0.2126, 0.7152, 0.0722));
    let shimmer = 0.9 + 0.1 * sin(in.world_pos.y * 40.0 - camera.water_time * 5.0);
    // Brighter than what it is made of, so that dark blocks stand out too.
    let color = (0.35 + 0.65 * mix(vec3<f32>(sqrt(grey)), texel, 0.35)) * vec3<f32>(0.45, 0.85, 1.15) * in.shade * in.glow.y * shimmer;
    // Not in your face when it is where you are.
    let nearness = smoothstep(0.8, 2.2, distance(in.world_pos, camera.eye));
    let opacity = 0.62 * in.glow.x * nearness * (1.0 - fog_at(in.world_pos));
    if opacity < 0.01 {
        discard;
    }
    return vec4<f32>(color, opacity);
}
