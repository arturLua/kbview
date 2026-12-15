//! Estilo visual do painel: paleta, tipografia e componentes reutilizáveis
//! (barra superior com abas, cartões com cabeçalho, controles e pré-visualização do teclado).

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, FontId, Margin, Pos2, Rect, RichText, Rounding, Sense, Stroke,
    TextStyle,
};

use crate::layout::{self, Layout};
use crate::theme::Theme;

// Paleta tirada da referência (iCUE): fundo da página #1F1F1F, cartões #131313, botões #2B2B2B,
// item ativo/hover #4B4B4B, texto branco/cinza #7C7D7F e destaque amarelo #ECE81A.
pub const BG: Color32 = Color32::from_rgb(31, 31, 31);
pub const SIDEBAR: Color32 = Color32::from_rgb(12, 12, 12); // campos de texto, pré-visualização
pub const SURFACE: Color32 = Color32::from_rgb(19, 19, 19); // cartões
pub const SURFACE_HI: Color32 = Color32::from_rgb(43, 43, 43); // botões, hover
pub const BORDER: Color32 = Color32::from_rgb(43, 43, 43);
pub const TEXT: Color32 = Color32::from_rgb(246, 250, 254);
pub const TEXT_DIM: Color32 = Color32::from_rgb(124, 125, 127);
pub const ACCENT: Color32 = Color32::from_rgb(236, 232, 26);
/// Fundo de itens selecionados (abas, layout ativo, ON): o próprio amarelo.
pub const ACCENT_BG: Color32 = Color32::from_rgb(236, 232, 26);
/// Texto/ícone por cima do amarelo.
pub const ON_ACCENT: Color32 = Color32::from_rgb(19, 19, 19);
pub const DANGER: Color32 = Color32::from_rgb(240, 100, 100);
pub const GOOD: Color32 = Color32::from_rgb(80, 200, 120);

/// Espaço entre os cartões de uma mesma linha.
pub const CARD_GAP: f32 = 14.0;

/// Família usada pelo preview das teclas: a fonte escolhida no tema (com fallback para a do painel,
/// para setas e outros símbolos que a fonte escolhida não tenha).
pub fn preview_family() -> egui::FontFamily {
    egui::FontFamily::Name("preview".into())
}

fn font_definitions(preview: Option<(Vec<u8>, u32)>) -> egui::FontDefinitions {
    // Segoe UI (fonte do Windows) deixa o painel com cara nativa; se não existir, fica a padrão.
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoeui".to_owned(), egui::FontData::from_owned(bytes));
        if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            fam.insert(0, "segoeui".to_owned());
        }
    }
    let mut chain: Vec<String> = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    if let Some((bytes, index)) = preview {
        let mut data = egui::FontData::from_owned(bytes);
        data.index = index; // face dentro de arquivos .ttc
        fonts.font_data.insert("preview".to_owned(), data);
        chain.insert(0, "preview".to_owned());
    }
    // A família "preview" SEMPRE existe (o egui dá panic se uma família nomeada não estiver registrada)
    fonts.families.insert(preview_family(), chain);
    fonts
}

/// Troca a fonte do preview (None = a do painel). Reconstrói o atlas de fontes: chamar só quando mudar.
pub fn set_preview_font(ctx: &egui::Context, preview: Option<(Vec<u8>, u32)>) {
    ctx.set_fonts(font_definitions(preview));
}

/// Aplica fonte, tipografia, cores e espaçamentos. Chamar uma vez ao criar a janela.
pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(font_definitions(None));

    let mut style = (*ctx.style()).clone();

    style.text_styles = [
        (TextStyle::Heading, FontId::new(24.0, egui::FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(14.5, egui::FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(14.5, egui::FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(12.5, egui::FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.5, egui::FontFamily::Monospace)),
    ]
    .into();

    let r = Rounding::same(8.0);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.extreme_bg_color = SIDEBAR; // fundo de campos de texto
    v.faint_bg_color = SURFACE;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_rounding = Rounding::same(12.0);
    v.menu_rounding = Rounding::same(10.0);
    v.selection.bg_fill = Color32::from_rgb(105, 102, 14);
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);

    v.widgets.noninteractive.bg_fill = SURFACE;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.noninteractive.rounding = r;

    v.widgets.inactive.bg_fill = Color32::from_rgb(60, 60, 60); // trilho dos sliders
    v.widgets.inactive.weak_bg_fill = SURFACE_HI; // fundo de botões
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.rounding = r;

    v.widgets.hovered.bg_fill = Color32::from_rgb(75, 75, 75);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(55, 55, 55);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(140, 137, 30));
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    v.widgets.hovered.rounding = r;

    v.widgets.active.bg_fill = Color32::from_rgb(75, 75, 75);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(65, 65, 65);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.active.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    v.widgets.active.rounding = r;

    v.widgets.open.bg_fill = SURFACE_HI;
    v.widgets.open.weak_bg_fill = SURFACE_HI;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.open.rounding = r;

    style.visuals = v;
    style.spacing.item_spacing = vec2(10.0, 10.0);
    style.spacing.button_padding = vec2(14.0, 7.0);
    style.spacing.interact_size = vec2(40.0, 30.0);
    style.spacing.slider_width = 220.0;
    style.spacing.menu_margin = Margin::same(8.0);
    ctx.set_style(style);
}

// ----------------------------------------------------------------------------------------
// Ícones desenhados em código (não dependem de nenhuma fonte)
// ----------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub enum Icon {
    Font,
    Colors,
    Look,
    Layout,
    Reset,
}

fn draw_icon(p: &egui::Painter, icon: Icon, c: Pos2, color: Color32) {
    let s = Stroke::new(1.6_f32, color);
    match icon {
        Icon::Font => {
            p.text(c, Align2::CENTER_CENTER, "Aa", FontId::proportional(15.0), color);
        }
        Icon::Colors => {
            p.circle_stroke(c + vec2(-3.5, 0.0), 6.5, s);
            p.circle_stroke(c + vec2(3.5, 0.0), 6.5, s);
        }
        Icon::Look => {
            p.rect_stroke(Rect::from_center_size(c, vec2(16.0, 16.0)), Rounding::same(5.0), s);
            p.circle_filled(c, 2.5, color);
        }
        Icon::Layout => {
            for row in 0..3 {
                for col in 0..3 {
                    let off = vec2((col as f32 - 1.0) * 6.0, (row as f32 - 1.0) * 6.0);
                    p.rect_filled(Rect::from_center_size(c + off, vec2(4.5, 4.5)), Rounding::same(1.0), color);
                }
            }
        }
        Icon::Reset => {
            let pts: Vec<Pos2> = (0..=18)
                .map(|i| {
                    let a = (40.0_f32 + i as f32 * 15.0).to_radians();
                    c + vec2(a.cos(), a.sin()) * 7.5
                })
                .collect();
            let end = pts[pts.len() - 1];
            p.add(egui::Shape::line(pts, s));
            let a = 310.0_f32.to_radians();
            let tan = vec2(-a.sin(), a.cos());
            let rad = vec2(a.cos(), a.sin());
            p.add(egui::Shape::convex_polygon(
                vec![end + tan * 5.0, end + rad * 3.8, end - rad * 3.8],
                color,
                Stroke::NONE,
            ));
        }
    }
}

fn font_width(ui: &egui::Ui, s: &str, font: FontId) -> f32 {
    ui.fonts(|f| f.layout_no_wrap(s.to_string(), font, Color32::WHITE).size().x)
}

fn text_width(ui: &egui::Ui, s: &str, size: f32) -> f32 {
    font_width(ui, s, FontId::proportional(size))
}

// ----------------------------------------------------------------------------------------
// Barra superior: marca, abas em "pílula" e ação
// ----------------------------------------------------------------------------------------

const TAB_PAD: f32 = 8.0;
const TAB_H: f32 = 40.0;
const TAB_GAP: f32 = 4.0;
pub const TOP_H: f32 = TAB_H + 2.0 * TAB_PAD;

fn tab_item_width(ui: &egui::Ui, text: &str) -> f32 {
    16.0 + 20.0 + 8.0 + text_width(ui, text, 14.5) + 18.0
}

pub fn tab_bar_width(ui: &egui::Ui, items: &[(Icon, &str)]) -> f32 {
    let n = items.len() as f32;
    items.iter().map(|(_, t)| tab_item_width(ui, t)).sum::<f32>() + (n - 1.0).max(0.0) * TAB_GAP + 2.0 * TAB_PAD
}

/// Grupo de abas: o item selecionado fica preenchido com o destaque. Devolve a aba clicada.
pub fn tab_bar(ui: &mut egui::Ui, selected: usize, items: &[(Icon, &str)]) -> Option<usize> {
    let total = tab_bar_width(ui, items);
    let (outer, _) = ui.allocate_exact_size(vec2(total, TOP_H), Sense::hover());
    ui.painter().rect_filled(outer, Rounding::same(14.0), SURFACE);
    ui.painter().rect_stroke(outer, Rounding::same(14.0), Stroke::new(1.0_f32, BORDER));

    let mut x = outer.min.x + TAB_PAD;
    let mut clicked = None;
    for (i, (icon, text)) in items.iter().enumerate() {
        let w = tab_item_width(ui, text);
        let r = Rect::from_min_size(pos2(x, outer.min.y + TAB_PAD), vec2(w, TAB_H));
        let resp = ui.interact(r, ui.id().with(("tab", i)), Sense::click());
        let is_sel = i == selected;
        if is_sel {
            ui.painter().rect_filled(r, Rounding::same(10.0), ACCENT_BG);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, Rounding::same(10.0), SURFACE_HI);
        }
        let color = if is_sel {
            ON_ACCENT
        } else if resp.hovered() {
            TEXT
        } else {
            TEXT_DIM
        };
        draw_icon(ui.painter(), *icon, pos2(r.min.x + 16.0 + 10.0, r.center().y), color);
        ui.painter().text(
            pos2(r.min.x + 16.0 + 20.0 + 8.0, r.center().y),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(14.5),
            color,
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            clicked = Some(i);
        }
        x += w + TAB_GAP;
    }
    clicked
}

/// Marca do app (canto superior esquerdo).
pub fn brand(ui: &mut egui::Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, TOP_H), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(14.0), SURFACE);
    p.rect_stroke(rect, Rounding::same(14.0), Stroke::new(1.0_f32, BORDER));
    let logo = Rect::from_min_size(rect.min + vec2(10.0, 10.0), vec2(36.0, 36.0));
    p.rect_filled(logo, Rounding::same(10.0), ACCENT);
    p.text(logo.center(), Align2::CENTER_CENTER, "kb", FontId::proportional(16.0), ON_ACCENT);
    p.text(
        pos2(rect.min.x + 58.0, rect.center().y - 8.0),
        Align2::LEFT_CENTER,
        "kbview",
        FontId::proportional(17.0),
        TEXT,
    );
    p.text(
        pos2(rect.min.x + 58.0, rect.center().y + 11.0),
        Align2::LEFT_CENTER,
        "Propriedades",
        FontId::proportional(12.0),
        TEXT_DIM,
    );
}

/// Botão de ação em "pílula" (canto superior direito).
pub fn action_pill(ui: &mut egui::Ui, width: f32, icon: Icon, text: &str) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(width, TOP_H), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(14.0), SURFACE);
    ui.painter().rect_stroke(rect, Rounding::same(14.0), Stroke::new(1.0_f32, BORDER));
    let inner = rect.shrink(TAB_PAD);
    let resp = ui.interact(inner, ui.id().with(("pill", text)), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(inner, Rounding::same(10.0), SURFACE_HI);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let color = if resp.hovered() { Color32::WHITE } else { TEXT };
    draw_icon(ui.painter(), icon, pos2(inner.min.x + 26.0, inner.center().y), color);
    ui.painter().text(
        pos2(inner.min.x + 48.0, inner.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(14.5),
        color,
    );
    resp.clicked()
}

// ----------------------------------------------------------------------------------------
// Coluna lateral
// ----------------------------------------------------------------------------------------

/// Faixa com fundo elevado, borda sutil e cantos arredondados.
pub fn surface<R>(ui: &mut egui::Ui, margin: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::none()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(Rounding::same(12.0))
        .inner_margin(Margin::same(margin))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn status_card(ui: &mut egui::Ui, status: &str) {
    surface(ui, 12.0, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            let c = if status.starts_with("Erro") { DANGER } else { GOOD };
            ui.painter().circle_filled(r.center(), 4.5, c);
            ui.label(RichText::new("Status").strong());
        });
        ui.label(RichText::new(status).small().color(TEXT_DIM));
    });
}

/// Item de lista (os layouts): selecionado = fundo de destaque com ponto branco.
pub fn list_item(ui: &mut egui::Ui, selected: bool, text: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let hovered = resp.hovered();
    if selected {
        ui.painter().rect_filled(rect, Rounding::same(9.0), ACCENT_BG);
        ui.painter().circle_filled(pos2(rect.min.x + 16.0, rect.center().y), 3.5, ON_ACCENT);
    } else if hovered {
        ui.painter().rect_filled(rect, Rounding::same(9.0), SURFACE_HI);
    }
    let color = if selected {
        ON_ACCENT
    } else if hovered {
        TEXT
    } else {
        TEXT_DIM
    };
    ui.painter().text(
        pos2(rect.min.x + 30.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(14.5),
        color,
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

// ----------------------------------------------------------------------------------------
// Cartões (cabeçalho + corpo, lado a lado)
// ----------------------------------------------------------------------------------------

/// Larguras das colunas de uma linha de cartões, proporcionais a `weights`.
pub fn col_widths(ui: &egui::Ui, weights: &[f32]) -> Vec<f32> {
    let total = ui.available_width() - CARD_GAP * (weights.len() as f32 - 1.0).max(0.0);
    let sum: f32 = weights.iter().sum::<f32>().max(0.001);
    weights.iter().map(|w| (total * w / sum).floor().max(120.0)).collect()
}

/// Cartão no estilo "barra de título + corpo": o título fica numa faixa própria e o conteúdo
/// numa área separada logo abaixo. O tamanho é FIXO (largura `width`, altura calculada a partir de
/// `body_h`): nenhum conteúdo consegue alargar ou desalinhar o cartão; o que não couber rola.
pub fn section(ui: &mut egui::Ui, width: f32, title: &str, body_h: f32, add: impl FnOnce(&mut egui::Ui)) {
    const HEADER_H: f32 = 46.0;
    const GAP: f32 = 6.0;
    const PAD: f32 = 18.0;

    let total_h = HEADER_H + GAP + body_h + 2.0 * PAD;
    let (rect, _) = ui.allocate_exact_size(vec2(width, total_h), Sense::hover());
    let header = Rect::from_min_size(rect.min, vec2(width, HEADER_H));
    let body = Rect::from_min_max(pos2(rect.min.x, rect.min.y + HEADER_H + GAP), rect.max);

    let round = Rounding::same(12.0);
    let stroke = Stroke::new(1.0_f32, BORDER);
    let p = ui.painter();
    p.rect_filled(header, round, SURFACE);
    p.rect_stroke(header, round, stroke);
    p.text(
        pos2(header.min.x + PAD, header.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(16.5),
        TEXT,
    );
    p.rect_filled(body, round, SURFACE);
    p.rect_stroke(body, round, stroke);

    let inner = body.shrink(PAD);
    let mut child = ui.child_ui(inner, egui::Layout::top_down(Align::LEFT));
    child.set_clip_rect(inner.expand(4.0).intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing.y = 8.0;
    egui::ScrollArea::vertical()
        .id_source(title)
        .auto_shrink([false, false])
        .show(&mut child, add);
}

/// Rótulo de um campo (com dica opcional em texto menor), para ficar acima do controle.
pub fn field_label(ui: &mut egui::Ui, label: &str, hint: Option<&str>) {
    ui.label(label);
    if let Some(h) = hint {
        ui.label(RichText::new(h).small().color(TEXT_DIM));
    }
}

pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).small().color(TEXT_DIM));
}

/// Interruptor "OFF | ON". Devolve true se mudou.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(88.0, 28.0), Sense::click());
    let mut changed = false;
    if resp.clicked() {
        *on = !*on;
        changed = true;
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(8.0), SIDEBAR);
    let half = rect.width() / 2.0;
    let left = Rect::from_min_size(rect.min, vec2(half, rect.height()));
    let right = Rect::from_min_size(rect.min + vec2(half, 0.0), vec2(half, rect.height()));
    if *on {
        p.rect_filled(right.shrink(2.0), Rounding::same(6.0), ACCENT_BG);
    } else {
        p.rect_filled(left.shrink(2.0), Rounding::same(6.0), Color32::from_rgb(75, 75, 75));
    }
    p.text(
        left.center(),
        Align2::CENTER_CENTER,
        "OFF",
        FontId::proportional(12.5),
        if *on { TEXT_DIM } else { Color32::WHITE },
    );
    p.text(
        right.center(),
        Align2::CENTER_CENTER,
        "ON",
        FontId::proportional(12.5),
        if *on { ON_ACCENT } else { TEXT_DIM },
    );
    changed
}

/// Linha "rótulo ........ [OFF|ON]".
pub fn toggle_row(ui: &mut egui::Ui, label: &str, on: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            changed = toggle(ui, on);
        });
    });
    changed
}

/// Slider + caixa numérica (arrastável) lado a lado. Devolve true se o valor mudou.
pub fn slider_row(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f64,
    suffix: &str,
) -> bool {
    let mut changed = false;
    let speed = (((*range.end() - *range.start()) / 200.0) as f64).max(0.01);
    ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 104.0).max(60.0);
        let mut s = egui::Slider::new(&mut *value, range.clone()).show_value(false);
        if step > 0.0 {
            s = s.step_by(step);
        }
        changed |= ui.add(s).changed();
        changed |= ui
            .add(
                egui::DragValue::new(&mut *value)
                    .speed(speed)
                    .clamp_range(range.clone())
                    .suffix(suffix),
            )
            .changed();
    });
    changed
}

// ----------------------------------------------------------------------------------------
// Cores
// ----------------------------------------------------------------------------------------

fn hex_text(c: &[f32; 4]) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = (c[3].clamp(0.0, 1.0) * 100.0).round() as u32;
    if a >= 100 {
        format!("#{:02X}{:02X}{:02X}", b(c[0]), b(c[1]), b(c[2]))
    } else {
        format!("#{:02X}{:02X}{:02X} · {}%", b(c[0]), b(c[1]), b(c[2]), a)
    }
}

/// Linha de cor: rótulo à esquerda; amostra clicável (e o valor em hexadecimal) à direita.
pub fn color_row(ui: &mut egui::Ui, label: &str, hint: Option<&str>, c: &mut [f32; 4]) {
    ui.horizontal(|ui| {
        let r = ui.label(label);
        if let Some(h) = hint {
            r.on_hover_text(h);
        }
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            color_swatch(ui, egui::Id::new(("swatch", label)), c);
            ui.label(RichText::new(hex_text(c)).small().monospace().color(TEXT_DIM));
        });
    });
}

fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Amostra de cor: a cor INTEIRA (com a opacidade real) sobre um xadrez sutil. Ao clicar abre o
/// seletor. O tema guarda valores sRGB "crus" (os mesmos que o overlay escreve), então a amostra
/// usa a mesma conta do overlay e o seletor converte de/para Color32 do jeito que o egui espera.
pub fn color_swatch(ui: &mut egui::Ui, id: egui::Id, c: &mut [f32; 4]) {
    let (rect, resp) = ui.allocate_exact_size(vec2(58.0, 28.0), Sense::click());
    let p = ui.painter_at(rect);
    let rounding = Rounding::same(5.0);

    p.rect_filled(rect, rounding, Color32::from_gray(52));
    let sq = 7.0_f32;
    let cols = (rect.width() / sq).ceil() as i32;
    let rows = (rect.height() / sq).ceil() as i32;
    for r in 0..rows {
        for cc in 0..cols {
            if (r + cc) % 2 == 1 {
                let min = pos2(rect.min.x + cc as f32 * sq, rect.min.y + r as f32 * sq);
                p.rect_filled(Rect::from_min_size(min, vec2(sq, sq)), Rounding::ZERO, Color32::from_gray(70));
            }
        }
    }
    p.rect_filled(rect, rounding, col(*c));
    let edge = if resp.hovered() { ACCENT } else { Color32::from_gray(90) };
    p.rect_stroke(rect, rounding, Stroke::new(1.0_f32, edge));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let popup_id = id.with("popup");
    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }
    egui::popup::popup_below_widget(ui, popup_id, &resp, |ui| {
        ui.set_min_width(250.0);

        // Guardamos o Color32 entre frames: recriá-lo a cada frame faz o seletor perder o
        // matiz ao arrastar para branco/preto.
        let state_id = id.with("c32");
        let from_floats =
            |v: [f32; 4]| Color32::from_rgba_unmultiplied(to_u8(v[0]), to_u8(v[1]), to_u8(v[2]), to_u8(v[3]));
        let (mut c32, last): (Color32, [f32; 4]) = ui
            .data_mut(|d| d.get_temp(state_id))
            .unwrap_or_else(|| (from_floats(*c), *c));
        if last != *c {
            c32 = from_floats(*c); // mudou por fora (ex.: "Restaurar padrão")
        }

        if egui::color_picker::color_picker_color32(ui, &mut c32, egui::color_picker::Alpha::OnlyBlend) {
            let [r, g, b, a] = c32.to_srgba_unmultiplied();
            *c = [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0];
        }
        ui.data_mut(|d| d.insert_temp(state_id, (c32, *c)));
    });
}

/// Converte uma cor do tema para o Color32 do egui fazendo a MESMA conta do overlay:
/// rgb * alpha direto nos valores sRGB (o `from_rgba_unmultiplied` do egui multiplica em
/// espaço linear, o que deixava as cores semitransparentes mais claras que no overlay).
fn col(c: [f32; 4]) -> Color32 {
    let a = c[3].clamp(0.0, 1.0);
    let pm = |v: f32| (v.clamp(0.0, 1.0) * a * 255.0).round() as u8;
    Color32::from_rgba_premultiplied(pm(c[0]), pm(c[1]), pm(c[2]), (a * 255.0).round() as u8)
}

// ----------------------------------------------------------------------------------------
// Pré-visualização ao vivo do teclado (o layout ativo com o tema atual)
// ----------------------------------------------------------------------------------------

fn lerp4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

/// Ponto do rastreador na forma escolhida (`half` = metade do lado).
pub fn dot_shape(p: &egui::Painter, c: Pos2, half: f32, shape: layout::TrackShape, color: Color32) {
    let sq = Rect::from_center_size(c, vec2(half * 2.0, half * 2.0));
    match shape {
        layout::TrackShape::Circle => {
            p.circle_filled(c, half, color);
        }
        layout::TrackShape::Square => {
            p.rect_filled(sq, Rounding::ZERO, color);
        }
        layout::TrackShape::Rounded => {
            p.rect_filled(sq, Rounding::same(half * 0.4), color);
        }
    }
}

fn shrink_round(r: Rounding, d: f32) -> Rounding {
    Rounding {
        nw: (r.nw - d).max(0.0),
        ne: (r.ne - d).max(0.0),
        se: (r.se - d).max(0.0),
        sw: (r.sw - d).max(0.0),
    }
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

/// Desenha o layout ativo com as cores, bordas, cantos e tamanhos de fonte do tema, sobre a cor
/// de fundo do overlay. Passar o mouse sobre uma tecla mostra como ela fica pressionada
/// (cor, borda e tamanho do texto, com o mesmo fade do overlay).
pub fn layout_preview(ui: &mut egui::Ui, layout: Option<&Layout>, t: &Theme, height: f32) {
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter_at(outer);
    p.rect_filled(outer, Rounding::same(16.0), SIDEBAR);
    p.rect_stroke(outer, Rounding::same(16.0), Stroke::new(1.0_f32, BORDER));

    let Some(l) = layout else {
        p.text(
            outer.center(),
            Align2::CENTER_CENTER,
            "Nenhum layout carregado",
            FontId::proportional(15.0),
            TEXT_DIM,
        );
        return;
    };

    let pitch = l.pitch.max(8.0);
    let gap = l.gap.max(0.0);
    let margin = l.margin.max(0.0);
    let (mut mx, mut my) = (0.0_f32, 0.0_f32);
    for k in &l.keys {
        mx = mx.max(k.x + k.w);
        my = my.max(k.y + k.h);
    }
    let cw = (mx * pitch - gap + 2.0 * margin).max(64.0);
    let ch = (my * pitch - gap + 2.0 * margin).max(64.0);

    let area = Rect::from_min_max(outer.min + vec2(18.0, 18.0), outer.max - vec2(18.0, 36.0));
    let zoom = (area.width() / cw).min(area.height() / ch).clamp(0.2, 1.6);
    let origin = area.center() - vec2(cw, ch) * zoom / 2.0;
    let canvas = Rect::from_min_size(origin, vec2(cw, ch) * zoom);
    let bg = t.obs_color;
    p.rect_filled(canvas, Rounding::same(6.0), col([bg[0], bg[1], bg[2], 1.0]));

    let pointer = ui.input(|i| i.pointer.hover_pos());
    let ctx = ui.ctx().clone();
    let fade = (t.fade_ms / 1000.0).max(0.001);

    for (i, k) in l.keys.iter().enumerate() {
        let is_body = k.body;
        let is_mouse = k.mouse.is_some();
        if !is_body && !is_mouse && k.scancode.is_none() {
            continue; // o overlay também ignora entradas sem tecla
        }
        let r = Rect::from_min_size(
            origin + vec2(margin + k.x * pitch, margin + k.y * pitch) * zoom,
            vec2((k.w * pitch - gap).max(2.0), (k.h * pitch - gap).max(2.0)) * zoom,
        );
        let poly: Option<Vec<Pos2>> = k.poly.as_ref().filter(|v| v.len() >= 3).map(|v| {
            layout::flatten_poly(v, [r.min.x, r.min.y, r.width(), r.height()], pitch * zoom)
                .into_iter()
                .map(|q| pos2(q[0], q[1]))
                .collect()
        });

        if k.mouse.as_deref() == Some("move") {
            // Rastreador do mouse: quadrado com um ponto que fica onde o ponteiro parou, com rastro
            let c = r.center();
            let rad = r.width().min(r.height()) / 2.0;
            let shape = k.style.track_shape;
            let dot_r = k
                .style
                .track_dot
                .map(|d| (d / 2.0 * zoom).max(1.0))
                .unwrap_or((rad * 0.12).max(3.0))
                .min(rad);
            let bw = if k.style.no_border { 0.0 } else { t.border_width * zoom };
            let rounding = Rounding::same((k.round.map(|q| q[0] * pitch).unwrap_or(t.corner_radius) * zoom).min(rad));
            let b = bw.min(rad);
            if b > 0.0 {
                p.rect_stroke(r.shrink(b / 2.0), shrink_round(rounding, b / 2.0), Stroke::new(b, col(t.border_up)));
                p.rect_filled(r.shrink(b), shrink_round(rounding, b), col(t.mouse_up));
            } else {
                p.rect_filled(r, rounding, col(t.mouse_up));
            }
            let (tx, ty) = ((r.width() / 2.0 - dot_r - b).max(0.0), (r.height() / 2.0 - dot_r - b).max(0.0));

            // Posição (-1..1) e rastro guardados entre quadros, para o ponto ficar onde o mouse saiu
            let sid = egui::Id::new(("kbtrk", i));
            let (mut pos, mut trail): ([f32; 2], Vec<[f32; 2]>) =
                ctx.data_mut(|d| d.get_temp(sid)).unwrap_or(([0.0, 0.0], Vec::new()));
            match pointer.filter(|pt| r.contains(*pt)) {
                Some(pt) => {
                    let np = [
                        ((pt.x - c.x) / tx.max(1.0)).clamp(-1.0, 1.0),
                        ((pt.y - c.y) / ty.max(1.0)).clamp(-1.0, 1.0),
                    ];
                    if (np[0] - pos[0]).abs() * tx + (np[1] - pos[1]).abs() * ty > 1.0 {
                        trail.push(np);
                        if trail.len() > 10 {
                            trail.remove(0);
                        }
                        pos = np;
                    }
                }
                None => {
                    if !trail.is_empty() {
                        trail.remove(0); // o rastro some sozinho
                        ctx.request_repaint();
                    }
                }
            }
            ctx.data_mut(|d| d.insert_temp(sid, (pos, trail.clone())));

            let mc = t.mouse_down;
            let n = trail.len().max(1) as f32;
            for (j, q) in trail.iter().enumerate() {
                let u = (j + 1) as f32 / n;
                dot_shape(
                    &p,
                    pos2(c.x + q[0] * tx, c.y + q[1] * ty),
                    (dot_r * (0.35 + 0.65 * u)).max(0.75),
                    shape,
                    col([mc[0], mc[1], mc[2], mc[3] * u * u]),
                );
            }
            dot_shape(&p, pos2(c.x + pos[0] * tx, c.y + pos[1] * ty), dot_r, shape, col(mc));
            continue;
        }

        let hit = !is_body
            && pointer.map_or(false, |pt| match &poly {
                Some(pts) => r.expand(2.0).contains(pt) && point_in_poly(pts, pt),
                None => r.contains(pt),
            });
        let lv = if is_body {
            0.0
        } else {
            ctx.animate_value_with_time(egui::Id::new(("kbprev", i)), if hit { 1.0 } else { 0.0 }, fade)
        };

        let (fu, fd) = if is_body {
            (t.mouse_body, t.mouse_body)
        } else if is_mouse {
            (t.mouse_up, t.mouse_down)
        } else {
            (t.key_up, t.key_down)
        };
        let fill = lerp4(fu, fd, lv);
        let border = lerp4(t.border_up, t.border_down, lv);
        let bw_up = if k.style.no_border { 0.0 } else { t.border_width };
        let bw_dn = if k.style.no_border || k.style.no_border_down {
            0.0
        } else {
            t.border_width_down.unwrap_or(t.border_width)
        };
        let bw = (bw_up + (bw_dn - bw_up) * lv) * zoom;

        if let Some(pts) = &poly {
            let flat: Vec<[f32; 2]> = pts.iter().map(|q| [q.x, q.y]).collect();
            let mut mesh = egui::Mesh::default();
            let c = col(fill);
            for q in pts {
                mesh.colored_vertex(*q, c);
            }
            for tri in layout::triangulate(&flat) {
                mesh.add_triangle(tri[0] as u32, tri[1] as u32, tri[2] as u32);
            }
            p.add(egui::Shape::mesh(mesh));
            if bw > 0.0 {
                p.add(egui::Shape::closed_line(pts.clone(), Stroke::new(bw, col(border))));
            }
        } else {
            let rad = |c: usize| k.round.map(|q| q[c] * pitch).unwrap_or(t.corner_radius) * zoom;
            let m = r.width().min(r.height()) / 2.0;
            let rounding = Rounding {
                nw: rad(0).min(m),
                ne: rad(1).min(m),
                se: rad(2).min(m),
                sw: rad(3).min(m),
            };
            let b = bw.min(m);
            if b > 0.0 {
                p.rect_stroke(r.shrink(b / 2.0), shrink_round(rounding, b / 2.0), Stroke::new(b, col(border)));
                p.rect_filled(r.shrink(b), shrink_round(rounding, b), col(fill));
            } else {
                p.rect_filled(r, rounding, col(fill));
            }
        }

        if !is_body && !k.label.is_empty() {
            let up_s = k.style.font_scale.unwrap_or(1.0);
            let dn_s = k.style.font_scale_down.unwrap_or(up_s);
            let base_up = t.font_size * up_s;
            let base_dn = t.font_size_down.unwrap_or(t.font_size) * dn_s;
            let mut px = (base_up + (base_dn - base_up) * lv).max(6.0) * zoom;
            let w = font_width(ui, &k.label, FontId::new(px, preview_family()));
            let avail = (r.width() - 6.0 * zoom).max(1.0);
            if w > avail {
                px = (px * avail / w).max(5.0);
            }
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                &k.label,
                FontId::new(px, preview_family()),
                col(lerp4(t.text_up, t.text_down, lv)),
            );
        }
    }

    p.text(
        pos2(outer.min.x + 20.0, outer.max.y - 18.0),
        Align2::LEFT_CENTER,
        "Pré-visualização ao vivo. Passe o mouse numa tecla para ver como ela fica pressionada.",
        FontId::proportional(12.5),
        TEXT_DIM,
    );
}