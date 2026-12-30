@group(0) @binding(0) var block_tex: texture_2d_array<f32>;
@group(0) @binding(1) var block_sampler: sampler;

const NO_TEXTURE: u32 = 0xffffffffu; // same as in hotbar.rs

struct VertexIn {
    @location(0) position: vec2<f32>, // already in clip space
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) texture: u32,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) texture: u32,
};

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip_pos = vec4<f32>(in.position, 0.0, 1.0);
    out.uv = in.uv;
    out.color = in.color;
    out.texture = in.texture;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let is_plain = in.texture == NO_TEXTURE;
    let texel = textureSample(block_tex, block_sampler, in.uv, select(in.texture, 0u, is_plain));
    return in.color * select(texel, vec4<f32>(1.0), is_plain);
}
