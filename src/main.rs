mod input;
mod layout;
mod overlay;

use std::time::{Duration, Instant};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{Event, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoopBuilder};
use winit::window::{WindowBuilder, WindowLevel};

use input::InputEvent;
use layout::{GAP, MARGIN, PITCH};
use overlay::{Overlay, Quad};

const W: u32 = 1100;
const H: u32 = 320;

const COLOR_UP: [f32; 4] = [0.12, 0.12, 0.14, 0.70];
const COLOR_DOWN: [f32; 4] = [0.00, 0.67, 1.00, 0.95];
const TEXT_UP: [f32; 4] = [0.80, 0.80, 0.85, 1.00];
const TEXT_DOWN: [f32; 4] = [1.00, 1.00, 1.00, 1.00];
const FADE_SECS: f32 = 0.08;

fn lerp4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn main() {
    let event_loop = EventLoopBuilder::<InputEvent>::with_user_event()
        .build()
        .expect("falha ao criar event loop");

    let window = WindowBuilder::new()
        .with_title("NohBoard-rs")
        .with_decorations(false)
        .with_resizable(false)
        .with_inner_size(PhysicalSize::new(W, H))
        .with_position(PhysicalPosition::new(100, 100))
        .with_window_level(WindowLevel::AlwaysOnTop)
        .build(&event_loop)
        .expect("falha ao criar janela");
    let _ = window.set_cursor_hittest(false);

    let hwnd = match window.window_handle().expect("window handle").as_raw() {
        RawWindowHandle::Win32(h) => h.hwnd.get(),
        _ => unreachable!("somente Windows"),
    };

    // Logs no console só com --verbose: println! pode BLOQUEAR (QuickEdit/seleção
    // no console pausa a saída) e congelaria o loop principal.
    let verbose = std::env::args().any(|a| a == "--verbose");

    // --font caminho\para\fonte.ttf  (opcional; sem isso usa a fonte padrão do sistema)
    let args: Vec<String> = std::env::args().collect();
    let font_path = args
        .iter()
        .position(|a| a == "--font")
        .and_then(|i| args.get(i + 1))
        .map(|s| s.as_str());

    let mut overlay = Overlay::new(hwnd, W, H, font_path);
    input::spawn(event_loop.create_proxy());

    let keys = layout::abnt2();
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
    let mut text_colors: Vec<[f32; 4]> = Vec::with_capacity(keys.len());
    let mut down = [false; 0x210];
    let mut level = vec![0.0f32; keys.len()];
    let mut quads: Vec<Quad> = Vec::with_capacity(keys.len());

    let mut dirty = true;
    let mut animating_prev = false;
    let mut last_frame = Instant::now();
    let mut pending: Option<Instant> = None; // instante do 1º evento ainda não desenhado
    let mut next_top = Instant::now() + Duration::from_secs(1);

    println!("NohBoard-rs rodando. Sair: Ctrl esquerdo + Shift esquerdo + F12 (ou Ctrl+C no console).");

    event_loop
        .run(move |event, elwt| {
            let _keep_alive = &window;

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

                    if dirty {
                        let dt = if animating_prev {
                            now.duration_since(last_frame).as_secs_f32().min(0.05)
                        } else {
                            1.0 / 60.0
                        };
                        last_frame = now;

                        let mut animating = false;
                        quads.clear();
                        text_colors.clear();
                        for (i, k) in keys.iter().enumerate() {
                            let target = if down[k.code as usize] { 1.0 } else { 0.0 };
                            let l = &mut level[i];
                            let step = dt / FADE_SECS;
                            if *l < target {
                                *l = (*l + step).min(target);
                            } else if *l > target {
                                *l = (*l - step).max(target);
                            }
                            if *l != target {
                                animating = true;
                            }
                            text_colors.push(lerp4(TEXT_UP, TEXT_DOWN, *l));
                            quads.push(Quad {
                                rect: [
                                    MARGIN + k.x * PITCH,
                                    MARGIN + k.y * PITCH,
                                    k.w * PITCH - GAP,
                                    k.h * PITCH - GAP,
                                ],
                                color: lerp4(COLOR_UP, COLOR_DOWN, *l),
                                radius: 8.0,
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

                    // Idle: dorme até o próximo tick de topmost. Animando: ~60 FPS.
                    elwt.set_control_flow(if dirty {
                        ControlFlow::WaitUntil(now + Duration::from_millis(16))
                    } else {
                        ControlFlow::WaitUntil(next_top)
                    });
                }
                _ => {}
            }
        })
        .expect("erro no event loop");
}