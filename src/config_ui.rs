//! Painel de propriedades. Roda quando o app é iniciado com `--config`
//! (o menu da bandeja faz isso). Edita o theme.json; o overlay recarrega sozinho.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::layout::{self, Layout};
use crate::theme::Theme;

pub const TITLE: &str = "kbview - Propriedades";

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Font,
    Colors,
    Look,
    Position,
    Layout,
}

struct App {
    theme: Theme,
    saved: Theme,
    fonts: Vec<String>,
    layouts: Vec<String>,
    filter: String,
    tab: Tab,
    dirty_since: Option<Instant>,
    status: String,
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
            filter: String::new(),
            tab: Tab::Font,
            dirty_since: None,
            status: format!("Arquivo: {}", Theme::path().display()),
        }
    }
}

fn color_row(ui: &mut egui::Ui, label: &str, c: &mut [f32; 4]) {
    ui.horizontal(|ui| {
        ui.color_edit_button_rgba_unmultiplied(c);
        ui.label(label);
    });
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::TopBottomPanel::top("tabs").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Font, "Fonte");
                ui.selectable_value(&mut self.tab, Tab::Colors, "Cores");
                ui.selectable_value(&mut self.tab, Tab::Look, "Aparência");
                ui.selectable_value(&mut self.tab, Tab::Position, "Posição");
                ui.selectable_value(&mut self.tab, Tab::Layout, "Layout");
            });
        });

        egui::TopBottomPanel::bottom("bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Restaurar padrão").clicked() {
                    self.theme = Theme::default();
                }
                ui.label(&self.status);
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.tab {
            Tab::Font => {
                ui.heading("Fonte");
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.label("Família:");
                    let selected = self
                        .theme
                        .font_family
                        .clone()
                        .unwrap_or_else(|| "(padrão do sistema)".to_string());
                    egui::ComboBox::from_id_source("family")
                        .width(280.0)
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            ui.text_edit_singleline(&mut self.filter);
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
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Arquivo .ttf/.otf:");
                    let mut s = self.theme.font_file.clone().unwrap_or_default();
                    if ui.add(egui::TextEdit::singleline(&mut s).desired_width(280.0)).changed() {
                        self.theme.font_file = if s.trim().is_empty() { None } else { Some(s) };
                    }
                });
                ui.small("Se preenchido, o arquivo tem prioridade sobre a família escolhida.");

                ui.add_space(10.0);
                ui.add(
                    egui::Slider::new(&mut self.theme.font_weight, 100..=900)
                        .step_by(100.0)
                        .text("Peso (400 = normal, 700 = negrito)"),
                );
                ui.add(egui::Slider::new(&mut self.theme.font_size, 8.0..=48.0).text("Tamanho"));
                ui.small("O peso só faz diferença se a família tiver várias versões (Regular, Bold...).");
            }
            Tab::Colors => {
                ui.heading("Cores");
                ui.add_space(6.0);
                color_row(ui, "Fundo do overlay (alpha 0 = transparente)", &mut self.theme.background);
                color_row(ui, "Tecla solta", &mut self.theme.key_up);
                color_row(ui, "Tecla pressionada", &mut self.theme.key_down);
                color_row(ui, "Texto da tecla solta", &mut self.theme.text_up);
                color_row(ui, "Texto da tecla pressionada", &mut self.theme.text_down);
            }
            Tab::Look => {
                ui.heading("Aparência");
                ui.add_space(6.0);
                ui.add(egui::Slider::new(&mut self.theme.corner_radius, 0.0..=22.0).text("Raio dos cantos"));
                ui.add(egui::Slider::new(&mut self.theme.fade_ms, 0.0..=500.0).text("Duração do fade (ms)"));
            }
            Tab::Position => {
                ui.heading("Posição do overlay");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("X:");
                    ui.add(egui::DragValue::new(&mut self.theme.pos_x).speed(1.0));
                    ui.label("Y:");
                    ui.add(egui::DragValue::new(&mut self.theme.pos_y).speed(1.0));
                });
                ui.small("Pixels a partir do canto superior esquerdo da tela principal.");
            }
            Tab::Layout => {
                ui.heading("Layout");
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.label("Layout ativo:");
                    egui::ComboBox::from_id_source("layout")
                        .width(240.0)
                        .selected_text(self.theme.layout.clone())
                        .show_ui(ui, |ui| {
                            for name in &self.layouts {
                                if ui.selectable_label(self.theme.layout == *name, name).clicked() {
                                    self.theme.layout = name.clone();
                                }
                            }
                        });
                    if ui.button("Atualizar lista").clicked() {
                        self.layouts = Layout::list();
                    }
                });

                ui.add_space(8.0);
                if ui.button("Abrir pasta de layouts").clicked() {
                    let _ = std::process::Command::new("explorer").arg(Layout::dir()).spawn();
                }
                ui.small(format!("Pasta: {}", Layout::dir().display()));
                ui.add_space(6.0);
                ui.small("Cada layout é um arquivo .json. Para criar o seu, copie um existente,");
                ui.small("renomeie e edite; clique em \"Atualizar lista\" para ele aparecer aqui.");
                ui.small("Editar o arquivo do layout ativo atualiza o overlay na hora.");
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
            .with_inner_size([500.0, 380.0])
            .with_title(TITLE),
        ..Default::default()
    };
    eframe::run_native(TITLE, options, Box::new(|_cc| Box::new(App::new()))).map_err(|e| e.to_string())
}