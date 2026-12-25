//! De tekenmotor: alles wordt platte vierhoeken op de GPU. Schermen tekenen op een vel van 720 hoog
//! (net als het origineel) en `Canvas` rekent dat om naar echte pixels.

use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::rc::Rc;

use crate::text::{Fonts, W};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Vtx {
    pos: [f32; 3],
    uv: [f32; 2],
    world: [f32; 2],
    local: [f32; 2],
    half: [f32; 2],
    color: [f32; 4],
    clip: [f32; 4],
    feather: [f32; 4],
    prm: [f32; 4],
}

pub type Rgba = [f32; 4];
pub const fn hex(v: u32) -> Rgba {
    [((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, 1.0]
}
pub fn al(c: Rgba, a: f32) -> Rgba {
    [c[0], c[1], c[2], c[3] * a]
}
pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
pub const WHITE: Rgba = [1.0, 1.0, 1.0, 1.0];

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub const fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}
impl R {
    pub fn grow(self, d: f32) -> R {
        r(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pipe {
    Quad(usize),
    Video,
    Bg,
}

struct Batch {
    pipe: Pipe,
    start: u32,
    end: u32,
}

/// Verplaatsing, vergroting, doorzichtigheid en uitsnede die voor alles daarbinnen gelden.
#[derive(Clone, Copy)]
pub struct Xf {
    pub s: f32,
    pub tx: f32,
    pub ty: f32,
    pub alpha: f32,
    pub clip: [f32; 4],
    pub feather: [f32; 4],
    /// Draaien om een verticale as op x = .0 met hoek .1 (3D, met perspectief).
    pub turn: Option<(f32, f32)>,
}

struct Tex {
    bind: wgpu::BindGroup,
    tex: wgpu::Texture,
}

pub struct Gfx {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub format: wgpu::TextureFormat,
    quad: wgpu::RenderPipeline,
    video: wgpu::RenderPipeline,
    bg: wgpu::RenderPipeline,
    tl: wgpu::BindGroupLayout,
    vl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    textures: Vec<Option<Tex>>,
    free: Vec<usize>,
    video_tex: Option<(Vec<wgpu::Texture>, wgpu::BindGroup, (u32, u32, i32))>,
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    cap: usize,
}

const ATLAS: u32 = 2048;
const T_ATLAS: usize = 0;
const T_LIGHT: usize = 1;

pub struct Canvas {
    pub w: f32,
    /// Echte pixels per eenheid.
    pub px: f32,
    pub time: f32,
    verts: Vec<Vtx>,
    batches: Vec<Batch>,
    pub xf: Xf,
    stack: Vec<Xf>,
    pub fonts: Fonts,
    glyphs: HashMap<(usize, u16, u16), Option<Glyph>>,
    icons: HashMap<(&'static str, u16), Glyph>,
    pen: (u32, u32, u32),
    uploads: Vec<(u32, u32, u32, u32, Vec<u8>)>,
    full: bool,
}

#[derive(Clone, Copy)]
struct Glyph {
    uv: [f32; 4],
    left: f32,
    top: f32,
    w: f32,
    h: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    L,
    C,
    R,
}

impl Gfx {
    pub fn instance() -> wgpu::Instance {
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle())
    }

    pub fn new(instance: &wgpu::Instance, surface: Option<&wgpu::Surface>) -> Gfx {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { compatible_surface: surface, ..Default::default() })).expect("geen grafische kaart");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { memory_hints: wgpu::MemoryHints::MemoryUsage, ..Default::default() })).expect("grafische kaart weigert");
        // Zonder sRGB-omrekening mengen, zoals het origineel dat ook deed.
        let format = surface
            .and_then(|s| s.get_capabilities(&adapter).formats.into_iter().find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm)))
            .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);
        let tex_entry = |b: u32| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let smp = |b: u32| wgpu::BindGroupLayoutEntry { binding: b, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None };
        let tl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[tex_entry(0), smp(1)] });
        let vl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[tex_entry(0), smp(1), tex_entry(2), tex_entry(3)] });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()) });
        let make = |layout: &wgpu::BindGroupLayout, entry: &str| {
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(layout)], immediate_size: 0 });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vtx>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x2, 3 => Float32x2, 4 => Float32x2, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4],
                    })],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let quad = make(&tl, "fs_quad");
        let bg = make(&tl, "fs_bg");
        let video = make(&vl, "fs_video");
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let vbuf = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 64, usage: wgpu::BufferUsages::VERTEX, mapped_at_creation: false });
        let ibuf = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 64, usage: wgpu::BufferUsages::INDEX, mapped_at_creation: false });
        let mut g = Gfx {  adapter, device, queue, format, quad, video, bg, tl, vl, sampler, textures: vec![], free: vec![], video_tex: None, vbuf, ibuf, cap: 0 };
        g.make_tex(ATLAS, ATLAS, wgpu::TextureFormat::R8Unorm, None);
        let light = crate::licht::light();
        g.make_tex(96, 54, wgpu::TextureFormat::Rgba8Unorm, Some(&light));
        g
    }

    fn write(&self, t: &wgpu::Texture, x: u32, y: u32, w: u32, h: u32, stride: u32, data: &[u8]) {
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: t, mip_level: 0, origin: wgpu::Origin3d { x, y, z: 0 }, aspect: wgpu::TextureAspect::All },
            data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: None },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }

    fn raw_tex(&self, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    }

    fn make_tex(&mut self, w: u32, h: u32, format: wgpu::TextureFormat, data: Option<&[u8]>) -> usize {
        let tex = self.raw_tex(w, h, format);
        if let Some(d) = data {
            self.write(&tex, 0, 0, w, h, w * 4, d);
        }
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.tl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&tex.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        let t = Some(Tex { bind, tex });
        match self.free.pop() {
            Some(i) => {
                self.textures[i] = t;
                i
            }
            None => {
                self.textures.push(t);
                self.textures.len() - 1
            }
        }
    }

    pub fn add_image(&mut self, w: u32, h: u32, rgba: &[u8]) -> usize {
        self.make_tex(w, h, wgpu::TextureFormat::Rgba8Unorm, Some(rgba))
    }

    pub fn drop_image(&mut self, id: usize) {
        if id > T_LIGHT && self.textures[id].take().is_some() {
            self.free.push(id);
        }
    }

    /// Nieuw videobeeld klaarzetten (I420 of NV12).
    pub fn set_video(&mut self, f: &crate::av::Frame) {
        use wgpu::TextureFormat::{R8Unorm, Rg8Unorm};
        let key = (f.w, f.h, f.format);
        if self.video_tex.as_ref().map(|v| v.2) != Some(key) {
            let (cw, ch) = (f.w.div_ceil(2), f.h.div_ceil(2));
            let list = if f.format == 1 { vec![self.raw_tex(f.w, f.h, R8Unorm), self.raw_tex(cw, ch, Rg8Unorm)] } else { vec![self.raw_tex(f.w, f.h, R8Unorm), self.raw_tex(cw, ch, R8Unorm), self.raw_tex(cw, ch, R8Unorm)] };
            let views: Vec<_> = list.iter().map(|t| t.create_view(&Default::default())).collect();
            let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.vl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&views[0]) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&views[1]) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(views.last().unwrap()) },
                ],
            });
            self.video_tex = Some((list, bind, key));
        }
        let list = &self.video_tex.as_ref().unwrap().0;
        for (i, t) in list.iter().enumerate() {
            let (w, h) = if i == 0 { (f.w, f.h) } else { (f.w.div_ceil(2), f.h.div_ceil(2)) };
            self.write(t, 0, 0, w, h, f.stride[i], &f.planes[i]);
        }
    }

    pub fn drop_video(&mut self) {
        self.video_tex = None;
    }

    pub fn render(&mut self, c: &mut Canvas, view: &wgpu::TextureView) {
        for (x, y, w, h, d) in c.uploads.drain(..) {
            self.write(&self.textures[T_ATLAS].as_ref().unwrap().tex, x, y, w, h, w, &d);
        }
        let quads = c.verts.len() / 4;
        if quads > self.cap {
            self.cap = quads.next_power_of_two().max(1024);
            self.vbuf = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (self.cap * 4 * std::mem::size_of::<Vtx>()) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            let idx: Vec<u32> = (0..self.cap as u32).flat_map(|q| [q * 4, q * 4 + 1, q * 4 + 2, q * 4 + 2, q * 4 + 1, q * 4 + 3]).collect();
            self.ibuf = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (idx.len() * 4) as u64, usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            self.queue.write_buffer(&self.ibuf, 0, bytemuck::cast_slice(&idx));
        }
        if quads > 0 {
            self.queue.write_buffer(&self.vbuf, 0, bytemuck::cast_slice(&c.verts));
        }
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            if quads > 0 {
                p.set_vertex_buffer(0, self.vbuf.slice(..));
                p.set_index_buffer(self.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                for b in &c.batches {
                    let bind = match b.pipe {
                        Pipe::Quad(t) => {
                            p.set_pipeline(&self.quad);
                            self.textures.get(t).and_then(|t| t.as_ref()).map(|t| &t.bind)
                        }
                        Pipe::Bg => {
                            p.set_pipeline(&self.bg);
                            self.textures[T_LIGHT].as_ref().map(|t| &t.bind)
                        }
                        Pipe::Video => {
                            p.set_pipeline(&self.video);
                            self.video_tex.as_ref().map(|v| &v.1)
                        }
                    };
                    let Some(bind) = bind else { continue };
                    p.set_bind_group(0, bind, &[]);
                    p.draw_indexed(b.start * 6..b.end * 6, 0, 0..1);
                }
            }
        }
        self.queue.submit([enc.finish()]);
    }

    /// Eén beeld naar een PNG (voor het vergelijken met de opname).
    pub fn shot(&mut self, c: &mut Canvas, w: u32, h: u32, path: &str) {
        let t = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        self.render(c, &t.create_view(&Default::default()));
        let row = (w * 4).div_ceil(256) * 256;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            t.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        let Ok(d) = buf.slice(..).get_mapped_range() else { return };
        let swap = self.format == wgpu::TextureFormat::Bgra8Unorm;
        let mut out = Vec::with_capacity((w * h * 3) as usize);
        for y in 0..h {
            for x in 0..w {
                let i = (y * row + x * 4) as usize;
                let p = [d[i], d[i + 1], d[i + 2]];
                out.extend(if swap { [p[2], p[1], p[0]] } else { p });
            }
        }
        let _ = image::save_buffer(path, &out, w, h, image::ExtendedColorType::Rgb8);
    }
}

impl Canvas {
    pub fn new() -> Canvas {
        let xf = Xf { s: 1.0, tx: 0.0, ty: 0.0, alpha: 1.0, clip: [-1e6, -1e6, 1e6, 1e6], feather: [0.0; 4], turn: None };
        Canvas { w: 1280.0, px: 1.0, time: 0.0, verts: vec![], batches: vec![], xf, stack: vec![], fonts: Fonts::load(), glyphs: HashMap::new(), icons: HashMap::new(), pen: (0, 0, 0), uploads: vec![], full: false }
    }

    pub fn begin(&mut self, w: u32, h: u32, time: f32) {
        self.px = h as f32 / 720.0;
        self.w = w as f32 / self.px;
        self.time = time;
        self.verts.clear();
        self.batches.clear();
        self.stack.clear();
        self.xf = Xf { s: 1.0, tx: 0.0, ty: 0.0, alpha: 1.0, clip: [-1e6, -1e6, 1e6, 1e6], feather: [0.0; 4], turn: None };
        if self.full {
            // Letterblad vol: opnieuw beginnen.
            self.glyphs.clear();
            self.icons.clear();
            self.pen = (0, 0, 0);
            self.full = false;
        }
    }

    // ---- toestand ----
    pub fn push(&mut self) {
        self.stack.push(self.xf);
    }
    pub fn pop(&mut self) {
        if let Some(x) = self.stack.pop() {
            self.xf = x;
        }
    }
    pub fn alpha(&mut self, a: f32) {
        self.xf.alpha *= a.clamp(0.0, 1.0);
    }
    pub fn shift(&mut self, x: f32, y: f32) {
        self.xf.tx += x * self.xf.s;
        self.xf.ty += y * self.xf.s;
    }
    /// Vergroten rond een vast punt.
    pub fn zoom(&mut self, s: f32, cx: f32, cy: f32) {
        self.shift(cx * (1.0 - s), cy * (1.0 - s));
        self.xf.s *= s;
    }
    /// Uitsnede met zachte randen (links, boven, rechts, onder).
    pub fn clip(&mut self, q: R, f: [f32; 4]) {
        let (a, b) = (self.pt(q.x, q.y), self.pt(q.x + q.w, q.y + q.h));
        let old = self.xf.clip;
        let n = [a.0, a.1, b.0, b.1];
        for i in 0..4 {
            let tighter = if i < 2 { n[i] > old[i] } else { n[i] < old[i] };
            if tighter {
                self.xf.clip[i] = n[i];
                self.xf.feather[i] = f[i] * self.xf.s;
            }
        }
    }
    pub fn pt(&self, x: f32, y: f32) -> (f32, f32) {
        (x * self.xf.s + self.xf.tx, y * self.xf.s + self.xf.ty)
    }
    /// Waar een rechthoek echt op het scherm komt (voor de muis), binnen de uitsnede.
    pub fn on_screen(&self, q: R) -> R {
        let (a, b) = (self.pt(q.x, q.y), self.pt(q.x + q.w, q.y + q.h));
        let c = self.xf.clip;
        let (x0, y0, x1, y1) = (a.0.max(c[0]), a.1.max(c[1]), b.0.min(c[2]), b.1.min(c[3]));
        r(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
    }

    // ---- vierhoeken ----
    fn quad(&mut self, pipe: Option<Pipe>, q: R, pad: f32, uv: [f32; 4], col: [Rgba; 4], prm: [f32; 4]) {
        let xf = self.xf;
        if xf.alpha <= 0.002 {
            return;
        }
        let g = q.grow(pad);
        let (a, b) = (self.pt(g.x, g.y), self.pt(g.x + g.w, g.y + g.h));
        if xf.turn.is_none() && (b.0 < 0.0 || a.0 > self.w || b.1 < 0.0 || a.1 > 720.0 || b.0 < xf.clip[0] || a.0 > xf.clip[2] || b.1 < xf.clip[1] || a.1 > xf.clip[3]) {
            return;
        }
        let n = (self.verts.len() / 4) as u32;
        match (pipe, self.batches.last_mut()) {
            (None, Some(l)) if matches!(l.pipe, Pipe::Quad(_)) => l.end = n + 1,
            (Some(p), Some(l)) if l.pipe == p => l.end = n + 1,
            (p, _) => self.batches.push(Batch { pipe: p.unwrap_or(Pipe::Quad(T_ATLAS)), start: n, end: n + 1 }),
        }
        let half = [q.w * xf.s / 2.0, q.h * xf.s / 2.0];
        for i in 0..4 {
            let (fx, fy) = ((i & 1) as f32, (i >> 1) as f32);
            let (x, y) = (if i & 1 == 0 { a.0 } else { b.0 }, if i >> 1 == 0 { a.1 } else { b.1 });
            let (mut sx, mut sy, mut w) = (x, y, 1.0);
            if let Some((axis, ang)) = xf.turn {
                let d = x - axis;
                w = 1.0 + d * ang.sin() / 1100.0;
                sx = axis + d * ang.cos() / w;
                sy = 360.0 + (y - 360.0) / w;
                sx = sx * w;
                sy = sy * w;
            }
            let c = col[i];
            self.verts.push(Vtx {
                pos: [sx / self.w * 2.0 - w, w - sy / 720.0 * 2.0, w],
                uv: [uv[0] + (uv[2] - uv[0]) * fx, uv[1] + (uv[3] - uv[1]) * fy],
                world: [x, y],
                local: [(fx - 0.5) * (half[0] + pad * xf.s) * 2.0, (fy - 0.5) * (half[1] + pad * xf.s) * 2.0],
                half,
                color: [c[0], c[1], c[2], c[3] * xf.alpha],
                clip: xf.clip,
                feather: xf.feather,
                prm: [prm[0], prm[1] * xf.s, prm[2] * xf.s, prm[3]],
            });
        }
    }

    pub fn rect(&mut self, q: R, radius: f32, c: Rgba) {
        self.quad(None, q, 1.0 / self.px, [0.0; 4], [c; 4], [0.0, radius, 0.0, 0.0]);
    }
    pub fn grad_v(&mut self, q: R, radius: f32, top: Rgba, bottom: Rgba) {
        self.quad(None, q, 0.5 / self.px, [0.0; 4], [top, top, bottom, bottom], [0.0, radius, 0.0, 0.0]);
    }
    /// Kleur per hoek: linksboven, rechtsboven, linksonder, rechtsonder.
    pub fn grad4(&mut self, q: R, radius: f32, c: [Rgba; 4]) {
        self.quad(None, q, 0.5 / self.px, [0.0; 4], c, [0.0, radius, 0.0, 0.0]);
    }
    pub fn stroke(&mut self, q: R, radius: f32, width: f32, top: Rgba, bottom: Rgba) {
        self.quad(None, q, 1.0, [0.0; 4], [top, top, bottom, bottom], [4.0, radius, width, 0.0]);
    }
    /// Zachte schaduw of gloed rond een rechthoek.
    pub fn glow(&mut self, q: R, radius: f32, blur: f32, c: Rgba) {
        self.quad(None, q, blur, [0.0; 4], [c; 4], [3.0, radius, blur, 0.0]);
    }
    pub fn image(&mut self, id: usize, q: R, radius: f32, c: Rgba) {
        self.quad(Some(Pipe::Quad(id)), q, 0.0, [0.0, 0.0, 1.0, 1.0], [c; 4], [1.0, radius, 0.0, 0.0]);
    }
    /// Plaatje dat de rechthoek vult (bijgesneden); `gray` 0..1.
    pub fn cover(&mut self, id: usize, size: (u32, u32), q: R, radius: f32, c: Rgba, gray: f32) {
        let (a, b) = (size.0 as f32 / size.1.max(1) as f32, q.w / q.h);
        let (mut u, mut v) = (0.0, 0.0);
        if a > b {
            u = (1.0 - b / a) / 2.0;
        } else {
            v = (1.0 - a / b) / 2.0;
        }
        self.quad(Some(Pipe::Quad(id)), q, 0.0, [u, v, 1.0 - u, 1.0 - v], [c; 4], [if gray > 0.0 { 5.0 } else { 1.0 }, radius, 0.0, gray]);
    }
    pub fn image_uv(&mut self, id: usize, q: R, uv: [f32; 4], c: Rgba) {
        self.quad(Some(Pipe::Quad(id)), q, 0.0, uv, [c; 4], [1.0, 0.0, 0.0, 0.0]);
    }
    pub fn background(&mut self, dim: f32) {
        let q = r(0.0, 0.0, self.w, 720.0);
        let t = self.time;
        self.quad(Some(Pipe::Bg), q, 0.0, [0.0, 0.0, 1.0, 1.0], [[dim, 0.0, 0.0, 1.0]; 4], [0.0, 0.0, 0.0, t]);
    }
    pub fn video(&mut self, q: R, rot: i32, format: i32, matrix: i32, full: bool, c: Rgba) {
        self.quad(Some(Pipe::Video), q, 0.0, [0.0, 0.0, 1.0, 1.0], [c; 4], [format as f32 + if full { 2.0 } else { 0.0 }, 0.0, 0.0, matrix as f32]);
        // Gedraaide telefoonvideo's: hoeken van het beeld doorschuiven.
        let n = self.verts.len();
        if rot != 0 && n >= 4 {
            let c = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
            let map: [usize; 4] = match rot {
                90 => [2, 0, 3, 1],
                180 => [3, 2, 1, 0],
                _ => [1, 3, 0, 2],
            };
            for i in 0..4 {
                self.verts[n - 4 + i].uv = c[map[i]];
            }
        }
    }

    // ---- letters ----
    fn room(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        let (mut x, mut y, mut row) = self.pen;
        if x + w + 1 > ATLAS {
            x = 0;
            y += row + 1;
            row = 0;
        }
        if y + h + 1 > ATLAS {
            self.full = true;
            return None;
        }
        self.pen = (x + w + 1, y, row.max(h));
        Some((x, y))
    }

    fn put(&mut self, w: u32, h: u32, left: f32, top: f32, data: Vec<u8>) -> Option<Glyph> {
        let (x, y) = self.room(w, h)?;
        self.uploads.push((x, y, w, h, data));
        let a = ATLAS as f32;
        Some(Glyph { uv: [x as f32 / a, y as f32 / a, (x + w) as f32 / a, (y + h) as f32 / a], left, top, w: w as f32, h: h as f32 })
    }

    pub fn width(&mut self, s: &str, size: f32, w: W) -> f32 {
        self.fonts.shape(s, w).1 * size
    }

    /// Tekst; `y` is het midden van de hoofdletters. Geeft de breedte terug.
    pub fn text(&mut self, s: &str, x: f32, y: f32, size: f32, w: W, c: Rgba, a: Align) -> f32 {
        let (run, adv): (Rc<Vec<_>>, f32) = self.fonts.shape(s, w);
        let width = adv * size;
        if c[3] * self.xf.alpha <= 0.003 || s.is_empty() {
            return width;
        }
        let x0 = match a {
            Align::L => x,
            Align::C => x - width / 2.0,
            Align::R => x - width,
        };
        let real = size * self.xf.s * self.px;
        let ppem = real.round().clamp(4.0, 400.0);
        let k = real / ppem / (self.xf.s * self.px); // rasterpixels naar eenheden
        let still = (real - ppem).abs() < 0.02 || self.xf.turn.is_none();
        let mut base = y + size * 0.35;
        if still {
            // Op hele pixels zetten, dat houdt letters scherp.
            let p = (base * self.xf.s + self.xf.ty) * self.px;
            base = (p.round() / self.px - self.xf.ty) / self.xf.s;
        }
        for g in run.iter() {
            let key = (g.font, g.id, ppem as u16);
            let gl = match self.glyphs.get(&key) {
                Some(g) => *g,
                None => {
                    let img = self.fonts.raster(g.font, g.id, ppem);
                    let made = match img {
                        Some(i) if i.placement.width > 0 && i.placement.height > 0 => {
                            let p = i.placement;
                            let m = self.put(p.width, p.height, p.left as f32, p.top as f32, i.data);
                            if m.is_none() {
                                continue;
                            }
                            m
                        }
                        _ => None,
                    };
                    self.glyphs.insert(key, made);
                    made
                }
            };
            if let Some(gl) = gl {
                let q = r(x0 + g.x * size + gl.left * k, base - gl.top * k - g.y * size, gl.w * k, gl.h * k);
                self.quad(Some(Pipe::Quad(T_ATLAS)), q, 0.0, gl.uv, [c; 4], [2.0, 0.0, 0.0, 0.0]);
            }
        }
        width
    }

    /// Tekst die rechts uitvloeit als hij niet past.
    pub fn text_fit(&mut self, s: &str, x: f32, y: f32, max: f32, size: f32, w: W, c: Rgba) -> f32 {
        let width = self.width(s, size, w);
        if width <= max {
            return self.text(s, x, y, size, w, c, Align::L);
        }
        self.push();
        self.clip(r(x - 4.0, y - size, max + 4.0, size * 2.0), [0.0, 0.0, size * 1.4, 0.0]);
        self.text(s, x, y, size, w, c, Align::L);
        self.pop();
        max
    }

    /// Lopende tekst in een gekozen knop, zoals "Lijst met nummers weergeven".
    pub fn text_run(&mut self, s: &str, x: f32, y: f32, max: f32, size: f32, w: W, c: Rgba, since: f32) {
        let width = self.width(s, size, w);
        if width <= max {
            self.text(s, x, y, size, w, c, Align::L);
            return;
        }
        let over = width - max + 6.0;
        let (wait, run) = (1.2, over / 45.0);
        let t = since % (wait + run + 1.2 + 0.4);
        let (off, a) = if t < wait {
            (0.0, (t / 0.25).min(1.0))
        } else if t < wait + run {
            ((t - wait) * 45.0, 1.0)
        } else if t < wait + run + 1.2 {
            (over, 1.0)
        } else {
            (over, 1.0 - (t - wait - run - 1.2) / 0.4)
        };
        self.push();
        self.clip(r(x - 6.0, y - size, max + 10.0, size * 2.0), [if off > 0.0 { size * 0.6 } else { 0.0 }, 0.0, size * 0.6, 0.0]);
        self.text(s, x - off, y, size, w, al(c, a), Align::L);
        self.pop();
    }

    pub fn wrap(&mut self, s: &str, size: f32, w: W, max: f32) -> Vec<String> {
        let mut out = vec![];
        for para in s.split('\n') {
            let mut line = String::new();
            for word in para.split_whitespace() {
                let probe = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
                if self.width(&probe, size, w) <= max {
                    line = probe;
                    continue;
                }
                if !line.is_empty() {
                    out.push(std::mem::take(&mut line));
                }
                // Te lang woord: afbreken, zoals het origineel doet.
                let mut part = String::new();
                for ch in word.chars() {
                    part.push(ch);
                    if self.width(&part, size, w) > max {
                        part.pop();
                        out.push(std::mem::take(&mut part));
                        part.push(ch);
                    }
                }
                line = part;
            }
            out.push(line);
        }
        out
    }

    pub fn para(&mut self, s: &str, x: f32, y: f32, max: f32, size: f32, lh: f32, w: W, c: Rgba, lines: usize) -> usize {
        let l = self.wrap(s, size, w, max);
        let n = l.len().min(lines);
        for (i, t) in l.iter().take(n).enumerate() {
            let last = i + 1 == n && l.len() > n;
            let t = if last { format!("{}…", t.trim_end_matches(['.', ',', ' '])) } else { t.clone() };
            self.text(&t, x, y + i as f32 * lh, size, w, c, Align::L);
        }
        n
    }

    /// Pictogram (vectorpad op een veld van 24×24), midden op (x, y).
    pub fn icon(&mut self, name: &'static str, x: f32, y: f32, size: f32, c: Rgba) {
        let ppem = (size * self.xf.s * self.px).round().clamp(4.0, 600.0) as u16;
        let g = match self.icons.get(&(name, ppem)) {
            Some(g) => *g,
            None => {
                let d = crate::icons::raster(name, ppem as u32);
                let Some(g) = self.put(ppem as u32, ppem as u32, 0.0, 0.0, d) else { return };
                self.icons.insert((name, ppem), g);
                g
            }
        };
        self.quad(Some(Pipe::Quad(T_ATLAS)), r(x - size / 2.0, y - size / 2.0, size, size), 0.0, g.uv, [c; 4], [2.0, 0.0, 0.0, 0.0]);
    }
}
