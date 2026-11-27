//! Renderização wgpu OFFSCREEN + entrega ao Windows via UpdateLayeredWindow.
//!
//! A GPU desenha numa textura BGRA premultiplicada, copiamos (~1 MB) para um DIB e o
//! DWM compõe com alpha por pixel. Funciona em qualquer GPU/driver.

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use bytemuck::{Pod, Zeroable};
use glyphon::{
    Attrs, Buffer, Color, Family, FontSystem, Metrics, Resolution, Shaping, SwashCache, TextArea,
    TextAtlas, TextBounds, TextRenderer,
};
use wgpu::util::{BufferInitDescriptor, DeviceExt};

use windows_sys::Win32::Foundation::{POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteObject, GetDC, ReleaseDC, SelectObject, BITMAPINFO,
    BLENDFUNCTION, SRCCOPY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, UpdateLayeredWindow, GWL_EXSTYLE,
    HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

use crate::layout::MAX_POLY_POINTS;
use crate::theme::Theme;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
const MAX_QUADS: u64 = 256;
const ULW_ALPHA: u32 = 2;
/// Buffer uniform com os contornos dos polígonos: 2 pontos por vec4 (16 bytes).
const PTS_BYTES: u64 = (MAX_POLY_POINTS / 2 * 16) as u64;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Quad {
    pub rect: [f32; 4],
    pub color: [f32; 4],
    pub radius: [f32; 4],
    pub border_color: [f32; 4],
    pub border_width: f32,
    /// (início, quantidade) no buffer de pontos; quantidade 0 = tecla retangular.
    pub poly: [u32; 2],
}

const ATTRS: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
    0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32, 5 => Uint32x2
];

/// Texto já modelado (shaped) e posicionado; só a cor muda a cada frame.
struct Label {
    buffer: Buffer,
    left: f32,
    top: f32,
    bounds: [i32; 4],
}

pub struct Overlay {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    quad_buf: wgpu::Buffer,
    target: wgpu::Texture,
    target_view: wgpu::TextureView,
    readback: wgpu::Buffer,
    w: u32,
    h: u32,
    padded_row: u32,
    hwnd: isize,
    screen_dc: isize,
    mem_dc: isize,
    bits: *mut u8,
    bmp: isize,
    bgl: wgpu::BindGroupLayout,
    pts_buf: wgpu::Buffer,
    // texto
    font_system: FontSystem,
    swash: SwashCache,
    atlas: TextAtlas,
    text_renderer: TextRenderer,
    family: Option<String>,
    face_pos: Option<usize>,
    font_size: f32,
    loaded_font: Option<(String, String)>, // (caminho do arquivo, família)
    label_items: Vec<(String, [f32; 4], f32)>, // (texto, retângulo, escala da fonte)
    labels: Vec<Label>,
    topmost: bool,
    obs_mode: bool,
}

impl Overlay {
    pub fn new(hwnd: isize, w: u32, h: u32) -> Self {
        // ---- Estilos da janela: layered + click-through + sem foco + sempre no topo ----
        // Sem WS_EX_TOOLWINDOW de propósito: o OBS não lista janelas com esse estilo na captura de janela.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let ex = (ex | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST) & !WS_EX_TOOLWINDOW;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }

        // ---- wgpu (sem surface) ----
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower, // iGPU: não disputa a GPU do jogo
            force_fallback_adapter: false,
            compatible_surface: None,
        }))
        .expect("nenhum adaptador de GPU encontrado");
        let info = adapter.get_info();
        vlog!("[gpu] {} ({:?})", info.name, info.backend);

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: None,
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults(),
            },
            None,
        ))
        .expect("falha ao criar device");

        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("target"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());

        let padded_row = (w * 4 + 255) / 256 * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (padded_row * h) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let globals = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("globals"),
            contents: bytemuck::cast_slice(&[w as f32, h as f32, 0.0f32, 0.0f32]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let pts_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("polys"),
            size: PTS_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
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
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: pts_buf.as_entire_binding() },
            ],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quads"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quads"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: size_of::<Quad>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &ATTRS,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: FORMAT,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let quad_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("quads"),
            size: MAX_QUADS * size_of::<Quad>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // ---- DIB (BGRA 32bpp top-down) que o DWM vai compor ----
        let (screen_dc, mem_dc, bmp, bits) = unsafe {
            let screen_dc = GetDC(0);
            let mem_dc = CreateCompatibleDC(screen_dc);
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader.biSize = size_of::<windows_sys::Win32::Graphics::Gdi::BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w as i32;
            bmi.bmiHeader.biHeight = -(h as i32); // negativo = top-down
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = 0; // BI_RGB
            let mut bits: *mut c_void = null_mut();
            let bmp = CreateDIBSection(screen_dc, &bmi, 0, &mut bits, 0, 0);
            assert!(bmp != 0 && !bits.is_null(), "CreateDIBSection falhou");
            SelectObject(mem_dc, bmp);
            (screen_dc, mem_dc, bmp, bits as *mut u8)
        };

        // ---- Texto (glyphon) ----
        let font_system = FontSystem::new(); // carrega as fontes instaladas no sistema
        let swash = SwashCache::new();
        let mut atlas = TextAtlas::new(&device, &queue, FORMAT);
        let text_renderer =
            TextRenderer::new(&mut atlas, &device, wgpu::MultisampleState::default(), None);

        Self {
            device, queue, pipeline, bind_group, quad_buf, target, target_view, readback,
            w, h, padded_row, hwnd, screen_dc, mem_dc, bits, bmp, bgl, pts_buf,
            font_system, swash, atlas, text_renderer,
            family: None,
            face_pos: None,
            font_size: 16.0,
            loaded_font: None,
            label_items: Vec::new(),
            labels: Vec::new(),
            topmost: true,
            obs_mode: false,
        }
    }

    /// Muda o tamanho do canvas (cada layout tem o seu). Recria textura, readback,
    /// uniform e o DIB; a janela é redimensionada pelo próprio UpdateLayeredWindow.
    pub fn resize(&mut self, w: u32, h: u32) {
        if w == self.w && h == self.h {
            return;
        }
        self.w = w;
        self.h = h;
        self.padded_row = (w * 4 + 255) / 256 * 256;

        self.target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("target"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        self.target_view = self.target.create_view(&wgpu::TextureViewDescriptor::default());

        self.readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (self.padded_row * h) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let globals = self.device.create_buffer_init(&BufferInitDescriptor {
            label: Some("globals"),
            contents: bytemuck::cast_slice(&[w as f32, h as f32, 0.0f32, 0.0f32]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        self.bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: self.pts_buf.as_entire_binding() },
            ],
        });

        unsafe {
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader.biSize = size_of::<windows_sys::Win32::Graphics::Gdi::BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w as i32;
            bmi.bmiHeader.biHeight = -(h as i32);
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = 0;
            let mut bits: *mut c_void = null_mut();
            let bmp = CreateDIBSection(self.screen_dc, &bmi, 0, &mut bits, 0, 0);
            assert!(bmp != 0 && !bits.is_null(), "CreateDIBSection falhou (resize)");
            SelectObject(self.mem_dc, bmp);
            DeleteObject(self.bmp); // o bitmap antigo já foi desselecionado
            self.bmp = bmp;
            self.bits = bits as *mut u8;

            // Redimensiona a JANELA de verdade, mantendo a posição. O UpdateLayeredWindow não
            // faz a janela crescer, e sem isso o layout maior era cortado no tamanho do anterior.
            SetWindowPos(
                self.hwnd,
                0,
                0,
                0,
                w as i32,
                h as i32,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// Posição (índice) da face da família `family` cujo peso é o mais próximo de `want`.
    /// Preferimos estilo Normal. Guardamos o índice para depois ler peso/largura/estilo exatos.
    fn pick_face_pos(&self, family: &str, want: u16) -> Option<usize> {
        self.font_system
            .db()
            .faces()
            .into_iter()
            .enumerate()
            .filter(|(_, f)| f.families.iter().any(|(n, _)| n == family))
            .min_by_key(|(_, f)| {
                (
                    format!("{:?}", f.style) != "Normal",
                    (f.weight.0 as i32 - want as i32).abs(),
                )
            })
            .map(|(i, _)| i)
    }

    /// Aplica fonte/peso/tamanho do tema e refaz os textos. Pode ser chamado em runtime.
    pub fn apply_font(&mut self, t: &Theme) {
        let mut family: Option<String> = t.font_family.clone();

        // Arquivo .ttf/.otf opcional: tem prioridade sobre a família escolhida
        if let Some(path) = t.font_file.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
            match &self.loaded_font {
                Some((p, fam)) if p == path => family = Some(fam.clone()),
                _ => {
                    let before: Vec<_> =
                        self.font_system.db().faces().into_iter().map(|f| f.id).collect();
                    match self.font_system.db_mut().load_font_file(path) {
                        Ok(()) => {
                            let new_family = self
                                .font_system
                                .db()
                                .faces()
                                .into_iter()
                                .filter(|f| !before.contains(&f.id))
                                .find_map(|f| f.families.first().map(|(n, _)| n.clone()));
                            if let Some(fam) = new_family {
                                self.loaded_font = Some((path.to_string(), fam.clone()));
                                family = Some(fam);
                            }
                        }
                        Err(e) => vlog!("[fonte] falha ao carregar '{path}': {e}"),
                    }
                }
            }
        }

        self.face_pos = family.as_deref().and_then(|f| self.pick_face_pos(f, t.font_weight));
        self.family = family;
        self.font_size = t.font_size.clamp(6.0, 120.0);
        self.rebuild_labels();
    }

    /// Envia os contornos (em pixels do overlay) das teclas de formato livre. Cada `Quad` com
    /// `poly = [início, quantidade]` aponta para um trecho desta lista.
    pub fn set_polygon_points(&mut self, pts: &[[f32; 2]]) {
        let mut data = vec![[0.0f32; 4]; MAX_POLY_POINTS / 2];
        for (i, p) in pts.iter().take(MAX_POLY_POINTS).enumerate() {
            let slot = &mut data[i / 2];
            if i % 2 == 0 {
                slot[0] = p[0];
                slot[1] = p[1];
            } else {
                slot[2] = p[0];
                slot[3] = p[1];
            }
        }
        self.queue.write_buffer(&self.pts_buf, 0, bytemuck::cast_slice(&data));
    }

    /// Define os textos (um por tecla, na mesma ordem das cores passadas em `render`).
    /// `rect` = [x, y, w, h] em pixels. O texto é centralizado e encolhe se não couber.
    pub fn set_labels(&mut self, items: &[(&str, [f32; 4], f32)]) {
        self.label_items = items.iter().map(|(t, r, s)| (t.to_string(), *r, *s)).collect();
        self.rebuild_labels();
    }

    fn rebuild_labels(&mut self) {
        self.labels.clear();
        let items = std::mem::take(&mut self.label_items);
        let base = self.font_size;

        // O cosmic-text só usa uma face se peso/largura/estilo baterem EXATAMENTE com o pedido;
        // então pedimos os mesmos valores da face escolhida (ex.: Medium/Condensed).
        let props = self.face_pos.and_then(|p| {
            self.font_system
                .db()
                .faces()
                .into_iter()
                .nth(p)
                .map(|f| (f.weight, f.stretch, f.style))
        });

        for (text, r, scale) in &items {
            let mut size = base * scale.max(0.1);
            let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(size, size * 1.25));
            buffer.set_size(&mut self.font_system, 600.0, 200.0);

            let mut attrs = match &self.family {
                Some(f) => Attrs::new().family(Family::Name(f)),
                None => Attrs::new().family(Family::SansSerif),
            };
            if let Some((w, s, st)) = props {
                attrs = attrs.weight(w).stretch(s).style(st);
            }
            buffer.set_text(&mut self.font_system, text, attrs, Shaping::Advanced);
            buffer.shape_until_scroll(&mut self.font_system);

            let measure = |b: &Buffer| b.layout_runs().map(|run| run.line_w).fold(0.0f32, f32::max);
            let mut lw = measure(&buffer);
            let avail = r[2] - 6.0;
            if lw > avail && lw > 0.0 {
                size = (size * avail / lw).max(7.0);
                buffer.set_metrics(&mut self.font_system, Metrics::new(size, size * 1.25));
                buffer.shape_until_scroll(&mut self.font_system);
                lw = measure(&buffer);
            }

            self.labels.push(Label {
                buffer,
                left: r[0] + (r[2] - lw) / 2.0,
                top: r[1] + (r[3] - size * 1.25) / 2.0,
                bounds: [r[0] as i32, r[1] as i32, (r[0] + r[2]) as i32, (r[1] + r[3]) as i32],
            });
        }
        self.label_items = items;
    }

    /// Liga/desliga o click-through. Desligado, a janela recebe o mouse (só onde o pixel
    /// não é 100% transparente) e dá para arrastá-la.
    pub fn set_click_through(&self, on: bool) {
        if self.obs_mode {
            return; // janela comum (sem transparência por pixel): não dá para ser click-through
        }
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32;
            let ex = if on { ex | WS_EX_TRANSPARENT } else { ex & !WS_EX_TRANSPARENT };
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, ex as isize);
        }
    }

    /// Modo OBS: sem WS_EX_LAYERED (janela comum, que o OBS captura mesmo sem foco e sem a borda
    /// amarela) e desenhada direto no DC da janela. Desligado, volta à transparência por pixel.
    /// Depois de chamar, reaplique `set_click_through` e redesenhe.
    pub fn set_obs_mode(&mut self, on: bool) {
        if self.obs_mode == on {
            return;
        }
        self.obs_mode = on;
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32;
            let ex = if on { ex & !(WS_EX_LAYERED | WS_EX_TRANSPARENT) } else { ex | WS_EX_LAYERED };
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, ex as isize);
            SetWindowPos(
                self.hwnd,
                0,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    /// "Sempre no topo" ligado/desligado. Desligado, a janela vira normal: quando você clica
    /// em outra janela, ela passa para trás (e continua visível para o OBS).
    pub fn set_topmost(&mut self, on: bool) {
        self.topmost = on;
        unsafe {
            SetWindowPos(
                self.hwnd,
                if on { HWND_TOPMOST } else { HWND_NOTOPMOST },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// Manda para baixo de todas as janelas (sem minimizar e sem tirar o foco de ninguém).
    pub fn send_to_back(&self) {
        unsafe {
            SetWindowPos(self.hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// Traz para a frente das janelas normais (sem tirar o foco de ninguém).
    pub fn bring_to_front(&self) {
        unsafe {
            SetWindowPos(self.hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    /// Reafirma TOPMOST (jogos borderless às vezes "roubam" o topo da pilha Z).
    pub fn keep_topmost(&self) {
        if !self.topmost {
            return;
        }
        unsafe {
            SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    pub fn render(&mut self, quads: &[Quad], text_colors: &[[f32; 4]]) {
        let n = quads.len().min(MAX_QUADS as usize);
        self.queue.write_buffer(&self.quad_buf, 0, bytemuck::cast_slice(&quads[..n]));

        let areas = self.labels.iter().enumerate().map(|(i, l)| {
            let c = text_colors.get(i).copied().unwrap_or([1.0; 4]);
            TextArea {
                buffer: &l.buffer,
                left: l.left,
                top: l.top,
                scale: 1.0,
                bounds: TextBounds {
                    left: l.bounds[0],
                    top: l.bounds[1],
                    right: l.bounds[2],
                    bottom: l.bounds[3],
                },
                default_color: Color::rgba(
                    (c[0] * 255.0) as u8,
                    (c[1] * 255.0) as u8,
                    (c[2] * 255.0) as u8,
                    (c[3] * 255.0) as u8,
                ),
            }
        });
        self.text_renderer
            .prepare(
                &self.device,
                &self.queue,
                &mut self.font_system,
                &mut self.atlas,
                Resolution { width: self.w, height: self.h },
                areas,
                &mut self.swash,
            )
            .expect("glyphon prepare falhou");

        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.target_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_vertex_buffer(0, self.quad_buf.slice(..));
            pass.draw(0..6, 0..n as u32);
            self.text_renderer
                .render(&self.atlas, &mut pass)
                .expect("glyphon render falhou");
        }
        enc.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture: &self.target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::ImageCopyBuffer {
                buffer: &self.readback,
                layout: wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_row),
                    rows_per_image: Some(self.h),
                },
            },
            wgpu::Extent3d { width: self.w, height: self.h, depth_or_array_layers: 1 },
        );
        self.queue.submit(Some(enc.finish()));
        self.atlas.trim();

        // Readback síncrono (~1 MB) e cópia linha a linha para o DIB
        let slice = self.readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.expect("map_async falhou"));
        self.device.poll(wgpu::Maintain::Wait);
        {
            let data = slice.get_mapped_range();
            let row = (self.w * 4) as usize;
            let pad = self.padded_row as usize;
            for y in 0..self.h as usize {
                let src = &data[y * pad..y * pad + row];
                unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), self.bits.add(y * row), row) };
            }
        }
        self.readback.unmap();

        if self.obs_mode {
            // Janela comum: copia o quadro direto para o DC da janela (o fundo é opaco)
            unsafe {
                let hdc = GetDC(self.hwnd);
                if hdc != 0 {
                    BitBlt(hdc, 0, 0, self.w as i32, self.h as i32, self.mem_dc, 0, 0, SRCCOPY);
                    ReleaseDC(self.hwnd, hdc);
                }
            }
            return;
        }

        unsafe {
            let size = SIZE { cx: self.w as i32, cy: self.h as i32 };
            let src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: 0,             // AC_SRC_OVER
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: 1,         // AC_SRC_ALPHA (alpha por pixel, premultiplicado)
            };
            // pptdst = null: mantém a posição atual da janela
            UpdateLayeredWindow(self.hwnd, self.screen_dc, null(), &size, self.mem_dc, &src, 0, &blend, ULW_ALPHA);
        }
    }
}