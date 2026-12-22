//! Truss patch: rounds the window's corners by fading out what's drawn there, as the last step
//! of each frame. Windows rounds them itself; on Linux it's up to the program.

use std::sync::atomic::{AtomicU32, Ordering};

/// The corners' radius in logical pixels; 0 leaves them square.
static RADIUS: AtomicU32 = AtomicU32::new(0);

/// Sets the corners' radius in logical pixels, from the next frame (0: square).
pub fn set_radius(radius: u32) {
    RADIUS.store(radius, Ordering::Relaxed);
}

const SHADER: &str = "
struct Window { size: vec2<f32>, radius: f32, unused: f32 }
@group(0) @binding(0) var<uniform> window: Window;

// A square in each corner, two triangles each.
@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    var square = array<vec2<f32>, 6>(
        vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0),
    );
    let inward = square[i % 6u] * window.radius;
    let corner = i / 6u;
    let far = vec2(f32(corner & 1u), f32(corner >> 1u));
    let at = mix(inward, window.size - inward, far) / window.size;
    return vec4(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0);
}

// How much of the pixel is inside the curve; the blend multiplies what's there by it.
@fragment
fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let r = vec2(window.radius);
    let centre = clamp(at.xy, r, window.size - r);
    return vec4(clamp(window.radius + 0.5 - distance(at.xy, centre), 0.0, 1.0));
}
";

#[derive(Debug)]
pub(super) struct Corners {
    pipeline: wgpu::RenderPipeline,
    window: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

impl Corners {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("window corners"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let multiply = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::SrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("window corners"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState { color: multiply, alpha: multiply }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let window = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("window corners"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("window corners"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: window.as_entire_binding() }],
        });
        Self { pipeline, window, bind_group }
    }

    /// Rounds the corners of a finished frame. `scale`: physical pixels to a logical one.
    pub(super) fn draw(&self, device: &wgpu::Device, queue: &wgpu::Queue, frame: &wgpu::Texture, scale: f32) {
        let radius = RADIUS.load(Ordering::Relaxed) as f32 * scale;
        if radius <= 0.0 {
            return;
        }
        let values = [frame.width() as f32, frame.height() as f32, radius, 0.0];
        queue.write_buffer(&self.window, 0, bytemuck::cast_slice(&values));
        let view = frame.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("window corners"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..24, 0..1);
        }
        let _ = queue.submit([encoder.finish()]);
    }
}
