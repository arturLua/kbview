//! Layout ABNT2 hardcoded (protótipo). Medidas em "unidades de tecla".
//! Código da tecla = scancode (| EXT para teclas estendidas) ou MOUSE_BASE+n.

pub const PITCH: f32 = 48.0; // pixels por unidade
pub const GAP: f32 = 4.0;
pub const MARGIN: f32 = 8.0;
pub const EXT: u16 = 0x100;
pub const MOUSE_BASE: u16 = 0x200;

pub struct Key {
    pub label: &'static str,
    pub code: u16,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

fn push(v: &mut Vec<Key>, label: &'static str, code: u16, x: f32, y: f32, w: f32, h: f32) {
    v.push(Key { label, code, x, y, w, h });
}

/// Sequência de teclas 1x1 a partir de x0.
fn run(v: &mut Vec<Key>, y: f32, x0: f32, items: &[(&'static str, u16)]) {
    for (i, (l, c)) in items.iter().enumerate() {
        push(v, l, *c, x0 + i as f32, y, 1.0, 1.0);
    }
}

pub fn abnt2() -> Vec<Key> {
    let mut v = Vec::new();

    // Fileira de funções
    push(&mut v, "Esc", 0x01, 0.0, 0.0, 1.0, 1.0);
    run(&mut v, 0.0, 2.0, &[("F1", 0x3B), ("F2", 0x3C), ("F3", 0x3D), ("F4", 0x3E)]);
    run(&mut v, 0.0, 6.5, &[("F5", 0x3F), ("F6", 0x40), ("F7", 0x41), ("F8", 0x42)]);
    run(&mut v, 0.0, 11.0, &[("F9", 0x43), ("F10", 0x44), ("F11", 0x57), ("F12", 0x58)]);

    // Números
    run(
        &mut v,
        1.25,
        0.0,
        &[
            ("'", 0x29), ("1", 0x02), ("2", 0x03), ("3", 0x04), ("4", 0x05), ("5", 0x06),
            ("6", 0x07), ("7", 0x08), ("8", 0x09), ("9", 0x0A), ("0", 0x0B), ("-", 0x0C), ("=", 0x0D),
        ],
    );
    push(&mut v, "Backspace", 0x0E, 13.0, 1.25, 2.0, 1.0);

    // QWERTY
    push(&mut v, "Tab", 0x0F, 0.0, 2.25, 1.5, 1.0);
    run(
        &mut v,
        2.25,
        1.5,
        &[
            ("Q", 0x10), ("W", 0x11), ("E", 0x12), ("R", 0x13), ("T", 0x14), ("Y", 0x15),
            ("U", 0x16), ("I", 0x17), ("O", 0x18), ("P", 0x19), ("´", 0x1A), ("[", 0x1B),
        ],
    );
    push(&mut v, "Enter", 0x1C, 13.5, 2.25, 1.5, 2.0); // Enter ABNT2 (alto)

    // ASDF
    push(&mut v, "Caps", 0x3A, 0.0, 3.25, 1.75, 1.0);
    run(
        &mut v,
        3.25,
        1.75,
        &[
            ("A", 0x1E), ("S", 0x1F), ("D", 0x20), ("F", 0x21), ("G", 0x22), ("H", 0x23),
            ("J", 0x24), ("K", 0x25), ("L", 0x26), ("Ç", 0x27), ("~", 0x28),
        ],
    );
    push(&mut v, "]", 0x2B, 12.75, 3.25, 0.75, 1.0);

    // ZXCV  (ABNT2: tecla extra "\" 0x56 e "/" 0x73)
    push(&mut v, "LShift", 0x2A, 0.0, 4.25, 1.25, 1.0);
    run(
        &mut v,
        4.25,
        1.25,
        &[
            ("\\", 0x56), ("Z", 0x2C), ("X", 0x2D), ("C", 0x2E), ("V", 0x2F), ("B", 0x30),
            ("N", 0x31), ("M", 0x32), (",", 0x33), (".", 0x34), (";", 0x35), ("/", 0x73),
        ],
    );
    push(&mut v, "RShift", 0x36, 13.25, 4.25, 1.75, 1.0);

    // Fileira inferior
    push(&mut v, "LCtrl", 0x1D, 0.0, 5.25, 1.25, 1.0);
    push(&mut v, "LWin", 0x5B | EXT, 1.25, 5.25, 1.25, 1.0);
    push(&mut v, "LAlt", 0x38, 2.5, 5.25, 1.25, 1.0);
    push(&mut v, "Space", 0x39, 3.75, 5.25, 6.25, 1.0);
    push(&mut v, "AltGr", 0x38 | EXT, 10.0, 5.25, 1.25, 1.0);
    push(&mut v, "RWin", 0x5C | EXT, 11.25, 5.25, 1.25, 1.0);
    push(&mut v, "Menu", 0x5D | EXT, 12.5, 5.25, 1.25, 1.0);
    push(&mut v, "RCtrl", 0x1D | EXT, 13.75, 5.25, 1.25, 1.0);

    // Bloco de navegação
    run(&mut v, 1.25, 15.5, &[("Ins", 0x52 | EXT), ("Home", 0x47 | EXT), ("PgUp", 0x49 | EXT)]);
    run(&mut v, 2.25, 15.5, &[("Del", 0x53 | EXT), ("End", 0x4F | EXT), ("PgDn", 0x51 | EXT)]);
    push(&mut v, "Up", 0x48 | EXT, 16.5, 4.25, 1.0, 1.0);
    push(&mut v, "Left", 0x4B | EXT, 15.5, 5.25, 1.0, 1.0);
    push(&mut v, "Down", 0x50 | EXT, 16.5, 5.25, 1.0, 1.0);
    push(&mut v, "Right", 0x4D | EXT, 17.5, 5.25, 1.0, 1.0);

    // Mouse
    push(&mut v, "Mouse-L", MOUSE_BASE, 19.5, 1.25, 1.0, 1.5);
    push(&mut v, "Mouse-M", MOUSE_BASE + 2, 20.5, 1.25, 0.5, 1.5);
    push(&mut v, "Mouse-R", MOUSE_BASE + 1, 21.0, 1.25, 1.0, 1.5);

    v
}
