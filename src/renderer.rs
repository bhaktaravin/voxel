use std::{collections::HashMap, sync::Arc};

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use wgpu::util::DeviceExt;
use winit::{event_loop::OwnedDisplayHandle, window::Window};

use crate::{
    camera::Camera,
    daylight::{GLOW, Sky},
    hotbar,
    mesh::{ChunkMesh, Mesh, Vertex},
    textures,
    trouble::{Trouble, because},
    ui::UiVertex,
    world::ChunkPos,
};

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// Where the fog begins, as a fraction of the distance at which it hides everything.
const FOG_START: f32 = 0.6;

/// Matches `Camera` in common.wgsl. Each `vec3` there is padded to 16 bytes, which the
/// single number after it fills up.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
    screen_to_direction: [[f32; 4]; 4],
    eye: [f32; 3],
    fog_start: f32,
    flash_pos: [f32; 3],
    flash: f32,
    sun: [f32; 3],
    stars: f32,
    light: [f32; 3],
    greyness: f32,
    zenith: [f32; 3],
    fog_end: f32,
    horizon: [f32; 3],
    eye_daylight: f32,
    glow: [f32; 3],
    glow_strength: f32,
    bubble_pos: [f32; 3],
    bubble_radius: f32,
    water_time: f32,
    under_water: f32,
    clouds: f32,
    padding: f32,
}

/// What to draw in a frame, apart from the meshes.
pub struct View<'a> {
    pub camera: &'a Camera,
    pub sky: Sky,
    /// How much of the sky is covered, from 0 to 1.
    pub clouds: f32,
    /// Nothing further away than this many blocks can be seen.
    pub fog_end: f32,
    /// The hotbar slot to highlight.
    pub selected: usize,
    pub counts: hotbar::Counts,
    /// Drains the colour from the world, from 0 to 1.
    pub greyness: f32,
    /// Position and brightness of an explosion's light.
    pub flash: (Vec3, f32),
    /// Centre and radius of the time bubble. The radius is 0 if there is none.
    pub bubble: (Vec3, f32),
    /// How much daylight there is around the player, from 0 to 1.
    pub eye_daylight: f32,
    /// Seconds, for the ripples on water. Runs backwards with time.
    pub water_time: f32,
    /// Whether the player's eyes are under water.
    pub under_water: bool,
    /// The menu, which takes the place of the hotbar and crosshair. Empty while playing.
    pub menu: &'a [UiVertex],
}

/// One mesh on the GPU.
struct MeshBuffers {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
}

/// Owns everything on the GPU side: device, surface, pipeline, buffers.
pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth_view: wgpu::TextureView,
    pipeline: wgpu::RenderPipeline,
    water_pipeline: wgpu::RenderPipeline,
    /// Finds the nearest surface of the ghost, and draws only that.
    ghost_pipelines: [wgpu::RenderPipeline; 2],
    sky_pipeline: wgpu::RenderPipeline,
    crosshair_pipeline: wgpu::RenderPipeline,
    ui_pipeline: wgpu::RenderPipeline,
    hotbar_vertices: wgpu::Buffer,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    texture_bind_group: wgpu::BindGroup,
    chunks: HashMap<ChunkPos, MeshBuffers>,
    /// The water in each chunk that has any.
    water: HashMap<ChunkPos, MeshBuffers>,
    moving: Option<MeshBuffers>,
    ghost: Option<MeshBuffers>,
    /// Whether the processor does all the drawing, for lack of a graphics driver.
    pub is_slow: bool,
}

impl Renderer {
    pub async fn new(window: Arc<Window>, display: OwnedDisplayHandle) -> Result<Self, Trouble> {
        let size = window.inner_size();

        // --- Instance / surface / adapter / device: the standard wgpu boilerplate ---
        // The variable WGPU_BACKEND can choose between vulkan, dx12 and gl, if one doesn't work.
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(display)));
        let surface = instance.create_surface(window).map_err(because(Trouble::NoGraphics))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .map_err(because(Trouble::NoGraphics))?;
        let info = adapter.get_info();
        log::info!("Using adapter: {info:?}");
        // Says what the driver is, for the report.
        let weak = |error: String| Trouble::WeakGraphics(format!("{} {}, {:?}: {error}", info.name, info.driver_info, info.backend));

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|error| weak(error.to_string()))?;

        // Prefer an sRGB surface format so colors look right without manual gamma.
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| weak("can't draw in windows".to_string()))?;
        let caps = surface.get_capabilities(&adapter);
        if let Some(srgb) = caps.formats.iter().find(|f| **f == f.add_srgb_suffix()) {
            config.format = *srgb;
        }
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&device, &config);

        let depth_view = create_depth_view(&device, &config);

        // --- Camera uniform (group 0) ---
        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera bind group"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: camera_buffer.as_entire_binding() }],
        });

        // --- Block textures, one per array layer (group 1) ---
        let tex_size = wgpu::Extent3d {
            width: textures::SIZE,
            height: textures::SIZE,
            depth_or_array_layers: textures::ALL.len() as u32,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("block textures"),
            size: tex_size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &textures::pixels(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * textures::SIZE),
                rows_per_image: Some(textures::SIZE),
            },
            tex_size,
        );
        let texture_view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        // Nearest filtering = crisp pixel-art look instead of blurry.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("texture layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let texture_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("texture bind group"),
            layout: &texture_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&texture_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });

        // --- Pipeline ---
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("block shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("common.wgsl"), include_str!("shader.wgsl")).into(),
            ),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pipeline layout"),
            bind_group_layouts: &[Some(&camera_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let create_pipeline = |label, fragment_shader, blend, cull_mode, write_mask, depth_compare| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(Vertex::layout())],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment_shader),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config.format,
                        blend: Some(blend),
                        write_mask,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(depth_compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        // Skips faces pointing away from the camera.
        let (all, less) = (wgpu::ColorWrites::ALL, wgpu::CompareFunction::Less);
        let back = Some(wgpu::Face::Back);
        let pipeline =
            create_pipeline("block pipeline", "fs_main", wgpu::BlendState::REPLACE, back, all, less);
        // The surface of water can also be seen from below.
        let water_pipeline =
            create_pipeline("water pipeline", "fs_water", wgpu::BlendState::ALPHA_BLENDING, None, all, less);
        // In two steps, so that its arms can't be seen through its body.
        let ghost_pipelines = [
            ("ghost depth pipeline", wgpu::ColorWrites::empty(), less),
            ("ghost pipeline", all, wgpu::CompareFunction::Equal),
        ]
        .map(|(label, write_mask, compare)| {
            create_pipeline(label, "fs_ghost", wgpu::BlendState::ALPHA_BLENDING, back, write_mask, compare)
        });

        // The sky and things drawn over the world take part in the same pass but ignore its depth.
        let overlay_depth = wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        };

        // --- Sky pipeline ---
        let sky_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sky shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("common.wgsl"), include_str!("sky.wgsl")).into(),
            ),
        });
        let sky_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky pipeline layout"),
            bind_group_layouts: &[Some(&camera_layout)],
            immediate_size: 0,
        });
        let sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky pipeline"),
            layout: Some(&sky_layout),
            vertex: wgpu::VertexState {
                module: &sky_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sky_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(config.format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(overlay_depth.clone()),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        // --- Crosshair pipeline: inverts the colours behind it ---
        let crosshair_shader = device.create_shader_module(wgpu::include_wgsl!("crosshair.wgsl"));
        let crosshair_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("crosshair pipeline layout"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });
        let invert = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::OneMinusDst,
            dst_factor: wgpu::BlendFactor::Zero,
            operation: wgpu::BlendOperation::Add,
        };
        let crosshair_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("crosshair pipeline"),
            layout: Some(&crosshair_layout),
            vertex: wgpu::VertexState {
                module: &crosshair_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &crosshair_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState { color: invert, alpha: wgpu::BlendComponent::REPLACE }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(overlay_depth.clone()),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        // --- Hotbar and menu pipeline ---
        let ui_shader = device.create_shader_module(wgpu::include_wgsl!("ui.wgsl"));
        let ui_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui pipeline layout"),
            bind_group_layouts: &[Some(&texture_layout)],
            immediate_size: 0,
        });
        let ui_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ui pipeline"),
            layout: Some(&ui_layout),
            vertex: wgpu::VertexState {
                module: &ui_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(UiVertex::layout())],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &ui_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(overlay_depth),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let hotbar_vertices = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hotbar vertices"),
            size: (hotbar::MAX_VERTEX_COUNT * std::mem::size_of::<UiVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Ok(Self {
            surface,
            device,
            queue,
            config,
            depth_view,
            pipeline,
            water_pipeline,
            ghost_pipelines,
            sky_pipeline,
            crosshair_pipeline,
            ui_pipeline,
            hotbar_vertices,
            camera_buffer,
            camera_bind_group,
            texture_bind_group,
            chunks: HashMap::new(),
            water: HashMap::new(),
            moving: None,
            ghost: None,
            is_slow: info.device_type == wgpu::DeviceType::Cpu,
        })
    }

    /// Uploads a chunk's mesh, replacing any earlier one at the same position.
    pub fn set_chunk_mesh(&mut self, pos: ChunkPos, mesh: &ChunkMesh) {
        let solid = self.upload(&mesh.solid.0, &mesh.solid.1);
        let water = self.upload(&mesh.water.0, &mesh.water.1);
        for (meshes, buffers) in [(&mut self.chunks, solid), (&mut self.water, water)] {
            match buffers {
                Some(buffers) => meshes.insert(pos, buffers),
                None => meshes.remove(&pos),
            };
        }
    }

    /// Replaces the mesh of everything that moves: debris and sheep.
    pub fn set_moving_mesh(&mut self, (vertices, indices): &Mesh) {
        self.moving = self.upload(vertices, indices);
    }

    /// Replaces the mesh of the see-through figure of your past self.
    pub fn set_ghost_mesh(&mut self, (vertices, indices): &Mesh) {
        self.ghost = self.upload(vertices, indices);
    }

    /// Returns `None` if there is nothing to draw.
    fn upload(&self, vertices: &[Vertex], indices: &[u32]) -> Option<MeshBuffers> {
        if indices.is_empty() {
            return None;
        }
        let buffer = |label, contents, usage| {
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage })
        };
        Some(MeshBuffers {
            vertices: buffer("mesh vertices", bytemuck::cast_slice(vertices), wgpu::BufferUsages::VERTEX),
            indices: buffer("mesh indices", bytemuck::cast_slice(indices), wgpu::BufferUsages::INDEX),
            index_count: indices.len() as u32,
        })
    }

    /// Frees the meshes of all other chunks.
    pub fn keep_chunks(&mut self, keep: impl Fn(ChunkPos) -> bool) {
        self.chunks.retain(|pos, _| keep(*pos));
        self.water.retain(|pos, _| keep(*pos));
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return; // minimized
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.depth_view = create_depth_view(&self.device, &self.config);
    }

    /// The size of the window in pixels.
    pub fn screen(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    pub fn aspect(&self) -> f32 {
        self.config.width as f32 / self.config.height as f32
    }

    pub fn render(&mut self, view: &View) {
        let View { camera, sky, clouds, fog_end, selected, greyness, flash, bubble, eye_daylight, counts, water_time, under_water, menu } =
            *view;
        let uniform = CameraUniform {
            view_proj: camera.view_proj().to_cols_array_2d(),
            screen_to_direction: camera.screen_to_direction().to_cols_array_2d(),
            eye: camera.position.to_array(),
            fog_start: fog_end * FOG_START,
            flash_pos: flash.0.to_array(),
            flash: flash.1,
            sun: sky.sun.to_array(),
            stars: sky.stars,
            light: sky.light.to_array(),
            greyness,
            zenith: sky.zenith.to_array(),
            fog_end,
            horizon: sky.horizon.to_array(),
            eye_daylight,
            glow: GLOW.to_array(),
            glow_strength: sky.glow_strength,
            bubble_pos: bubble.0.to_array(),
            bubble_radius: bubble.1,
            water_time,
            under_water: under_water as u32 as f32,
            clouds,
            padding: 0.0,
        };
        self.queue.write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&uniform));
        let hotbar = hotbar::vertices(selected, counts, self.screen());
        self.queue.write_buffer(&self.hotbar_vertices, 0, bytemuck::cast_slice(&hotbar));
        let menu_vertices = (!menu.is_empty()).then(|| {
            self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("menu vertices"),
                contents: bytemuck::cast_slice(menu),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            other => {
                log::warn!("skipping frame: {other:?}");
                return;
            }
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), // the sky covers all of it
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            // First, so that everything else ends up in front of it.
            pass.set_pipeline(&self.sky_pipeline);
            pass.set_bind_group(0, &self.camera_bind_group, &[]);
            pass.draw(0..3, 0..1);

            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.camera_bind_group, &[]);
            pass.set_bind_group(1, &self.texture_bind_group, &[]);
            let draw = |pass: &mut wgpu::RenderPass, mesh: &MeshBuffers| {
                pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.index_count, 0, 0..1);
            };
            for mesh in self.chunks.values().chain(&self.moving) {
                draw(&mut pass, mesh);
            }
            // After everything that can be seen through it.
            pass.set_pipeline(&self.water_pipeline);
            for mesh in self.water.values() {
                draw(&mut pass, mesh);
            }

            if let Some(ghost) = &self.ghost {
                for pipeline in &self.ghost_pipelines {
                    pass.set_pipeline(pipeline);
                    draw(&mut pass, ghost);
                }
            }

            pass.set_pipeline(&self.ui_pipeline);
            pass.set_bind_group(0, &self.texture_bind_group, &[]);
            if let Some(vertices) = &menu_vertices {
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.draw(0..menu.len() as u32, 0..1);
            } else {
                pass.set_vertex_buffer(0, self.hotbar_vertices.slice(..));
                pass.draw(0..hotbar.len() as u32, 0..1);
            }

            // Last, because it changes the scissor rect.
            // Crosshair: a horizontal bar, then the vertical one in two halves so that the
            // middle isn't inverted twice.
            const ARM: u32 = 9;
            let (cx, cy) = (self.config.width / 2, self.config.height / 2);
            if menu.is_empty() && cx > ARM && cy > ARM {
                pass.set_pipeline(&self.crosshair_pipeline);
                for (x, y, w, h) in [
                    (cx - ARM, cy - 1, 2 * ARM, 2),
                    (cx - 1, cy - ARM, 2, ARM - 1),
                    (cx - 1, cy + 1, 2, ARM - 1),
                ] {
                    pass.set_scissor_rect(x, y, w, h);
                    pass.draw(0..3, 0..1);
                }
            }
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
    }
}

fn create_depth_view(device: &wgpu::Device, config: &wgpu::SurfaceConfiguration) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d { width: config.width, height: config.height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .create_view(&Default::default())
}

#[cfg(test)]
mod tests {
    use wgpu::naga;

    #[test]
    fn shaders_are_valid() {
        for (name, source) in [
            ("shader", concat!(include_str!("common.wgsl"), include_str!("shader.wgsl"))),
            ("sky", concat!(include_str!("common.wgsl"), include_str!("sky.wgsl"))),
            ("crosshair", include_str!("crosshair.wgsl")),
            ("ui", include_str!("ui.wgsl")),
        ] {
            let module = naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|error| panic!("{name}: {}", error.emit_to_string(source)));
            naga::valid::Validator::new(Default::default(), Default::default())
                .validate(&module)
                .unwrap_or_else(|error| panic!("{name}: {}", error.emit_to_string(source)));
        }
    }
}
