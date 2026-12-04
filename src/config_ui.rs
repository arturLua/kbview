//! Painel de propriedades. Roda quando o app é iniciado com `--config`
//! (o menu da bandeja faz isso). Edita o theme.json; o overlay recarrega sozinho.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, Margin, RichText};

use crate::layout::{self, Layout};
use crate::layout_editor::Editor;
use crate::theme::Theme;
use crate::ui_style as st;

pub const TITLE: &str = "kbview - Propriedades";

/// Arquivo pelo qual o overlay pede ao painel para abrir numa aba ("layout", "font"...).
fn tab_file() -> PathBuf {
    Theme::path().with_file_name("kbview-tab.txt")
}

pub fn request_tab(name: &str) {
    let _ = std::fs::write(tab_file(), name);
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Font,
    Colors,
    Look,
    Layout,
}

struct App {
    theme: Theme,
    saved: Theme,
    fonts: Vec<String>,
    layouts: Vec<String>,
    editor: Editor,
    preview_bg: u8,
    filter: String,
    tab: Tab,
    dirty_since: Option<Instant>,
    status: String,
    file_mtime: Option<SystemTime>,
    next_poll: Instant,
}

impl App {
    fn new() -> Self {
        layout::ensure_defaults();
        let theme = Theme::load().unwrap_or_default();

        // Famílias de fontes instaladas no sistema
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let set: BTreeSet<String> = db
            .faces()
            .into_iter()
            .filter_map(|f| f.families.first().map(|(n, _)| n.clone()))
            .collect();

        Self {
            saved: theme.clone(),
            theme,
            fonts: set.into_iter().collect(),
            layouts: Layout::list(),
            editor: Editor::new(),
            preview_bg: 0,
            filter: String::new(),
            tab: Tab::Font,
            dirty_since: None,
            status: format!("Arquivo: {}", Theme::path().display()),
            file_mtime: mtime(&Theme::path()),
            next_poll: Instant::now(),
        }
    }

    /// Olha (a cada ~0,4 s) se o overlay pediu outra aba ou mudou posição/travamento no
    /// theme.json (ex.: o usuário arrastou a janela com o painel aberto).
    fn poll_external(&mut self) {
        if let Ok(s) = std::fs::read_to_string(tab_file()) {
            let _ = std::fs::remove_file(tab_file());
            self.tab = match s.trim() {
                "layout" => Tab::Layout,
                "font" => Tab::Font,
                "colors" => Tab::Colors,
                "look" => Tab::Look,
                _ => self.tab,
            };
        }
        let m = mtime(&Theme::path());
        if m != self.file_mtime {
            self.file_mtime = m;
            if let Ok(t) = Theme::load() {
                // Só estes campos: o resto é do painel. Em `saved` também, para não contar como edição.
                for th in [&mut self.theme, &mut self.saved] {
                    th.pos_x = t.pos_x;
                    th.pos_y = t.pos_y;
                    th.locked = t.locked;
                }
            }
        }
    }

    // ------------------------------------------------------------------ páginas

    fn page_font(&mut self, ui: &mut egui::Ui) {
        st::page_header(ui, "Fonte", "Tipografia usada nos nomes das teclas.");

        st::card(ui, "Família", |ui| {
            egui::Grid::new("font_family_grid")
                .num_columns(2)
                .spacing([24.0_f32, 14.0_f32])
                .min_col_width(170.0)
                .show(ui, |ui| {
                    st::setting_label(ui, "Fonte instalada", Some("Escolha uma fonte do sistema"));
                    let selected = self
                        .theme
                        .font_family
                        .clone()
                        .unwrap_or_else(|| "(padrão do sistema)".to_string());
                    egui::ComboBox::from_id_source("family")
                        .width(300.0)
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("Buscar fonte..."));
                            ui.separator();
                            let filter = self.filter.to_lowercase();
                            if ui
                                .selectable_label(self.theme.font_family.is_none(), "(padrão do sistema)")
                                .clicked()
                            {
                                self.theme.font_family = None;
                            }
                            for name in &self.fonts {
                                if !filter.is_empty() && !name.to_lowercase().contains(&filter) {
                                    continue;
                                }
                                let is_sel = self.theme.font_family.as_deref() == Some(name.as_str());
                                if ui.selectable_label(is_sel, name).clicked() {
                                    self.theme.font_family = Some(name.clone());
                                }
                            }
                        });
                    ui.end_row();

                    st::setting_label(ui, "Arquivo de fonte", Some(".ttf ou .otf (opcional)"));
                    ui.vertical(|ui| {
                        let mut s = self.theme.font_file.clone().unwrap_or_default();
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut s)
                                    .desired_width(300.0)
                                    .hint_text("Ex.: C:\\Fontes\\MinhaFonte.ttf"),
                            )
                            .changed()
                        {
                            self.theme.font_file = if s.trim().is_empty() { None } else { Some(s) };
                        }
                        ui.label(
                            RichText::new("Se preenchido, tem prioridade sobre a fonte instalada.")
                                .small()
                                .color(st::TEXT_DIM),
                        );
                    });
                    ui.end_row();
                });
        });

        st::card(ui, "Estilo", |ui| {
            egui::Grid::new("font_style_grid")
                .num_columns(2)
                .spacing([24.0_f32, 14.0_f32])
                .min_col_width(170.0)
                .show(ui, |ui| {
                    st::setting_label(ui, "Peso", Some("400 = normal, 700 = negrito"));
                    ui.add(egui::Slider::new(&mut self.theme.font_weight, 100_u16..=900_u16).step_by(100.0));
                    ui.end_row();

                    st::setting_label(ui, "Tamanho", None);
                    ui.add(egui::Slider::new(&mut self.theme.font_size, 8.0_f32..=48.0_f32).suffix(" px"));
                    ui.end_row();

                    st::setting_label(
                        ui,
                        "Tamanho ao pressionar",
                        Some("Vale para todas as teclas. Cada tecla pode ter o seu em Avançado"),
                    );
                    ui.horizontal(|ui| {
                        let mut down = self.theme.font_size_down.unwrap_or(self.theme.font_size);
                        if ui
                            .add(egui::Slider::new(&mut down, 8.0_f32..=48.0_f32).suffix(" px"))
                            .changed()
                        {
                            self.theme.font_size_down = Some(down);
                        }
                        if ui.small_button("Igual ao solto").clicked() {
                            self.theme.font_size_down = None;
                        }
                    });
                    ui.end_row();
                });
            ui.add_space(4.0);
            ui.label(
                RichText::new("O peso só faz diferença se a família tiver várias versões (Regular, Bold...).")
                    .small()
                    .color(st::TEXT_DIM),
            );
        });
    }

    fn page_colors(&mut self, ui: &mut egui::Ui) {
        st::page_header(ui, "Cores", "Cores das teclas, do texto, das bordas e do fundo do overlay.");

        let mut nohboard = false;
        st::card(ui, "Visual pronto", |ui| {
            ui.horizontal(|ui| {
                if ui.button("Estilo NohBoard").clicked() {
                    nohboard = true;
                }
                ui.label(
                    RichText::new("Aplica as cores, a borda e os cantos desse visual. Depois é só ajustar nas caixas abaixo.")
                        .small()
                        .color(st::TEXT_DIM),
                );
            });
        });
        if nohboard {
            self.theme.apply_nohboard_look();
        }

        st::card(ui, "Pré-visualização", |ui| {
            st::key_preview(ui, &self.theme, self.preview_bg);
        });

        st::card(ui, "Teclas e texto", |ui| {
            egui::Grid::new("colors_keys_grid")
                .num_columns(2)
                .spacing([24.0_f32, 14.0_f32])
                .min_col_width(170.0)
                .show(ui, |ui| {
                    st::color_row(ui, "Tecla solta", None, &mut self.theme.key_up);
                    st::color_row(ui, "Tecla pressionada", None, &mut self.theme.key_down);
                    st::color_row(ui, "Texto da tecla solta", None, &mut self.theme.text_up);
                    st::color_row(ui, "Texto da tecla pressionada", None, &mut self.theme.text_down);
                });
        });

        st::card(ui, "Mouse", |ui| {
            egui::Grid::new("colors_mouse_grid")
                .num_columns(2)
                .spacing([24.0_f32, 14.0_f32])
                .min_col_width(170.0)
                .show(ui, |ui| {
                    st::color_row(ui, "Botão do mouse solto", Some("Botões, roda e botões laterais"), &mut self.theme.mouse_up);
                    st::color_row(ui, "Botão do mouse pressionado", None, &mut self.theme.mouse_down);
                    st::color_row(ui, "Corpo do mouse", Some("Silhueta atrás dos botões"), &mut self.theme.mouse_body);
                });
        });

        st::card(ui, "Fundo do overlay", |ui| {
            ui.label(
                RichText::new(
                    "O overlay é uma janela comum de cor sólida, como no NohBoard. No OBS: Captura de Janela (método BitBlt) e o filtro Chroma Key com esta mesma cor. Use cores de tecla opacas, senão elas se misturam com o fundo.",
                )
                .small()
                .color(st::TEXT_DIM),
            );
            ui.add_space(6.0);
            egui::Grid::new("colors_obs_grid")
                .num_columns(2)
                .spacing([24.0_f32, 14.0_f32])
                .min_col_width(170.0)
                .show(ui, |ui| {
                    st::color_row(
                        ui,
                        "Cor do fundo (Chroma Key)",
                        Some("Verde puro é o padrão do filtro do OBS"),
                        &mut self.theme.obs_color,
                    );
                });
        });

        st::card(ui, "Bordas", |ui| {
            egui::Grid::new("colors_border_grid")
                .num_columns(2)
                .spacing([24.0_f32, 14.0_f32])
                .min_col_width(170.0)
                .show(ui, |ui| {
                    st::color_row(
                        ui,
                        "Borda da tecla solta",
                        Some("Aparece se a espessura for maior que 0"),
                        &mut self.theme.border_up,
                    );
                    st::color_row(ui, "Borda da tecla pressionada", None, &mut self.theme.border_down);
                });
        });
    }

    fn page_look(&mut self, ui: &mut egui::Ui) {
        st::page_header(ui, "Aparência", "Formato das teclas e animação.");

        st::card(ui, "Pré-visualização", |ui| {
            st::key_preview(ui, &self.theme, self.preview_bg);
        });

        st::card(ui, "Formato", |ui| {
            egui::Grid::new("look_shape_grid")
                .num_columns(2)
                .spacing([24.0_f32, 14.0_f32])
                .min_col_width(170.0)
                .show(ui, |ui| {
                    st::setting_label(ui, "Raio dos cantos", None);
                    ui.add(egui::Slider::new(&mut self.theme.corner_radius, 0.0_f32..=22.0_f32).suffix(" px"));
                    ui.end_row();

                    st::setting_label(ui, "Espessura da borda", Some("0 = sem borda"));
                    ui.add(
                        egui::Slider::new(&mut self.theme.border_width, 0.0_f32..=8.0_f32)
                            .step_by(0.5)
                            .suffix(" px"),
                    );
                    ui.end_row();

                    st::setting_label(ui, "Borda ao pressionar", Some("Mais grossa que a de cima dá impressão de profundidade"));
                    ui.horizontal(|ui| {
                        let mut down = self.theme.border_width_down.unwrap_or(self.theme.border_width);
                        if ui
                            .add(egui::Slider::new(&mut down, 0.0_f32..=12.0_f32).step_by(0.5).suffix(" px"))
                            .changed()
                        {
                            self.theme.border_width_down = Some(down);
                        }
                        if ui.small_button("Igual à solta").clicked() {
                            self.theme.border_width_down = None;
                        }
                    });
                    ui.end_row();
                });
        });

        st::card(ui, "Animação", |ui| {
            egui::Grid::new("look_anim_grid")
                .num_columns(2)
                .spacing([24.0_f32, 14.0_f32])
                .min_col_width(170.0)
                .show(ui, |ui| {
                    st::setting_label(ui, "Duração do fade", Some("Transição solta/pressionada"));
                    ui.add(egui::Slider::new(&mut self.theme.fade_ms, 0.0_f32..=500.0_f32).suffix(" ms"));
                    ui.end_row();
                });
        });
    }

}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        if now >= self.next_poll {
            self.next_poll = now + Duration::from_millis(400);
            self.poll_external();
        }
        ctx.request_repaint_after(Duration::from_millis(400));

        // ---- Barra de status (embaixo) ----
        egui::TopBottomPanel::bottom("status")
            .frame(egui::Frame::none().fill(st::SIDEBAR).inner_margin(Margin::symmetric(18.0, 10.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let color = if self.status.starts_with("Erro") { st::DANGER } else { st::TEXT_DIM };
                    ui.label(RichText::new(&self.status).small().color(color));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Restaurar padrão").clicked() {
                            // Mantém onde a janela está e se está travada
                            let keep = (self.theme.pos_x, self.theme.pos_y, self.theme.locked);
                            self.theme = Theme::default();
                            (self.theme.pos_x, self.theme.pos_y, self.theme.locked) = keep;
                        }
                    });
                });
            });

        // ---- Navegação lateral ----
        egui::SidePanel::left("nav")
            .exact_width(200.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(st::SIDEBAR).inner_margin(Margin::symmetric(14.0, 22.0)))
            .show(ctx, |ui| {
                ui.label(RichText::new("kbview").size(21.0).strong());
                ui.label(RichText::new("Propriedades").small().color(st::TEXT_DIM));
                ui.add_space(22.0);

                ui.spacing_mut().item_spacing.y = 4.0;
                for (tab, name) in [
                    (Tab::Font, "Fonte"),
                    (Tab::Colors, "Cores"),
                    (Tab::Look, "Aparência"),
                    (Tab::Layout, "Layout"),
                ] {
                    if st::nav_item(ui, self.tab == tab, name) {
                        self.tab = tab;
                    }
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(
                        RichText::new("As alterações são salvas\nautomaticamente.")
                            .small()
                            .color(st::TEXT_DIM),
                    );
                });
            });

        // ---- Conteúdo ----
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(st::BG).inner_margin(Margin::symmetric(28.0, 22.0)))
            .show(ctx, |ui| match self.tab {
                Tab::Layout => {
                    st::page_header(ui, "Layout", "Escolha, edite e organize as teclas que aparecem no overlay.");
                    self.editor.ui(ui, &mut self.theme, &mut self.status, &mut self.layouts);
                }
                tab => {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match tab {
                        Tab::Font => self.page_font(ui),
                        Tab::Colors => self.page_colors(ui),
                        Tab::Look => self.page_look(ui),
                        Tab::Layout => {}
                    });
                }
            });

        // Salvamento automático com debounce (200 ms depois da última mudança)
        if self.theme != self.saved {
            let since = *self.dirty_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= Duration::from_millis(200) {
                self.status = match self.theme.save() {
                    Ok(()) => "Salvo. O overlay atualiza em até 0,5 s.".to_string(),
                    Err(e) => format!("Erro ao salvar: {e}"),
                };
                self.saved = self.theme.clone();
                self.file_mtime = mtime(&Theme::path());
                self.dirty_since = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
    }
}

pub fn run() -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([900.0_f32, 700.0_f32])
            .with_min_inner_size([780.0_f32, 560.0_f32])
            .with_title(TITLE),
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(|cc| {
            st::apply(&cc.egui_ctx);
            Box::new(App::new())
        }),
    )
    .map_err(|e| e.to_string())
}