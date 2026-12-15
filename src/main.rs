#![windows_subsystem = "windows"] // sem janela de console

use std::collections::VecDeque;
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
use winit::window::WindowBuilder;

use windows_sys::Win32::Foundation::{GetLastError, FILETIME, POINT};
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, GetProcessTimes};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, MapVirtualKeyW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetCursorPos, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

use input::InputEvent;
use layout::{Layout, ResolvedLayout, TrackShape, BODY, MOUSE_MOVE, WHEEL_UP};
use overlay::{Overlay, Quad};
use theme::Theme;

/// Quanto tempo a "tecla" de scroll fica acesa a cada tick da roda.
const WHEEL_FLASH: Duration = Duration::from_millis(120);

/// Rastreador de movimento do mouse: quantas contagens do sensor levam o ponto do centro até a
/// borda da tecla (com sensibilidade 1.0), duração do rastro (s) e intervalo mínimo entre quadros
/// causados só por movimento (16 ms = ~60 quadros/s).
const TRACK_RANGE: f32 = 1200.0;
const TRACK_TRAIL: f32 = 0.45;
const TRACK_FRAME: Duration = Duration::from_millis(16);

/// Intervalo com que o overlay confere se theme.json / layout .json mudaram.
const RELOAD_POLL: Duration = Duration::from_millis(30);

fn lerp4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

/// Tempo total de CPU (kernel + usuário) deste processo, em unidades de 100 ns.
fn cpu_time_100ns() -> u64 {
    unsafe {
        let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut c, mut e, mut k, mut u) = (z, z, z, z);
        GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u);
        let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        ft(k) + ft(u)
    }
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

/// Liga a captura de movimento do mouse só se o layout tem a tecla de rastreador.
/// Raio dos cantos do ponto conforme a forma (`half` = metade do lado).
fn dot_corner(shape: TrackShape, half: f32) -> f32 {
    match shape {
        TrackShape::Circle => half,
        TrackShape::Square => 0.0,
        TrackShape::Rounded => half * 0.4,
    }
}

/// Ponto do rastro (quadrado de meio-lado `half` em x,y, com cantos `corner`). Respeita o limite de
/// quads do overlay.
fn trail_dot(quads: &mut Vec<Quad>, limit: usize, x: f32, y: f32, half: f32, corner: f32, color: [f32; 4]) {
    if quads.len() >= limit {
        return;
    }
    quads.push(Quad {
        rect: [x - half, y - half, half * 2.0, half * 2.0],
        color,
        radius: [corner; 4],
        border_color: [0.0; 4],
        border_width: 0.0,
        poly: [0, 0],
    });
}

/// Estado de uma tecla de rastreador: posição do ponto (-1..1 em cada eixo, 0 = centro; fica onde
/// parou até o mouse movê-lo) e as últimas posições, que formam o rastro.
#[derive(Default)]
struct Track {
    pos: (f32, f32),
    trail: VecDeque<(Instant, (f32, f32))>,
}

fn new_tracks(rl: &ResolvedLayout) -> Vec<Track> {
    (0..rl.keys.len()).map(|_| Track::default()).collect()
}

fn sync_tracker(rl: &ResolvedLayout) -> bool {
    let on = rl.keys.iter().any(|k| k.code == MOUSE_MOVE);
    input::set_tracking(on);
    on
}

fn font_changed(a: &Theme, b: &Theme) -> bool {
    a.font_family != b.font_family
        || a.font_file != b.font_file
        || a.font_weight != b.font_weight
        || a.font_size != b.font_size
        || a.font_size_down != b.font_size_down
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
            .map(|k| {
                let up = k.style.font_scale.unwrap_or(1.0);
                let down = k.style.font_scale_down.unwrap_or(up);
                (k.label.as_str(), k.rect, up, down)
            })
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
        .build(&event_loop)
        .expect("falha ao criar janela");

    let hwnd = match window.window_handle().expect("window handle").as_raw() {
        RawWindowHandle::Win32(h) => h.hwnd.get(),
        _ => unreachable!("somente Windows"),
    };

    let mut overlay = Overlay::new(hwnd, rl.width, rl.height);
    let ctx_proxy = event_loop.create_proxy();
    input::spawn(event_loop.create_proxy());

    // Ícone da bandeja (precisa viver até o fim do loop)
    let tray = match tray::create(event_loop.create_proxy(), theme.locked) {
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
    let mut has_tracker = sync_tracker(&rl);
    let mut tracks: Vec<Track> = new_tracks(&rl); // um por tecla do layout (só as de rastreador são usadas)
    let mut next_track = Instant::now();

    let mut wheel_until: [Option<Instant>; 2] = [None, None];
    let mut quads: Vec<Quad> = Vec::with_capacity(rl.keys.len() + 1);
    let mut text_colors: Vec<[f32; 4]> = Vec::with_capacity(rl.keys.len());
    let mut text_levels: Vec<f32> = Vec::with_capacity(rl.keys.len());

    let mut dirty = true;
    let mut animating_prev = false;
    let mut last_frame = Instant::now();
    let mut pending: Option<Instant> = None; // instante do 1º evento ainda não desenhado
    let mut next_resync = Instant::now() + Duration::from_millis(250);
    // Estatísticas de desempenho (só com --verbose): resumo no log a cada 10 s
    let verbose = LOG.get().is_some();
    let mut next_perf = Instant::now() + Duration::from_secs(10);
    let (mut p_events, mut p_lat_n, mut p_rnd_n) = (0u32, 0u32, 0u32);
    let (mut p_lat_sum, mut p_lat_max) = (0.0f64, 0.0f64);
    let (mut p_rnd_sum, mut p_rnd_max) = (0.0f64, 0.0f64);
    let mut p_cpu0 = cpu_time_100ns();
    let mut p_wall0 = Instant::now();
    let mut next_theme_check = Instant::now() + RELOAD_POLL;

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
                        p_events += 1;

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
                // Só acorda o loop: o movimento acumulado é lido no AboutToWait (ver rastreador)
                Event::UserEvent(InputEvent::Move) => {}
                Event::UserEvent(InputEvent::OpenSettings) => open_settings(&mut settings_child, None),
                Event::UserEvent(InputEvent::OpenEditor) => open_settings(&mut settings_child, Some("layout")),
                Event::UserEvent(InputEvent::BringFront) => overlay.bring_to_front(),
                Event::UserEvent(InputEvent::ToggleLock) => {
                    theme.locked = !theme.locked;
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
                        (MouseButton::Right, ElementState::Released) => {
                            drag = None;
                            // O menu roda em outra thread: o overlay segue atualizando enquanto ele está aberto
                            tray::show_context_menu(ctx_proxy.clone(), theme.locked);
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

                    // Resumo de desempenho no log (a cada 10 s, só com --verbose)
                    if verbose && now >= next_perf {
                        let wall = now.duration_since(p_wall0).as_secs_f64().max(0.001);
                        let cpu = cpu_time_100ns();
                        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
                        let cpu_pct = (cpu.saturating_sub(p_cpu0) as f64 / 1e7) / wall / cores * 100.0;
                        let avg = |sum: f64, n: u32| if n > 0 { sum / n as f64 } else { 0.0 };
                        vlog!(
                            "[perf] {:.0}s: {} eventos | evento->tela: média {:.2} ms, máx {:.2} ms ({} quadros) | desenho: média {:.2} ms, máx {:.2} ms | CPU do kbview: {:.2}%",
                            wall,
                            p_events,
                            avg(p_lat_sum, p_lat_n),
                            p_lat_max,
                            p_lat_n,
                            avg(p_rnd_sum, p_rnd_n),
                            p_rnd_max,
                            cpu_pct
                        );
                        p_events = 0;
                        p_lat_n = 0;
                        p_rnd_n = 0;
                        p_lat_sum = 0.0;
                        p_lat_max = 0.0;
                        p_rnd_sum = 0.0;
                        p_rnd_max = 0.0;
                        p_cpu0 = cpu;
                        p_wall0 = now;
                        next_perf = now + Duration::from_secs(10);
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
                        next_theme_check = now + RELOAD_POLL;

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
                                        if let Some(t) = &tray {
                                            t.set_locked(new_theme.locked);
                                        }
                                        drag = None;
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
                        if cur_path != layout_path {
                            layout_path = cur_path;
                            layout_mtime = lm;
                            rl = load_layout(&theme.layout);
                            apply_layout(&mut overlay, &rl, &mut level);
                            has_tracker = sync_tracker(&rl);
                            tracks = new_tracks(&rl);
                            dirty = true;
                        } else if lm != layout_mtime {
                            // Se a leitura falhar (arquivo em uso), mantém o layout atual e
                            // NÃO atualiza layout_mtime: tenta de novo no próximo tick.
                            if let Ok(l) = Layout::load(&theme.layout) {
                                layout_mtime = lm;
                                rl = l.resolve();
                                apply_layout(&mut overlay, &rl, &mut level);
                                has_tracker = sync_tracker(&rl);
                                tracks = new_tracks(&rl);
                                dirty = true;
                            }
                        }
                    }

                    // Rastreador de movimento do mouse: soma o movimento acumulado à posição do ponto
                    // (que fica onde parou) e guarda o rastro. Quadros causados só por movimento saem a
                    // cada TRACK_FRAME, no mínimo; parado e sem rastro a apagar, o overlay não redesenha.
                    if has_tracker && now >= next_track {
                        let (dx, dy) = input::take_motion();
                        let fading = tracks.iter().any(|t| !t.trail.is_empty());
                        if dx != 0 || dy != 0 || fading {
                            for (i, k) in rl.keys.iter().enumerate() {
                                if k.code != MOUSE_MOVE {
                                    continue;
                                }
                                let Some(tr) = tracks.get_mut(i) else { continue };
                                if dx != 0 || dy != 0 {
                                    let gain = k.style.track_gain.unwrap_or(1.0).max(0.05);
                                    let old = tr.pos;
                                    tr.pos.0 = (tr.pos.0 + dx as f32 * gain / TRACK_RANGE).clamp(-1.0, 1.0);
                                    tr.pos.1 = (tr.pos.1 + dy as f32 * gain / TRACK_RANGE).clamp(-1.0, 1.0);
                                    if tr.pos != old {
                                        tr.trail.push_back((now, tr.pos));
                                    }
                                }
                                while tr
                                    .trail
                                    .front()
                                    .map_or(false, |(t, _)| now.duration_since(*t).as_secs_f32() > TRACK_TRAIL)
                                {
                                    tr.trail.pop_front();
                                }
                            }
                            next_track = now + TRACK_FRAME;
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
                        text_levels.clear();

                        // Fundo opaco de cor sólida (o Chroma Key do OBS remove essa cor)
                        quads.push(Quad {
                            rect: [0.0, 0.0, rl.width as f32, rl.height as f32],
                            color: [theme.obs_color[0], theme.obs_color[1], theme.obs_color[2], 1.0],
                            radius: [0.0; 4],
                            border_color: [0.0; 4],
                            border_width: 0.0,
                            poly: [0, 0],
                        });

                        for (i, k) in rl.keys.iter().enumerate() {
                            if k.code == MOUSE_MOVE {
                                // Rastreador: a tecla é um quadrado (cores do mouse) e o ponto anda dentro dele,
                                // ficando onde parou. Atrás do ponto, um rastro que some.
                                text_colors.push([0.0; 4]); // mantém os índices alinhados com os labels
                                text_levels.push(0.0);
                                let bw = if k.style.no_border { 0.0 } else { theme.border_width };
                                quads.push(Quad {
                                    rect: k.rect,
                                    color: theme.mouse_up,
                                    radius: k.radius.unwrap_or([theme.corner_radius; 4]),
                                    border_color: theme.border_up,
                                    border_width: bw,
                                    poly: [0, 0],
                                });
                                let (cx, cy) = (k.rect[0] + k.rect[2] / 2.0, k.rect[1] + k.rect[3] / 2.0);
                                let shape = k.style.track_shape;
                                let max_half = k.rect[2].min(k.rect[3]) / 2.0;
                                let dot_r = k
                                    .style
                                    .track_dot
                                    .map(|d| (d / 2.0).max(1.0))
                                    .unwrap_or((max_half * 0.12).max(3.0))
                                    .min(max_half);
                                let (tx, ty) = (
                                    (k.rect[2] / 2.0 - dot_r - bw).max(0.0),
                                    (k.rect[3] / 2.0 - dot_r - bw).max(0.0),
                                );
                                let limit = 256usize.saturating_sub(rl.keys.len() - i);
                                let mc = theme.mouse_down;
                                let (pos, trail) = match tracks.get(i) {
                                    Some(t) => (t.pos, Some(&t.trail)),
                                    None => ((0.0, 0.0), None),
                                };
                                let mut prev: Option<(f32, f32, f32)> = None; // x, y, brilho
                                for (t, p) in trail.into_iter().flatten() {
                                    let age = now.duration_since(*t).as_secs_f32();
                                    let f = (1.0 - age / TRACK_TRAIL).clamp(0.0, 1.0);
                                    let (x, y) = (cx + p.0 * tx, cy + p.1 * ty);
                                    // Liga um ponto ao anterior com pontos intermediários (sem buracos em movimento rápido)
                                    let (px, py, pf) = prev.unwrap_or((x, y, f));
                                    let steps = (((x - px).hypot(y - py) / (dot_r * 0.9)).ceil() as usize).clamp(1, 6);
                                    for st in 1..=steps {
                                        let u = st as f32 / steps as f32;
                                        let sf = pf + (f - pf) * u;
                                        let hh = (dot_r * (0.35 + 0.65 * sf)).max(0.75);
                                        trail_dot(
                                            &mut quads,
                                            limit,
                                            px + (x - px) * u,
                                            py + (y - py) * u,
                                            hh,
                                            dot_corner(shape, hh),
                                            [mc[0], mc[1], mc[2], mc[3] * sf * sf],
                                        );
                                    }
                                    prev = Some((x, y, f));
                                }
                                trail_dot(&mut quads, limit, cx + pos.0 * tx, cy + pos.1 * ty, dot_r, dot_corner(shape, dot_r), mc);
                                continue;
                            }
                            if k.code == BODY {
                                text_colors.push([0.0; 4]); // mantém os índices alinhados com os labels
                                text_levels.push(0.0);
                                let (qrect, qpoly) = quad_geom(k);
                                quads.push(Quad {
                                    rect: qrect,
                                    color: theme.mouse_body,
                                    radius: k.radius.unwrap_or([theme.corner_radius; 4]),
                                    border_color: theme.border_up,
                                    border_width: if k.style.no_border { 0.0 } else { theme.border_width },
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
                            text_levels.push(*l);
                            // Botões do mouse e roda têm cores próprias no tema (aba Cores > Mouse)
                            let (fill_up, fill_down) = if k.code >= 0x200 {
                                (theme.mouse_up, theme.mouse_down)
                            } else {
                                (theme.key_up, theme.key_down)
                            };
                            // Bordas por tecla: "sem borda" zera sempre; "sem borda ao pressionar" zera só ao apertar
                            let bw_up = if k.style.no_border { 0.0 } else { theme.border_width };
                            let bw_down = if k.style.no_border || k.style.no_border_down {
                                0.0
                            } else {
                                theme.border_width_down.unwrap_or(theme.border_width)
                            };
                            let (qrect, qpoly) = quad_geom(k);
                            quads.push(Quad {
                                rect: qrect,
                                color: lerp4(fill_up, fill_down, *l),
                                radius: k.radius.unwrap_or([theme.corner_radius; 4]),
                                border_color: lerp4(theme.border_up, theme.border_down, *l),
                                // Espessura: de `border_width` (solta) até `border_width_down` (pressionada)
                                border_width: bw_up + (bw_down - bw_up) * *l,
                                poly: qpoly,
                            });
                        }

                        let t_render = Instant::now();
                        overlay.render(&quads, &text_colors, &text_levels);
                        let spent = t_render.elapsed();
                        if verbose {
                            let ms = spent.as_secs_f64() * 1000.0;
                            p_rnd_n += 1;
                            p_rnd_sum += ms;
                            p_rnd_max = p_rnd_max.max(ms);
                        }
                        if spent > Duration::from_millis(30) {
                            vlog!("[render] lento: {:.1} ms", spent.as_secs_f64() * 1000.0);
                        }

                        if let Some(t) = pending.take() {
                            let ms = t.elapsed().as_secs_f64() * 1000.0;
                            if verbose {
                                p_lat_n += 1;
                                p_lat_sum += ms;
                                p_lat_max = p_lat_max.max(ms);
                            }
                            vlog!("   -> latência até entregar o frame ao DWM: {:.2} ms", ms);
                        }

                        animating_prev = animating;
                        dirty = animating;
                    }

                    // Idle: dorme até o próximo tick (topmost / tema / fim do flash da roda).
                    // Animando: ~60 FPS.
                    let mut wake = next_theme_check;
                    for t in wheel_until.iter().flatten() {
                        wake = wake.min(*t);
                    }
                    if let Some(t0) = pos_save_at {
                        wake = wake.min(t0 + Duration::from_millis(300));
                    }
                    if down.iter().any(|d| *d) {
                        wake = wake.min(next_resync); // só confere enquanto há algo pressionado
                    }
                    if has_tracker && tracks.iter().any(|t| !t.trail.is_empty()) {
                        wake = wake.min(next_track); // rastro ainda sumindo
                    }
                    if verbose {
                        wake = wake.min(next_perf);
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