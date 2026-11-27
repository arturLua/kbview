//! Ícone na bandeja do sistema (menu: "Editar layout...", "Propriedades...", travar, "Sair")
//! e o menu de contexto da própria janela do overlay (botão direito, quando destravada).
//! Os cliques viram InputEvent::{OpenEditor, OpenSettings, ToggleLock, Quit} no loop do winit.

use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use winit::event_loop::EventLoopProxy;

use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DestroyMenu, DestroyWindow, GetCursorPos, PostMessageW,
    SetForegroundWindow, TrackPopupMenu, MF_GRAYED, MF_SEPARATOR, MF_STRING, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    WM_NULL, WS_POPUP,
};

use crate::input::InputEvent;

/// Mantém o ícone vivo e permite trocar o texto do item de travar/destravar.
pub struct Tray {
    _icon: TrayIcon,
    lock_item: MenuItem,
    top_item: MenuItem,
    obs_item: MenuItem,
}

impl Tray {
    pub fn set_locked(&self, locked: bool) {
        self.lock_item.set_text(lock_text(locked));
    }

    pub fn set_topmost(&self, on: bool) {
        self.top_item.set_text(top_text(on));
    }

    pub fn set_obs(&self, on: bool) {
        self.obs_item.set_text(obs_text(on));
    }
}

fn lock_text(locked: bool) -> &'static str {
    if locked {
        "Destravar posição (permitir mover)"
    } else {
        "Travar posição (clicar através)"
    }
}

fn obs_text(on: bool) -> &'static str {
    if on {
        "Desativar Modo OBS"
    } else {
        "Ativar Modo OBS (fundo sólido para Chroma Key)"
    }
}

fn top_text(on: bool) -> &'static str {
    if on {
        "Desativar 'sempre no topo'"
    } else {
        "Ativar 'sempre no topo'"
    }
}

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
/// `Tray` retornado deve ficar vivo enquanto o app roda.
pub fn create(proxy: EventLoopProxy<InputEvent>, locked: bool, topmost: bool, obs: bool) -> Result<Tray, String> {
    let menu = Menu::new();
    let editor = MenuItem::new("Editar layout...", true, None);
    let props = MenuItem::new("Propriedades...", true, None);
    let lock = MenuItem::new(lock_text(locked), true, None);
    let top = MenuItem::new(top_text(topmost), true, None);
    let back = MenuItem::new("Enviar para trás das outras janelas", true, None);
    let front = MenuItem::new("Trazer para a frente", true, None);
    let obs_item = MenuItem::new(obs_text(obs), true, None);
    let quit = MenuItem::new("Sair", true, None);
    menu.append(&editor).map_err(|e| e.to_string())?;
    menu.append(&props).map_err(|e| e.to_string())?;
    menu.append(&PredefinedMenuItem::separator()).map_err(|e| e.to_string())?;
    menu.append(&top).map_err(|e| e.to_string())?;
    menu.append(&back).map_err(|e| e.to_string())?;
    menu.append(&front).map_err(|e| e.to_string())?;
    menu.append(&obs_item).map_err(|e| e.to_string())?;
    menu.append(&lock).map_err(|e| e.to_string())?;
    menu.append(&PredefinedMenuItem::separator()).map_err(|e| e.to_string())?;
    menu.append(&quit).map_err(|e| e.to_string())?;

    let map = vec![
        (editor.id().clone(), InputEvent::OpenEditor),
        (props.id().clone(), InputEvent::OpenSettings),
        (top.id().clone(), InputEvent::ToggleTopmost),
        (back.id().clone(), InputEvent::SendBack),
        (front.id().clone(), InputEvent::BringFront),
        (obs_item.id().clone(), InputEvent::ToggleObs),
        (lock.id().clone(), InputEvent::ToggleLock),
        (quit.id().clone(), InputEvent::Quit),
    ];
    let proxy = Mutex::new(proxy);

    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        if let Some((_, ev)) = map.iter().find(|(id, _)| *id == e.id) {
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(*ev); // também acorda o loop do winit
            }
        }
    }));

    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("kbview")
        .with_icon(make_icon()?)
        .build()
        .map_err(|e| e.to_string())?;

    Ok(Tray { _icon: icon, lock_item: lock, top_item: top, obs_item })
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Só um menu de contexto aberto por vez.
static MENU_OPEN: AtomicBool = AtomicBool::new(false);

/// Menu de contexto do overlay (botão direito sobre a janela destravada), em Win32 puro.
///
/// Roda numa THREAD PRÓPRIA, com uma janelinha invisível como dona do menu. Assim o loop
/// principal continua atualizando as teclas enquanto o menu está aberto (um menu modal dentro
/// do loop congelava o overlay) e o menu fecha normalmente ao clicar fora. A escolha volta ao
/// loop como InputEvent pelo proxy.
pub fn show_context_menu(proxy: EventLoopProxy<InputEvent>, topmost: bool, obs: bool) {
    if MENU_OPEN.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new().name("ctxmenu".into()).spawn(move || {
        let ev = unsafe { run_context_menu(topmost, obs) };
        MENU_OPEN.store(false, Ordering::SeqCst);
        if let Some(ev) = ev {
            let _ = proxy.send_event(ev);
        }
    });
    if spawned.is_err() {
        MENU_OPEN.store(false, Ordering::SeqCst);
    }
}

unsafe fn run_context_menu(topmost: bool, obs: bool) -> Option<InputEvent> {
    // Janela invisível, só para ser dona do menu (precisa pertencer a esta thread)
    let class = wide("STATIC");
    let owner = CreateWindowExW(
        0,
        class.as_ptr(),
        null(),
        WS_POPUP,
        0,
        0,
        0,
        0,
        0,
        0,
        GetModuleHandleW(null()),
        null(),
    );
    if owner == 0 {
        return None;
    }
    let menu = CreatePopupMenu();
    if menu == 0 {
        DestroyWindow(owner);
        return None;
    }
    let add = |id: usize, text: &str| {
        let w = wide(text);
        AppendMenuW(menu, MF_STRING, id, w.as_ptr());
    };
    add(1, "Editar layout...");
    add(2, "Propriedades...");
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    add(5, top_text(topmost));
    // "Enviar para trás" não faz sentido enquanto a janela é sempre-no-topo
    let back = wide("Enviar para trás das outras janelas");
    AppendMenuW(menu, if topmost { MF_STRING | MF_GRAYED } else { MF_STRING }, 6, back.as_ptr());
    add(7, obs_text(obs));
    add(3, "Travar posição (clicar através)");
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    add(4, "Sair");

    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    // A dona do menu precisa estar em primeiro plano para o menu fechar ao clicar fora dele
    SetForegroundWindow(owner);
    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, owner, null());
    PostMessageW(owner, WM_NULL, 0, 0);
    DestroyMenu(menu);
    DestroyWindow(owner);

    match cmd {
        1 => Some(InputEvent::OpenEditor),
        2 => Some(InputEvent::OpenSettings),
        3 => Some(InputEvent::ToggleLock),
        4 => Some(InputEvent::Quit),
        5 => Some(InputEvent::ToggleTopmost),
        6 => Some(InputEvent::SendBack),
        7 => Some(InputEvent::ToggleObs),
        _ => None,
    }
}