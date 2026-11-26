//! Estilo visual do painel: paleta, tipografia e componentes reutilizáveis
//! (cards, linhas de configuração, navegação lateral e pré-visualização das teclas).

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Margin, Pos2, Rect, RichText, Rounding, Sense, Stroke,
    TextStyle,
};

use crate::theme::Theme;

pub const BG: Color32 = Color32::from_rgb(20, 22, 27);
pub const SIDEBAR: Color32 = Color32::from_rgb(15, 17, 21);
pub const SURFACE: Color32 = Color32::from_rgb(28, 31, 38);
pub const SURFACE_HI: Color32 = Color32::from_rgb(38, 42, 53);
pub const BORDER: Color32 = Color32::from_rgb(45, 50, 61);
pub const TEXT: Color32 = Color32::from_rgb(232, 234, 240);
pub const TEXT_DIM: Color32 = Color32::from_rgb(150, 157, 172);
pub const ACCENT: Color32 = Color32::from_rgb(0, 170, 255);
pub const DANGER: Color32 = Color32::from_rgb(240, 100, 100);

/// Aplica fonte, tipografia, cores e espaçamentos. Chamar uma vez ao criar a janela.
pub fn apply(ctx: &egui::Context) {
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
    ctx.set_fonts(fonts);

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
    v.extreme_bg_color = Color32::from_rgb(15, 17, 21); // fundo de campos de texto
    v.faint_bg_color = SURFACE;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_rounding = Rounding::same(12.0);
    v.menu_rounding = Rounding::same(10.0);
    v.selection.bg_fill = Color32::from_rgb(0, 110, 175);
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);

    v.widgets.noninteractive.bg_fill = SURFACE;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.noninteractive.rounding = r;

    v.widgets.inactive.bg_fill = Color32::from_rgb(52, 57, 70); // trilho dos sliders
    v.widgets.inactive.weak_bg_fill = SURFACE_HI; // fundo de botões
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.rounding = r;

    v.widgets.hovered.bg_fill = Color32::from_rgb(62, 68, 84);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(46, 51, 64);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(70, 130, 170));
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    v.widgets.hovered.rounding = r;

    v.widgets.active.bg_fill = Color32::from_rgb(72, 80, 98);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(54, 60, 76);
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

/// Título da página + descrição curta.
pub fn page_header(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).heading().strong());
    ui.add_space(2.0);
    ui.label(RichText::new(subtitle).color(TEXT_DIM));
    ui.add_space(16.0);
}

/// Seção em "card": fundo elevado, borda sutil, cantos arredondados e título.
pub fn card(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(Rounding::same(12.0))
        .inner_margin(Margin::same(18.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if !title.is_empty() {
                ui.label(RichText::new(title).strong().size(15.5));
                ui.add_space(8.0);
            }
            add(ui);
        });
    ui.add_space(14.0);
}

/// Rótulo da linha de configuração (com dica opcional em texto menor).
pub fn setting_label(ui: &mut egui::Ui, text: &str, hint: Option<&str>) {
    ui.vertical(|ui| {
        ui.label(text);
        if let Some(h) = hint {
            ui.label(RichText::new(h).small().color(TEXT_DIM));
        }
    });
}

fn hex_text(c: &[f32; 4]) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02X}{:02X}{:02X}   opacidade {}%",
        b(c[0]),
        b(c[1]),
        b(c[2]),
        (c[3].clamp(0.0, 1.0) * 100.0).round() as u32
    )
}

/// Linha de cor dentro de um Grid: rótulo + amostra clicável + valor em hexadecimal.
pub fn color_row(ui: &mut egui::Ui, label: &str, hint: Option<&str>, c: &mut [f32; 4]) {
    setting_label(ui, label, hint);
    ui.horizontal(|ui| {
        color_swatch(ui, egui::Id::new(("swatch", label)), c);
        ui.label(RichText::new(hex_text(c)).monospace().color(TEXT_DIM));
    });
    ui.end_row();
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

/// Escolha do fundo da pré-visualização (a aparência real depende do que está atrás do overlay).
pub fn backdrop_picker(ui: &mut egui::Ui, backdrop: &mut u8) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Fundo da prévia:").small().color(TEXT_DIM));
        for (v, name) in [(0_u8, "Xadrez"), (1_u8, "Escuro"), (2_u8, "Claro")] {
            ui.selectable_value(&mut *backdrop, v, name);
        }
    });
    ui.add_space(4.0);
}

/// Item da navegação lateral: barra de destaque quando selecionado, hover suave.
pub fn nav_item(ui: &mut egui::Ui, selected: bool, text: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let hovered = resp.hovered();
    if selected {
        ui.painter()
            .rect_filled(rect, Rounding::same(8.0), Color32::from_rgb(34, 40, 54));
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min + vec2(0.0, 9.0), vec2(3.0, rect.height() - 18.0)),
            Rounding::same(2.0),
            ACCENT,
        );
    } else if hovered {
        ui.painter()
            .rect_filled(rect, Rounding::same(8.0), Color32::from_rgb(26, 29, 37));
    }
    let color = if selected {
        Color32::WHITE
    } else if hovered {
        TEXT
    } else {
        TEXT_DIM
    };
    ui.painter().text(
        rect.left_center() + vec2(16.0, 0.0),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(15.0),
        color,
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// Converte uma cor do tema para o Color32 do egui fazendo a MESMA conta do overlay:
/// rgb * alpha direto nos valores sRGB (o `from_rgba_unmultiplied` do egui multiplica em
/// espaço linear, o que deixava as cores semitransparentes mais claras que no overlay).
fn col(c: [f32; 4]) -> Color32 {
    let a = c[3].clamp(0.0, 1.0);
    let pm = |v: f32| (v.clamp(0.0, 1.0) * a * 255.0).round() as u8;
    Color32::from_rgba_premultiplied(pm(c[0]), pm(c[1]), pm(c[2]), (a * 255.0).round() as u8)
}

fn draw_key(
    p: &egui::Painter,
    t: &Theme,
    center: Pos2,
    fill: [f32; 4],
    border: [f32; 4],
    border_w: f32,
    text: [f32; 4],
    caption: &str,
) {
    let key = 56.0_f32;
    let r = Rect::from_center_size(center, vec2(key, key));
    let radius = t.corner_radius.clamp(0.0, key / 2.0);
    let bw = border_w.clamp(0.0, key / 2.0);

    if bw > 0.0 {
        // No overlay a borda SUBSTITUI o preenchimento na faixa externa (não fica por cima dele).
        // Aqui: anel da borda + miolo do preenchimento, sem sobreposição.
        p.rect_stroke(
            r.shrink(bw / 2.0),
            Rounding::same((radius - bw / 2.0).max(0.0)),
            Stroke::new(bw, col(border)),
        );
        p.rect_filled(r.shrink(bw), Rounding::same((radius - bw).max(0.0)), col(fill));
    } else {
        p.rect_filled(r, Rounding::same(radius), col(fill));
    }
    p.text(center, Align2::CENTER_CENTER, "A", FontId::proportional(22.0), col(text));
    p.text(
        center + vec2(0.0, key / 2.0 + 14.0),
        Align2::CENTER_CENTER,
        caption,
        FontId::proportional(12.0),
        Color32::from_gray(210),
    );
}

/// Pré-visualização das teclas com o tema atual, sobre um xadrez (mostra a transparência).
pub fn key_preview(ui: &mut egui::Ui, t: &Theme, backdrop: u8) {
    let size = vec2(ui.available_width(), 132.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(rect);

    match backdrop {
        1 => {
            p.rect_filled(rect, Rounding::ZERO, Color32::from_rgb(18, 18, 20));
        }
        2 => {
            p.rect_filled(rect, Rounding::ZERO, Color32::from_rgb(226, 226, 232));
        }
        _ => {
            p.rect_filled(rect, Rounding::ZERO, Color32::from_gray(54));
            let sq = 10.0_f32;
            let cols = (rect.width() / sq).ceil() as i32;
            let rows = (rect.height() / sq).ceil() as i32;
            for r in 0..rows {
                for c in 0..cols {
                    if (r + c) % 2 == 1 {
                        let min = pos2(rect.min.x + c as f32 * sq, rect.min.y + r as f32 * sq);
                        p.rect_filled(
                            Rect::from_min_size(min, vec2(sq, sq)),
                            Rounding::ZERO,
                            Color32::from_gray(66),
                        );
                    }
                }
            }
        }
    }

    // Fundo do overlay (se tiver opacidade)
    if t.background[3] > 0.001 {
        p.rect_filled(rect.shrink(10.0), Rounding::same(14.0), col(t.background));
    }

    let cy = rect.center().y - 10.0;
    draw_key(
        &p,
        t,
        pos2(rect.center().x - 80.0, cy),
        t.key_up,
        t.border_up,
        t.border_width,
        t.text_up,
        "solta",
    );
    draw_key(
        &p,
        t,
        pos2(rect.center().x + 80.0, cy),
        t.key_down,
        t.border_down,
        t.border_width_down.unwrap_or(t.border_width),
        t.text_down,
        "pressionada",
    );
}