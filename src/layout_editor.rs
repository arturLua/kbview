//! Editor visual de layouts (aba "Layout" do painel).
//!
//! Edita o layout ATIVO (o escolhido em `theme.layout`). Salva sozinho no .json com
//! debounce; como o overlay recarrega o arquivo quando ele muda, a edição aparece ao vivo.

use std::time::{Duration, Instant};

use eframe::egui::{self, vec2, Align2, Color32, FontId, Key, Rect, RichText, Rounding, Sense, Stroke, Vec2};

use crate::layout::{self, KeyDef, Layout};
use crate::theme::Theme;
use crate::ui_style as st;

/// (título no menu, nome no JSON, rótulo curto na tecla)
const MOUSE_CATALOG: [(&str, &str, &str); 7] = [
    ("Botão esquerdo", "left", "L"),
    ("Botão direito", "right", "R"),
    ("Botão do meio", "middle", "M"),
    ("Botão lateral X1", "x1", "X1"),
    ("Botão lateral X2", "x2", "X2"),
    ("Roda para cima", "wheel_up", "^"),
    ("Roda para baixo", "wheel_down", "v"),
];

#[derive(Clone, Copy, PartialEq)]
enum DragMode {
    Move,
    Resize,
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
            x,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        },
    }
}

/// Faixa com fundo sutil, usada nas linhas de opções do editor.
fn panel(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(st::SURFACE)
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
    }

    fn builtin(&self) -> Option<Layout> {
        match self.loaded_name.as_str() {
            "abnt2-completo" => Some(layout::abnt2()),
            "jogos" => Some(layout::jogos()),
            _ => None,
        }
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        theme: &mut Theme,
        status: &mut String,
        layouts: &mut Vec<String>,
    ) {
        // Trocou o layout ativo (aqui ou por "Criar cópia"): grava o anterior e carrega o novo
        if self.loaded_name != theme.layout {
            self.flush();
            let name = theme.layout.clone();
            self.load(&name);
        }

        self.top_bar(ui, theme, status, layouts);
        self.copy_row(ui, theme, status, layouts);
        self.general_row(ui);
        ui.add_space(2.0);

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
        let new_x = extents(layout_ref).0 + 0.25;

        self.toolbar(ui, new_x);

        // ---- Canvas (reserva espaço para o painel da tecla selecionada) ----
        let extra = if self.selected.is_some() && self.show_adv { 90.0 } else { 0.0 };
        let canvas_h = (ui.available_height() - 175.0 - extra).clamp(150.0, 520.0);
        egui::ScrollArea::both()
            .id_source("canvas_scroll")
            .max_height(canvas_h)
            .auto_shrink([false, false])
            .drag_to_scroll(false)
            .show(ui, |ui| self.canvas(ui));

        // ---- Tecla selecionada ----
        self.properties(ui);

        self.autosave(ui.ctx(), status);
    }

    /// Linha de cima: escolha do layout + menu "Mais..." com o que se usa pouco.
    fn top_bar(
        &mut self,
        ui: &mut egui::Ui,
        theme: &mut Theme,
        status: &mut String,
        layouts: &mut Vec<String>,
    ) {
        let builtin = self.builtin();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Layout:").color(st::TEXT_DIM));
            egui::ComboBox::from_id_source("layout")
                .width(220.0)
                .selected_text(theme.layout.clone())
                .show_ui(ui, |ui| {
                    for name in layouts.iter() {
                        if ui.selectable_label(theme.layout == *name, name).clicked() {
                            theme.layout = name.clone();
                        }
                    }
                });

            ui.menu_button("Mais...", |ui| {
                if ui.button("Criar cópia deste layout...").clicked() {
                    self.show_copy = true;
                    ui.close_menu();
                }
                if ui.button("Ajustes gerais (tamanho, espaço, margem)").clicked() {
                    self.show_general = !self.show_general;
                    ui.close_menu();
                }
                if ui
                    .add_enabled(builtin.is_some(), egui::Button::new("Restaurar ao padrão"))
                    .clicked()
                {
                    if let Some(b) = builtin {
                        self.layout = Some(b);
                        self.selected = None;
                        self.zoom = 0.0;
                        *status = "Layout restaurado ao padrão.".to_string();
                    }
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("Abrir pasta dos layouts").clicked() {
                    let _ = std::process::Command::new("explorer").arg(Layout::dir()).spawn();
                    ui.close_menu();
                }
                if ui.button("Atualizar lista").clicked() {
                    *layouts = Layout::list();
                    ui.close_menu();
                }
            });
        });
        ui.add_space(4.0);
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
            ui.horizontal(|ui| {
                ui.label("Nome do novo layout:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_name)
                        .desired_width(180.0)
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

        ui.horizontal(|ui| {
            ui.menu_button("+ Adicionar", |ui| {
                if ui.button("Mouse completo (desenho)").clicked() {
                    add_many = Some(layout::mouse_parts(new_x, 0.0));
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
            ui.label("Zoom:");
            ui.add(egui::Slider::new(&mut self.zoom, 0.3..=2.0).show_value(false));
        });
        ui.add_space(4.0);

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
        let Some(layout) = self.layout.as_mut() else { return };

        let pitch = layout.pitch.max(8.0);
        let gap = layout.gap.max(0.0);
        let margin = layout.margin.max(0.0);
        let (mx, my) = extents(layout);
        let content = vec2(mx * pitch - gap + 2.0 * margin, my * pitch - gap + 2.0 * margin) * zoom;

        let avail = ui.available_size();
        let size = vec2((content.x + 40.0).max(avail.x), (content.y + 40.0).max(avail.y));
        let (resp, painter) = ui.allocate_painter(size, Sense::click_and_drag());
        let origin = resp.rect.min + vec2(10.0, 10.0);

        let rect_of = move |k: &KeyDef| {
            Rect::from_min_size(
                origin + vec2(margin + k.x * pitch, margin + k.y * pitch) * zoom,
                vec2((k.w * pitch - gap).max(2.0), (k.h * pitch - gap).max(2.0)) * zoom,
            )
        };
        let handle_of = |r: Rect| Rect::from_min_max(r.max - vec2(14.0, 14.0), r.max);

        // ---- Interação ----
        if resp.drag_started() {
            if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                let mut target: Option<(usize, DragMode)> = None;
                if let Some(s) = self.selected {
                    if s < layout.keys.len() && handle_of(rect_of(&layout.keys[s])).expand(4.0).contains(p) {
                        target = Some((s, DragMode::Resize));
                    }
                }
                if target.is_none() {
                    for i in (0..layout.keys.len()).rev() {
                        if rect_of(&layout.keys[i]).contains(p) {
                            target = Some((i, DragMode::Move));
                            break;
                        }
                    }
                }
                if let Some((i, mode)) = target {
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
                let sn = |v: f32| if snap > 0.0 { (v / snap).round() * snap } else { v };
                if let Some(k) = layout.keys.get_mut(d.idx) {
                    match d.mode {
                        DragMode::Move => {
                            k.x = sn(d.origin[0] + du.x).max(0.0);
                            k.y = sn(d.origin[1] + du.y).max(0.0);
                        }
                        DragMode::Resize => {
                            let min = snap.max(0.25);
                            k.w = sn(d.origin[2] + du.x).max(min);
                            k.h = sn(d.origin[3] + du.y).max(min);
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
                self.selected = (0..layout.keys.len()).rev().find(|&i| rect_of(&layout.keys[i]).contains(p));
            }
        }

        // Teclado: Delete remove, setas movem (só se nenhum campo de texto está em foco)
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
                    layout.keys.remove(s);
                    self.selected = None;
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

        // Cursor de redimensionar sobre a alça da tecla selecionada
        if let (Some(p), Some(s)) = (resp.hover_pos(), self.selected) {
            if s < layout.keys.len() && handle_of(rect_of(&layout.keys[s])).contains(p) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
            }
        }

        // ---- Desenho ----
        painter.rect_filled(resp.rect, 0.0, Color32::from_gray(22));
        // Área real do overlay (tudo fora dela não aparece)
        let overlay_rect = Rect::from_min_size(origin, content);
        painter.rect_filled(overlay_rect, Rounding::same(6.0), Color32::from_gray(34));
        painter.rect_stroke(overlay_rect, Rounding::same(6.0), Stroke::new(1.0_f32, Color32::from_gray(90)));

        let font = FontId::proportional((14.0 * zoom).clamp(8.0, 22.0));
        for (i, k) in layout.keys.iter().enumerate() {
            let r = rect_of(k);
            let invalid = k.mouse.is_none() && k.scancode.is_none() && !k.body;
            let fill = if k.body {
                Color32::from_rgb(66, 70, 84)
            } else if invalid {
                Color32::from_rgb(120, 40, 40)
            } else if k.mouse.is_some() {
                Color32::from_rgb(44, 70, 92)
            } else {
                Color32::from_rgb(52, 56, 68)
            };
            let rounding = match k.round {
                Some(q) => {
                    let m = r.width().min(r.height()) / 2.0;
                    let f = |v: f32| (v * pitch * zoom).min(m);
                    Rounding { nw: f(q[0]), ne: f(q[1]), se: f(q[2]), sw: f(q[3]) }
                }
                None => Rounding::same((6.0 * zoom).max(2.0)),
            };
            painter.rect_filled(r, rounding, fill);
            painter.with_clip_rect(r).text(
                r.center(),
                Align2::CENTER_CENTER,
                &k.label,
                font.clone(),
                Color32::from_gray(235),
            );
            if self.selected == Some(i) {
                painter.rect_stroke(r, rounding, Stroke::new(2.0_f32, Color32::from_rgb(0, 170, 255)));
                painter.rect_filled(handle_of(r), 2.0, Color32::from_rgb(0, 170, 255));
            }
        }
    }

    /// Painel da tecla selecionada: o básico sempre visível, o técnico em "Avançado".
    fn properties(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        let Some(layout) = self.layout.as_mut() else { return };
        let Some(i) = self.selected.filter(|&i| i < layout.keys.len()) else {
            ui.label(
                RichText::new("Clique numa tecla para editar. Arraste para mover e puxe o canto para redimensionar. Delete remove.")
                    .small()
                    .color(st::TEXT_DIM),
            );
            return;
        };

        let mut pick: Option<Pick> = None;
        let mut remove = false;
        let mut dup = false;
        let catalog = &self.catalog;
        let filter = &mut self.key_filter;
        let show_adv = &mut self.show_adv;

        {
            let k = &mut layout.keys[i];
            panel(ui, |ui| {
                // ---- Linha 1: o que a tecla é ----
                ui.horizontal(|ui| {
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
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Remover").clicked() {
                            remove = true;
                        }
                        if ui.button("Duplicar").clicked() {
                            dup = true;
                        }
                    });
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
                    if ui.selectable_label(*show_adv, "Avançado").clicked() {
                        *show_adv = !*show_adv;
                    }
                });

                // ---- Avançado: scancode, corpo e cantos ----
                if *show_adv {
                    ui.separator();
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
                        if ui.checkbox(&mut custom, "Cantos próprios").changed() {
                            k.round = if custom { Some([0.25; 4]) } else { None };
                        }
                        if let Some(r) = k.round.as_mut() {
                            for (name, v) in ["sup. esq.", "sup. dir.", "inf. dir.", "inf. esq."].iter().zip(r.iter_mut()) {
                                ui.label(*name);
                                ui.add(egui::DragValue::new(v).speed(0.02).clamp_range(0.0..=3.0).fixed_decimals(2));
                            }
                        }
                    });
                }
            });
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

    /// Salva com debounce de 300 ms; o overlay recarrega o arquivo em até 0,5 s.
    fn autosave(&mut self, ctx: &egui::Context, status: &mut String) {
        if self.layout.is_none() || self.layout == self.saved {
            self.dirty_since = None;
            return;
        }
        let since = *self.dirty_since.get_or_insert_with(Instant::now);
        if since.elapsed() >= Duration::from_millis(300) {
            let res = self.layout.as_ref().map(|l| l.save(&self.loaded_name));
            match res {
                Some(Ok(())) => {
                    self.saved = self.layout.clone();
                    self.dirty_since = None;
                    *status = "Layout salvo. O overlay atualiza em até 0,5 s.".to_string();
                }
                Some(Err(e)) => {
                    *status = format!("Erro ao salvar layout: {e}");
                    self.dirty_since = Some(Instant::now());
                    ctx.request_repaint_after(Duration::from_millis(500));
                }
                None => {}
            }
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}