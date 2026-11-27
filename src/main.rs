#![windows_subsystem = "windows"] // sem janela de console

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

// ---------------------------------------------------------------------------------------
// Log opcional em arquivo (kbview.log, ao lado do .exe), ligado com --verbose.
// Sem console não há onde dar println!, e escrever em arquivo nunca bloqueia o loop como
// o console (QuickEdit) fazia. Definido ANTES dos `mod` para os módulos enxergarem vlog!.
// ---------------------------------------------------------------------------------------
static LOG: OnceLock<Mutex<std::fs::File>> = OnceLock::new();

fn log_line(msg: &str) {
    if let Some(m) = LOG.get() {
        if let Ok(mut f) = m.lock() {
            let _ = writeln!(f, "{msg}");
        }
    }
}

macro_rules! vlog {
    ($($t:tt)*) => {
        if $crate::LOG.get().is_some() {
            $crate::log_line(&format!($($t)*));
        }
    };
}

mod config_ui;
mod input;
mod layout;
mod layout_editor;
mod overlay;
mod theme;
mod tray;
mod ui_style;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Event, MouseButton, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoopBuilder};
use winit::window::{WindowBuilder, WindowLevel};

use windows_sys::Win32::Foundation::{GetLastError, POINT};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, MapVirtualKeyW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetCursorPos, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

use input::InputEvent;
use layout::{Layout, ResolvedLayout, BODY, WHEEL_UP};
use overlay::{Overlay, Quad};
use theme::Theme;

/// Quanto tempo a "tecla" de scroll fica acesa a cada tick da roda.
const WHEEL_FLASH: Duration = Duration::from_millis(120);

fn lerp4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

/// O Windows confirma que a tecla/botão `code` (o mesmo código de `down[]`) está mesmo
/// pressionado agora? `None` = não dá para saber (então não mexemos no estado).
fn physically_down(code: usize) -> Option<bool> {
    unsafe {
        let pressed = |vk: i32| (GetAsyncKeyState(vk) as u16) & 0x8000 != 0;
        if code >= 0x200 {
            let vk = match code - 0x200 {
                0 => 0x01, // esquerdo
                1 => 0x02, // direito
                2 => 0x04, // meio
                3 => 0x05, // X1
                4 => 0x06, // X2
                _ => return None, // roda: acende por tempo, não tem "solto"
            };
            return Some(pressed(vk));
        }
        let sc = (code & 0xFF) as u32;
        let ext = code & 0x100 != 0;
        // MAPVK_VSC_TO_VK_EX (3): scancode -> tecla virtual, separando esquerda/direita
        let vk = MapVirtualKeyW(if ext { 0xE000 | sc } else { sc }, 3);
        if vk == 0 {
            return None;
        }
        let mut any = pressed(vk as i32);
        if !ext {
            // Teclado numérico: o mapeamento devolve a tecla de navegação; confere o numpad também
            let np = match sc {
                0x47 => 0x67,
                0x48 => 0x68,
                0x49 => 0x69,
                0x4A => 0x6D,
                0x4B => 0x64,
                0x4C => 0x65,
                0x4D => 0x66,
                0x4E => 0x6B,
                0x4F => 0x61,
                0x50 => 0x62,
                0x51 => 0x63,
                0x52 => 0x60,
                0x53 => 0x6E,
                _ => 0,
            };
            if np != 0 {
                any |= pressed(np);
            }
        }
        Some(any)
    }
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

fn font_changed(a: &Theme, b: &Theme) -> bool {
    a.font_family != b.font_family
        || a.font_file != b.font_file
        || a.font_weight != b.font_weight
        || a.font_size != b.font_size
}

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Sem console, um panic seria invisível: grava em kbview-crash.log ao lado do .exe.
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("{info}\n\n{}", std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(exe_dir().join("kbview-crash.log"), msg);
    }));
}

/// Mutex nomeado: impede dois overlays ao mesmo tempo. O handle fica aberto até o processo morrer.
fn already_running() -> bool {
    unsafe {
        let name = wide("Local\\kbview_single_instance");
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        h != 0 && GetLastError() == 183 // ERROR_ALREADY_EXISTS
    }
}

fn focus_settings() {
    unsafe {
        let title = wide(config_ui::TITLE);
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd != 0 {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
    }
}

/// Abre o painel como processo filho (este mesmo .exe com --config). Se já estiver aberto,
/// só traz a janela para a frente.
fn open_settings(child: &mut Option<Child>, tab: Option<&str>) {
    if let Some(t) = tab {
        config_ui::request_tab(t);
    }
    if let Some(c) = child.as_mut() {
        if matches!(c.try_wait(), Ok(None)) {
            focus_settings();
            return;
        }
    }
    match std::env::current_exe().and_then(|exe| Command::new(exe).arg("--config").spawn()) {
        Ok(c) => *child = Some(c),
        Err(e) => vlog!("[tray] falha ao abrir propriedades: {e}"),
    }
}

fn kill_child(child: &mut Option<Child>) {
    if let Some(c) = child.as_mut() {
        let _ = c.kill();
    }
}

/// Carrega o layout pelo nome; se o arquivo sumiu ou está inválido, usa o ABNT2 embutido.
fn load_layout(name: &str) -> ResolvedLayout {
    match Layout::load(name) {
        Ok(l) => {
            let r = l.resolve();
            vlog!("[layout] '{name}' carregado: {} teclas, {}x{}", r.keys.len(), r.width, r.height);
            r
        }
        Err(e) => {
            vlog!("[layout] erro em '{name}': {e} (usando ABNT2 embutido)");
            layout::abnt2().resolve()
        }
    }
}

/// Retângulo do quad + trecho de pontos. Teclas de formato livre ganham 2 px de folga para o
/// anti-aliasing da borda não ser cortado pelo retângulo.
fn quad_geom(k: &layout::Key) -> ([f32; 4], [u32; 2]) {
    match k.poly {
        Some((s, n)) => (
            [k.rect[0] - 2.0, k.rect[1] - 2.0, k.rect[2] + 4.0, k.rect[3] + 4.0],
            [s, n],
        ),
        None => (k.rect, [0, 0]),
    }
}

/// Aplica um layout: redimensiona o canvas, refaz os textos e zera os níveis de fade.
fn apply_layout(overlay: &mut Overlay, rl: &ResolvedLayout, level: &mut Vec<f32>) {
    overlay.resize(rl.width, rl.height);
    overlay.set_polygon_points(&rl.points);
    overlay.set_labels(
        &rl.keys
            .iter()
            .map(|k| (k.label.as_str(), k.rect, k.style.font_scale.unwrap_or(1.0)))
            .collect::<Vec<_>>(),
    );
    level.clear();
    level.resize(rl.keys.len(), 0.0);
}

fn main() {
    install_panic_hook();
    let args: Vec<String> = std::env::args().collect();

    // Modo painel: só a janela de propriedades, sem overlay nem captura de input.
    if args.iter().any(|a| a == "--config") {
        if let Err(e) = config_ui::run() {
            let _ = std::fs::write(exe_dir().join("kbview-crash.log"), format!("painel: {e}"));
        }
        return;
    }

    if args.iter().any(|a| a == "--verbose") {
        if let Ok(f) = std::fs::File::create(exe_dir().join("kbview.log")) {
            let _ = LOG.set(Mutex::new(f));
        }
    }

    if already_running() {
        return; // já existe um overlay rodando (use o ícone da bandeja)
    }

    layout::ensure_defaults();

    let theme_path = Theme::path();
    let mut theme = Theme::load_from(&theme_path).unwrap_or_default();
    let mut theme_mtime = mtime(&theme_path);

    let mut rl = load_layout(&theme.layout);
    let mut layout_path = Layout::path_of(&theme.layout);
    let mut layout_mtime = mtime(&layout_path);

    let event_loop = EventLoopBuilder::<InputEvent>::with_user_event()
        .build()
        .expect("falha ao criar event loop");

    let window = WindowBuilder::new()
        .with_title("kbview")
        .with_decorations(false)
        .with_resizable(false)
        .with_inner_size(PhysicalSize::new(rl.width, rl.height))
        .with_position(PhysicalPosition::new(theme.pos_x, theme.pos_y))
        .with_window_level(WindowLevel::AlwaysOnTop)
        .build(&event_loop)
        .expect("falha ao criar janela");

    let hwnd = match window.window_handle().expect("window handle").as_raw() {
        RawWindowHandle::Win32(h) => h.hwnd.get(),
        _ => unreachable!("somente Windows"),
    };

    let mut overlay = Overlay::new(hwnd, rl.width, rl.height);
    overlay.set_obs_mode(theme.obs_mode);
    overlay.set_click_through(theme.locked);
    overlay.set_topmost(theme.always_on_top);
    let ctx_proxy = event_loop.create_proxy();
    input::spawn(event_loop.create_proxy());

    // Ícone da bandeja (precisa viver até o fim do loop)
    let tray = match tray::create(event_loop.create_proxy(), theme.locked, theme.always_on_top, theme.obs_mode) {
        Ok(t) => Some(t),
        Err(e) => {
            vlog!("[tray] falha ao criar ícone: {e}");
            None
        }
    };
    let mut settings_child: Option<Child> = None;
    // Arrasto da janela: (cursor na tela, posição da janela) no começo do arrasto
    let mut drag: Option<(POINT, PhysicalPosition<i32>)> = None;
    let mut pos_save_at: Option<Instant> = None; // quando salvar a nova posição no theme.json

    let mut down = [false; 0x210];
    let mut level: Vec<f32> = Vec::new();
    overlay.apply_font(&theme);
    apply_layout(&mut overlay, &rl, &mut level);

    let mut wheel_until: [Option<Instant>; 2] = [None, None];
    let mut quads: Vec<Quad> = Vec::with_capacity(rl.keys.len() + 1);
    let mut text_colors: Vec<[f32; 4]> = Vec::with_capacity(rl.keys.len());

    let mut dirty = true;
    let mut animating_prev = false;
    let mut last_frame = Instant::now();
    let mut pending: Option<Instant> = None; // instante do 1º evento ainda não desenhado
    let mut next_top = Instant::now() + Duration::from_secs(1);
    let mut next_resync = Instant::now() + Duration::from_millis(250);
    let mut next_theme_check = Instant::now() + Duration::from_millis(500);

    vlog!("kbview iniciado. Tema: {}", theme_path.display());

    event_loop
        .run(move |event, elwt| {
            let _keep_alive = (&window, &tray);

            match event {
                Event::UserEvent(InputEvent::Key { code, down: d, t }) => {
                    let i = code as usize;
                    if i < down.len() && down[i] != d {
                        // só reage a mudança real de estado (ignora key repeat)
                        down[i] = d;
                        dirty = true;
                        pending.get_or_insert(t);

                        let name = rl
                            .keys
                            .iter()
                            .find(|k| k.code == code)
                            .map(|k| {
                                if code >= 0x200 {
                                    format!("Mouse-{}", k.label)
                                } else {
                                    k.label.clone()
                                }
                            })
                            .unwrap_or_else(|| format!("0x{code:03X}"));
                        vlog!(
                            "{:<8} {}   (captura -> loop: {:.2} ms)",
                            name,
                            if d { "DOWN" } else { "UP  " },
                            t.elapsed().as_secs_f64() * 1000.0
                        );

                        // Saída de emergência: LCtrl + LShift + F12
                        if d && down[0x1D] && down[0x2A] && down[0x58] {
                            kill_child(&mut settings_child);
                            elwt.exit();
                        }
                    }
                }
                Event::UserEvent(InputEvent::Wheel { delta }) => {
                    // A roda não tem "soltar": acendemos a tecla e apagamos depois de WHEEL_FLASH
                    let idx = if delta > 0 { 0usize } else { 1usize };
                    down[WHEEL_UP as usize + idx] = true;
                    wheel_until[idx] = Some(Instant::now() + WHEEL_FLASH);
                    dirty = true;
                    pending.get_or_insert(Instant::now());
                    vlog!("Scroll   {}", if delta > 0 { "UP" } else { "DOWN" });
                }
                Event::UserEvent(InputEvent::OpenSettings) => open_settings(&mut settings_child, None),
                Event::UserEvent(InputEvent::OpenEditor) => open_settings(&mut settings_child, Some("layout")),
                Event::UserEvent(InputEvent::ToggleTopmost) => {
                    theme.always_on_top = !theme.always_on_top;
                    overlay.set_topmost(theme.always_on_top);
                    if let Some(t) = &tray {
                        t.set_topmost(theme.always_on_top);
                    }
                    let v = theme.always_on_top;
                    if let Err(e) = Theme::patch_on_disk(|t| t.always_on_top = v) {
                        vlog!("[tema] erro ao salvar sempre-no-topo: {e}");
                    }
                }
                Event::UserEvent(InputEvent::ToggleObs) => {
                    theme.obs_mode = !theme.obs_mode;
                    overlay.set_obs_mode(theme.obs_mode);
                    overlay.set_click_through(theme.locked);
                    if let Some(t) = &tray {
                        t.set_obs(theme.obs_mode);
                    }
                    let v = theme.obs_mode;
                    if let Err(e) = Theme::patch_on_disk(|t| t.obs_mode = v) {
                        vlog!("[tema] erro ao salvar modo OBS: {e}");
                    }
                    dirty = true;
                }
                Event::UserEvent(InputEvent::SendBack) => overlay.send_to_back(),
                Event::UserEvent(InputEvent::BringFront) => overlay.bring_to_front(),
                Event::UserEvent(InputEvent::ToggleLock) => {
                    theme.locked = !theme.locked;
                    overlay.set_click_through(theme.locked);
                    if let Some(t) = &tray {
                        t.set_locked(theme.locked);
                    }
                    drag = None;
                    let l = theme.locked;
                    if let Err(e) = Theme::patch_on_disk(|t| t.locked = l) {
                        vlog!("[tema] erro ao salvar travamento: {e}");
                    }
                    dirty = true;
                }
                Event::UserEvent(InputEvent::Quit) => {
                    kill_child(&mut settings_child);
                    elwt.exit();
                }
                Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                    kill_child(&mut settings_child);
                    elwt.exit();
                }
                // ---- Janela destravada: arrastar (esquerdo) e menu de contexto (direito) ----
                Event::WindowEvent { event: WindowEvent::MouseInput { state, button, .. }, .. } => {
                    match (button, state) {
                        (MouseButton::Left, ElementState::Pressed) if !theme.locked => {
                            let mut pt = POINT { x: 0, y: 0 };
                            unsafe { GetCursorPos(&mut pt) };
                            if let Ok(p) = window.outer_position() {
                                drag = Some((pt, p));
                            }
                        }
                        (MouseButton::Left, ElementState::Released) => {
                            if drag.take().is_some() {
                                pos_save_at = Some(Instant::now());
                            }
                        }
                        (MouseButton::Right, ElementState::Released) if !theme.locked => {
                            drag = None;
                            // O menu roda em outra thread: o overlay segue atualizando enquanto ele está aberto
                            tray::show_context_menu(ctx_proxy.clone(), theme.always_on_top, theme.obs_mode);
                        }
                        _ => {}
                    }
                }
                Event::WindowEvent { event: WindowEvent::CursorMoved { .. }, .. } => {
                    if let Some((c0, w0)) = drag {
                        let mut pt = POINT { x: 0, y: 0 };
                        unsafe { GetCursorPos(&mut pt) };
                        let (nx, ny) = (w0.x + (pt.x - c0.x), w0.y + (pt.y - c0.y));
                        window.set_outer_position(PhysicalPosition::new(nx, ny));
                        theme.pos_x = nx;
                        theme.pos_y = ny;
                    }
                }

                // A janela pediu para ser redesenhada (ex.: ficou descoberta): redesenha
                Event::WindowEvent { event: WindowEvent::RedrawRequested, .. } => {
                    dirty = true;
                }
                Event::WindowEvent { event: WindowEvent::Focused(f), .. } => {
                    vlog!("[janela] foco: {f}");
                }

                Event::AboutToWait => {
                    let now = Instant::now();

                    if now >= next_top {
                        overlay.keep_topmost();
                        next_top = now + Duration::from_secs(1);
                    }

                    // Rede de segurança: se o Windows diz que uma tecla/botão não está pressionado mas
                    // o overlay ainda mostra pressionado (um "soltar" perdido), solta.
                    if now >= next_resync {
                        next_resync = now + Duration::from_millis(250);
                        for i in 0..down.len() {
                            if down[i] && physically_down(i) == Some(false) {
                                down[i] = false;
                                dirty = true;
                                vlog!("[resync] 0x{i:03X} estava preso; solto");
                            }
                        }
                    }

                    // Terminou de arrastar: grava a posição (relendo o arquivo, sem pisar no painel)
                    if let Some(t0) = pos_save_at {
                        if drag.is_none() && now.duration_since(t0) >= Duration::from_millis(300) {
                            pos_save_at = None;
                            let (x, y) = (theme.pos_x, theme.pos_y);
                            if let Err(e) = Theme::patch_on_disk(|t| {
                                t.pos_x = x;
                                t.pos_y = y;
                            }) {
                                vlog!("[tema] erro ao salvar posição: {e}");
                            }
                        }
                    }

                    // Apaga as teclas de scroll depois do flash
                    for idx in 0..2 {
                        if let Some(t) = wheel_until[idx] {
                            if now >= t {
                                wheel_until[idx] = None;
                                down[WHEEL_UP as usize + idx] = false;
                                dirty = true;
                            }
                        }
                    }

                    // Hot-reload do tema e do layout: alguns stat() a cada 500 ms (custo desprezível)
                    if now >= next_theme_check {
                        next_theme_check = now + Duration::from_millis(500);

                        let m = mtime(&theme_path);
                        if m != theme_mtime {
                            theme_mtime = m;
                            match Theme::load_from(&theme_path) {
                                Ok(mut new_theme) => {
                                    // Durante/logo após um arrasto, a posição local manda
                                    if drag.is_some() || pos_save_at.is_some() {
                                        new_theme.pos_x = theme.pos_x;
                                        new_theme.pos_y = theme.pos_y;
                                    }
                                    if new_theme.locked != theme.locked {
                                        overlay.set_click_through(new_theme.locked);
                                        if let Some(t) = &tray {
                                            t.set_locked(new_theme.locked);
                                        }
                                        drag = None;
                                    }
                                    if new_theme.always_on_top != theme.always_on_top {
                                        overlay.set_topmost(new_theme.always_on_top);
                                        if let Some(t) = &tray {
                                            t.set_topmost(new_theme.always_on_top);
                                        }
                                    }
                                    if new_theme.obs_mode != theme.obs_mode {
                                        overlay.set_obs_mode(new_theme.obs_mode);
                                        overlay.set_click_through(new_theme.locked);
                                        if let Some(t) = &tray {
                                            t.set_obs(new_theme.obs_mode);
                                        }
                                    }
                                    if font_changed(&theme, &new_theme) {
                                        overlay.apply_font(&new_theme);
                                    }
                                    if (theme.pos_x, theme.pos_y) != (new_theme.pos_x, new_theme.pos_y) {
                                        window.set_outer_position(PhysicalPosition::new(
                                            new_theme.pos_x,
                                            new_theme.pos_y,
                                        ));
                                    }
                                    theme = new_theme;
                                    dirty = true;
                                    vlog!("[tema] recarregado");
                                }
                                Err(e) => {
                                    // Mantém o tema anterior se o JSON estiver inválido
                                    vlog!("[tema] erro ao ler, mantendo o anterior: {e}");
                                }
                            }
                        }

                        // Layout: recarrega se trocou o nome (painel) ou se o arquivo foi editado
                        let cur_path = Layout::path_of(&theme.layout);
                        let lm = mtime(&cur_path);
                        if cur_path != layout_path || lm != layout_mtime {
                            layout_path = cur_path;
                            layout_mtime = lm;
                            rl = load_layout(&theme.layout);
                            apply_layout(&mut overlay, &rl, &mut level);
                            dirty = true;
                        }
                    }

                    if dirty {
                        let dt = if animating_prev {
                            now.duration_since(last_frame).as_secs_f32().min(0.05)
                        } else {
                            1.0 / 60.0
                        };
                        last_frame = now;
                        let fade = (theme.fade_ms / 1000.0).max(0.001);

                        let mut animating = false;
                        quads.clear();
                        text_colors.clear();

                        // Destravado e sem fundo: um véu quase invisível (2%) deixa a janela inteira
                        // "agarrável" (pixels 100% transparentes deixam o mouse passar).
                        let bg = if theme.obs_mode {
                            // Modo OBS: fundo opaco de cor sólida (para o Chroma Key), sem cantos arredondados
                            Some([theme.obs_color[0], theme.obs_color[1], theme.obs_color[2], 1.0])
                        } else if theme.background[3] > 0.001 {
                            Some(theme.background)
                        } else if !theme.locked {
                            Some([0.0, 0.0, 0.0, 0.02])
                        } else {
                            None
                        };
                        if let Some(bg) = bg {
                            quads.push(Quad {
                                rect: [0.0, 0.0, rl.width as f32, rl.height as f32],
                                color: bg,
                                radius: [if theme.obs_mode { 0.0 } else { 14.0 }; 4],
                                border_color: [0.0; 4],
                                border_width: 0.0,
                                poly: [0, 0],
                            });
                        }

                        for (i, k) in rl.keys.iter().enumerate() {
                            if k.code == BODY {
                                text_colors.push([0.0; 4]); // mantém os índices alinhados com os labels
                                let (qrect, qpoly) = quad_geom(k);
                                quads.push(Quad {
                                    rect: qrect,
                                    color: theme.mouse_body,
                                    radius: k.radius.unwrap_or([theme.corner_radius; 4]),
                                    border_color: theme.border_up,
                                    border_width: theme.border_width,
                                    poly: qpoly,
                                });
                                continue;
                            }
                            let target = if down[k.code as usize] { 1.0 } else { 0.0 };
                            let l = &mut level[i];
                            let step = dt / fade;
                            if *l < target {
                                *l = (*l + step).min(target);
                            } else if *l > target {
                                *l = (*l - step).max(target);
                            }
                            if *l != target {
                                animating = true;
                            }
                            text_colors.push(lerp4(theme.text_up, theme.text_down, *l));
                            // Botões do mouse e roda têm cores próprias no tema (aba Cores > Mouse)
                            let (fill_up, fill_down) = if k.code >= 0x200 {
                                (theme.mouse_up, theme.mouse_down)
                            } else {
                                (theme.key_up, theme.key_down)
                            };
                            let (qrect, qpoly) = quad_geom(k);
                            quads.push(Quad {
                                rect: qrect,
                                color: lerp4(fill_up, fill_down, *l),
                                radius: k.radius.unwrap_or([theme.corner_radius; 4]),
                                border_color: lerp4(theme.border_up, theme.border_down, *l),
                                // Espessura: de `border_width` (solta) até `border_width_down` (pressionada)
                                border_width: theme.border_width
                                    + (theme.border_width_down.unwrap_or(theme.border_width) - theme.border_width) * *l,
                                poly: qpoly,
                            });
                        }

                        let t_render = Instant::now();
                        overlay.render(&quads, &text_colors);
                        let spent = t_render.elapsed();
                        if spent > Duration::from_millis(30) {
                            vlog!("[render] lento: {:.1} ms", spent.as_secs_f64() * 1000.0);
                        }

                        if let Some(t) = pending.take() {
                            vlog!(
                                "   -> latência até entregar o frame ao DWM: {:.2} ms",
                                t.elapsed().as_secs_f64() * 1000.0
                            );
                        }

                        animating_prev = animating;
                        dirty = animating;
                    }

                    // Idle: dorme até o próximo tick (topmost / tema / fim do flash da roda).
                    // Animando: ~60 FPS.
                    let mut wake = next_top.min(next_theme_check);
                    for t in wheel_until.iter().flatten() {
                        wake = wake.min(*t);
                    }
                    if let Some(t0) = pos_save_at {
                        wake = wake.min(t0 + Duration::from_millis(300));
                    }
                    if down.iter().any(|d| *d) {
                        wake = wake.min(next_resync); // só confere enquanto há algo pressionado
                    }
                    elwt.set_control_flow(if dirty {
                        ControlFlow::WaitUntil(now + Duration::from_millis(16))
                    } else {
                        ControlFlow::WaitUntil(wake)
                    });
                }
                _ => {}
            }
        })
        .expect("erro no event loop");
}