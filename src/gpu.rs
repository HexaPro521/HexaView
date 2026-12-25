//! Drawing on the graphics card: Vulkan, DirectX 12 or Metal through wgpu, with OpenGL as the
//! last resort. The interface itself is drawn by egui; this adds what egui has no shapes for.
use crate::mesh::{Camera, Mesh};
use eframe::{egui, egui_wgpu::{RenderState, WgpuConfiguration}, wgpu};

/// The usual way to choose by hand: vulkan, dx12, metal, gl, or several with commas.
#[cfg(not(target_arch = "wasm32"))]
const CHOICE: &str = "WGPU_BACKEND";
/// The browser decides: WebGPU, or WebGL 2 where that is missing.
#[cfg(target_arch = "wasm32")]
pub fn options() -> WgpuConfiguration { WgpuConfiguration::default() }
/// Only the best system for this computer. Loading the others as well doubles the start-up time.
#[cfg(not(target_arch = "wasm32"))]
pub fn options() -> WgpuConfiguration {
    let mut o = WgpuConfiguration::default();
    if std::env::var_os(CHOICE).is_none() && let eframe::egui_wgpu::WgpuSetup::CreateNew(s) = &mut o.wgpu_setup {
        s.instance_descriptor.backends = if cfg!(target_os = "macos") { wgpu::Backends::METAL } else { wgpu::Backends::VULKAN };
        // On 32-bit ARM, Vulkan without a graphics chip can crash (Mesa's llvmpipe). OpenGL works there.
        #[cfg(all(target_os = "linux", target_arch = "arm"))]
        {
            s.instance_descriptor.backends = wgpu::Backends::VULKAN | wgpu::Backends::GL;
            s.native_adapter_selector = Some(std::sync::Arc::new(|all, surface| {
                let rank = |a: &wgpu::Adapter| { let i = a.get_info(); match i.backend { wgpu::Backend::Vulkan if i.device_type != wgpu::DeviceType::Cpu => 0, wgpu::Backend::Gl => 1, _ => 2 } };
                all.iter().filter(|a| surface.is_none_or(|s| a.is_surface_supported(s))).min_by_key(|a| rank(a)).cloned().ok_or("no graphics driver found".into())
            }));
        }
    }
    // Debug builds listen to Vulkan's messages, but wgpu ends the program when one is not aligned for Rust.
    if cfg!(all(windows, target_pointer_width = "32")) && let eframe::egui_wgpu::WgpuSetup::CreateNew(s) = &mut o.wgpu_setup { s.instance_descriptor.flags = wgpu::InstanceFlags::empty() }
    o
}
/// After a failed start: starts the program again with everything allowed, and waits for it.
/// Not DirectX 12 in the 32-bit version, where wgpu can not use it.
/// False if that is what just failed.
#[cfg(not(target_arch = "wasm32"))]
pub fn retry() -> bool {
    if std::env::var_os(CHOICE).is_some() { return false }
    let Ok(exe) = std::env::current_exe() else { return false };
    std::process::Command::new(exe).args(std::env::args_os().skip(1)).env(CHOICE, if cfg!(all(windows, target_pointer_width = "32")) { "vulkan,gl" } else { "vulkan,dx12,metal,gl" }).status().is_ok_and(|s| s.success())
}

/// Makes the graphics device available to the views. Call once, when the window is made.
pub fn init(cc: &eframe::CreationContext) { if let Some(s) = &cc.wgpu_render_state { cc.egui_ctx.data_mut(|d| { d.insert_temp(egui::Id::NULL, s.clone()); }) } }
fn state(ctx: &egui::Context) -> Option<RenderState> { ctx.data(|d| d.get_temp(egui::Id::NULL)) }
/// For people, such as "Vulkan · NVIDIA GeForce RTX 4070".
pub fn describe(ctx: &egui::Context) -> String {
    let Some(s) = state(ctx) else { return "unknown".into() };
    let i = s.adapter.get_info();
    let api = match i.backend { wgpu::Backend::Vulkan => "Vulkan", wgpu::Backend::Dx12 => "DirectX 12", wgpu::Backend::Metal => "Metal", wgpu::Backend::Gl => if cfg!(target_arch = "wasm32") { "WebGL" } else { "OpenGL" }, wgpu::Backend::BrowserWebGpu => "WebGPU", _ => "Other" };
    // Browsers often keep the name of the card to themselves.
    if i.name.is_empty() { api.into() } else { format!("{api} · {}", i.name) }
}

const SHADER: &str = "
struct View { mid: vec4f, turn: vec4f, place: vec4f }
@group(0) @binding(0) var<uniform> u: View;
struct Out { @builtin(position) at: vec4f, @location(0) p: vec3f }
@vertex fn vs(@location(0) v: vec3f) -> Out {
    let p = (v - u.mid.xyz) * u.mid.w;
    let x = p.x * u.turn.y + p.y * u.turn.x;
    let y = p.y * u.turn.y - p.x * u.turn.x;
    // Right, up, towards the viewer.
    let q = vec3f(x, p.z * u.turn.w + y * u.turn.z, p.z * u.turn.z - y * u.turn.w);
    var o: Out;
    o.p = q;
    o.at = vec4f((q.x + u.place.x) * u.place.z, (q.y - u.place.y) * u.place.w, 0.5 - q.z * 0.49, 1.0);
    return o;
}
@fragment fn fs(i: Out) -> @location(0) vec4f {
    var n = cross(dpdx(i.p) * 512.0, dpdy(i.p) * 512.0);
    // To length 1 by Newton's method: a software driver for 32-bit ARM gets square roots wrong.
    n = n / max(max(abs(n.x), abs(n.y)), max(abs(n.z), 1e-9));
    let q = dot(n, n);
    var r = 0.75;
    for (var k = 0; k < 4; k++) { r = r * (1.5 - 0.5 * q * r * r); }
    n = n * r;
    if n.z < 0.0 { n = -n; }
    let light = 0.22 + 0.5 * max(dot(n, vec3f(-0.35, 0.55, 0.76)), 0.0) + 0.3 * n.z;
    return vec4f(min(light * vec3f(0.698, 0.804, 0.831), vec3f(1.0)), 1.0);
}";
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
/// Triangles per buffer, below the size every graphics card accepts, and in total.
const PART: usize = 3_000_000;
const MOST: usize = 14_000_000;

/// A 3D model in graphics memory and the picture it is drawn into.
pub struct Model { gpu: RenderState, pipeline: wgpu::RenderPipeline, parts: Vec<(wgpu::Buffer, u32)>, uniform: wgpu::Buffer, bind: wgpu::BindGroup, target: Option<([u32; 2], [wgpu::TextureView; 3])>, pub id: Option<egui::TextureId> }
impl Model {
    /// None if there is no graphics device or the model is too large for it.
    pub fn new(ctx: &egui::Context, m: &Mesh) -> Option<Self> {
        let gpu = state(ctx)?;
        if m.tris.len() > MOST { return None }
        let d = &gpu.device;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("model"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("model"),
            layout: None,
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[Some(wgpu::VertexBufferLayout { array_stride: 12, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3] })] },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::Less), stencil: Default::default(), bias: Default::default() }),
            multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(COLOR.into())] }),
            multiview_mask: None,
            cache: None,
        });
        let buffer = |size, usage| d.create_buffer(&wgpu::BufferDescriptor { label: Some("model"), size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let parts = m.tris.chunks(PART).map(|t| {
            let bytes: &[u8] = bytemuck::cast_slice(t);
            let b = buffer(bytes.len() as u64, wgpu::BufferUsages::VERTEX);
            gpu.queue.write_buffer(&b, 0, bytes);
            (b, t.len() as u32 * 3)
        }).collect();
        let uniform = buffer(48, wgpu::BufferUsages::UNIFORM);
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("model"), layout: &pipeline.get_bind_group_layout(0), entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }] });
        Some(Self { pipeline, parts, uniform, bind, target: None, id: None, gpu })
    }
    pub fn draw(&mut self, m: &Mesh, size: [usize; 2], cam: Camera) -> egui::TextureId {
        let d = &self.gpu.device;
        let most = d.limits().max_texture_dimension_2d;
        let size = size.map(|s| (s as u32).clamp(1, most));
        if self.target.as_ref().is_none_or(|t| t.0 != size) {
            let make = |format, samples, usage| d.create_texture(&wgpu::TextureDescriptor { label: Some("model"), size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: samples, dimension: wgpu::TextureDimension::D2, format, usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage, view_formats: &[] }).create_view(&Default::default());
            let none = wgpu::TextureUsages::empty();
            let views = [make(COLOR, SAMPLES, none), make(DEPTH, SAMPLES, none), make(COLOR, 1, wgpu::TextureUsages::TEXTURE_BINDING)];
            let mut r = self.gpu.renderer.write();
            match self.id { Some(id) => r.update_egui_texture_from_wgpu_texture(d, &views[2], wgpu::FilterMode::Linear, id), None => self.id = Some(r.register_native_texture(d, &views[2], wgpu::FilterMode::Linear)) }
            self.target = Some((size, views));
        }
        let (radius, mid) = m.frame();
        let scale = size[0].min(size[1]) as f32 * 0.47 * cam.zoom;
        let ((sy, cy), (sp, cp)) = (cam.yaw.sin_cos(), cam.pitch.sin_cos());
        let u = [mid[0], mid[1], mid[2], 1.0 / radius, sy, cy, sp, cp, cam.pan[0], cam.pan[1], scale * 2.0 / size[0] as f32, scale * 2.0 / size[1] as f32];
        self.gpu.queue.write_buffer(&self.uniform, 0, bytemuck::cast_slice(&u));
        let [color, depth, out] = &self.target.as_ref().unwrap().1;
        let mut e = d.create_command_encoder(&Default::default());
        {
            let mut p = e.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("model"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: color, depth_slice: None, resolve_target: Some(out), ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Discard } })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }), stencil_ops: None }),
                ..Default::default()
            });
            p.set_pipeline(&self.pipeline);
            p.set_bind_group(0, &self.bind, &[]);
            for (b, n) in &self.parts { p.set_vertex_buffer(0, b.slice(..)); p.draw(0..*n, 0..1) }
        }
        self.gpu.queue.submit([e.finish()]);
        self.id.unwrap()
    }
    /// Waits until the card is done. For measuring.
    pub fn finish(&self) { let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely()); }
}
impl Drop for Model { fn drop(&mut self) { if let Some(id) = &self.id { self.gpu.renderer.write().free_texture(id) } } }

/// The current picture of a video, copied within the graphics card.
#[cfg(target_arch = "wasm32")]
pub struct Film { gpu: RenderState, tex: Option<wgpu::Texture>, pub id: Option<egui::TextureId> }
#[cfg(target_arch = "wasm32")]
impl Film {
    pub fn new(ctx: &egui::Context) -> Option<Self> { Some(Self { gpu: state(ctx)?, tex: None, id: None }) }
    pub fn copy(&mut self, v: &web_sys::HtmlVideoElement) {
        let d = &self.gpu.device;
        let size = wgpu::Extent3d { width: v.video_width(), height: v.video_height(), depth_or_array_layers: 1 };
        if size.width.max(size.height) > d.limits().max_texture_dimension_2d { return }
        if self.tex.as_ref().is_none_or(|t| t.size() != size) {
            let t = d.create_texture(&wgpu::TextureDescriptor { label: Some("video"), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: COLOR, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT, view_formats: &[] });
            let view = t.create_view(&Default::default());
            let mut r = self.gpu.renderer.write();
            match self.id { Some(id) => r.update_egui_texture_from_wgpu_texture(d, &view, wgpu::FilterMode::Linear, id), None => self.id = Some(r.register_native_texture(d, &view, wgpu::FilterMode::Linear)) }
            self.tex = Some(t);
        }
        let to = wgpu::CopyExternalImageDestInfo { texture: self.tex.as_ref().unwrap(), mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All, color_space: wgpu::PredefinedColorSpace::Srgb, premultiplied_alpha: false };
        self.gpu.queue.copy_external_image_to_texture(&wgpu::CopyExternalImageSourceInfo { source: wgpu::ExternalImageSource::HTMLVideoElement(v.clone()), origin: wgpu::Origin2d::ZERO, flip_y: false }, to, size);
    }
}
#[cfg(target_arch = "wasm32")]
impl Drop for Film { fn drop(&mut self) { if let Some(id) = &self.id { self.gpu.renderer.write().free_texture(id) } } }
