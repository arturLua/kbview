//! Captura global de teclado/mouse via Raw Input (RIDEV_INPUTSINK).
//! Roda em thread própria com message loop; envia eventos ao loop principal
//! pelo EventLoopProxy do winit (que também acorda o loop).

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::null;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::Instant;

use winit::event_loop::EventLoopProxy;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
    TranslateMessage, HWND_MESSAGE, MSG, WNDCLASSW,
};

use crate::layout::{EXT, MOUSE_BASE};

const WM_INPUT: u32 = 0x00FF;
const RID_INPUT: u32 = 0x1000_0003;
const RIDEV_INPUTSINK: u32 = 0x0000_0100;
const RIM_TYPEMOUSE: u32 = 0;
const RIM_TYPEKEYBOARD: u32 = 1;
const RI_KEY_BREAK: u16 = 1;
const RI_KEY_E0: u16 = 2;
const RI_KEY_E1: u16 = 4;

#[derive(Debug, Clone, Copy)]
pub enum InputEvent {
    /// code = scancode (| 0x100 se estendida) ou 0x200+n para botões do mouse
    Key { code: u16, down: bool, t: Instant },
    Wheel { delta: i16 },
    /// Há movimento acumulado do mouse para ler com `take_motion()` (só acordo: os deltas ficam nos atômicos)
    Move,
    /// Enviados pelo menu da bandeja (ver tray.rs)
    OpenSettings,
    OpenEditor, // abre o painel direto na aba Layout
    ToggleLock, // trava/destrava a posição (impede arrastar a janela)
    BringFront, // traz a janela para a frente das outras
    Quit,
}

// ---- Rastreador de movimento do mouse ----
// O mouse gera 500-1000+ eventos/s. Em vez de mandar um InputEvent por movimento, a thread de
// captura soma os deltas nestes atômicos e só acorda o loop principal se ele ainda não foi avisado.
static TRACKING: AtomicBool = AtomicBool::new(false);
static MOVE_PENDING: AtomicBool = AtomicBool::new(false);
static MOVE_DX: AtomicI32 = AtomicI32::new(0);
static MOVE_DY: AtomicI32 = AtomicI32::new(0);

/// Liga/desliga a captura do movimento (só ligada quando o layout tem a tecla de rastreador).
pub fn set_tracking(on: bool) {
    TRACKING.store(on, Ordering::SeqCst);
    if !on {
        MOVE_PENDING.store(false, Ordering::SeqCst);
        MOVE_DX.store(0, Ordering::SeqCst);
        MOVE_DY.store(0, Ordering::SeqCst);
    }
}

/// Devolve (e zera) o movimento acumulado desde a última chamada, em contagens do sensor.
pub fn take_motion() -> (i32, i32) {
    MOVE_PENDING.store(false, Ordering::SeqCst);
    (MOVE_DX.swap(0, Ordering::SeqCst), MOVE_DY.swap(0, Ordering::SeqCst))
}

thread_local! {
    static PROXY: RefCell<Option<EventLoopProxy<InputEvent>>> = const { RefCell::new(None) };
}

fn send(ev: InputEvent) {
    PROXY.with(|p| {
        if let Some(p) = p.borrow().as_ref() {
            let _ = p.send_event(ev);
        }
    });
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_INPUT {
        on_raw_input(lp);
    }
    // Obrigatório chamar DefWindowProc em WM_INPUT (limpeza interna do Windows)
    DefWindowProcW(hwnd, msg, wp, lp)
}

unsafe fn on_raw_input(lp: LPARAM) {
    let t = Instant::now();

    // RAWINPUT na pilha: sem alocação por evento (teclado/mouse cabem folgado)
    let mut raw: RAWINPUT = zeroed();
    let mut size = size_of::<RAWINPUT>() as u32;
    let r = GetRawInputData(
        lp as HRAWINPUT,
        RID_INPUT,
        &mut raw as *mut RAWINPUT as *mut c_void,
        &mut size,
        size_of::<RAWINPUTHEADER>() as u32,
    );
    if r == u32::MAX {
        return;
    }

    match raw.header.dwType {
        RIM_TYPEKEYBOARD => {
            let kb = raw.data.keyboard;
            let make = kb.MakeCode;
            let flags = kb.Flags;

            if make == 0 || make == 0xFF {
                return; // overrun / evento inválido
            }
            if flags & RI_KEY_E1 != 0 {
                return; // Pause/Break (sequência E1) - ignorado no protótipo
            }
            let ext = flags & RI_KEY_E0 != 0;
            // "Shifts fantasmas": o Windows injeta LShift/RShift falsos (E0 + 0x2A/0x36)
            // ao redor de PrintScreen, Insert, Home, setas etc. Ignorar.
            if ext && (make == 0x2A || make == 0x36) {
                return;
            }
            let down = flags & RI_KEY_BREAK == 0;
            let code = make | if ext { EXT } else { 0 };
            send(InputEvent::Key { code, down, t });
        }
        RIM_TYPEMOUSE => {
            let m = raw.data.mouse;
            // Movimento relativo (o absoluto, de tablets/área remota, é ignorado)
            if TRACKING.load(Ordering::Relaxed)
                && (m.usFlags as u32 & 1) == 0
                && (m.lLastX != 0 || m.lLastY != 0)
            {
                MOVE_DX.fetch_add(m.lLastX, Ordering::SeqCst);
                MOVE_DY.fetch_add(m.lLastY, Ordering::SeqCst);
                if !MOVE_PENDING.swap(true, Ordering::SeqCst) {
                    send(InputEvent::Move);
                }
            }
            let bf = m.Anonymous.Anonymous.usButtonFlags;
            let bd = m.Anonymous.Anonymous.usButtonData;
            if bf == 0 {
                return; // só movimento: ignorado (barato)
            }
            // (flag_down, flag_up) para L, R, M, X1, X2
            const PAIRS: [(u16, u16); 5] = [
                (0x0001, 0x0002),
                (0x0004, 0x0008),
                (0x0010, 0x0020),
                (0x0040, 0x0080),
                (0x0100, 0x0200),
            ];
            for (i, (d, u)) in PAIRS.iter().enumerate() {
                if bf & d != 0 {
                    send(InputEvent::Key { code: MOUSE_BASE + i as u16, down: true, t });
                }
                if bf & u != 0 {
                    send(InputEvent::Key { code: MOUSE_BASE + i as u16, down: false, t });
                }
            }
            if bf & 0x0400 != 0 {
                send(InputEvent::Wheel { delta: bd as i16 });
            }
        }
        _ => {}
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn spawn(proxy: EventLoopProxy<InputEvent>) {
    std::thread::Builder::new()
        .name("rawinput".into())
        .spawn(move || unsafe {
            PROXY.with(|p| *p.borrow_mut() = Some(proxy));

            let hinst = GetModuleHandleW(null());
            let class = wide("KbViewRawInput");

            let mut wc: WNDCLASSW = zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = hinst;
            wc.lpszClassName = class.as_ptr();
            if RegisterClassW(&wc) == 0 {
                vlog!("[input] RegisterClassW falhou");
                return;
            }

            // Janela message-only: invisível, só recebe mensagens
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                0,
                hinst,
                null(),
            );
            if hwnd == 0 {
                vlog!("[input] CreateWindowExW falhou");
                return;
            }

            let devices = [
                RAWINPUTDEVICE { usUsagePage: 0x01, usUsage: 0x06, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd }, // teclado
                RAWINPUTDEVICE { usUsagePage: 0x01, usUsage: 0x02, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd }, // mouse
            ];
            if RegisterRawInputDevices(
                devices.as_ptr(),
                devices.len() as u32,
                size_of::<RAWINPUTDEVICE>() as u32,
            ) == 0
            {
                vlog!("[input] RegisterRawInputDevices falhou");
                return;
            }
            vlog!("[input] Raw Input registrado (teclado + mouse, global)");

            let mut msg: MSG = zeroed();
            while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .expect("falha ao criar thread de input");
}