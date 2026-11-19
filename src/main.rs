mod input;
mod layout;
mod overlay;
mod theme;

use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{Event, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoopBuilder};
use winit::window::{WindowBuilder, WindowLevel};

use input::InputEvent;
use layout::{GAP, MARGIN, PITCH};
use overlay::{Overlay, Quad};
use theme::Theme;

const W: u32 = 1100;
const H: u32 = 320;

fn lerp4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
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

fn main() {
    // Logs no console só com --verbose: println! pode BLOQUEAR (QuickEdit/seleção no
    // console pausa a saída) e congelaria o loop principal.
    let verbose = std::env::args().any(|a| a == "--verbose");

    let theme_path = Theme::path();
    let mut theme = Theme::load_from(&theme_path).unwrap_or_default();
    let mut theme_mtime = mtime(&theme_path);

    let event_loop = EventLoopBuilder::<InputEvent>::with_user_event()
        .build()
        .expect("falha ao criar event loop");

    let window = WindowBuilder::new()
        .with_title("kbview")
        .with_decorations(false)
        .with_resizable(false)
        .with_inner_size(PhysicalSize::new(W, H))
        .with_position(PhysicalPosition::new(theme.pos_x, theme.pos_y))
        .with_window_level(WindowLevel::AlwaysOnTop)
        .build(&event_loop)
        .expect("falha ao criar janela");
    let _ = window.set_cursor_hittest(false);

    let hwnd = match window.window_handle().expect("window handle").as_raw() {
        RawWindowHandle::Win32(h) => h.hwnd.get(),
        _ => unreachable!("somente Windows"),
    };

    let mut overlay = Overlay::new(hwnd, W, H);
    input::spawn(event_loop.create_proxy());

    let keys = layout::abnt2();
    overlay.apply_font(&theme);
    overlay.set_labels(
        &keys
            .iter()
            .map(|k| {
                (
                    k.label,
                    [
                        MARGIN + k.x * PITCH,
                        MARGIN + k.y * PITCH,
                        k.w * PITCH - GAP,
                        k.h * PITCH - GAP,
                    ],
                )
            })
            .collect::<Vec<_>>(),
    );

    let mut down = [false; 0x210];
    let mut level = vec![0.0f32; keys.len()];
    let mut quads: Vec<Quad> = Vec::with_capacity(keys.len() + 1);
    let mut text_colors: Vec<[f32; 4]> = Vec::with_capacity(keys.len());

    let mut dirty = true;
    let mut animating_prev = false;
    let mut last_frame = Instant::now();
    let mut pending: Option<Instant> = None; // instante do 1º evento ainda não desenhado
    let mut next_top = Instant::now() + Duration::from_secs(1);
    let mut next_theme_check = Instant::now() + Duration::from_millis(500);

    println!("kbview rodando. Sair: Ctrl esquerdo + Shift esquerdo + F12 (ou Ctrl+C no console).");
    println!("Tema: {}", theme_path.display());

    event_loop
        .run(move |event, elwt| {
            match event {
                Event::UserEvent(InputEvent::Key { code, down: d, t }) => {
                    let i = code as usize;
                    if i < down.len() && down[i] != d {
                        // só reage a mudança real de estado (ignora key repeat)
                        down[i] = d;
                        dirty = true;
                        pending.get_or_insert(t);

                        if verbose {
                            let name = keys
                                .iter()
                                .find(|k| k.code == code)
                                .map(|k| {
                                    if code >= 0x200 {
                                        format!("Mouse-{}", k.label)
                                    } else {
                                        k.label.to_string()
                                    }
                                })
                                .unwrap_or_else(|| format!("0x{code:03X}"));
                            println!(
                                "{:<8} {}   (captura -> loop: {:.2} ms)",
                                name,
                                if d { "DOWN" } else { "UP  " },
                                t.elapsed().as_secs_f64() * 1000.0
                            );
                        }

                        // Saída de emergência: LCtrl + LShift + F12
                        if d && down[0x1D] && down[0x2A] && down[0x58] {
                            elwt.exit();
                        }
                    }
                }
                Event::UserEvent(InputEvent::Wheel { delta }) => {
                    if verbose {
                        println!("Scroll   {}", if delta > 0 { "UP" } else { "DOWN" });
                    }
                }
                Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => elwt.exit(),

                Event::AboutToWait => {
                    let now = Instant::now();

                    if now >= next_top {
                        overlay.keep_topmost();
                        next_top = now + Duration::from_secs(1);
                    }

                    // Hot-reload do tema: um stat() a cada 500 ms (custo desprezível)
                    if now >= next_theme_check {
                        next_theme_check = now + Duration::from_millis(500);
                        let m = mtime(&theme_path);
                        if m != theme_mtime {
                            theme_mtime = m;
                            match Theme::load_from(&theme_path) {
                                Ok(new_theme) => {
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
                                    if verbose {
                                        println!("[tema] recarregado");
                                    }
                                }
                                Err(e) => {
                                    // Mantém o tema anterior se o JSON estiver inválido
                                    if verbose {
                                        eprintln!("[tema] erro ao ler, mantendo o anterior: {e}");
                                    }
                                }
                            }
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

                        if theme.background[3] > 0.001 {
                            quads.push(Quad {
                                rect: [0.0, 0.0, W as f32, H as f32],
                                color: theme.background,
                                radius: 14.0,
                            });
                        }

                        for (i, k) in keys.iter().enumerate() {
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
                            quads.push(Quad {
                                rect: [
                                    MARGIN + k.x * PITCH,
                                    MARGIN + k.y * PITCH,
                                    k.w * PITCH - GAP,
                                    k.h * PITCH - GAP,
                                ],
                                color: lerp4(theme.key_up, theme.key_down, *l),
                                radius: theme.corner_radius,
                            });
                        }

                        overlay.render(&quads, &text_colors);

                        if let Some(t) = pending.take() {
                            if verbose {
                                println!(
                                    "   -> latência até entregar o frame ao DWM: {:.2} ms",
                                    t.elapsed().as_secs_f64() * 1000.0
                                );
                            }
                        }

                        animating_prev = animating;
                        dirty = animating;
                    }

                    // Idle: dorme até o próximo tick (topmost / checagem do tema). Animando: ~60 FPS.
                    elwt.set_control_flow(if dirty {
                        ControlFlow::WaitUntil(now + Duration::from_millis(16))
                    } else {
                        ControlFlow::WaitUntil(next_top.min(next_theme_check))
                    });
                }
                _ => {}
            }
        })
        .expect("erro no event loop");
}