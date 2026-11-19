//! Ícone na bandeja do sistema com menu: "Propriedades..." e "Sair".
//! Os cliques do menu viram InputEvent::{OpenSettings, Quit} no loop do winit.

use std::sync::Mutex;

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use winit::event_loop::EventLoopProxy;

use crate::input::InputEvent;

/// Distância assinada até um retângulo arredondado (centro cx,cy; meia-largura hx,hy).
fn sd_round_rect(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hx + r;
    let qy = (py - cy).abs() - hy + r;
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

/// Ícone 32x32 desenhado em código: uma "tecla" azul com miolo escuro.
fn make_icon() -> Result<Icon, String> {
    const N: u32 = 32;
    let mut rgba = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let outer = sd_round_rect(px, py, 16.0, 16.0, 13.0, 13.0, 6.0);
            let inner = sd_round_rect(px, py, 16.0, 16.0, 8.5, 8.5, 3.0);
            let alpha = ((0.5 - outer).clamp(0.0, 1.0) * 255.0) as u8;
            let (r, g, b) = if inner < 0.0 { (24, 26, 32) } else { (0, 170, 255) };
            rgba.extend_from_slice(&[r, g, b, alpha]);
        }
    }
    Icon::from_rgba(rgba, N, N).map_err(|e| e.to_string())
}

/// Cria o ícone. Precisa ser chamado na thread principal (a do loop do winit) e o
/// TrayIcon retornado deve ficar vivo enquanto o app roda.
pub fn create(proxy: EventLoopProxy<InputEvent>) -> Result<TrayIcon, String> {
    let menu = Menu::new();
    let open = MenuItem::new("Propriedades...", true, None);
    let quit = MenuItem::new("Sair", true, None);
    menu.append(&open).map_err(|e| e.to_string())?;
    menu.append(&PredefinedMenuItem::separator()).map_err(|e| e.to_string())?;
    menu.append(&quit).map_err(|e| e.to_string())?;

    let open_id = open.id().clone();
    let quit_id = quit.id().clone();
    let proxy = Mutex::new(proxy);

    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        let ev = if e.id == open_id {
            Some(InputEvent::OpenSettings)
        } else if e.id == quit_id {
            Some(InputEvent::Quit)
        } else {
            None
        };
        if let Some(ev) = ev {
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(ev); // também acorda o loop do winit
            }
        }
    }));

    TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("kbview")
        .with_icon(make_icon()?)
        .build()
        .map_err(|e| e.to_string())
}
