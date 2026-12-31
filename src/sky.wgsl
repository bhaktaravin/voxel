struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) screen: vec2<f32>,
};

// One triangle covering the whole screen.
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VertexOut {
    var out: VertexOut;
    out.screen = vec2<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1));
    out.clip_pos = vec4<f32>(out.screen, 0.0, 1.0);
    return out;
}

// Whether a direction is within a square of this half-size around the sun's or moon's.
fn in_square(offset: vec2<f32>, size: f32) -> bool {
    return max(abs(offset.x), abs(offset.y)) < size;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let far = camera.screen_to_direction * vec4<f32>(in.screen, 1.0, 1.0);
    let direction = normalize(far.xyz / far.w);
    var color = sky_color(direction);

    // Axes that turn with the sun, so the whole sky moves together.
    let side = normalize(cross(camera.sun, vec3<f32>(0.0, 0.0, 1.0)));
    let up = cross(side, camera.sun);
    let turned = vec3<f32>(dot(direction, side), dot(direction, up), dot(direction, camera.sun));

    // A few of the small cells the sky is divided into hold a star.
    let cell = floor(turned * 130.0);
    let random = fract(sin(dot(cell, vec3<f32>(12.9898, 78.233, 37.719))) * 43758.547);
    if random > 0.994 {
        // Hidden in the haze near the horizon.
        let clearness = smoothstep(0.05, 0.35, direction.y);
        color += vec3<f32>(0.8, 0.85, 1.0) * camera.stars * clearness * (random - 0.994) * 170.0;
    }
    let sky = color;
    if turned.z > 0.0 && in_square(turned.xy, 0.045) {
        color = vec3<f32>(1.0, 0.93, 0.70);
    }
    if turned.z < 0.0 && in_square(turned.xy, 0.035) {
        // A few darker patches.
        let patch_pos = floor((turned.xy + 0.035) / 0.07 * 6.0);
        let crater = fract(sin(dot(patch_pos, vec2<f32>(41.3, 17.7))) * 951.13) > 0.75;
        color = select(vec3<f32>(0.75, 0.80, 0.90), vec3<f32>(0.50, 0.54, 0.64), crater);
    }
    color = mix(color, sky, camera.clouds);
    if camera.under_water > 0.0 {
        color = murk_color();
    }
    return vec4<f32>(drain_color(color), 1.0);
}
