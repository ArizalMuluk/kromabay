use std::sync::Arc;

use eframe::egui_wgpu::{CallbackResources, CallbackTrait, RenderState, ScreenDescriptor};
use eframe::wgpu;

use crate::grading::{GradeParams, GradeUniforms};
use crate::media::Frame;

const SHADER_WGSL: &str = include_str!("shader.wgsl");

/// Persistent GPU resources stored inside `egui_wgpu`'s `CallbackResources`.
pub struct GradingRenderResources {
    pub pipeline: wgpu::RenderPipeline,
    pub export_pipeline: wgpu::RenderPipeline,
    pub bind_group_layout: wgpu::BindGroupLayout,
    pub sampler: wgpu::Sampler,
    pub uniform_buffer: wgpu::Buffer,
    pub target_is_srgb: bool,

    uploaded_frame_id: Option<u64>,
    source_texture: Option<wgpu::Texture>,
    source_view: Option<wgpu::TextureView>,
    bind_group: Option<wgpu::BindGroup>,
}

impl GradingRenderResources {
    pub fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kromabay_grading_shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER_WGSL.into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("kromabay_grading_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("kromabay_grading_pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let pipeline = create_grading_pipeline(
            device,
            &pipeline_layout,
            &shader,
            target_format,
            Some(wgpu::BlendState::ALPHA_BLENDING),
            "kromabay_viewport_pipeline",
        );

        let export_pipeline = create_grading_pipeline(
            device,
            &pipeline_layout,
            &shader,
            wgpu::TextureFormat::Rgba8Unorm,
            Some(wgpu::BlendState::REPLACE),
            "kromabay_export_pipeline",
        );

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("kromabay_linear_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kromabay_grade_uniforms"),
            size: std::mem::size_of::<GradeUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            pipeline,
            export_pipeline,
            bind_group_layout,
            sampler,
            uniform_buffer,
            target_is_srgb: target_format.is_srgb(),
            uploaded_frame_id: None,
            source_texture: None,
            source_view: None,
            bind_group: None,
        }
    }

    /// Uploads a frame to a linear `Rgba16Float` GPU texture if its `id` changed.
    pub fn ensure_frame_uploaded(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &Frame,
    ) {
        if self.uploaded_frame_id == Some(frame.id) {
            return;
        }

        let size = wgpu::Extent3d {
            width: frame.width,
            height: frame.height,
            depth_or_array_layers: 1,
        };

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("kromabay_source_frame_tex"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            frame.as_bytes(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(frame.width * 8), // 4 channels * 2 bytes (f16)
                rows_per_image: Some(frame.height),
            },
            size,
        );

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("kromabay_grading_bg"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.uniform_buffer.as_entire_binding(),
                },
            ],
        });

        self.source_texture = Some(texture);
        self.source_view = Some(view);
        self.bind_group = Some(bind_group);
        self.uploaded_frame_id = Some(frame.id);
    }
}

fn create_grading_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    target_format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    label: &str,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: target_format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Paint callback submitted to `egui_wgpu` every frame to render the graded image in the viewport.
pub struct ViewportPaintCallback {
    pub frame: Arc<Frame>,
    pub params: GradeParams,
    pub bypass: bool,
    pub split_enabled: bool,
    pub split_x: f32,
    /// Normalized image rect inside the canvas `[min_x, min_y, max_x, max_y]`.
    pub img_rect: [f32; 4],
}

impl CallbackTrait for ViewportPaintCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(res) = callback_resources.get_mut::<GradingRenderResources>() {
            res.ensure_frame_uploaded(device, queue, &self.frame);
            let uniforms = GradeUniforms::from_params(
                &self.params,
                self.bypass,
                self.split_enabled,
                self.split_x,
                res.target_is_srgb,
                self.img_rect,
            );
            queue.write_buffer(&res.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &CallbackResources,
    ) {
        if let Some(res) = callback_resources.get::<GradingRenderResources>()
            && let Some(bg) = &res.bind_group
        {
            render_pass.set_pipeline(&res.pipeline);
            render_pass.set_bind_group(0, bg, &[]);
            render_pass.draw(0..3, 0..1);
        }
    }
}

/// Initialize the persistent GPU grading pipeline inside `eframe`'s wgpu render state.
pub fn init_gpu_resources(render_state: &RenderState) {
    let resources = GradingRenderResources::new(&render_state.device, render_state.target_format);
    render_state
        .renderer
        .write()
        .callback_resources
        .insert(resources);
}

/// Self-contained, `Send` GPU export job holding cloned lightweight `wgpu` handles
/// so full-resolution offscreen render + readback can run on a background thread
/// without holding `egui_wgpu`'s renderer lock or dropping UI FPS.
pub struct GpuExportJob {
    device: wgpu::Device,
    queue: wgpu::Queue,
    export_pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    source_view: wgpu::TextureView,
    pub width: u32,
    pub height: u32,
}

impl GpuExportJob {
    /// Snapshot GPU handles under a brief lock (< 0.1ms) for background execution.
    pub fn prepare(render_state: &RenderState, frame: &Frame) -> Result<Self, String> {
        let mut renderer = render_state.renderer.write();
        let res = renderer
            .callback_resources
            .get_mut::<GradingRenderResources>()
            .ok_or_else(|| "GPU grading resources belum terinisialisasi".to_string())?;
        res.ensure_frame_uploaded(&render_state.device, &render_state.queue, frame);
        let source_view = res
            .source_view
            .clone()
            .ok_or_else(|| "Source texture belum tersedia di GPU".to_string())?;

        Ok(Self {
            device: render_state.device.clone(),
            queue: render_state.queue.clone(),
            export_pipeline: res.export_pipeline.clone(),
            bind_group_layout: res.bind_group_layout.clone(),
            sampler: res.sampler.clone(),
            source_view,
            width: frame.width,
            height: frame.height,
        })
    }

    /// Execute offscreen GPU grading render and read back tightly-packed RGBA8 pixels.
    pub fn render_rgba8(&self, params: &GradeParams) -> Result<Vec<u8>, String> {
        render_graded_rgba8_from_handles(
            &self.device,
            &self.queue,
            &self.export_pipeline,
            &self.bind_group_layout,
            &self.sampler,
            &self.source_view,
            self.width,
            self.height,
            params,
        )
    }
}

/// Reusable headless GPU grading context for CLI batch processing without opening a window.
pub struct HeadlessGpuGrader {
    device: wgpu::Device,
    queue: wgpu::Queue,
    resources: GradingRenderResources,
    pub adapter_name: String,
}

impl HeadlessGpuGrader {
    pub fn new() -> Result<Self, String> {
        use std::future::Future;
        use std::pin::pin;
        use std::task::{Context, Poll, Waker};

        fn block_on<F: Future>(fut: F) -> F::Output {
            let mut fut = pin!(fut);
            let waker = Waker::noop();
            let mut cx = Context::from_waker(waker);
            loop {
                match fut.as_mut().poll(&mut cx) {
                    Poll::Ready(v) => return v,
                    Poll::Pending => std::thread::yield_now(),
                }
            }
        }

        let instance = wgpu::Instance::default();
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .map_err(|e| format!("Gagal menemukan GPU adapter: {e}"))?;

        let info = adapter.get_info();
        let adapter_name = format!("{:?} ({})", info.backend, info.name);

        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("kromabay_headless_device"),
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .map_err(|e| format!("Gagal membuat wgpu device: {e}"))?;

        let resources = GradingRenderResources::new(&device, wgpu::TextureFormat::Rgba8Unorm);
        Ok(Self {
            device,
            queue,
            resources,
            adapter_name,
        })
    }

    pub fn grade_frame_rgba8(
        &mut self,
        frame: &Frame,
        params: &GradeParams,
    ) -> Result<Vec<u8>, String> {
        render_graded_rgba8_with_resources(
            &self.device,
            &self.queue,
            &mut self.resources,
            frame,
            params,
        )
    }
}

/// Core offscreen GPU grading pass decoupled from `egui_wgpu::RenderState`
/// so headless tests and batch/video exporters can invoke it directly.
pub fn render_graded_rgba8_with_resources(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    res: &mut GradingRenderResources,
    frame: &Frame,
    params: &GradeParams,
) -> Result<Vec<u8>, String> {
    res.ensure_frame_uploaded(device, queue, frame);
    let src_view = res
        .source_view
        .as_ref()
        .ok_or_else(|| "Source texture belum tersedia di GPU".to_string())?;
    render_graded_rgba8_from_handles(
        device,
        queue,
        &res.export_pipeline,
        &res.bind_group_layout,
        &res.sampler,
        src_view,
        frame.width,
        frame.height,
        params,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_graded_rgba8_from_handles(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    export_pipeline: &wgpu::RenderPipeline,
    bind_group_layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    src_view: &wgpu::TextureView,
    width: u32,
    height: u32,
    params: &GradeParams,
) -> Result<Vec<u8>, String> {
    let out_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("kromabay_export_target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let out_view = out_texture.create_view(&wgpu::TextureViewDescriptor::default());

    let export_uniforms = GradeUniforms::from_params(
        params,
        false,
        false,
        0.0,
        false, // Rgba8Unorm expects sRGB values directly
        [0.0, 0.0, 1.0, 1.0],
    );
    let export_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("kromabay_export_uniforms"),
        size: std::mem::size_of::<GradeUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&export_uniform_buf, 0, bytemuck::bytes_of(&export_uniforms));

    let unpadded_bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let staging_size = padded_bytes_per_row as u64 * height as u64;

    let staging_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("kromabay_export_staging"),
        size: staging_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("kromabay_export_encoder"),
    });

    let export_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("kromabay_export_bg"),
        layout: bind_group_layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(src_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: export_uniform_buf.as_entire_binding(),
            },
        ],
    });

    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("kromabay_export_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &out_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        pass.set_pipeline(export_pipeline);
        pass.set_bind_group(0, &export_bg, &[]);
        pass.draw(0..3, 0..1);
    }

    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &out_texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging_buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );

    queue.submit(Some(encoder.finish()));

    let slice = staging_buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });

    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| format!("GPU poll error saat export: {e:?}"))?;

    rx.recv()
        .map_err(|e| format!("Gagal menerima status GPU buffer map: {e}"))?
        .map_err(|e| format!("Gagal mapping GPU staging buffer: {e:?}"))?;

    let mapped = slice
        .get_mapped_range()
        .map_err(|e| format!("Gagal membaca GPU buffer: {e:?}"))?;
    let mut rgba = Vec::with_capacity((unpadded_bytes_per_row * height) as usize);
    for row in 0..height as usize {
        let start = row * padded_bytes_per_row as usize;
        let end = start + unpadded_bytes_per_row as usize;
        rgba.extend_from_slice(&mapped[start..end]);
    }
    drop(mapped);
    staging_buffer.unmap();

    Ok(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grading::{apply_grade_cpu, srgb_to_linear_channel};
    use half::f16;
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    fn block_on_simple<F: Future>(fut: F) -> F::Output {
        let mut fut = pin!(fut);
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        loop {
            match fut.as_mut().poll(&mut cx) {
                Poll::Ready(v) => return v,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[test]
    fn wgsl_gpu_pipeline_matches_cpu_reference() {
        let instance = wgpu::Instance::default();
        let adapter = match block_on_simple(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
            ..Default::default()
        })) {
            Ok(a) => a,
            Err(_) => {
                // Skip gracefully on headless CI machines without any Vulkan/GL/software adapter
                return;
            }
        };

        let (device, queue) =
            block_on_simple(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .expect("failed to request wgpu device");

        let mut resources =
            GradingRenderResources::new(&device, wgpu::TextureFormat::Bgra8Unorm);

        let test_srgb: [[f32; 3]; 4] = [
            [0.10, 0.15, 0.25],
            [0.50, 0.50, 0.50],
            [0.85, 0.42, 0.20],
            [0.22, 0.78, 0.60],
        ];
        let mut linear_rgba_f16 = Vec::with_capacity(16);
        for px in test_srgb {
            linear_rgba_f16.push(f16::from_f32(srgb_to_linear_channel(px[0])));
            linear_rgba_f16.push(f16::from_f32(srgb_to_linear_channel(px[1])));
            linear_rgba_f16.push(f16::from_f32(srgb_to_linear_channel(px[2])));
            linear_rgba_f16.push(f16::from_f32(1.0));
        }

        let frame = Frame {
            id: 999_001,
            width: 2,
            height: 2,
            linear_rgba_f16,
            source_bit_depth: 16,
            source_name: "test_2x2".to_string(),
            source_path: None,
        };

        let wheel_stress = GradeParams {
            lift: crate::grading::ColorWheel {
                x: -0.25,
                y: -0.15,
                luma: -0.10,
            },
            gamma: crate::grading::ColorWheel {
                x: 0.15,
                y: 0.20,
                luma: 0.08,
            },
            gain: crate::grading::ColorWheel {
                x: 0.30,
                y: -0.10,
                luma: 0.12,
            },
            offset: crate::grading::ColorWheel {
                x: -0.12,
                y: 0.18,
                luma: 0.05,
            },
            ..GradeParams::neutral()
        };
        let curve_stress = GradeParams {
            curves: crate::grading::ToneCurves {
                master: crate::grading::CurveChannel::preset_film_matte(),
                red: crate::grading::CurveChannel::from_points(&[[0.0, 0.02], [0.4, 0.52], [1.0, 0.98]]),
                green: crate::grading::CurveChannel::preset_soft_s(),
                blue: crate::grading::CurveChannel::from_points(&[[0.0, 0.06], [0.6, 0.54], [1.0, 0.90]]),
            },
            ..GradeParams::neutral()
        };
        let presets = [
            GradeParams::neutral(),
            GradeParams::built_in_presets()[1].1, // Teal & Orange (Color Wheels)
            GradeParams::built_in_presets()[2].1, // Cinematic Warm
            GradeParams::built_in_presets()[6].1, // Kodak 2383 Matte (Wheels + Curves)
            GradeParams::built_in_presets()[7].1, // High Contrast B&W
            wheel_stress,
            curve_stress,
        ];

        for params in presets {
            let gpu_rgba =
                render_graded_rgba8_with_resources(&device, &queue, &mut resources, &frame, &params)
                    .expect("GPU export pass failed");
            assert_eq!(gpu_rgba.len(), 16);

            for (idx, px_srgb) in test_srgb.iter().enumerate() {
                let lin = [
                    f16::from_f32(srgb_to_linear_channel(px_srgb[0])).to_f32(),
                    f16::from_f32(srgb_to_linear_channel(px_srgb[1])).to_f32(),
                    f16::from_f32(srgb_to_linear_channel(px_srgb[2])).to_f32(),
                ];
                let expected = apply_grade_cpu(lin, &params);
                for ch in 0..3 {
                    let exp_u8 = (expected[ch] * 255.0).round() as i32;
                    let got_u8 = gpu_rgba[idx * 4 + ch] as i32;
                    assert!(
                        (exp_u8 - got_u8).abs() <= 2,
                        "GPU/CPU mismatch at px {idx} ch {ch}: expected {exp_u8}, got {got_u8} (params: {params:?})"
                    );
                }
                assert_eq!(gpu_rgba[idx * 4 + 3], 255);
            }
        }
    }
}
