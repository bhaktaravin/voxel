use bytemuck::{Pod, Zeroable};
use glam::{IVec3, Quat, Vec3};

use crate::{
    blocklight::{BlockLight, Glow, Light},
    chunk::{Block, Chunk, DEPTH, Facing, HEIGHT, WIDTH},
    door::add_door,
    skylight::SkyLight,
    textures::{self, Texture},
    water,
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
    /// The same for the light of torches and crystals. More than 1 is brighter than anything
    /// they shine on.
    pub glow: Glow,
}

impl Vertex {
    const ATTRIBS: [wgpu::VertexAttribute; 6] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Uint32, 3 => Float32, 4 => Float32, 5 => Float32x2];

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
        Block::Air | Block::Water => None, // water is drawn on its own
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
        Block::Sapling => Some(Texture::Leaves),
        // Only for the pieces of a broken one: whole torches aren't cubes.
        Block::Torch(_) => Some(Texture::WoodSide),
        Block::Door(_) => Some(Texture::WoodEnd),
        Block::Glass => Some(Texture::Glass),
        Block::Coal => Some(Texture::Coal),
        Block::Iron => Some(Texture::Iron),
        Block::Gold => Some(Texture::Gold),
        Block::Crystal => Some(Texture::Crystal),
    }
}

/// A torch's width and height in pixels.
const TORCH_WIDTH: f32 = 2.0;
const TORCH_HEIGHT: f32 = 10.0;
/// How brightly torches and crystals themselves are drawn.
const TORCH_GLOW: Glow = [1.2, 0.0];
const CRYSTAL_GLOW: Glow = [0.0, 1.2];

/// Adds a torch, which stands upright or leans away from a wall. `corner` is the lowest corner
/// of its block.
fn add_torch(vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>, corner: Vec3, facing: Facing) {
    let size = textures::SIZE as f32;
    let lean = facing.direction().as_vec3() * Vec3::new(1.0, 0.0, 1.0);
    let (bottom, base) = match facing {
        Facing::Up => (0.0, Vec3::ZERO),
        _ => (0.2, lean * -0.43),
    };
    for face in &FACES {
        // The part of the texture with the torch on it. A little inside its edges, so rounding
        // can't pick a pixel next to it.
        let (top_row, rows) = match face.normal[1] {
            0 => (size - TORCH_HEIGHT, TORCH_HEIGHT),
            1 => (size - TORCH_HEIGHT, TORCH_WIDTH),
            _ => (size - TORCH_WIDTH, TORCH_WIDTH),
        };
        let start = vertices.len() as u32;
        for (part, [u, v]) in face.corners.into_iter().zip(FACE_UVS) {
            let part = Vec3::from_array(part);
            let across = (part - 0.5) * Vec3::new(1.0, 0.0, 1.0) * TORCH_WIDTH / size;
            let up = Vec3::Y * (bottom + part.y * TORCH_HEIGHT / size);
            let position = corner + Vec3::new(0.5, 0.0, 0.5) + base + across + up + lean * 0.25 * part.y;
            let inset = |t: f32| 0.02 + 0.96 * t;
            vertices.push(Vertex {
                position: position.to_array(),
                uv: [
                    ((size - TORCH_WIDTH) / 2.0 + inset(u) * TORCH_WIDTH) / size,
                    (top_row + inset(v) * rows) / size,
                ],
                texture: Texture::Torch as u32,
                shade: 1.0,
                daylight: 0.0,
                glow: TORCH_GLOW,
            });
        }
        indices.extend_from_slice(&[start, start + 1, start + 2, start, start + 2, start + 3]);
    }
}

/// Adds a cube of any size, with its textures cropped so their pixels stay the usual size.
pub fn add_cube(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    centre: Vec3,
    size: f32,
    (daylight, glow): (f32, Glow),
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
                glow,
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Adds a box that can be turned any way. `low` and `high` are two opposite corners of it, before
/// `place` puts each point where it belongs and `turn` says how it is turned. Sides without a
/// `texture` are left out.
pub fn add_box(
    (vertices, indices): &mut Mesh,
    low: Vec3,
    high: Vec3,
    place: impl Fn(Vec3) -> Vec3,
    turn: Quat,
    (daylight, glow): (f32, Glow),
    texture: impl Fn([i32; 3]) -> Option<Texture>,
) {
    let size = high - low;
    for face in &FACES {
        let Some(texture) = texture(face.normal) else { continue };
        let [x, y, z] = face.normal;
        // The face's width and height, to keep the texture's pixels the usual size.
        let (width, height) = if x != 0 {
            (size.z, size.y)
        } else if y != 0 {
            (size.x, size.z)
        } else {
            (size.x, size.y)
        };
        let normal = turn * Vec3::new(x as f32, y as f32, z as f32);
        // The same as for blocks, and something in between for slanted sides.
        let squares = normal * normal;
        let shade = squares.x * 0.8 + squares.z * 0.7 + squares.y * if normal.y > 0.0 { 1.0 } else { 0.5 };
        let base = vertices.len() as u32;
        for (corner, [u, v]) in face.corners.into_iter().zip(FACE_UVS) {
            vertices.push(Vertex {
                position: place(low + size * Vec3::from_array(corner)).to_array(),
                uv: [u * width.min(1.0), v * height.min(1.0)],
                texture: texture as u32,
                shade,
                daylight,
                glow,
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Vertices and the triangles between them.
pub type Mesh = (Vec<Vertex>, Vec<u32>);

pub struct ChunkMesh {
    pub solid: Mesh,
    /// Drawn after everything solid, because it is see-through.
    pub water: Mesh,
}

/// Builds the visible surface of a chunk: a face is emitted only where a solid block
/// touches air or a torch. Blocks on the chunk's border are checked against the neighbouring chunk
/// in `world`. Vertex positions are world positions.
pub fn chunk_mesh(world: &World, (cx, cz): ChunkPos, chunk: &Chunk) -> ChunkMesh {
    let sky_light = SkyLight::new(world, (cx, cz), chunk);
    let block_light = BlockLight::new(world, (cx, cz), chunk);
    let (origin_x, origin_z) = (cx * WIDTH as i32, cz * DEPTH as i32);
    let mut solid = Mesh::default();
    let mut water = (Vec::new(), Vec::new());
    for y in 0..HEIGHT {
        for z in 0..DEPTH {
            for x in 0..WIDTH {
                let block = chunk.get(x, y, z);
                if block == Block::Sapling {
                    continue; // the garden draws it
                }
                let corner = IVec3::new(origin_x + x as i32, y as i32, origin_z + z as i32).as_vec3();
                if let Block::Torch(facing) = block {
                    add_torch(&mut solid.0, &mut solid.1, corner, facing);
                    continue;
                }
                if let Block::Door(door) = block {
                    let here = IVec3::new(x as i32, y as i32, z as i32);
                    let light = (sky_light.at(here.x, here.y, here.z), block_light.at_corner(here, Vec3::ZERO));
                    add_door(&mut solid, corner, door, light);
                    continue;
                }
                let is_water = block == Block::Water;
                // Lowers the surface, but not where there is more water on top.
                let above = || chunk.try_get(x as i32, y as i32 + 1, z as i32).unwrap_or(Block::Air);
                let height = if is_water && above() != Block::Water { water::SURFACE } else { 1.0 };
                for face in &FACES {
                    let texture = match face_texture(block, face.normal) {
                        Some(texture) => texture,
                        None if is_water => Texture::Stone, // not used
                        None => break,
                    };
                    let [nx, ny, nz] = face.normal;
                    let (nx, ny, nz) = (x as i32 + nx, y as i32 + ny, z as i32 + nz);
                    // Only border blocks need the slower lookup through the world.
                    let neighbour = chunk
                        .try_get(nx, ny, nz)
                        .unwrap_or_else(|| world.get(origin_x + nx, ny, origin_z + nz));
                    let is_same = neighbour == block && matches!(block, Block::Water | Block::Glass);
                    if neighbour.is_opaque() || is_same {
                        continue; // hidden behind the neighbour
                    }
                    let daylight = sky_light.at(nx, ny, nz);
                    let (vertices, indices) =
                        if is_water { (&mut water.0, &mut water.1) } else { (&mut solid.0, &mut solid.1) };
                    let base = vertices.len() as u32;
                    for ([corner_x, corner_y, corner_z], uv) in face.corners.into_iter().zip(FACE_UVS) {
                        vertices.push(Vertex {
                            position: [
                                (origin_x + x as i32) as f32 + corner_x,
                                y as f32 + corner_y * height,
                                (origin_z + z as i32) as f32 + corner_z,
                            ],
                            uv,
                            texture: texture as u32,
                            shade: face.shade,
                            daylight,
                            glow: match block.light() {
                                Some(Light::Crystal) => CRYSTAL_GLOW,
                                _ => block_light.at_corner(
                                    IVec3::new(nx, ny, nz),
                                    // Zero along the direction the face looks in.
                                    Vec3::new(corner_x - 0.5, corner_y - 0.5, corner_z - 0.5)
                                        * (1.0 - Vec3::from_array(face.normal.map(|n| n as f32)).abs()),
                                ),
                            },
                        });
                    }
                    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                }
            }
        }
    }
    ChunkMesh { solid, water }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face_count(chunk: &Chunk) -> usize {
        let (vertices, indices) = chunk_mesh(&World::new(0, Vec::new()), (0, 0), chunk).solid;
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
        let (vertices, _) = chunk_mesh(&World::new(0, Vec::new()), (0, 0), &chunk).solid;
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
    fn water_is_separate_and_hides_nothing() {
        let mut chunk = Chunk::new();
        chunk.set(5, 5, 5, Block::Stone);
        chunk.set(5, 6, 5, Block::Water);
        chunk.set(5, 7, 5, Block::Water);
        assert_eq!(face_count(&chunk), 6);
        let (vertices, _) = chunk_mesh(&World::new(0, Vec::new()), (0, 0), &chunk).water;
        assert_eq!(vertices.len() / 4, 4 + 4 + 1); // sides and the surface
        let highest = vertices.iter().map(|vertex| vertex.position[1]).fold(0.0, f32::max);
        assert_eq!(highest, 7.0 + water::SURFACE);
    }

    #[test]
    fn torches_hide_nothing_and_stay_within_their_block() {
        for facing in Facing::ALL {
            let mut chunk = Chunk::new();
            chunk.set(5, 5, 5, Block::Torch(facing));
            let (vertices, _) = chunk_mesh(&World::new(0, Vec::new()), (0, 0), &chunk).solid;
            assert_eq!(vertices.len(), 24);
            for vertex in vertices {
                assert!(vertex.position.iter().all(|p| (5.0..=6.0).contains(p)), "{:?}", vertex.position);
            }
            let holder = IVec3::splat(5) - facing.direction();
            chunk.set(holder.x as usize, holder.y as usize, holder.z as usize, Block::Stone);
            assert_eq!(face_count(&chunk), 12);
        }
    }

    #[test]
    fn you_can_see_through_glass_and_past_doors() {
        let mut chunk = Chunk::new();
        chunk.set(5, 5, 5, Block::Glass);
        chunk.set(6, 5, 5, Block::Glass);
        assert_eq!(face_count(&chunk), 10);
        chunk.set(7, 5, 5, Block::Stone);
        assert_eq!(face_count(&chunk), 9 + 6); // the glass has none towards the stone
        chunk.set(8, 5, 5, Block::Door(crate::door::Door::ITEM));
        assert_eq!(face_count(&chunk), 9 + 6 + 6);
    }

    #[test]
    fn no_faces_between_neighbouring_chunks() {
        let mut world = World::new(0, Vec::new());
        let positions = [(-1, -1), (0, -1), (-1, 0), (0, 0)];
        for pos in positions {
            world.load(pos);
        }
        for pos in positions {
            let (vertices, _) = chunk_mesh(&world, pos, world.chunk(pos).unwrap()).solid;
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
