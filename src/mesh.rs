use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use crate::{
    chunk::{Block, Chunk, DEPTH, HEIGHT, WIDTH},
    skylight::SkyLight,
    textures::Texture,
    world::{ChunkPos, World},
};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    /// Which `Texture` to use.
    pub texture: u32,
    /// The face's brightness.
    pub shade: f32,
    /// How much daylight gets here, from 0 to 1.
    pub daylight: f32,
}

impl Vertex {
    const ATTRIBS: [wgpu::VertexAttribute; 5] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Uint32, 3 => Float32, 4 => Float32];

    pub fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBS,
        }
    }
}

/// One side of a unit cube.
struct Face {
    /// Offset to the neighbouring block this face looks at.
    normal: [i32; 3],
    /// Corners in counter-clockwise order seen from outside.
    corners: [[f32; 3]; 4],
    /// Brightness, so the sides are distinguishable without real lighting.
    shade: f32,
}

#[rustfmt::skip]
const FACES: [Face; 6] = [
    Face { normal: [ 0,  1,  0], corners: [[0., 1., 1.], [1., 1., 1.], [1., 1., 0.], [0., 1., 0.]], shade: 1.0 }, // top
    Face { normal: [ 0, -1,  0], corners: [[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]], shade: 0.5 }, // bottom
    Face { normal: [ 1,  0,  0], corners: [[1., 0., 1.], [1., 0., 0.], [1., 1., 0.], [1., 1., 1.]], shade: 0.8 }, // east
    Face { normal: [-1,  0,  0], corners: [[0., 0., 0.], [0., 0., 1.], [0., 1., 1.], [0., 1., 0.]], shade: 0.8 }, // west
    Face { normal: [ 0,  0,  1], corners: [[0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]], shade: 0.7 }, // south
    Face { normal: [ 0,  0, -1], corners: [[1., 0., 0.], [0., 0., 0.], [0., 1., 0.], [1., 1., 0.]], shade: 0.7 }, // north
];

const FACE_UVS: [[f32; 2]; 4] = [[0., 1.], [1., 1.], [1., 0.], [0., 0.]];

/// The texture on the side of a block facing `normal`, or `None` if the block is invisible.
pub fn face_texture(block: Block, normal: [i32; 3]) -> Option<Texture> {
    match block {
        Block::Air => None,
        Block::Stone => Some(Texture::Stone),
        Block::Dirt => Some(Texture::Dirt),
        Block::Grass => Some(match normal[1] {
            1 => Texture::GrassTop,
            -1 => Texture::Dirt,
            _ => Texture::GrassSide,
        }),
        Block::Wood if normal[1] == 0 => Some(Texture::WoodSide),
        Block::Wood => Some(Texture::WoodEnd),
        Block::Leaves => Some(Texture::Leaves),
    }
}

/// Adds a cube of any size, with its textures cropped so their pixels stay the usual size.
pub fn add_cube(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    centre: Vec3,
    size: f32,
    daylight: f32,
    texture: impl Fn([i32; 3]) -> Option<Texture>,
) {
    for face in &FACES {
        let Some(texture) = texture(face.normal) else { continue };
        let base = vertices.len() as u32;
        for (corner, uv) in face.corners.into_iter().zip(FACE_UVS) {
            vertices.push(Vertex {
                position: (centre + (Vec3::from_array(corner) - 0.5) * size).to_array(),
                uv: uv.map(|coordinate| coordinate * size.min(1.0)),
                texture: texture as u32,
                shade: face.shade,
                daylight,
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Builds the visible surface of a chunk: a face is emitted only where a solid block
/// touches air. Blocks on the chunk's border are checked against the neighbouring chunk
/// in `world`. Vertex positions are world positions.
pub fn chunk_mesh(world: &World, (cx, cz): ChunkPos, chunk: &Chunk) -> (Vec<Vertex>, Vec<u32>) {
    let sky_light = SkyLight::new(world, (cx, cz), chunk);
    let (origin_x, origin_z) = (cx * WIDTH as i32, cz * DEPTH as i32);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for y in 0..HEIGHT {
        for z in 0..DEPTH {
            for x in 0..WIDTH {
                let block = chunk.get(x, y, z);
                for face in &FACES {
                    let Some(texture) = face_texture(block, face.normal) else { break };
                    let [nx, ny, nz] = face.normal;
                    let (nx, ny, nz) = (x as i32 + nx, y as i32 + ny, z as i32 + nz);
                    // Only border blocks need the slower lookup through the world.
                    let neighbour = chunk
                        .try_get(nx, ny, nz)
                        .unwrap_or_else(|| world.get(origin_x + nx, ny, origin_z + nz));
                    if neighbour != Block::Air {
                        continue; // hidden behind the neighbour
                    }
                    let daylight = sky_light.at(nx, ny, nz);
                    let base = vertices.len() as u32;
                    for ([corner_x, corner_y, corner_z], uv) in face.corners.into_iter().zip(FACE_UVS) {
                        vertices.push(Vertex {
                            position: [
                                (origin_x + x as i32) as f32 + corner_x,
                                y as f32 + corner_y,
                                (origin_z + z as i32) as f32 + corner_z,
                            ],
                            uv,
                            texture: texture as u32,
                            shade: face.shade,
                            daylight,
                        });
                    }
                    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                }
            }
        }
    }
    (vertices, indices)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face_count(chunk: &Chunk) -> usize {
        let (vertices, indices) = chunk_mesh(&World::new(0, Vec::new()), (0, 0), chunk);
        assert_eq!(vertices.len() / 4, indices.len() / 6);
        indices.len() / 6
    }

    #[test]
    fn only_exposed_faces_are_meshed() {
        let mut chunk = Chunk::new();
        assert_eq!(face_count(&chunk), 0);
        chunk.set(5, 5, 5, Block::Stone);
        assert_eq!(face_count(&chunk), 6);
        chunk.set(6, 5, 5, Block::Dirt); // the two touching faces disappear
        assert_eq!(face_count(&chunk), 10);
        chunk.set(0, 0, 0, Block::Grass); // chunk borders are drawn
        assert_eq!(face_count(&chunk), 16);
    }

    #[test]
    fn grass_has_a_different_texture_on_each_kind_of_side() {
        let mut chunk = Chunk::new();
        chunk.set(5, 5, 5, Block::Grass);
        let (vertices, _) = chunk_mesh(&World::new(0, Vec::new()), (0, 0), &chunk);
        for quad in vertices.chunks(4) {
            let all_at = |y: f32| quad.iter().all(|v| v.position[1] == y);
            let expected = if all_at(6.0) {
                Texture::GrassTop
            } else if all_at(5.0) {
                Texture::Dirt
            } else {
                // The top row of the image (v = 0) must be at the top of the block.
                assert!(quad.iter().all(|v| (v.uv[1] == 0.0) == (v.position[1] == 6.0)));
                Texture::GrassSide
            };
            assert!(quad.iter().all(|v| v.texture == expected as u32));
        }
    }

    #[test]
    fn no_faces_between_neighbouring_chunks() {
        let mut world = World::new(0, Vec::new());
        let positions = [(-1, -1), (0, -1), (-1, 0), (0, 0)];
        for pos in positions {
            world.load(pos);
        }
        for pos in positions {
            let (vertices, _) = chunk_mesh(&world, pos, world.chunk(pos).unwrap());
            // Blocks at the bottom are solid everywhere, so no side face there may lie on
            // the x = 0 or z = 0 planes where the four chunks meet.
            for quad in vertices.chunks(4).filter(|q| q.iter().all(|v| v.position[1] <= 1.0)) {
                let is_side = quad.iter().any(|v| v.position[1] != quad[0].position[1]);
                assert!(!(is_side && quad.iter().all(|v| v.position[0] == 0.0)));
                assert!(!(is_side && quad.iter().all(|v| v.position[2] == 0.0)));
            }
        }
    }

    #[test]
    fn faces_wind_counter_clockwise_from_outside() {
        for face in &FACES {
            let [a, b, c, d] = face.corners.map(Vec3::from_array);
            let normal = Vec3::from_array(face.normal.map(|n| n as f32));
            assert_eq!((b - a).cross(c - a), normal);
            assert_eq!((c - a).cross(d - a), normal);
        }
    }
}
