//! Editor visual de layouts (aba "Layout" do painel).
//!
//! Edita o layout ATIVO (o escolhido em `theme.layout`). Salva sozinho no .json com
//! debounce; como o overlay recarrega o arquivo quando ele muda, a edição aparece ao vivo.

use std::time::{Duration, Instant};

use eframe::egui::{self, vec2, Align2, Color32, FontId, Key, Pos2, Rect, RichText, Rounding, Sense, Stroke, Vec2};

use serde::{Deserialize, Serialize};

use crate::layout::{self, KeyDef, Layout};
use crate::theme::Theme;
use crate::ui_style as st;

/// (título no menu, nome no JSON, rótulo curto na tecla)
const MOUSE_CATALOG: [(&str, &str, &str); 8] = [
    ("Botão esquerdo", "left", "L"),
    ("Botão direito", "right", "R"),
    ("Botão do meio", "middle", "M"),
    ("Botão lateral X1", "x1", "X1"),
    ("Botão lateral X2", "x2", "X2"),
    ("Roda para cima", "wheel_up", "^"),
    ("Roda para baixo", "wheel_down", "v"),
    ("Movimento do mouse (rastro)", "move", ""),
];

#[derive(Clone, Copy, PartialEq)]
enum DragMode {
    Move,
    /// Redimensiona puxando um canto: 0 = sup-esq, 1 = sup-dir, 2 = inf-dir, 3 = inf-esq.
    Resize(usize),
    /// Arredonda um canto (mesma numeração) puxando a bolinha.
    Radius(usize),
    /// Formato livre: move o vértice de índice `n`.
    Vertex(usize),
    /// Formato livre: raio de arredondamento do vértice de índice `n`.
    VertexRadius(usize),
}

/// Lado do quadradinho de redimensionar em cada canto (px de tela).
const RESIZE_HANDLE: f32 = 11.0;
/// Distância mínima da bolinha de raio até o canto, para não cobrir o quadradinho (px de tela).
const RADIUS_INSET: f32 = 14.0;
/// Direção "para dentro da tecla" de cada canto, na ordem sup-esq, sup-dir, inf-dir, inf-esq.
const INWARD: [(f32, f32); 4] = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];

fn corners(r: Rect) -> [Pos2; 4] {
    [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()]
}

/// Onde fica a bolinha de raio do canto `c`: na diagonal, para dentro, afastada conforme o raio.
fn radius_handle_pos(r: Rect, c: usize, radius_px: f32) -> Pos2 {
    let m = r.width().min(r.height()) / 2.0;
    let off = (radius_px.min(m) + RADIUS_INSET).min(m);
    corners(r)[c] + vec2(INWARD[c].0, INWARD[c].1) * off
}

/// Contorno de uma tecla de formato livre em pixels de tela (com os cantos já arredondados).
fn screen_poly(k: &KeyDef, r: Rect, pitch_px: f32) -> Vec<Pos2> {
    match &k.poly {
        Some(v) => layout::flatten_poly(v, [r.min.x, r.min.y, r.width(), r.height()], pitch_px)
            .into_iter()
            .map(|p| Pos2::new(p[0], p[1]))
            .collect(),
        None => Vec::new(),
    }
}

/// Vértices de controle (sem arredondar) em pixels de tela.
fn control_pts(k: &KeyDef, r: Rect) -> Vec<Pos2> {
    k.poly
        .iter()
        .flatten()
        .map(|v| Pos2::new(r.min.x + v[0] * r.width(), r.min.y + v[1] * r.height()))
        .collect()
}

fn point_in_poly(pts: &[Pos2], p: Pos2) -> bool {
    let n = pts.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (pts[i], pts[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Direção da bissetriz do vértice `i` (para onde a bolinha de raio fica).
fn bisector(pts: &[Pos2], i: usize) -> Vec2 {
    let n = pts.len();
    let (prev, cur, next) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
    let a = (prev - cur).normalized();
    let b = (next - cur).normalized();
    let s = a + b;
    if s.length() < 1e-3 {
        vec2(-a.y, a.x)
    } else {
        s.normalized()
    }
}

/// (distância, posição 0..1 ao longo do segmento) do ponto `p` ao segmento a-b.
fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> (f32, f32) {
    let ab = b - a;
    let l2 = ab.length_sq().max(1e-6);
    let t = ((p - a).dot(ab) / l2).clamp(0.0, 1.0);
    (p.distance(a + ab * t), t)
}

/// Retângulo com cantos arredondados como contorno livre (ponto de partida da edição).
fn rect_to_poly(round: [f32; 4]) -> Vec<[f32; 3]> {
    vec![[0.0, 0.0, round[0]], [1.0, 0.0, round[1]], [1.0, 1.0, round[2]], [0.0, 1.0, round[3]]]
}

/// Espelha a forma da tecla dentro do próprio retângulo (horizontal: esquerda <-> direita;
/// vertical: cima <-> baixo). A posição e o tamanho da tecla não mudam.
fn flip_key(k: &mut KeyDef, horizontal: bool) {
    if let Some(v) = k.poly.as_mut() {
        for q in v.iter_mut() {
            if horizontal {
                q[0] = 1.0 - q[0];
            } else {
                q[1] = 1.0 - q[1];
            }
        }
    }
    // Cantos do retângulo na ordem [sup-esq, sup-dir, inf-dir, inf-esq]
    if let Some(r) = k.round.as_mut() {
        *r = if horizontal { [r[1], r[0], r[3], r[2]] } else { [r[3], r[2], r[1], r[0]] };
    }
}

/// Um número opcional da tecla (espessura da borda, escala do texto).
fn opt_f32(
    ui: &mut egui::Ui,
    label: &str,
    slot: &mut Option<f32>,
    fallback: f32,
    range: std::ops::RangeInclusive<f32>,
    speed: f64,
) {
    let mut on = slot.is_some();
    if ui.checkbox(&mut on, label).changed() {
        *slot = if on { Some(fallback) } else { None };
    }
    if let Some(v) = slot.as_mut() {
        ui.add(egui::DragValue::new(v).speed(speed).clamp_range(range));
    }
}

/// Formato do que vai para a área de transferência do sistema ao copiar teclas.
#[derive(Serialize, Deserialize)]
struct ClipPayload {
    kbview_keys: Vec<KeyDef>,
}

fn payload_json(keys: &[KeyDef]) -> Option<String> {
    serde_json::to_string(&ClipPayload { kbview_keys: keys.to_vec() }).ok()
}

struct Drag {
    idx: usize,
    mode: DragMode,
    origin: [f32; 4], // x, y, w, h no começo do arrasto (em unidades)
    accum: Vec2,      // deslocamento total em pixels de tela
}

pub struct Editor {
    loaded_name: String,
    layout: Option<Layout>,
    saved: Option<Layout>,
    error: Option<String>,
    selected: Option<usize>,
    drag: Option<Drag>,
    zoom: f32, // 0.0 = calcular para caber na largura
    snap: f32, // 0.0 = livre
    dirty_since: Option<Instant>,
    new_name: String,
    catalog: Vec<(String, u16, bool)>,
    key_filter: String, // busca nos menus de escolha de tecla
    show_copy: bool,    // linha "criar cópia" visível
    show_general: bool, // linha de ajustes gerais visível
    show_adv: bool,     // opções avançadas da tecla selecionada
    theme_radius: f32,  // corner_radius do tema (px): raio das teclas sem "cantos próprios"
    sel_vertex: Option<usize>, // vértice selecionado (teclas de formato livre)
    // Histórico (desfazer/refazer): `committed` é o último estado já registrado
    committed: Option<Layout>,
    undo_stack: Vec<Layout>,
    redo_stack: Vec<Layout>,
    change_at: Option<Instant>, // quando a mudança ainda não registrada começou
    // Copiar/colar
    clipboard: Vec<KeyDef>,
    paste_n: u32,                  // colagens seguidas sem ponteiro: cada uma desloca mais
    hover_units: Option<[f32; 2]>, // ponteiro sobre o canvas, em unidades de tecla
}

fn sanitize(name: &str) -> String {
    name.trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

/// Extremos do layout em unidades (maior x+w e maior y+h).
fn extents(l: &Layout) -> (f32, f32) {
    l.keys
        .iter()
        .fold((0.0f32, 0.0f32), |(mx, my), k| (mx.max(k.x + k.w), my.max(k.y + k.h)))
}

/// Resultado do menu de escolha de tecla.
enum Pick {
    Key(String, u16, bool),
    Mouse(&'static str, &'static str), // (nome no JSON, rótulo curto)
}

fn mouse_title(name: &str) -> String {
    MOUSE_CATALOG
        .iter()
        .find(|(_, n, _)| *n == name)
        .map(|(t, _, _)| t.to_string())
        .unwrap_or_else(|| name.to_string())
}

fn key_title(catalog: &[(String, u16, bool)], sc: Option<u16>, ext: bool) -> String {
    match sc {
        None => "(escolher...)".to_string(),
        Some(sc) => catalog
            .iter()
            .find(|(_, s, e)| *s == sc && *e == ext)
            .map(|(l, _, _)| l.clone())
            .unwrap_or_else(|| format!("0x{sc:02X}")),
    }
}

fn key_from_pick(p: Pick, x: f32) -> KeyDef {
    match p {
        Pick::Key(label, sc, ext) => KeyDef {
            label,
            scancode: Some(sc),
            extended: ext,
            mouse: None,
            body: false,
            round: None,
            poly: None,
            style: layout::KeyStyle::default(),
            x,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        },
        Pick::Mouse(name, short) => KeyDef {
            label: short.to_string(),
            scancode: None,
            extended: false,
            mouse: Some(name.to_string()),
            body: false,
            round: None,
            poly: None,
            style: layout::KeyStyle::default(),
            x,
            y: 0.0,
            w: if name == "move" { 3.0 } else { 1.0 },
            h: if name == "move" { 3.0 } else { 1.0 },
        },
    }
}

/// Faixa com fundo sutil, usada nas linhas de opções do editor.
fn panel(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(st::BG)
        .stroke(Stroke::new(1.0_f32, st::BORDER))
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(14.0, 10.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui);
        });
}

/// Conteúdo do menu de escolha de tecla: busca + mouse + teclado.
fn pick_menu(ui: &mut egui::Ui, catalog: &[(String, u16, bool)], filter: &mut String) -> Option<Pick> {
    let mut out: Option<Pick> = None;
    ui.add(
        egui::TextEdit::singleline(filter)
            .desired_width(200.0)
            .hint_text("Buscar..."),
    );
    let f = filter.to_lowercase();
    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
        let mut header = false;
        for (title, name, short) in MOUSE_CATALOG {
            if !f.is_empty() && !title.to_lowercase().contains(&f) && !short.to_lowercase().contains(&f) {
                continue;
            }
            if !header {
                ui.strong("Mouse");
                header = true;
            }
            if ui.button(title).clicked() {
                out = Some(Pick::Mouse(name, short));
                ui.close_menu();
            }
        }
        let mut header = false;
        for (label, sc, ext) in catalog {
            if !f.is_empty() && !label.to_lowercase().contains(&f) {
                continue;
            }
            if !header {
                ui.strong("Teclado");
                header = true;
            }
            if ui.button(label).clicked() {
                out = Some(Pick::Key(label.clone(), *sc, *ext));
                ui.close_menu();
            }
        }
    });
    if out.is_some() {
        filter.clear();
    }
    out
}

impl Editor {
    pub fn new() -> Self {
        Self {
            loaded_name: String::new(),
            layout: None,
            saved: None,
            error: None,
            selected: None,
            drag: None,
            zoom: 0.0,
            snap: 0.25,
            dirty_since: None,
            new_name: String::new(),
            catalog: layout::key_catalog(),
            key_filter: String::new(),
            show_copy: false,
            show_general: false,
            show_adv: false,
            theme_radius: 8.0,
            sel_vertex: None,
            committed: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            change_at: None,
            clipboard: Vec::new(),
            paste_n: 0,
            hover_units: None,
        }
    }

    /// Grava edições pendentes antes de trocar de layout.
    fn flush(&mut self) {
        if self.layout.is_some() && self.layout != self.saved {
            let ok = self
                .layout
                .as_ref()
                .map(|l| l.save(&self.loaded_name).is_ok())
                .unwrap_or(false);
            if ok {
                self.saved = self.layout.clone();
                self.dirty_since = None;
            }
        }
    }

    fn load(&mut self, name: &str) {
        self.loaded_name = name.to_string();
        self.selected = None;
        self.sel_vertex = None;
        self.drag = None;
        self.zoom = 0.0;
        self.dirty_since = None;
        match Layout::load(name) {
            Ok(l) => {
                self.saved = Some(l.clone());
                self.layout = Some(l);
                self.error = None;
            }
            Err(e) => {
                self.layout = None;
                self.saved = None;
                self.error = Some(e);
            }
        }
        // Cada layout tem o seu histórico
        self.committed = self.layout.clone();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.change_at = None;
    }

    // ------------------------------------------------------------ histórico

    /// Fecha um ponto de controle: o que mudou desde o último vira um passo do "desfazer".
    fn commit_now(&mut self) {
        let Some(l) = self.layout.clone() else { return };
        if self.committed.as_ref() == Some(&l) {
            return;
        }
        if let Some(old) = self.committed.replace(l) {
            self.undo_stack.push(old);
            if self.undo_stack.len() > 100 {
                self.undo_stack.remove(0);
            }
        }
        self.redo_stack.clear();
        self.change_at = None;
    }

    /// Chamado a cada quadro: registra a mudança quando o usuário termina o gesto (soltou o
    /// mouse) e a edição "assentou" por 300 ms. Um arrasto inteiro vira um único passo.
    fn track_history(&mut self, ctx: &egui::Context) {
        if self.layout.is_none() || self.committed.as_ref() == self.layout.as_ref() {
            self.change_at = None;
            return;
        }
        if ctx.input(|i| i.pointer.any_down()) {
            self.change_at = Some(Instant::now()); // ainda arrastando
            return;
        }
        let since = *self.change_at.get_or_insert_with(Instant::now);
        if since.elapsed() >= Duration::from_millis(300) {
            self.commit_now();
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn undo(&mut self) {
        self.commit_now(); // se há mudança pendente, ela vira o passo a desfazer
        if let Some(prev) = self.undo_stack.pop() {
            if let Some(cur) = self.committed.replace(prev.clone()) {
                self.redo_stack.push(cur);
            }
            self.layout = Some(prev);
            self.after_history_jump();
        }
    }

    fn redo(&mut self) {
        self.commit_now();
        if let Some(next) = self.redo_stack.pop() {
            if let Some(cur) = self.committed.replace(next.clone()) {
                self.undo_stack.push(cur);
            }
            self.layout = Some(next);
            self.after_history_jump();
        }
    }

    fn after_history_jump(&mut self) {
        self.drag = None;
        self.sel_vertex = None;
        self.change_at = None;
        let n = self.layout.as_ref().map_or(0, |l| l.keys.len());
        if self.selected.map_or(false, |s| s >= n) {
            self.selected = None;
        }
    }

    // ------------------------------------------------------------ copiar / colar

    /// Copia a tecla selecionada (com a forma) para a área de transferência do sistema, em
    /// JSON, e guarda também uma cópia interna (usada pelo menu "Colar").
    fn copy_selected(&mut self, ctx: &egui::Context) {
        let key = match (self.layout.as_ref(), self.selected) {
            (Some(l), Some(s)) if s < l.keys.len() => l.keys[s].clone(),
            _ => return,
        };
        self.clipboard = vec![key];
        self.paste_n = 0;
        if let Some(json) = payload_json(&self.clipboard) {
            ctx.output_mut(|o| o.copied_text = json);
        }
    }

    fn remove_selected(&mut self) {
        if let (Some(l), Some(s)) = (self.layout.as_mut(), self.selected) {
            if s < l.keys.len() {
                l.keys.remove(s);
            }
        }
        self.selected = None;
        self.sel_vertex = None;
    }

    /// Cola as teclas: centradas no ponteiro (se ele está sobre o canvas) ou, senão,
    /// deslocadas um pouco da posição original.
    fn paste_keys(&mut self, mut keys: Vec<KeyDef>) {
        if keys.is_empty() {
            return;
        }
        let snap = self.snap;
        let hover = self.hover_units;
        let Some(l) = self.layout.as_mut() else { return };

        // Caixa que envolve tudo o que está sendo colado
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for k in &keys {
            x0 = x0.min(k.x);
            y0 = y0.min(k.y);
            x1 = x1.max(k.x + k.w);
            y1 = y1.max(k.y + k.h);
        }
        let (tx, ty) = match hover {
            Some([hx, hy]) => {
                let sn = |v: f32| if snap > 0.0 { (v / snap).round() * snap } else { v };
                self.paste_n = 0;
                (sn(hx - (x1 - x0) / 2.0), sn(hy - (y1 - y0) / 2.0))
            }
            None => {
                self.paste_n += 1;
                let o = 0.5 * self.paste_n as f32;
                (x0 + o, y0 + o)
            }
        };
        let (dx, dy) = (tx.max(0.0) - x0, ty.max(0.0) - y0);
        for k in keys.iter_mut() {
            k.x = (k.x + dx).max(0.0);
            k.y = (k.y + dy).max(0.0);
        }
        let n = keys.len();
        let first = l.keys.len();
        l.keys.extend(keys);
        self.selected = Some(first + n - 1);
        self.sel_vertex = None;
    }

    /// Atalhos: Ctrl+Z desfaz, Ctrl+Y (ou Ctrl+Shift+Z) refaz, Ctrl+C/Ctrl+X/Ctrl+V.
    /// Não age enquanto um campo de texto está em foco (ele tem o seu próprio desfazer).
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let (undo, redo, copy, cut, paste) = ctx.input(|i| {
            let z = i.key_pressed(Key::Z) && i.modifiers.command;
            let y = i.key_pressed(Key::Y) && i.modifiers.command;
            let (mut copy, mut cut) = (false, false);
            let mut paste: Option<String> = None;
            // O egui converte Ctrl+C/X/V em eventos próprios (não em Key)
            for e in &i.events {
                match e {
                    egui::Event::Copy => copy = true,
                    egui::Event::Cut => cut = true,
                    egui::Event::Paste(t) => paste = Some(t.clone()),
                    _ => {}
                }
            }
            (z && !i.modifiers.shift, y || (z && i.modifiers.shift), copy, cut, paste)
        });
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
        if copy || cut {
            self.copy_selected(ctx);
            if cut {
                self.remove_selected();
            }
        }
        if let Some(text) = paste {
            // Só cola se for texto copiado pelo kbview; qualquer outro texto é ignorado
            if let Ok(p) = serde_json::from_str::<ClipPayload>(&text) {
                self.clipboard = p.kbview_keys.clone();
                self.paste_keys(p.kbview_keys);
            }
        }
    }

    fn builtin(&self) -> Option<Layout> {
        match self.loaded_name.as_str() {
            "abnt2-completo" => Some(layout::abnt2()),
            "jogos" => Some(layout::jogos()),
            "nohboard" => Some(layout::nohboard()),
            _ => None,
        }
    }

    /// Chamado a cada quadro, em qualquer aba: se o layout ativo mudou, grava o anterior e
    /// carrega o novo.
    pub fn begin(&mut self, theme: &Theme) {
        if self.loaded_name != theme.layout {
            self.flush();
            let name = theme.layout.clone();
            self.load(&name);
        }
        self.theme_radius = theme.corner_radius;
    }

    /// Layout carregado (usado pela pré-visualização das outras abas).
    pub fn layout(&self) -> Option<&Layout> {
        self.layout.as_ref()
    }

    /// Histórico e salvamento automático. Chamar uma vez por quadro, depois de desenhar.
    pub fn end(&mut self, ctx: &egui::Context, status: &mut String) {
        self.track_history(ctx);
        self.autosave(ctx, status);
    }

    /// Área de edição (canvas). Só é desenhada na aba Layout; os atalhos (Ctrl+Z, Ctrl+C...)
    /// também só valem lá.
    pub fn canvas_ui(&mut self, ui: &mut egui::Ui, height: f32) {
        self.shortcuts(ui.ctx());

        let Some(layout_ref) = self.layout.as_ref() else {
            if let Some(e) = &self.error {
                ui.colored_label(Color32::LIGHT_RED, format!("Não foi possível ler o layout: {e}"));
            }
            return;
        };

        // Zoom inicial: cabe na largura disponível
        if self.zoom <= 0.0 {
            let (mx, _) = extents(layout_ref);
            let w = (mx * layout_ref.pitch.max(8.0) - layout_ref.gap + 2.0 * layout_ref.margin).max(1.0);
            self.zoom = ((ui.available_width() - 30.0) / w).clamp(0.4, 1.5);
        }

        egui::ScrollArea::both()
            .id_source("canvas_scroll")
            .max_height(height)
            .auto_shrink([false, false])
            .drag_to_scroll(false)
            .show(ui, |ui| self.canvas(ui));
    }

    /// Cartão "Layout": desfazer/refazer e ações sobre o arquivo do layout.
    pub fn actions_ui(
        &mut self,
        ui: &mut egui::Ui,
        theme: &mut Theme,
        status: &mut String,
        layouts: &mut Vec<String>,
    ) {
        let builtin = self.builtin();
        let can_undo = !self.undo_stack.is_empty() || self.committed.as_ref() != self.layout.as_ref();
        let can_redo = !self.redo_stack.is_empty();
        let (mut do_undo, mut do_redo) = (false, false);
        let w = ui.available_width();
        let half = ((w - ui.spacing().item_spacing.x) / 2.0).max(60.0);

        ui.horizontal(|ui| {
            if ui
                .add_enabled(can_undo, egui::Button::new("Desfazer").min_size(vec2(half, 30.0)))
                .on_hover_text("Ctrl+Z")
                .clicked()
            {
                do_undo = true;
            }
            if ui
                .add_enabled(can_redo, egui::Button::new("Refazer").min_size(vec2(half, 30.0)))
                .on_hover_text("Ctrl+Y (ou Ctrl+Shift+Z)")
                .clicked()
            {
                do_redo = true;
            }
        });

        let full = vec2(w, 30.0);
        if ui.add(egui::Button::new("Criar cópia deste layout...").min_size(full)).clicked() {
            self.show_copy = !self.show_copy;
        }
        if ui
            .add(egui::Button::new("Ajustes gerais (tamanho, espaço, margem)").min_size(full))
            .clicked()
        {
            self.show_general = !self.show_general;
        }
        if ui
            .add_enabled(builtin.is_some(), egui::Button::new("Restaurar ao padrão").min_size(full))
            .clicked()
        {
            if let Some(b) = builtin {
                self.layout = Some(b);
                self.selected = None;
                self.zoom = 0.0;
                *status = "Layout restaurado ao padrão.".to_string();
            }
        }
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new("Abrir pasta").min_size(vec2(half, 28.0))).clicked() {
                let _ = std::process::Command::new("explorer").arg(Layout::dir()).spawn();
            }
            if ui.add(egui::Button::new("Atualizar lista").min_size(vec2(half, 28.0))).clicked() {
                *layouts = Layout::list();
            }
        });

        self.copy_row(ui, theme, status, layouts);
        self.general_row(ui);

        if do_undo {
            self.undo();
        }
        if do_redo {
            self.redo();
        }
    }

    /// Cartão "Ferramentas": adicionar, grade e zoom.
    pub fn tools_ui(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().slider_width = (ui.available_width() - 70.0).clamp(60.0, 200.0);
        let new_x = self.layout.as_ref().map_or(0.0, |l| extents(l).0 + 0.25);
        self.toolbar(ui, new_x);
    }

    /// Linha que aparece só quando se pede "Criar cópia".
    fn copy_row(
        &mut self,
        ui: &mut egui::Ui,
        theme: &mut Theme,
        status: &mut String,
        layouts: &mut Vec<String>,
    ) {
        if !self.show_copy {
            return;
        }
        let mut create = false;
        let mut cancel = false;
        panel(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Nome do novo layout:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_name)
                        .desired_width(130.0)
                        .hint_text("meu-layout"),
                );
                if ui.button("Criar cópia").clicked() {
                    create = true;
                }
                if ui.button("Cancelar").clicked() {
                    cancel = true;
                }
            });
        });
        ui.add_space(6.0);

        if cancel {
            self.show_copy = false;
        }
        if create {
            let name = sanitize(&self.new_name);
            if name.is_empty() {
                *status = "Digite um nome para o novo layout.".to_string();
            } else if Layout::path_of(&name).exists() {
                *status = format!("Já existe um layout chamado '{name}'.");
            } else if let Some(mut copy) = self.layout.clone() {
                copy.name = self.new_name.trim().to_string();
                match copy.save(&name) {
                    Ok(()) => {
                        self.flush(); // grava também as edições pendentes do layout atual
                        *layouts = Layout::list();
                        theme.layout = name; // vira o layout ativo; o editor recarrega no próximo frame
                        self.new_name.clear();
                        self.show_copy = false;
                        *status = "Cópia criada e ativada.".to_string();
                    }
                    Err(e) => *status = format!("Erro ao criar cópia: {e}"),
                }
            }
        }
    }

    /// Linha que aparece só quando se pede "Ajustes gerais".
    fn general_row(&mut self, ui: &mut egui::Ui) {
        if !self.show_general {
            return;
        }
        let mut close = false;
        if let Some(l) = self.layout.as_mut() {
            panel(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Nome:");
                    ui.add(egui::TextEdit::singleline(&mut l.name).desired_width(150.0));
                    ui.label("Tamanho da tecla (px):");
                    ui.add(egui::DragValue::new(&mut l.pitch).speed(0.5).clamp_range(16.0..=120.0));
                    ui.label("Espaço (px):");
                    ui.add(egui::DragValue::new(&mut l.gap).speed(0.2).clamp_range(0.0..=20.0));
                    ui.label("Margem (px):");
                    ui.add(egui::DragValue::new(&mut l.margin).speed(0.2).clamp_range(0.0..=60.0));
                    if ui.button("Fechar").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(6.0);
        }
        if close {
            self.show_general = false;
        }
    }

    /// Barra de ferramentas: adicionar, grade, zoom.
    fn toolbar(&mut self, ui: &mut egui::Ui, new_x: f32) {
        let mut add: Option<KeyDef> = None;
        let mut add_many: Option<Vec<KeyDef>> = None;
        let mut paste_req = false;

        ui.vertical(|ui| {
            ui.menu_button("+ Adicionar", |ui| {
                if ui.button("Mouse completo (desenho)").clicked() {
                    add_many = Some(layout::mouse_parts(new_x, 0.0));
                    ui.close_menu();
                }
                let can_paste = !self.clipboard.is_empty();
                if ui.add_enabled(can_paste, egui::Button::new("Colar tecla copiada (Ctrl+V)")).clicked() {
                    paste_req = true;
                    ui.close_menu();
                }
                ui.separator();
                if let Some(p) = pick_menu(ui, &self.catalog, &mut self.key_filter) {
                    add = Some(key_from_pick(p, new_x));
                }
            });

            ui.separator();
            let mut grid = self.snap > 0.0;
            if ui.checkbox(&mut grid, "Alinhar à grade").changed() {
                self.snap = if grid { 0.25 } else { 0.0 };
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Zoom:");
                ui.add(egui::Slider::new(&mut self.zoom, 0.3..=2.0).show_value(false));
            });
        });
        ui.add_space(4.0);

        if paste_req {
            let ks = self.clipboard.clone();
            self.paste_keys(ks);
        }
        if let Some(k) = add {
            if let Some(l) = self.layout.as_mut() {
                l.keys.push(k);
                self.selected = Some(l.keys.len() - 1);
            }
        }
        if let Some(ks) = add_many {
            if let Some(l) = self.layout.as_mut() {
                l.keys.extend(ks);
                self.selected = None;
            }
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let zoom = self.zoom.max(0.1);
        let snap = self.snap;
        let theme_r = self.theme_radius;
        let Some(layout) = self.layout.as_mut() else { return };

        let pitch = layout.pitch.max(8.0);
        let gap = layout.gap.max(0.0);
        let margin = layout.margin.max(0.0);
        let def_r = theme_r / pitch; // raio padrão do tema em unidades de tecla
        let (mx, my) = extents(layout);
        let content = vec2(mx * pitch - gap + 2.0 * margin, my * pitch - gap + 2.0 * margin) * zoom;

        let avail = ui.available_size();
        let size = vec2((content.x + 40.0).max(avail.x), (content.y + 40.0).max(avail.y));
        let (resp, painter) = ui.allocate_painter(size, Sense::click_and_drag());
        let origin = resp.rect.min + vec2(10.0, 10.0);
        // Para "colar": onde o ponteiro está, em unidades de tecla (None se fora do canvas)
        self.hover_units = resp.hover_pos().map(|p| {
            [
                (((p.x - origin.x) / zoom - margin) / pitch).max(0.0),
                (((p.y - origin.y) / zoom - margin) / pitch).max(0.0),
            ]
        });

        let rect_of = move |k: &KeyDef| {
            Rect::from_min_size(
                origin + vec2(margin + k.x * pitch, margin + k.y * pitch) * zoom,
                vec2((k.w * pitch - gap).max(2.0), (k.h * pitch - gap).max(2.0)) * zoom,
            )
        };
        // Raio de um canto em pixels de tela
        let radius_px = move |k: &KeyDef, c: usize| k.round.map(|q| q[c]).unwrap_or(def_r) * pitch * zoom;

        // Reajusta x/y/w/h da tecla ao contorno (pontos em pixels de tela) e renormaliza os vértices
        let refit = move |k: &mut KeyDef, pts: &[Pos2]| {
            if pts.len() < 3 {
                return;
            }
            let (mut lo, mut hi) = (pts[0], pts[0]);
            for p in pts {
                lo.x = lo.x.min(p.x);
                lo.y = lo.y.min(p.y);
                hi.x = hi.x.max(p.x);
                hi.y = hi.y.max(p.y);
            }
            let ew = (hi.x - lo.x).max(2.0);
            let eh = (hi.y - lo.y).max(2.0);
            k.x = (((lo.x - origin.x) / zoom - margin) / pitch).max(0.0);
            k.y = (((lo.y - origin.y) / zoom - margin) / pitch).max(0.0);
            k.w = ((ew / zoom + gap) / pitch).max(0.05);
            k.h = ((eh / zoom + gap) / pitch).max(0.05);
            if let Some(v) = k.poly.as_mut() {
                for (q, p) in v.iter_mut().zip(pts) {
                    q[0] = (p.x - lo.x) / ew;
                    q[1] = (p.y - lo.y) / eh;
                }
            }
        };
        // Remove o vértice `vi` (mínimo de 3) e reajusta a forma
        let drop_vertex = move |k: &mut KeyDef, vi: usize| {
            let r = rect_of(&*k);
            let mut pts = control_pts(&*k, r);
            if pts.len() > 3 && vi < pts.len() {
                pts.remove(vi);
                if let Some(v) = k.poly.as_mut() {
                    v.remove(vi);
                }
                refit(k, &pts);
            }
        };

        // A tecla está sob o ponteiro? (formato livre: dentro do contorno)
        let key_hit = move |k: &KeyDef, p: Pos2| -> bool {
            let r = rect_of(k);
            if k.poly.is_some() {
                r.expand(2.0).contains(p) && point_in_poly(&screen_poly(k, r, pitch * zoom), p)
            } else {
                r.contains(p)
            }
        };
        // Qual alça (se alguma) está sob o ponteiro
        let hit_handle = move |k: &KeyDef, p: Pos2, sv: Option<usize>| -> Option<DragMode> {
            let r = rect_of(k);
            if let Some(v) = &k.poly {
                let cp = control_pts(k, r);
                if let Some(i) = sv.filter(|&i| i < cp.len()) {
                    let hp = cp[i] + bisector(&cp, i) * (v[i][2] * pitch * zoom + RADIUS_INSET);
                    if hp.distance(p) <= 9.0 {
                        return Some(DragMode::VertexRadius(i));
                    }
                }
                let mut best: Option<(f32, usize)> = None;
                for (i, q) in cp.iter().enumerate() {
                    let d = q.distance(p);
                    if d <= 9.0 && best.map_or(true, |(bd, _)| d < bd) {
                        best = Some((d, i));
                    }
                }
                return best.map(|(_, i)| DragMode::Vertex(i));
            }
            // Retângulo: bolinha de raio primeiro, depois quadradinho do canto
            let mut best: Option<(f32, usize)> = None;
            // O rastreador é um círculo: sem bolinhas de raio
            let n_radius = if k.mouse.as_deref() == Some("move") { 0 } else { 4 };
            for c in 0..n_radius {
                let d = radius_handle_pos(r, c, radius_px(k, c)).distance(p);
                if d <= 9.0 && best.map_or(true, |(bd, _)| d < bd) {
                    best = Some((d, c));
                }
            }
            if let Some((_, c)) = best {
                return Some(DragMode::Radius(c));
            }
            for (c, pt) in corners(r).iter().enumerate() {
                if Rect::from_center_size(*pt, vec2(RESIZE_HANDLE, RESIZE_HANDLE)).expand(3.0).contains(p) {
                    return Some(DragMode::Resize(c));
                }
            }
            None
        };

        // ---- Interação ----
        if resp.drag_started() {
            if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                let mut target: Option<(usize, DragMode)> = None;
                if let Some(s) = self.selected {
                    if s < layout.keys.len() {
                        if let Some(m) = hit_handle(&layout.keys[s], p, self.sel_vertex) {
                            target = Some((s, m));
                        }
                    }
                }
                if target.is_none() {
                    for i in (0..layout.keys.len()).rev() {
                        if key_hit(&layout.keys[i], p) {
                            target = Some((i, DragMode::Move));
                            break;
                        }
                    }
                }
                if let Some((i, mode)) = target {
                    // Arredondar uma tecla sem "cantos próprios": parte do raio do tema
                    if matches!(mode, DragMode::Radius(_)) && layout.keys[i].round.is_none() {
                        layout.keys[i].round = Some([def_r; 4]);
                    }
                    if self.selected != Some(i) {
                        self.sel_vertex = None;
                    }
                    if let DragMode::Vertex(j) | DragMode::VertexRadius(j) = mode {
                        self.sel_vertex = Some(j);
                    }
                    let k = &layout.keys[i];
                    self.selected = Some(i);
                    self.drag = Some(Drag {
                        idx: i,
                        mode,
                        origin: [k.x, k.y, k.w, k.h],
                        accum: Vec2::ZERO,
                    });
                }
            }
        }
        if resp.dragged() {
            if let Some(d) = self.drag.as_mut() {
                d.accum += resp.drag_delta();
                let du = d.accum / (pitch * zoom);
                let shift = ui.input(|i| i.modifiers.shift);
                let pointer = ui.input(|i| i.pointer.latest_pos());
                let sn = |v: f32| if snap > 0.0 { (v / snap).round() * snap } else { v };
                if let Some(k) = layout.keys.get_mut(d.idx) {
                    match d.mode {
                        DragMode::Move => {
                            k.x = sn(d.origin[0] + du.x).max(0.0);
                            k.y = sn(d.origin[1] + du.y).max(0.0);
                        }
                        DragMode::Resize(c) => {
                            // O canto oposto fica parado. Shift = mantém a proporção.
                            let [ox, oy, ow, oh] = d.origin;
                            let min = snap.max(0.25);
                            let left = c == 0 || c == 3;
                            let top = c == 0 || c == 1;
                            let (mut nx, mut ny) = (ox, oy);
                            let mut nw: f32;
                            let mut nh: f32;
                            if shift {
                                let wx = if left { -du.x } else { du.x };
                                let hy = if top { -du.y } else { du.y };
                                let f = (((ow + wx) / ow + (oh + hy) / oh) * 0.5).max(min / ow.min(oh));
                                nw = ow * f;
                                nh = oh * f;
                                nx = if left { ox + ow - nw } else { ox };
                                ny = if top { oy + oh - nh } else { oy };
                            } else {
                                if left {
                                    nx = sn(ox + du.x).min(ox + ow - min);
                                    nw = ox + ow - nx;
                                } else {
                                    nw = (sn(ox + ow + du.x) - ox).max(min);
                                }
                                if top {
                                    ny = sn(oy + du.y).min(oy + oh - min);
                                    nh = oy + oh - ny;
                                } else {
                                    nh = (sn(oy + oh + du.y) - oy).max(min);
                                }
                            }
                            if nx < 0.0 {
                                nw += nx;
                                nx = 0.0;
                            }
                            if ny < 0.0 {
                                nh += ny;
                                ny = 0.0;
                            }
                            k.x = nx;
                            k.y = ny;
                            k.w = nw.max(min);
                            k.h = nh.max(min);
                        }
                        DragMode::Radius(c) => {
                            // Raio = quanto o ponteiro se afasta do canto na diagonal (menos o recuo da bolinha).
                            // Shift = os 4 cantos juntos.
                            if let Some(p) = pointer {
                                let corner = corners(rect_of(&*k))[c];
                                let (sx, sy) = INWARD[c];
                                let off = ((p.x - corner.x) * sx + (p.y - corner.y) * sy) * 0.5;
                                let max_r = (k.w * pitch - gap).min(k.h * pitch - gap).max(0.0) * 0.5 / pitch;
                                let v = (off - RADIUS_INSET).max(0.0) / (pitch * zoom);
                                let v = ((v / 0.02).round() * 0.02).clamp(0.0, max_r);
                                let q = k.round.get_or_insert([def_r; 4]);
                                if shift {
                                    *q = [v; 4];
                                } else {
                                    q[c] = v;
                                }
                            }
                        }
                        DragMode::Vertex(j) => {
                            // O vértice segue o ponteiro (alinhado à grade; Shift = livre) e a tecla
                            // se reajusta ao novo contorno.
                            if let Some(p) = pointer {
                                let u = vec2(
                                    ((p.x - origin.x) / zoom - margin) / pitch,
                                    ((p.y - origin.y) / zoom - margin) / pitch,
                                );
                                let snapv = |v: f32| if shift { v } else { sn(v) };
                                let u = vec2(snapv(u.x).max(0.0), snapv(u.y).max(0.0));
                                let target = origin + (vec2(margin, margin) + u * pitch) * zoom;
                                let r = rect_of(&*k);
                                let mut pts = control_pts(&*k, r);
                                if j < pts.len() {
                                    pts[j] = target;
                                    refit(k, &pts);
                                }
                            }
                        }
                        DragMode::VertexRadius(j) => {
                            // Raio = distância do ponteiro ao vértice ao longo da bissetriz (menos o recuo).
                            // Shift = todos os vértices juntos.
                            if let Some(p) = pointer {
                                let r = rect_of(&*k);
                                let cp = control_pts(&*k, r);
                                if j < cp.len() {
                                    let off = (p - cp[j]).dot(bisector(&cp, j));
                                    let v = (off - RADIUS_INSET).max(0.0) / (pitch * zoom);
                                    let v = ((v / 0.02).round() * 0.02).clamp(0.0, 3.0);
                                    if let Some(poly) = k.poly.as_mut() {
                                        if shift {
                                            for q in poly.iter_mut() {
                                                q[2] = v;
                                            }
                                        } else {
                                            poly[j][2] = v;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if resp.drag_stopped() {
            self.drag = None;
        }
        if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                // Clicar numa alça não desmarca a tecla (e, num vértice, seleciona o vértice)
                let hit = self
                    .selected
                    .filter(|&s| s < layout.keys.len())
                    .and_then(|s| hit_handle(&layout.keys[s], p, self.sel_vertex));
                match hit {
                    Some(DragMode::Vertex(j)) | Some(DragMode::VertexRadius(j)) => self.sel_vertex = Some(j),
                    Some(_) => {}
                    None => {
                        let new = (0..layout.keys.len()).rev().find(|&i| key_hit(&layout.keys[i], p));
                        if new != self.selected {
                            self.sel_vertex = None;
                        }
                        self.selected = new;
                    }
                }
            }
        }
        // Duplo clique numa aresta do contorno livre: acrescenta um vértice ali
        if resp.double_clicked() {
            if let (Some(p), Some(s)) = (resp.interact_pointer_pos(), self.selected) {
                if let Some(k) = layout.keys.get_mut(s) {
                    if k.poly.is_some() {
                        let r = rect_of(&*k);
                        let cp = control_pts(&*k, r);
                        let n = cp.len();
                        let on_vertex = cp.iter().any(|q| q.distance(p) <= 10.0);
                        let mut best: Option<(f32, usize, f32)> = None;
                        for i in 0..n {
                            let (d, t) = seg_dist(p, cp[i], cp[(i + 1) % n]);
                            if d <= 8.0 && best.map_or(true, |b| d < b.0) {
                                best = Some((d, i, t));
                            }
                        }
                        if let (false, Some((_, i, t))) = (on_vertex, best) {
                            if let Some(v) = k.poly.as_mut() {
                                let (a, b) = (v[i], v[(i + 1) % n]);
                                v.insert(i + 1, [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, 0.0]);
                                self.sel_vertex = Some(i + 1);
                            }
                        }
                    }
                }
            }
        }
        // Botão direito sobre um vértice: remove (mínimo de 3)
        if resp.secondary_clicked() {
            if let (Some(p), Some(s)) = (resp.interact_pointer_pos(), self.selected) {
                if let Some(k) = layout.keys.get_mut(s) {
                    if k.poly.is_some() {
                        let r = rect_of(&*k);
                        let cp = control_pts(&*k, r);
                        if let Some(i) = cp.iter().position(|q| q.distance(p) <= 10.0) {
                            drop_vertex(k, i);
                            self.sel_vertex = None;
                        }
                    }
                }
            }
        }

        // Teclado: Delete remove (o vértice selecionado, se houver; senão a tecla), setas movem
        if !ui.ctx().wants_keyboard_input() {
            if let Some(s) = self.selected.filter(|&s| s < layout.keys.len()) {
                let step = if snap > 0.0 { snap } else { 0.05 };
                let (del, l, r, u, d) = ui.input(|i| {
                    (
                        i.key_pressed(Key::Delete),
                        i.key_pressed(Key::ArrowLeft),
                        i.key_pressed(Key::ArrowRight),
                        i.key_pressed(Key::ArrowUp),
                        i.key_pressed(Key::ArrowDown),
                    )
                });
                if del {
                    let vcount = layout.keys[s].poly.as_ref().map(|v| v.len());
                    match (vcount, self.sel_vertex) {
                        (Some(n), Some(vi)) if n > 3 && vi < n => {
                            drop_vertex(&mut layout.keys[s], vi);
                            self.sel_vertex = None;
                        }
                        _ => {
                            layout.keys.remove(s);
                            self.selected = None;
                        }
                    }
                } else {
                    let k = &mut layout.keys[s];
                    if l {
                        k.x = (k.x - step).max(0.0);
                    }
                    if r {
                        k.x += step;
                    }
                    if u {
                        k.y = (k.y - step).max(0.0);
                    }
                    if d {
                        k.y += step;
                    }
                }
            }
        }

        // Cursor: sobre uma alça (ou durante o arrasto) mostra o que vai acontecer
        let icon_for = |m: DragMode| match m {
            DragMode::Resize(c) => {
                if c == 0 || c == 2 {
                    egui::CursorIcon::ResizeNwSe
                } else {
                    egui::CursorIcon::ResizeNeSw
                }
            }
            DragMode::Radius(_) | DragMode::VertexRadius(_) => egui::CursorIcon::Grab,
            DragMode::Vertex(_) => egui::CursorIcon::Move,
            DragMode::Move => egui::CursorIcon::Grabbing,
        };
        if let Some(d) = &self.drag {
            ui.ctx().set_cursor_icon(icon_for(d.mode));
        } else if let (Some(p), Some(s)) = (resp.hover_pos(), self.selected) {
            if s < layout.keys.len() {
                if let Some(m) = hit_handle(&layout.keys[s], p, self.sel_vertex) {
                    ui.ctx().set_cursor_icon(icon_for(m));
                }
            }
        }

        // ---- Desenho ----
        painter.rect_filled(resp.rect, 0.0, Color32::from_gray(22));
        // Área real do overlay (tudo fora dela não aparece)
        let overlay_rect = Rect::from_min_size(origin, content);
        painter.rect_filled(overlay_rect, Rounding::same(6.0), Color32::from_gray(34));
        painter.rect_stroke(overlay_rect, Rounding::same(6.0), Stroke::new(1.0_f32, Color32::from_gray(90)));

        let accent = st::ACCENT;
        let orange = Color32::WHITE;
        let font = FontId::proportional((14.0 * zoom).clamp(8.0, 22.0));
        let hover = if self.drag.is_none() { resp.hover_pos() } else { None };
        for (i, k) in layout.keys.iter().enumerate() {
            let r = rect_of(k);
            let invalid = k.mouse.is_none() && k.scancode.is_none() && !k.body;
            let fill = if k.body {
                Color32::from_rgb(75, 75, 75)
            } else if invalid {
                Color32::from_rgb(120, 40, 40)
            } else if k.mouse.is_some() {
                Color32::from_rgb(72, 70, 46)
            } else {
                Color32::from_rgb(55, 55, 55)
            };
            let selected = self.selected == Some(i);

            let is_tracker = k.mouse.as_deref() == Some("move");
            if is_tracker {
                // Rastreador do mouse: quadrado com um ponto e um rastro de exemplo
                let c = r.center();
                let rad = r.width().min(r.height()) / 2.0;
                let shape = k.style.track_shape;
                let dot_r = k
                    .style
                    .track_dot
                    .map(|d| (d / 2.0 * zoom).max(1.0))
                    .unwrap_or((rad * 0.12).max(3.0))
                    .min(rad);
                painter.rect_filled(r, Rounding::same(8.0), fill);
                let head = c + vec2(rad * 0.35, -rad * 0.12);
                for s in (1..=5).rev() {
                    let f = 1.0 - s as f32 / 6.0;
                    let pos = head - vec2(rad * 0.14, -rad * 0.05) * s as f32;
                    st::dot_shape(&painter, pos, (dot_r * (0.35 + 0.65 * f)).max(0.75), shape, Color32::from_gray(235).gamma_multiply(f * f));
                }
                st::dot_shape(&painter, head, dot_r, shape, Color32::from_gray(235));
                if selected {
                    painter.rect_stroke(r, Rounding::same(8.0), Stroke::new(2.0_f32, accent));
                }
            } else if k.poly.is_some() {
                // Formato livre: preenche o contorno (triangulado) e desenha o rótulo
                let pts = screen_poly(k, r, pitch * zoom);
                let flat: Vec<[f32; 2]> = pts.iter().map(|p| [p.x, p.y]).collect();
                let mut mesh = egui::Mesh::default();
                for p in &pts {
                    mesh.colored_vertex(*p, fill);
                }
                for t in layout::triangulate(&flat) {
                    mesh.add_triangle(t[0] as u32, t[1] as u32, t[2] as u32);
                }
                painter.add(egui::Shape::mesh(mesh));
                painter.with_clip_rect(r).text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    &k.label,
                    font.clone(),
                    Color32::from_gray(235),
                );
                if selected {
                    painter.add(egui::Shape::closed_line(pts, Stroke::new(2.0_f32, accent)));
                }
            } else {
                let m = r.width().min(r.height()) / 2.0;
                let rounding = match k.round {
                    Some(q) => {
                        let f = |v: f32| (v * pitch * zoom).min(m);
                        Rounding { nw: f(q[0]), ne: f(q[1]), se: f(q[2]), sw: f(q[3]) }
                    }
                    None => Rounding::same((theme_r * zoom).min(m)),
                };
                painter.rect_filled(r, rounding, fill);
                painter.with_clip_rect(r).text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    &k.label,
                    font.clone(),
                    Color32::from_gray(235),
                );
                if selected {
                    painter.rect_stroke(r, rounding, Stroke::new(2.0_f32, accent));
                }
            }

            if selected {
                if let Some(v) = &k.poly {
                    // Contorno de controle: arestas (a que está sob o ponteiro fica laranja:
                    // duplo clique ali acrescenta um vértice) e os vértices
                    let cp = control_pts(k, r);
                    let n = cp.len();
                    for e in 0..n {
                        let (a, b) = (cp[e], cp[(e + 1) % n]);
                        let hot = hover.map_or(false, |h| {
                            seg_dist(h, a, b).0 <= 6.0 && cp.iter().all(|q| q.distance(h) > 10.0)
                        });
                        let (w, c) = if hot { (3.0_f32, orange) } else { (1.0_f32, accent.gamma_multiply(0.6)) };
                        painter.line_segment([a, b], Stroke::new(w, c));
                    }
                    for (vi, q) in cp.iter().enumerate() {
                        let sel = self.sel_vertex == Some(vi);
                        painter.rect_filled(
                            Rect::from_center_size(*q, vec2(9.0, 9.0)),
                            2.0,
                            if sel { Color32::WHITE } else { accent },
                        );
                    }
                    // Bolinha de raio só no vértice selecionado (evita sobreposição)
                    if let Some(vi) = self.sel_vertex.filter(|&vi| vi < n) {
                        let hp = cp[vi] + bisector(&cp, vi) * (v[vi][2] * pitch * zoom + RADIUS_INSET);
                        painter.line_segment([cp[vi], hp], Stroke::new(1.0_f32, accent.gamma_multiply(0.6)));
                        painter.circle_filled(hp, 5.0, Color32::from_gray(25));
                        painter.circle_stroke(hp, 5.0, Stroke::new(1.5_f32, accent));
                    }
                } else {
                    // Retângulo: quadradinhos nos 4 cantos (redimensionar) e bolinhas (arredondar)
                    for pt in corners(r) {
                        painter.rect_filled(Rect::from_center_size(pt, vec2(RESIZE_HANDLE, RESIZE_HANDLE)), 2.0, accent);
                    }
                    for c in 0..(if is_tracker { 0 } else { 4 }) {
                        let hp = radius_handle_pos(r, c, radius_px(k, c));
                        painter.circle_filled(hp, 5.0, Color32::from_gray(25));
                        painter.circle_stroke(hp, 5.0, Stroke::new(1.5_f32, accent));
                    }
                }
            }
        }
    }

    /// Painel da tecla selecionada: o básico sempre visível, o técnico em "Avançado".
    pub fn properties_ui(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        let Some(layout) = self.layout.as_mut() else { return };
        let Some(i) = self.selected.filter(|&i| i < layout.keys.len()) else {
            ui.label(
                RichText::new("Clique numa tecla para editar. Arraste para mover e puxe os cantos para redimensionar. Delete remove. Ctrl+C / Ctrl+V copia e cola a tecla (com a forma); Ctrl+Z desfaz.")
                    .small()
                    .color(st::TEXT_DIM),
            );
            return;
        };

        let mut pick: Option<Pick> = None;
        let mut remove = false;
        let mut dup = false;
        let (mut copy_req, mut flip_h, mut flip_v) = (false, false, false);
        let catalog = &self.catalog;
        let filter = &mut self.key_filter;
        let show_adv = &mut self.show_adv;
        let def_r = self.theme_radius / layout.pitch.max(8.0);
        let (pitch_px, gap_px) = (layout.pitch.max(8.0), layout.gap.max(0.0));
        let mut reset_vertex = false;

        {
            let k = &mut layout.keys[i];
            panel(ui, |ui| {
                // ---- Linha 1: o que a tecla é ----
                ui.horizontal_wrapped(|ui| {
                    if k.body {
                        ui.label(RichText::new("Silhueta do mouse (decorativa, não reage a cliques)").strong());
                    } else {
                        ui.label("Rótulo:");
                        ui.add(egui::TextEdit::singleline(&mut k.label).desired_width(70.0));
                        ui.label("Tecla:");
                        let current = match &k.mouse {
                            Some(m) => mouse_title(m),
                            None => key_title(catalog, k.scancode, k.extended),
                        };
                        ui.menu_button(current, |ui| {
                            if let Some(p) = pick_menu(ui, catalog, filter) {
                                pick = Some(p);
                            }
                        });
                    }
                    let mut free = k.poly.is_some();
                    if ui.checkbox(&mut free, "Formato livre").changed() {
                        k.poly = if free { Some(rect_to_poly(k.round.unwrap_or([def_r; 4]))) } else { None };
                        reset_vertex = true;
                    }
                });

                // ---- Linha 2: posição e tamanho ----
                ui.horizontal_wrapped(|ui| {
                    ui.label("X:");
                    ui.add(egui::DragValue::new(&mut k.x).speed(0.05).clamp_range(0.0..=100.0).fixed_decimals(2));
                    ui.label("Y:");
                    ui.add(egui::DragValue::new(&mut k.y).speed(0.05).clamp_range(0.0..=100.0).fixed_decimals(2));
                    ui.label("Largura:");
                    ui.add(egui::DragValue::new(&mut k.w).speed(0.05).clamp_range(0.25..=30.0).fixed_decimals(2));
                    ui.label("Altura:");
                    ui.add(egui::DragValue::new(&mut k.h).speed(0.05).clamp_range(0.25..=30.0).fixed_decimals(2));
                });

                // ---- Linha 3: ações ----
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Copiar").on_hover_text("Ctrl+C. Cola com Ctrl+V, levando a forma junto").clicked() {
                        copy_req = true;
                    }
                    if ui.button("Duplicar").clicked() {
                        dup = true;
                    }
                    if ui.button("Remover").clicked() {
                        remove = true;
                    }
                    ui.separator();
                    if ui
                        .button("Espelhar H")
                        .on_hover_text("Espelha a forma na horizontal (esquerda e direita)")
                        .clicked()
                    {
                        flip_h = true;
                    }
                    if ui
                        .button("Espelhar V")
                        .on_hover_text("Espelha a forma na vertical (cima e baixo)")
                        .clicked()
                    {
                        flip_v = true;
                    }
                    ui.separator();
                    if ui.selectable_label(*show_adv, "Avançado").clicked() {
                        *show_adv = !*show_adv;
                    }
                });

                // ---- Avançado: scancode, corpo e cantos ----
                if *show_adv {
                    ui.separator();
                    egui::ScrollArea::vertical().max_height(120.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut k.body, "Corpo decorativo");
                        if !k.body && k.mouse.is_none() {
                            ui.label("Scancode:");
                            let mut sc = k.scancode.unwrap_or(0);
                            if ui
                                .add(egui::DragValue::new(&mut sc).hexadecimal(2, true, false).clamp_range(0..=255))
                                .changed()
                            {
                                k.scancode = Some(sc);
                            }
                            ui.checkbox(&mut k.extended, "Estendida");
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        let mut custom = k.round.is_some();
                        if k.poly.is_none() && ui.checkbox(&mut custom, "Cantos próprios").changed() {
                            k.round = if custom { Some([0.25; 4]) } else { None };
                        }
                        if let (true, Some(r)) = (k.poly.is_none(), k.round.as_mut()) {
                            for (name, v) in ["sup. esq.", "sup. dir.", "inf. dir.", "inf. esq."].iter().zip(r.iter_mut()) {
                                ui.label(*name);
                                ui.add(egui::DragValue::new(v).speed(0.02).clamp_range(0.0..=3.0).fixed_decimals(2));
                            }
                        }
                    });
                        ui.separator();
                        if k.mouse.as_deref() == Some("move") {
                            opt_f32(ui, "Sensibilidade do movimento (x)", &mut k.style.track_gain, 1.0, 0.1..=5.0, 0.05);
                            let side = (k.w * pitch_px - gap_px).min(k.h * pitch_px - gap_px);
                            let auto_d = ((side / 2.0 * 0.12).max(3.0) * 2.0).round();
                            opt_f32(ui, "Tamanho do ponto (px)", &mut k.style.track_dot, auto_d, 1.0..=200.0, 0.5);
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Forma do ponto:");
                                ui.selectable_value(&mut k.style.track_shape, layout::TrackShape::Circle, "Círculo");
                                ui.selectable_value(&mut k.style.track_shape, layout::TrackShape::Square, "Quadrado");
                                ui.selectable_value(&mut k.style.track_shape, layout::TrackShape::Rounded, "Arredondado");
                            });
                        }
                        opt_f32(ui, "Tamanho do texto (x)", &mut k.style.font_scale, 1.0, 0.1..=3.0, 0.05);
                        let down_default = k.style.font_scale.unwrap_or(1.0);
                        opt_f32(
                            ui,
                            "Tamanho do texto pressionada (x)",
                            &mut k.style.font_scale_down,
                            down_default,
                            0.1..=3.0,
                            0.05,
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(&mut k.style.no_border, "Sem borda");
                            ui.add_enabled(
                                !k.style.no_border,
                                egui::Checkbox::new(&mut k.style.no_border_down, "Sem borda ao pressionar"),
                            );
                        });
                    });
                }
                ui.label(
                    RichText::new(if k.poly.is_some() {
                        "Formato livre: arraste os vértices (Shift = sem grade). Duplo clique numa aresta acrescenta um vértice; clique direito (ou Delete) num vértice remove. A bolinha do vértice selecionado arredonda (Shift = todos)."
                    } else {
                        "Quadradinhos nos cantos: redimensionar (Shift mantém a proporção). Bolinhas: arredondar o canto (Shift = os 4 juntos). Para pontas e lados inclinados, marque \"Formato livre\"."
                    })
                        .small()
                        .color(st::TEXT_DIM),
                );
            });
        }

        if reset_vertex {
            self.sel_vertex = None;
        }
        if flip_h {
            flip_key(&mut layout.keys[i], true);
        }
        if flip_v {
            flip_key(&mut layout.keys[i], false);
        }
        if copy_req {
            self.clipboard = vec![layout.keys[i].clone()];
            self.paste_n = 0;
            if let Some(json) = payload_json(&self.clipboard) {
                ui.ctx().output_mut(|o| o.copied_text = json);
            }
        }

        if let Some(p) = pick {
            let k = &mut layout.keys[i];
            match p {
                Pick::Key(label, sc, ext) => {
                    k.scancode = Some(sc & 0xFF);
                    k.extended = ext;
                    k.mouse = None;
                    k.label = label;
                }
                Pick::Mouse(name, short) => {
                    k.mouse = Some(name.to_string());
                    k.scancode = None;
                    k.extended = false;
                    k.label = short.to_string();
                }
            }
        }
        if dup {
            let mut c = layout.keys[i].clone();
            c.x += 0.25;
            c.y += 0.25;
            layout.keys.push(c);
            self.selected = Some(layout.keys.len() - 1);
        } else if remove {
            layout.keys.remove(i);
            self.selected = None;
        }
    }

    /// Salva na hora a cada mudança (gravação atômica); o overlay percebe em ~30 ms.
    fn autosave(&mut self, ctx: &egui::Context, status: &mut String) {
        if self.layout.is_none() || self.layout == self.saved {
            self.dirty_since = None;
            return;
        }
        let res = self.layout.as_ref().map(|l| l.save(&self.loaded_name));
        match res {
            Some(Ok(())) => {
                self.saved = self.layout.clone();
                self.dirty_since = None;
                *status = "Layout salvo. O overlay atualiza na hora.".to_string();
            }
            Some(Err(e)) => {
                // Ex.: o overlay estava lendo o arquivo naquele instante; tenta de novo já já
                *status = format!("Erro ao salvar layout: {e}");
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            None => {}
        }
    }
}