//! 用 GPU（wgpu：Mac 是 Metal，Windows 是 DirectX 12）畫光球，視窗背景透明。
//! 做法跟網頁的 canvas 一模一樣：一張 8 位元、預乘透明度的畫布，每格先淡掉一點（destination-out，拖尾），
//! 再把光暈、粒子、漣漪用 lighter（相加）疊上去，最後原樣貼到視窗。
//! 顏色一律預乘透明度：Mac 的 CAMetalLayer、Windows 的 DirectComposition 都是照預乘來合成。
//! 開不起來就回 None，改用 CPU 畫。

use crate::orb::Prim;
use std::sync::Arc;
use winit::window::Window;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Inst {
    a: [f32; 4],      // cx, cy, r, 種類（0 實心圓、1 漸層圓、2 圓環）
    b: [f32; 4],      // 環寬, 段數
    offs: [f32; 4],   // 漸層各段位置
    c: [[f32; 4]; 4], // 各段顏色（0～1，沒預乘）和透明度
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uni {
    size: [f32; 2],
    dpr: f32,
    keep: f32,
}

const SHADER: &str = r#"
struct U { size: vec2<f32>, dpr: f32, keep: f32 };
@group(0) @binding(0) var<uniform> u: U;

struct VOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) p: vec2<f32>,
  @location(1) @interpolate(flat) a: vec4<f32>,
  @location(2) @interpolate(flat) b: vec4<f32>,
  @location(3) @interpolate(flat) offs: vec4<f32>,
  @location(4) @interpolate(flat) c0: vec4<f32>,
  @location(5) @interpolate(flat) c1: vec4<f32>,
  @location(6) @interpolate(flat) c2: vec4<f32>,
  @location(7) @interpolate(flat) c3: vec4<f32>,
};

fn corner(i: u32) -> vec2<f32> {
  var q = array<vec2<f32>, 6>(vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
  return q[i];
}

@vertex
fn vs_prim(@builtin(vertex_index) vi: u32, @location(0) a: vec4<f32>, @location(1) b: vec4<f32>, @location(2) offs: vec4<f32>,
           @location(3) c0: vec4<f32>, @location(4) c1: vec4<f32>, @location(5) c2: vec4<f32>, @location(6) c3: vec4<f32>) -> VOut {
  var o: VOut;
  let center = a.xy * u.dpr;
  let half = max(a.z * u.dpr, 1.0) + b.x * u.dpr + 2.0;
  let p = center + corner(vi) * half;
  o.pos = vec4<f32>(p.x / u.size.x * 2.0 - 1.0, 1.0 - p.y / u.size.y * 2.0, 0.0, 1.0);
  o.p = p; o.a = a; o.b = b; o.offs = offs; o.c0 = c0; o.c1 = c1; o.c2 = c2; o.c3 = c3;
  return o;
}

fn pre(c: vec4<f32>) -> vec4<f32> { return vec4<f32>(c.rgb * c.a, c.a); }
fn stop_col(i: i32, v: VOut) -> vec4<f32> {
  if (i == 0) { return v.c0; } if (i == 1) { return v.c1; } if (i == 2) { return v.c2; } return v.c3;
}
fn stop_off(i: i32, v: VOut) -> f32 {
  if (i == 0) { return v.offs.x; } if (i == 1) { return v.offs.y; } if (i == 2) { return v.offs.z; } return v.offs.w;
}

// 輸出都是預乘透明度，用相加疊上去（canvas 的 lighter）
@fragment
fn fs_prim(v: VOut) -> @location(0) vec4<f32> {
  let center = v.a.xy * u.dpr;
  let d = distance(v.p, center);
  let r = v.a.z * u.dpr;
  let kind = i32(v.a.w + 0.5);
  if (kind == 1) {
    // 放射狀漸層
    let f = d / max(r, 1e-4);
    if (f >= 1.0) { discard; }
    let n = i32(v.b.y + 0.5);
    var k = n - 1;
    for (var i = 1; i < n; i++) { if (stop_off(i, v) >= f) { k = i; break; } }
    let o0 = stop_off(k - 1, v); let o1 = stop_off(k, v);
    let t = clamp((f - o0) / max(o1 - o0, 1e-6), 0.0, 1.0);
    return mix(pre(stop_col(k - 1, v)), pre(stop_col(k, v)), t);
  }
  if (kind == 2) {
    let hw = v.b.x * u.dpr * 0.5;
    let cov = clamp(hw + 0.5 - abs(d - r), 0.0, 1.0);
    return pre(v.c0) * cov;
  }
  // 實心圓：反鋸齒覆蓋率；比一個像素小的圓，亮度照面積縮小（跟 canvas 一樣）
  var rr = r; var gain = 1.0;
  if (r < 1.0) { rr = 1.0; gain = r * r; }
  let cov = clamp(rr + 0.5 - d, 0.0, 1.0) * gain;
  return pre(v.c0) * cov;
}

struct FOut { @builtin(position) pos: vec4<f32> };

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> FOut {
  var p = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
  var o: FOut;
  o.pos = vec4<f32>(p[vi], 0.0, 1.0);
  return o;
}

// 拖尾：上一格乘上 keep（canvas 的 destination-out）
@fragment
fn fs_fade(v: FOut) -> @location(0) vec4<f32> {
  return vec4<f32>(0.0, 0.0, 0.0, 1.0 - u.keep);
}

@group(1) @binding(0) var tex: texture_2d<f32>;

// 原樣貼到視窗（已經是預乘透明度）
@fragment
fn fs_show(v: FOut) -> @location(0) vec4<f32> {
  return textureLoad(tex, vec2<i32>(v.pos.xy), 0);
}
"#;

const CANVAS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn canvas_tex(device: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat) -> (wgpu::Texture, wgpu::TextureView) {
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("光球畫布"),
        size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let v = t.create_view(&Default::default());
    (t, v)
}

/// 畫到哪裡：視窗，或測試用的離屏圖。
enum Target {
    Window { surface: wgpu::Surface<'static>, config: wgpu::SurfaceConfiguration },
    Offscreen { tex: wgpu::Texture, view: wgpu::TextureView },
}

pub struct Gpu {
    target: Target,
    device: wgpu::Device,
    queue: wgpu::Queue,
    size: (u32, u32),
    canvas: wgpu::Texture,
    canvas_view: wgpu::TextureView,
    uni: wgpu::Buffer,
    uni_bg: wgpu::BindGroup,
    tex_bg: wgpu::BindGroup,
    tex_layout: wgpu::BindGroupLayout,
    insts: wgpu::Buffer,
    cap: usize,
    fade: wgpu::RenderPipeline,
    prim: wgpu::RenderPipeline,
    show: wgpu::RenderPipeline,
    dpr: f32,
}

fn instance() -> wgpu::Instance {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = if cfg!(windows) { wgpu::Backends::DX12 } else { wgpu::Backends::METAL };
    // Windows：用 DirectComposition 的交換鏈，才有每個像素的透明度
    desc.backend_options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
    wgpu::Instance::new(desc)
}

fn device(adapter: &wgpu::Adapter) -> Option<(wgpu::Device, wgpu::Queue)> {
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).map_err(|e| println!("GPU 裝置開不了：{e}")).ok()
}

impl Gpu {
    /// 開視窗用的 GPU 畫布；做不到透明背景就回 None（呼叫的人改用 CPU）。
    pub fn new(window: Arc<Window>) -> Option<Self> {
        let instance = instance();
        let surface = instance.create_surface(window.clone()).map_err(|e| println!("GPU 畫布開不了：{e}")).ok()?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|e| println!("找不到 GPU：{e}"))
        .ok()?;
        let (device, queue) = device(&adapter)?;
        let caps = surface.get_capabilities(&adapter);
        // 要透明：Windows 有 PreMultiplied；Mac 的 Metal 只列 PostMultiplied，但它其實只是把圖層設成「不是不透明」，
        // 系統合成時一樣當成預乘透明度。所以兩邊都輸出預乘的顏色，貼到視窗時不再除回去。
        let Some(alpha_mode) =
            [wgpu::CompositeAlphaMode::PreMultiplied, wgpu::CompositeAlphaMode::PostMultiplied].into_iter().find(|m| caps.alpha_modes.contains(m))
        else {
            println!("GPU 畫布不支援透明背景（{:?}），改用 CPU 畫", caps.alpha_modes);
            return None;
        };
        // 不用 sRGB 格式：canvas 是直接在 0～255 的數值上相加，這樣顏色和淡出才一樣
        let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0]);
        let s = window.inner_size();
        let mut config = surface.get_default_config(&adapter, s.width.max(1), s.height.max(1))?;
        config.format = format;
        config.alpha_mode = alpha_mode;
        config.present_mode = wgpu::PresentMode::Fifo;
        config.view_formats = vec![];
        surface.configure(&device, &config);
        println!("光球用 GPU 畫（{:?}，{:?}，輸出預乘透明度）", adapter.get_info().backend, alpha_mode);
        let size = (config.width, config.height);
        Some(Self::build(device, queue, format, size, window.scale_factor() as f32, Target::Window { surface, config }))
    }

    /// 測試用：不開視窗，畫到離屏圖，之後可以讀回來比對。
    pub fn offscreen(w: u32, h: u32, dpr: f32) -> Option<Self> {
        let instance = instance();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .ok()?;
        let (device, queue) = device(&adapter)?;
        let (tex, view) = canvas_tex(&device, w, h, CANVAS);
        Some(Self::build(device, queue, CANVAS, (w, h), dpr, Target::Offscreen { tex, view }))
    }

    fn build(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat, size: (u32, u32), dpr: f32, target: Target) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("光球"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let uni = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: std::mem::size_of::<Uni>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uni_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let uni_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &uni_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uni.as_entire_binding() }],
        });
        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let (canvas, canvas_view) = canvas_tex(&device, size.0, size.1, CANVAS);
        let tex_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &tex_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&canvas_view) }],
        });
        let layout1 = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&uni_layout)], immediate_size: 0 });
        let layout2 =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&uni_layout), Some(&tex_layout)], immediate_size: 0 });
        // lighter：預乘的顏色和透明度都相加（8 位元畫布超過 1 就停在 1，跟 canvas 一樣）
        let add = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        // destination-out：原本的乘上（1－來源透明度）
        let erase = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
        let attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4];
        let pipe = |label: &str, layout: &wgpu::PipelineLayout, vs: &str, fs: &str, fmt: wgpu::TextureFormat, blend: Option<wgpu::BlendState>, inst: bool| {
            let buffers = [Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Inst>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &attrs })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), compilation_options: Default::default(), buffers: if inst { &buffers } else { &[] } },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: fmt, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let fade = pipe("淡出", &layout1, "vs_full", "fs_fade", CANVAS, Some(wgpu::BlendState { color: erase, alpha: erase }), false);
        let prim = pipe("疊加", &layout1, "vs_prim", "fs_prim", CANVAS, Some(wgpu::BlendState { color: add, alpha: add }), true);
        // 貼到視窗：清成全透明，再原樣放上預乘的畫布
        let show = pipe("貼到視窗", &layout2, "vs_full", "fs_show", format, None, false);
        let cap = 1024;
        let insts = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (cap * std::mem::size_of::<Inst>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Gpu { target, device, queue, size, canvas, canvas_view, uni, uni_bg, tex_bg, tex_layout, insts, cap, fade, prim, show, dpr }
    }

    pub fn resize(&mut self, w: u32, h: u32, dpr: f32) {
        if w == 0 || h == 0 {
            return;
        }
        self.dpr = dpr;
        self.size = (w, h);
        if let Target::Window { surface, config } = &mut self.target {
            config.width = w;
            config.height = h;
            surface.configure(&self.device, config);
        }
        let (t, v) = canvas_tex(&self.device, w, h, CANVAS);
        self.tex_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.tex_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&v) }],
        });
        self.canvas = t;
        self.canvas_view = v;
    }

    /// 畫一格：先淡掉上一格，再疊上這一格的清單，最後貼到視窗。
    pub fn draw(&mut self, prims: &[Prim], keep: f32) {
        let insts: Vec<Inst> = prims.iter().map(to_inst).collect();
        if insts.len() > self.cap {
            self.cap = insts.len().next_power_of_two();
            self.insts = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: (self.cap * std::mem::size_of::<Inst>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        let u = Uni { size: [self.size.0 as f32, self.size.1 as f32], dpr: self.dpr, keep };
        self.queue.write_buffer(&self.uni, 0, bytemuck::bytes_of(&u));
        self.queue.write_buffer(&self.insts, 0, bytemuck::cast_slice(&insts));
        let mut frame = None;
        let view = match &self.target {
            Target::Window { surface, config } => match surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                    let v = t.texture.create_view(&Default::default());
                    frame = Some(t);
                    v
                }
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    surface.configure(&self.device, config);
                    return;
                }
                _ => return,
            },
            Target::Offscreen { view, .. } => view.clone(),
        };
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.canvas_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_bind_group(0, &self.uni_bg, &[]);
            pass.set_pipeline(&self.fade);
            pass.draw(0..3, 0..1);
            if !insts.is_empty() {
                pass.set_pipeline(&self.prim);
                pass.set_vertex_buffer(0, self.insts.slice(..));
                pass.draw(0..6, 0..insts.len() as u32);
            }
        }
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_bind_group(0, &self.uni_bg, &[]);
            pass.set_bind_group(1, &self.tex_bg, &[]);
            pass.set_pipeline(&self.show);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([enc.finish()]);
        if let Some(f) = frame {
            self.queue.present(f);
        }
    }

    /// 讀回「貼到視窗」的那張圖：預乘透明度的 RGBA（離屏模式讀離屏圖；視窗模式讀畫布）。
    pub fn read_rgba(&self) -> Vec<u8> {
        let (w, h) = self.size;
        let tex = match &self.target {
            Target::Offscreen { tex, .. } => tex,
            Target::Window { .. } => &self.canvas,
        };
        let row = (w * 4).div_ceil(256) * 256;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        let Ok(data) = buf.slice(..).get_mapped_range() else { return vec![] };
        let mut px = vec![0u8; (w * h * 4) as usize];
        for y in 0..h as usize {
            px[y * w as usize * 4..(y + 1) * w as usize * 4].copy_from_slice(&data[y * row as usize..y * row as usize + w as usize * 4]);
        }
        px
    }
}

fn straight(c: [f32; 3], a: f32) -> [f32; 4] {
    [c[0] / 255.0, c[1] / 255.0, c[2] / 255.0, a]
}

fn to_inst(p: &Prim) -> Inst {
    let mut i = Inst { a: [0.0; 4], b: [0.0; 4], offs: [1.0; 4], c: [[0.0; 4]; 4] };
    match *p {
        Prim::Disc { cx, cy, r, c, a } => {
            i.a = [cx, cy, r, 0.0];
            i.c[0] = straight(c, a);
        }
        Prim::Radial { cx, cy, r, stops, n } => {
            i.a = [cx, cy, r, 1.0];
            i.b = [0.0, n as f32, 0.0, 0.0];
            for k in 0..4 {
                i.offs[k] = stops[k].0;
                i.c[k] = straight(stops[k].1, stops[k].2);
            }
        }
        Prim::Ring { cx, cy, r, w, c, a } => {
            i.a = [cx, cy, r, 2.0];
            i.b = [w, 0.0, 0.0, 0.0];
            i.c[0] = straight(c, a);
        }
    }
    i
}
