//! Layouts de teclado em arquivos JSON, na pasta `layouts\` ao lado do .exe.
//!
//! Medidas em "unidades de tecla" (1.0 = uma tecla). Cada tecla é um scancode
//! (com `"extended": true` para as estendidas: setas, Win, AltGr, Ctrl direito...)
//! ou um elemento do mouse (`"mouse": "left"`).

use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const EXT: u16 = 0x100;
pub const MOUSE_BASE: u16 = 0x200;
pub const WHEEL_UP: u16 = MOUSE_BASE + 5;
pub const WHEEL_DOWN: u16 = MOUSE_BASE + 6;
/// "Tecla" de rastreador: círculo com um ponto que mostra para onde o mouse está se movendo.
pub const MOUSE_MOVE: u16 = MOUSE_BASE + 7;
/// Máximo de pontos (já com cantos arredondados) somados de todos os polígonos do layout.
pub const MAX_POLY_POINTS: usize = 2048;
pub const BODY: u16 = 0xFFFF; // "código" do corpo decorativo (nunca acende)

/// A ordem tem que casar com os índices de botões em input.rs (left, right, middle, x1, x2).
pub const MOUSE_NAMES: [&str; 8] = ["left", "right", "middle", "x1", "x2", "wheel_up", "wheel_down", "move"];

fn one() -> f32 {
    1.0
}
fn d_pitch() -> f32 {
    48.0
}
fn d_gap() -> f32 {
    4.0
}
fn d_margin() -> f32 {
    8.0
}
fn is_false(b: &bool) -> bool {
    !*b
}

// scancode aceita número (16) ou texto ("0x10") no JSON; é gravado como "0x10".
#[derive(Deserialize)]
#[serde(untagged)]
enum Code {
    N(u16),
    S(String),
}

fn de_scancode<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u16>, D::Error> {
    match Option::<Code>::deserialize(d)? {
        None => Ok(None),
        Some(Code::N(n)) => Ok(Some(n)),
        Some(Code::S(s)) => {
            let t = s.trim();
            let parsed = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                Some(h) => u16::from_str_radix(h, 16),
                None => t.parse::<u16>(),
            };
            parsed
                .map(Some)
                .map_err(|_| serde::de::Error::custom(format!("scancode inválido: {s}")))
        }
    }
}

fn ser_scancode<S: Serializer>(v: &Option<u16>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(n) => s.serialize_str(&format!("0x{n:02X}")),
        None => s.serialize_none(),
    }
}

/// Forma do ponto do rastreador de mouse.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum TrackShape {
    #[default]
    Circle,
    Square,
    Rounded,
}

impl TrackShape {
    pub fn is_default(&self) -> bool {
        *self == TrackShape::Circle
    }
}

/// Ajustes próprios de uma tecla. Só o tamanho do texto: as cores, a borda e os cantos vêm do
/// tema (aba Cores). Layouts antigos que gravaram cores por tecla continuam carregando; esses
/// campos são ignorados.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct KeyStyle {
    /// Multiplica o tamanho da fonte do tema (1.0 = igual).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_scale: Option<f32>,
    /// Multiplica o tamanho da fonte (de pressionada) do tema. None = usa a mesma escala da tecla solta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_scale_down: Option<f32>,
    /// true = esta tecla não tem borda nenhuma (nem solta, nem pressionada).
    #[serde(default, skip_serializing_if = "is_false")]
    pub no_border: bool,
    /// true = esta tecla perde a borda ao ser pressionada (a borda some junto com o fade).
    #[serde(default, skip_serializing_if = "is_false")]
    pub no_border_down: bool,
    /// Só para a tecla de rastreador do mouse ("move"): multiplica a sensibilidade (1.0 = padrão).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_gain: Option<f32>,
    /// Rastreador: tamanho (lado/diâmetro, em px do overlay) do ponto. None = automático.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_dot: Option<f32>,
    /// Rastreador: forma do ponto (e do rastro).
    #[serde(default, skip_serializing_if = "TrackShape::is_default")]
    pub track_shape: TrackShape,
}

impl KeyStyle {
    pub fn is_empty(&self) -> bool {
        *self == KeyStyle::default()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct KeyDef {
    pub label: String,
    #[serde(
        default,
        deserialize_with = "de_scancode",
        serialize_with = "ser_scancode",
        skip_serializing_if = "Option::is_none"
    )]
    pub scancode: Option<u16>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub extended: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mouse: Option<String>,
    /// Elemento decorativo (não reage a nenhuma tecla), desenhado atrás dos botões.
    #[serde(default, skip_serializing_if = "is_false")]
    pub body: bool,
    /// Raio de cada canto em unidades de tecla: [sup-esq, sup-dir, inf-dir, inf-esq].
    /// None = usa o `corner_radius` do tema.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<[f32; 4]>,
    /// Contorno livre: vértices [x, y, raio]. x e y vão de 0 a 1 dentro do retângulo da tecla;
    /// raio em unidades de tecla (0 = ponta viva). Quando existe, substitui o retângulo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poly: Option<Vec<[f32; 3]>>,
    /// Cores/texto próprios (vazio = usa o tema).
    #[serde(default, skip_serializing_if = "KeyStyle::is_empty")]
    pub style: KeyStyle,
    pub x: f32,
    pub y: f32,
    #[serde(default = "one")]
    pub w: f32,
    #[serde(default = "one")]
    pub h: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Layout {
    #[serde(default)]
    pub name: String,
    #[serde(default = "d_pitch")]
    pub pitch: f32,
    #[serde(default = "d_gap")]
    pub gap: f32,
    #[serde(default = "d_margin")]
    pub margin: f32,
    pub keys: Vec<KeyDef>,
}

/// Tecla pronta para desenhar: código de estado + retângulo em pixels.
pub struct Key {
    pub label: String,
    pub code: u16,
    pub rect: [f32; 4], // x, y, w, h em pixels
    pub radius: Option<[f32; 4]>, // raios dos cantos em pixels
    pub poly: Option<(u32, u32)>, // trecho de `ResolvedLayout::points` com o contorno
    pub style: KeyStyle,
}

pub struct ResolvedLayout {
    pub keys: Vec<Key>,
    /// Contornos (pixels do overlay) de todas as teclas de formato livre, em sequência.
    pub points: Vec<[f32; 2]>,
    pub width: u32,
    pub height: u32,
}

impl Layout {
    pub fn dir() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("layouts")))
            .unwrap_or_else(|| PathBuf::from("layouts"))
    }

    pub fn path_of(name: &str) -> PathBuf {
        Self::dir().join(format!("{name}.json"))
    }

    /// Nomes (sem .json) dos layouts disponíveis, em ordem alfabética.
    pub fn list() -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(Self::dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) == Some("json") {
                    p.file_stem().and_then(|s| s.to_str()).map(|s| s.to_string())
                } else {
                    None
                }
            })
            .collect();
        v.sort();
        v
    }

    pub fn load(name: &str) -> Result<Layout, String> {
        if name.is_empty() || name.contains(|c| c == '/' || c == '\\' || c == ':') {
            return Err(format!("nome de layout inválido: '{name}'"));
        }
        let s = std::fs::read_to_string(Self::path_of(name)).map_err(|e| e.to_string())?;
        serde_json::from_str(&s).map_err(|e| e.to_string())
    }

    /// Grava o layout em `layouts\<name>.json` (arquivo temporário + rename, para o overlay
    /// nunca ler um JSON pela metade).
    pub fn save(&self, name: &str) -> Result<(), String> {
        if name.is_empty() || name.contains(|c| c == '/' || c == '\\' || c == ':') {
            return Err(format!("nome de layout inválido: '{name}'"));
        }
        let _ = std::fs::create_dir_all(Self::dir());
        let path = Self::path_of(name);
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, self.to_json_string()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    /// Converte para teclas em pixels e calcula o tamanho do canvas.
    /// Entradas sem scancode nem mouse válido são ignoradas.
    pub fn resolve(&self) -> ResolvedLayout {
        let pitch = self.pitch.max(8.0);
        let gap = self.gap.max(0.0);
        let margin = self.margin.max(0.0);

        let mut keys = Vec::with_capacity(self.keys.len());
        let mut points: Vec<[f32; 2]> = Vec::new();
        let (mut max_x, mut max_y) = (0.0f32, 0.0f32);

        for d in &self.keys {
            let code = if d.body {
                BODY
            } else if let Some(m) = &d.mouse {
                match MOUSE_NAMES.iter().position(|n| n.eq_ignore_ascii_case(m)) {
                    Some(i) => MOUSE_BASE + i as u16,
                    None => continue,
                }
            } else if let Some(sc) = d.scancode {
                if sc > 0xFF {
                    continue;
                }
                sc | if d.extended { EXT } else { 0 }
            } else {
                continue;
            };

            let rect = [
                margin + d.x * pitch,
                margin + d.y * pitch,
                d.w * pitch - gap,
                d.h * pitch - gap,
            ];
            let poly = match &d.poly {
                Some(v) if v.len() >= 3 => {
                    let dense = flatten_poly(v, rect, pitch);
                    if points.len() + dense.len() <= MAX_POLY_POINTS {
                        let start = points.len() as u32;
                        points.extend_from_slice(&dense);
                        Some((start, dense.len() as u32))
                    } else {
                        None // pontos demais: cai para o retângulo
                    }
                }
                _ => None,
            };
            keys.push(Key {
                label: d.label.clone(),
                code,
                rect,
                radius: d.round.map(|r| r.map(|v| v * pitch)),
                poly,
                style: d.style,
            });
            max_x = max_x.max(d.x + d.w);
            max_y = max_y.max(d.y + d.h);
        }

        ResolvedLayout {
            keys,
            points,
            width: ((max_x * pitch - gap + 2.0 * margin).ceil() as u32).max(64),
            height: ((max_y * pitch - gap + 2.0 * margin).ceil() as u32).max(64),
        }
    }

    /// JSON legível: cabeçalho + uma tecla por linha.
    pub fn to_json_string(&self) -> String {
        let mut s = String::from("{\n");
        s.push_str(&format!("  \"name\": {},\n", serde_json::to_string(&self.name).unwrap_or_default()));
        s.push_str(&format!(
            "  \"pitch\": {},\n  \"gap\": {},\n  \"margin\": {},\n",
            self.pitch, self.gap, self.margin
        ));
        s.push_str("  \"keys\": [\n");
        for (i, k) in self.keys.iter().enumerate() {
            s.push_str("    ");
            s.push_str(&serde_json::to_string(k).unwrap_or_default());
            if i + 1 < self.keys.len() {
                s.push(',');
            }
            s.push('\n');
        }
        s.push_str("  ]\n}\n");
        s
    }
}

/// Contorno livre -> pontos em pixels, com cada vértice arredondado pelo seu raio.
/// `verts` = [x, y, raio] (x, y em 0..1 dentro de `rect` = [x, y, w, h] em pixels;
/// raio em unidades de tecla, multiplicado por `pitch`). Raio 0 = ponta viva.
pub fn flatten_poly(verts: &[[f32; 3]], rect: [f32; 4], pitch: f32) -> Vec<[f32; 2]> {
    use std::f32::consts::PI;
    let n = verts.len();
    let p: Vec<[f32; 2]> = verts
        .iter()
        .map(|v| [rect[0] + v[0] * rect[2], rect[1] + v[1] * rect[3]])
        .collect();
    if n < 3 {
        return p;
    }
    let sub = |a: [f32; 2], b: [f32; 2]| [a[0] - b[0], a[1] - b[1]];
    let len = |a: [f32; 2]| (a[0] * a[0] + a[1] * a[1]).sqrt();

    let mut out = Vec::with_capacity(n * 6);
    for i in 0..n {
        let (prev, cur, next) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        let r = (verts[i][2] * pitch).max(0.0);
        let (la, lb) = (sub(prev, cur), sub(next, cur));
        let (ll_a, ll_b) = (len(la), len(lb));
        if r < 0.5 || ll_a < 1e-3 || ll_b < 1e-3 {
            out.push(cur);
            continue;
        }
        let a = [la[0] / ll_a, la[1] / ll_a];
        let b = [lb[0] / ll_b, lb[1] / ll_b];
        // Ângulo entre as duas arestas que saem do vértice
        let ang = (a[0] * b[0] + a[1] * b[1]).clamp(-1.0, 1.0).acos();
        if ang < 0.02 || ang > PI - 0.02 {
            out.push(cur); // aresta reta ou ponta de agulha: nada a arredondar
            continue;
        }
        let tan_half = (ang * 0.5).tan();
        // Quanto o arco "come" de cada aresta (no máximo metade, para os vizinhos também arredondarem)
        let t = (r / tan_half).min(0.5 * ll_a.min(ll_b));
        let r_eff = t * tan_half;
        let p1 = [cur[0] + a[0] * t, cur[1] + a[1] * t];
        let p2 = [cur[0] + b[0] * t, cur[1] + b[1] * t];
        let bis = [a[0] + b[0], a[1] + b[1]];
        let bl = len(bis).max(1e-6);
        let dist = t / (ang * 0.5).cos(); // do vértice até o centro do arco
        let c = [cur[0] + bis[0] / bl * dist, cur[1] + bis[1] / bl * dist];
        let a1 = (p1[1] - c[1]).atan2(p1[0] - c[0]);
        let a2 = (p2[1] - c[1]).atan2(p2[0] - c[0]);
        let mut da = a2 - a1;
        while da > PI {
            da -= 2.0 * PI;
        }
        while da < -PI {
            da += 2.0 * PI;
        }
        let steps = ((da.abs() / (PI / 18.0)).ceil() as usize).max(2);
        for s in 0..=steps {
            let a_s = a1 + da * (s as f32 / steps as f32);
            out.push([c[0] + r_eff * a_s.cos(), c[1] + r_eff * a_s.sin()]);
        }
    }
    out
}

fn in_tri(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    let s = |p1: [f32; 2], p2: [f32; 2], p3: [f32; 2]| {
        (p1[0] - p3[0]) * (p2[1] - p3[1]) - (p2[0] - p3[0]) * (p1[1] - p3[1])
    };
    let (d1, d2, d3) = (s(p, a, b), s(p, b, c), s(p, c, a));
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

/// Triangula um polígono simples (ear clipping). Usado pelo editor para preencher a forma.
pub fn triangulate(pts: &[[f32; 2]]) -> Vec<[usize; 3]> {
    let n = pts.len();
    if n < 3 {
        return Vec::new();
    }
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    let mut idx: Vec<usize> = if area >= 0.0 { (0..n).collect() } else { (0..n).rev().collect() };
    let mut tris = Vec::with_capacity(n);
    let mut guard = 0;
    while idx.len() > 3 && guard < 100_000 {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for k in 0..m {
            let (ia, ib, ic) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if cross <= 1e-6 {
                continue; // vértice côncavo ou degenerado
            }
            let blocked = idx
                .iter()
                .any(|&j| j != ia && j != ib && j != ic && in_tri(pts[j], a, b, c));
            if blocked {
                continue;
            }
            tris.push([ia, ib, ic]);
            idx.remove(k);
            clipped = true;
            break;
        }
        if !clipped {
            // Polígono com autointerseção: corta qualquer coisa para não travar
            let m = idx.len();
            tris.push([idx[m - 1], idx[0], idx[1]]);
            idx.remove(0);
        }
    }
    if idx.len() == 3 {
        tris.push([idx[0], idx[1], idx[2]]);
    }
    tris
}

/// Grava os layouts embutidos em `layouts\` se ainda não existirem (nunca sobrescreve).
pub fn ensure_defaults() {
    let dir = Layout::dir();
    let _ = std::fs::create_dir_all(&dir);
    for (file, layout) in [("abnt2-completo", abnt2()), ("jogos", jogos()), ("nohboard", nohboard())] {
        let p = dir.join(format!("{file}.json"));
        if !p.exists() {
            let _ = std::fs::write(p, layout.to_json_string());
        }
    }
}

// ----------------------------------------------------------------------------------------
// Layouts embutidos
// ----------------------------------------------------------------------------------------

/// `code` = scancode | EXT para estendidas, ou MOUSE_BASE + n para o mouse.
fn push(v: &mut Vec<KeyDef>, label: &str, code: u16, x: f32, y: f32, w: f32, h: f32) {
    let (scancode, extended, mouse) = if code >= MOUSE_BASE {
        (None, false, Some(MOUSE_NAMES[(code - MOUSE_BASE) as usize].to_string()))
    } else {
        (Some(code & 0xFF), code & EXT != 0, None)
    };
    v.push(KeyDef { label: label.to_string(), scancode, extended, mouse, body: false, round: None, poly: None, style: KeyStyle::default(), x, y, w, h });
}

/// Sequência de teclas 1x1 a partir de x0.
fn run(v: &mut Vec<KeyDef>, y: f32, x0: f32, items: &[(&str, u16)]) {
    for (i, (l, c)) in items.iter().enumerate() {
        push(v, l, *c, x0 + i as f32, y, 1.0, 1.0);
    }
}

/// `push` + cantos próprios.
fn shaped(v: &mut Vec<KeyDef>, label: &str, code: u16, x: f32, y: f32, w: f32, h: f32, round: [f32; 4]) {
    push(v, label, code, x, y, w, h);
    if let Some(k) = v.last_mut() {
        k.round = Some(round);
    }
}

/// Desenho de um mouse a partir de (x0, y0): corpo + L/R + roda (3 segmentos) + X1/X2.
/// Ocupa 4.0 x 5.0 unidades. A ordem importa: o corpo vem primeiro (fica por baixo).
pub fn mouse_parts(x0: f32, y0: f32) -> Vec<KeyDef> {
    let mut v = Vec::new();
    v.push(KeyDef {
        label: String::new(),
        scancode: None,
        extended: false,
        mouse: None,
        body: true,
        round: Some([1.0, 1.0, 1.6, 1.6]),
        poly: None,
        style: KeyStyle::default(),
        x: x0,
        y: y0,
        w: 4.0,
        h: 5.0,
    });
    let s = 0.1_f32;
    shaped(&mut v, "L", MOUSE_BASE, x0 + 0.15, y0 + 0.15, 1.65, 2.1, [0.85, s, s, s]);
    shaped(&mut v, "R", MOUSE_BASE + 1, x0 + 2.2, y0 + 0.15, 1.65, 2.1, [s, 0.85, s, s]);
    // roda: uma pílula dividida em ^ / M / v
    shaped(&mut v, "^", WHEEL_UP, x0 + 1.8, y0 + 0.35, 0.4, 0.6, [0.2, 0.2, 0.05, 0.05]);
    shaped(&mut v, "M", MOUSE_BASE + 2, x0 + 1.8, y0 + 0.95, 0.4, 0.6, [0.05; 4]);
    shaped(&mut v, "v", WHEEL_DOWN, x0 + 1.8, y0 + 1.55, 0.4, 0.6, [0.05, 0.05, 0.2, 0.2]);
    // botões laterais
    shaped(&mut v, "X1", MOUSE_BASE + 3, x0 + 0.15, y0 + 2.6, 0.7, 0.7, [s; 4]);
    shaped(&mut v, "X2", MOUSE_BASE + 4, x0 + 0.15, y0 + 3.4, 0.7, 0.7, [s; 4]);
    v
}

pub fn abnt2() -> Layout {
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

    // Mouse (desenho completo: corpo + botões + roda)
    v.extend(mouse_parts(19.5, 1.25));

    Layout { name: "ABNT2 completo".into(), pitch: 48.0, gap: 4.0, margin: 8.0, keys: v }
}

/// Layout enxuto para jogos: Q W E R / A S D F G / Shift X / Ctrl Alt Espaço / setas / mouse.
pub fn jogos() -> Layout {
    let mut v = Vec::new();

    run(&mut v, 0.0, 0.5, &[("Q", 0x10), ("W", 0x11), ("E", 0x12), ("R", 0x13)]);
    run(&mut v, 1.0, 0.75, &[("A", 0x1E), ("S", 0x1F), ("D", 0x20), ("F", 0x21), ("G", 0x22)]);

    push(&mut v, "Shift", 0x2A, 0.0, 2.0, 1.5, 1.0);
    push(&mut v, "X", 0x2D, 1.5, 2.0, 1.0, 1.0);

    push(&mut v, "Ctrl", 0x1D, 0.0, 3.0, 1.25, 1.0);
    push(&mut v, "Alt", 0x38, 1.25, 3.0, 1.25, 1.0);
    push(&mut v, "Space", 0x39, 2.5, 3.0, 4.25, 1.0);

    // Setas em "T" invertido
    push(&mut v, "Up", 0x48 | EXT, 9.0, 2.0, 1.0, 1.0);
    push(&mut v, "Left", 0x4B | EXT, 8.0, 3.0, 1.0, 1.0);
    push(&mut v, "Down", 0x50 | EXT, 9.0, 3.0, 1.0, 1.0);
    push(&mut v, "Right", 0x4D | EXT, 10.0, 3.0, 1.0, 1.0);

    // Mouse (desenho completo)
    v.extend(mouse_parts(12.0, 0.0));

    Layout { name: "Jogos".into(), pitch: 48.0, gap: 4.0, margin: 8.0, keys: v }
}

// ----------------------------------------------------------------------------------------
// Layout "Estilo NohBoard": só a geometria, com medidas tiradas de uma imagem de referência
// (pitch 48, espaço 1, margem 2). O mouse é feito de polígonos. As cores vêm do tema: na aba
// Cores, o botão "Estilo NohBoard" aplica o visual da referência.
// ----------------------------------------------------------------------------------------

/// Tecla retangular com o seu ajuste (tamanho do texto).
fn nb_key(v: &mut Vec<KeyDef>, style: KeyStyle, label: &str, code: u16, x: f32, y: f32, w: f32, h: f32) {
    push(v, label, code, x, y, w, h);
    if let Some(k) = v.last_mut() {
        k.style = style;
    }
}

/// Elemento do mouse como polígono, a partir de pontos em pixels da imagem de referência.
/// `code`: Some(botão do mouse) ou None para o corpo decorativo.
fn nb_poly(v: &mut Vec<KeyDef>, style: KeyStyle, code: Option<u16>, pts: &[[f32; 2]]) {
    let (pitch, margin, gap) = (48.0_f32, 2.0_f32, 1.0_f32);
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in pts {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    let (dx, dy) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
    let verts: Vec<[f32; 3]> = pts.iter().map(|p| [(p[0] - x0) / dx, (p[1] - y0) / dy, 0.0]).collect();
    // No eixo y a origem da imagem é 1 (a primeira fileira de teclas começa em y = 1)
    let (x, y, w, h) = ((x0 - margin) / pitch, (y0 - 1.0) / pitch, (dx + gap) / pitch, (dy + gap) / pitch);
    match code {
        Some(c) => push(v, "", c, x, y, w, h),
        None => v.push(KeyDef {
            label: String::new(),
            scancode: None,
            extended: false,
            mouse: None,
            body: true,
            round: None,
            poly: None,
            style: KeyStyle::default(),
            x,
            y,
            w,
            h,
        }),
    }
    if let Some(k) = v.last_mut() {
        k.poly = Some(verts);
        k.style = style;
    }
}

pub fn nohboard() -> Layout {
    let none = KeyStyle::default();
    // Setas: o triângulo é desenhado com metade do tamanho do texto
    let arrow = KeyStyle { font_scale: Some(0.5), ..KeyStyle::default() };

    let mut v = Vec::new();
    let h = 0.875;
    let (r0, r1, r2, r3) = (0.0, 0.875, 1.75, 2.625);

    nb_key(&mut v, none, "TAB", 0x0F, 0.0, r0, 1.8, h);
    for (i, (l, c)) in [("Q", 0x10u16), ("W", 0x11), ("E", 0x12), ("R", 0x13)].iter().enumerate() {
        nb_key(&mut v, none, l, *c, 1.8 + i as f32, r0, 1.0, h);
    }
    nb_key(&mut v, none, "ESC", 0x01, 5.8, r0, 1.0, h);

    nb_key(&mut v, none, "SHIFT", 0x2A, 0.0, r1, 1.8, h);
    for (i, (l, c)) in [("A", 0x1Eu16), ("S", 0x1F), ("D", 0x20), ("F", 0x21), ("G", 0x22)].iter().enumerate() {
        nb_key(&mut v, none, l, *c, 1.8 + i as f32, r1, 1.0, h);
    }

    nb_key(&mut v, none, "CTRL", 0x1D, 0.0, r2, 1.8, h);
    nb_key(&mut v, none, "X", 0x2D, 1.8, r2, 1.0, h);
    nb_key(&mut v, arrow, "\u{25C4}", 0x4B | EXT, 2.8, r2, 1.0, h);
    nb_key(&mut v, arrow, "\u{25BA}", 0x4D | EXT, 3.8, r2, 1.0, h);
    nb_key(&mut v, arrow, "\u{25B2}", 0x48 | EXT, 4.8, r2, 1.0, h);
    nb_key(&mut v, arrow, "\u{25BC}", 0x50 | EXT, 5.8, r2, 1.0, h);

    nb_key(&mut v, none, "ALT", 0x38, 0.0, r3, 1.8, h);
    nb_key(&mut v, none, "SPACE", 0x39, 1.8, r3, 5.0, h);

    // Mouse (pixels da imagem de referência). O corpo vem primeiro: fica por baixo.
    nb_poly(
        &mut v,
        none,
        None,
        &[
            [377.0, 1.0], [349.0, 11.0], [339.0, 54.0], [339.0, 141.0], [368.0, 163.0],
            [414.0, 163.0], [443.0, 141.0], [443.0, 54.0], [433.0, 11.0], [405.0, 1.0],
        ],
    );
    nb_poly(&mut v, none, Some(MOUSE_BASE), &[[377.0, 1.0], [349.0, 11.0], [339.0, 54.0], [377.0, 54.0]]);
    nb_poly(&mut v, none, Some(MOUSE_BASE + 1), &[[405.0, 1.0], [433.0, 11.0], [443.0, 54.0], [405.0, 54.0]]);
    // Roda: duas metades que se alargam em direção ao centro
    nb_poly(&mut v, none, Some(WHEEL_UP), &[[381.0, 2.0], [401.0, 2.0], [404.0, 26.0], [378.0, 26.0]]);
    nb_poly(&mut v, none, Some(WHEEL_DOWN), &[[378.0, 27.0], [404.0, 27.0], [401.0, 50.0], [381.0, 50.0]]);
    // Botões laterais: o de cima é "avançar" (X2), o de baixo é "voltar" (X1)
    nb_poly(&mut v, none, Some(MOUSE_BASE + 4), &[[335.0, 55.0], [346.0, 55.0], [346.0, 95.0], [335.0, 95.0]]);
    nb_poly(&mut v, none, Some(MOUSE_BASE + 3), &[[335.0, 96.0], [346.0, 96.0], [346.0, 136.0], [335.0, 136.0]]);

    Layout { name: "Estilo NohBoard".into(), pitch: 48.0, gap: 1.0, margin: 2.0, keys: v }
}

/// Teclas que o editor oferece para escolher: (rótulo, scancode, estendida).
/// Vem dos layouts embutidos + teclado numérico e algumas extras.
pub fn key_catalog() -> Vec<(String, u16, bool)> {
    let mut v: Vec<(String, u16, bool)> = abnt2()
        .keys
        .iter()
        .filter_map(|k| k.scancode.map(|sc| (k.label.clone(), sc, k.extended)))
        .collect();

    let extra: &[(&str, u16, bool)] = &[
        ("Num0", 0x52, false),
        ("Num1", 0x4F, false),
        ("Num2", 0x50, false),
        ("Num3", 0x51, false),
        ("Num4", 0x4B, false),
        ("Num5", 0x4C, false),
        ("Num6", 0x4D, false),
        ("Num7", 0x47, false),
        ("Num8", 0x48, false),
        ("Num9", 0x49, false),
        ("Num.", 0x53, false),
        ("Num,", 0x7E, false), // tecla extra do numpad ABNT2
        ("NumLock", 0x45, false),
        ("Num/", 0x35, true),
        ("Num*", 0x37, false),
        ("Num-", 0x4A, false),
        ("Num+", 0x4E, false),
        ("NumEnter", 0x1C, true),
        ("ScrLk", 0x46, false),
        ("PrtSc", 0x37, true),
    ];
    for (l, sc, ext) in extra {
        v.push((l.to_string(), *sc, *ext));
    }

    // Sem duplicatas (mesmo scancode + estendida): fica a primeira
    let mut seen = std::collections::HashSet::new();
    v.retain(|(_, sc, ext)| seen.insert((*sc, *ext)));
    v
}