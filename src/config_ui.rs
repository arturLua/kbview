//! Painel de propriedades. Roda quando o app é iniciado com `--config`
//! (o menu da bandeja faz isso). Edita o theme.json; o overlay recarrega sozinho.
//!
//! Estrutura da janela: barra superior (marca, abas, ação), coluna lateral com os layouts,
//! pré-visualização ao vivo do teclado e, embaixo, uma linha de cartões com os ajustes da aba.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, Margin, RichText};

use crate::layout::{self, Layout};
use crate::layout_editor::Editor;
use crate::theme::Theme;
use crate::ui_style as st;

pub const TITLE: &str = "kbview - Propriedades";

/// Altura da área de conteúdo dos cartões.
const BODY_H: f32 = 270.0;
/// Largura das extremidades da barra superior (marca e ação): iguais, para centralizar as abas.
const TOP_SIDE_W: f32 = 210.0;

#[cfg(windows)]
fn maximize_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, ShowWindow, SW_MAXIMIZE};
    let title: Vec<u16> = TITLE.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd != 0 {
            ShowWindow(hwnd, SW_MAXIMIZE);
        }
    }
}

#[cfg(not(windows))]
fn maximize_window() {}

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

impl Tab {
    fn index(self) -> usize {
        match self {
            Tab::Font => 0,
            Tab::Colors => 1,
            Tab::Look => 2,
            Tab::Layout => 3,
        }
    }

    fn from_index(i: usize) -> Tab {
        match i {
            0 => Tab::Font,
            1 => Tab::Colors,
            2 => Tab::Look,
            _ => Tab::Layout,
        }
    }
}

struct App {
    theme: Theme,
    saved: Theme,
    fonts: Vec<String>,
    layouts: Vec<String>,
    editor: Editor,
    filter: String,
    tab: Tab,
    dirty_since: Option<Instant>,
    status: String,
    file_mtime: Option<SystemTime>,
    next_poll: Instant,
    frames: u32,
    font_db: fontdb::Database,
    preview_key: Option<(String, Option<fontdb::ID>)>, // (arquivo, face escolhida) da última checagem
    preview_applied: Option<String>,                   // identificação da fonte registrada no egui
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
            font_db: db,
            preview_key: None,
            preview_applied: None,
            layouts: Layout::list(),
            editor: Editor::new(),
            filter: String::new(),
            tab: Tab::Font,
            dirty_since: None,
            status: "Pronto. As alterações são salvas automaticamente.".to_string(),
            file_mtime: mtime(&Theme::path()),
            next_poll: Instant::now(),
            frames: 0,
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

    /// Mesma regra do overlay (pick_face_pos): face da família com o peso mais próximo, preferindo estilo Normal.
    fn preview_face(&self) -> Option<fontdb::ID> {
        let fam = self.theme.font_family.as_deref()?;
        let want = self.theme.font_weight as i32;
        self.font_db
            .faces()
            .into_iter()
            .filter(|f| f.families.iter().any(|(n, _)| n == fam))
            .min_by_key(|f| (f.style != fontdb::Style::Normal, (f.weight.0 as i32 - want).abs()))
            .map(|f| f.id)
    }

    /// (identificação, bytes, índice da face). O arquivo de fonte tem prioridade, como no overlay.
    fn load_preview_font(&self, file: &str, face: Option<fontdb::ID>) -> Option<(String, Vec<u8>, u32)> {
        if !file.is_empty() {
            // Banco temporário: também valida o arquivo (um .ttf inválido faria o egui dar panic)
            let mut tmp = fontdb::Database::new();
            if tmp.load_font_file(file).is_ok() {
                let id = tmp.faces().into_iter().next().map(|f| f.id);
                if let Some(id) = id {
                    if let Some((b, i)) = tmp.with_face_data(id, |d, i| (d.to_vec(), i)) {
                        return Some((format!("file:{file}"), b, i));
                    }
                }
            }
        }
        let id = face?;
        let (b, i) = self.font_db.with_face_data(id, |d, i| (d.to_vec(), i))?;
        Some((format!("face:{id:?}"), b, i))
    }

    /// Registra no egui a fonte do tema. Só mexe nas fontes quando a face escolhida realmente muda
    /// (arrastar o peso entre valores que caem na mesma face não reconstrói nada).
    fn sync_preview_font(&mut self, ctx: &egui::Context) {
        let file = self.theme.font_file.as_deref().map(str::trim).unwrap_or("").to_string();
        let face = self.preview_face();
        let key = Some((file.clone(), face));
        if key == self.preview_key {
            return;
        }
        self.preview_key = key;

        let loaded = self.load_preview_font(&file, face);
        let ident = loaded.as_ref().map(|l| l.0.clone());
        if ident == self.preview_applied {
            return;
        }
        self.preview_applied = ident;
        st::set_preview_font(ctx, loaded.map(|(_, bytes, index)| (bytes, index)));
    }

    // ------------------------------------------------------------------ páginas

    fn page_font(&mut self, ui: &mut egui::Ui) {
        let w = st::col_widths(ui, &[1.0, 1.0, 1.0]);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = st::CARD_GAP;

            st::section(ui, w[0], "Família", BODY_H, |ui| {
                st::field_label(ui, "Fonte instalada", Some("Escolha uma fonte do sistema"));
                let selected = self
                    .theme
                    .font_family
                    .clone()
                    .unwrap_or_else(|| "(padrão do sistema)".to_string());
                egui::ComboBox::from_id_source("family")
                    .width((ui.available_width() - 12.0).max(80.0))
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
                ui.add_space(4.0);
                st::hint(
                    ui,
                    "A pré-visualização usa a fonte e o peso escolhidos aqui. Se a família tiver só uma versão, o peso não muda o desenho.",
                );
            });

            st::section(ui, w[1], "Tamanho", BODY_H, |ui| {
                st::field_label(ui, "Tamanho", None);
                st::slider_row(ui, &mut self.theme.font_size, 8.0..=48.0, 0.5, " px");
                ui.add_space(4.0);

                let mut diff = self.theme.font_size_down.is_some();
                if st::toggle_row(ui, "Tamanho ao pressionar", &mut diff) {
                    self.theme.font_size_down = if diff { Some(self.theme.font_size) } else { None };
                }
                if let Some(d) = self.theme.font_size_down.as_mut() {
                    st::slider_row(ui, d, 8.0..=48.0, 0.5, " px");
                }
                st::hint(
                    ui,
                    "Vale para todas as teclas. Cada tecla pode ter o seu em Layout > Avançado.",
                );
            });

            st::section(ui, w[2], "Peso e arquivo", BODY_H, |ui| {
                st::field_label(ui, "Peso", Some("400 = normal, 700 = negrito"));
                let mut weight = self.theme.font_weight as f32;
                if st::slider_row(ui, &mut weight, 100.0..=900.0, 100.0, "") {
                    self.theme.font_weight = weight.round().clamp(100.0, 900.0) as u16;
                }
                st::hint(ui, "O peso só faz diferença se a família tiver várias versões (Regular, Bold...).");
                ui.add_space(6.0);

                st::field_label(ui, "Arquivo de fonte", Some(".ttf ou .otf (opcional)"));
                let mut s = self.theme.font_file.clone().unwrap_or_default();
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut s)
                            .desired_width((ui.available_width() - 12.0).max(80.0))
                            .hint_text("Ex.: C:\\Fontes\\MinhaFonte.ttf"),
                    )
                    .changed()
                {
                    self.theme.font_file = if s.trim().is_empty() { None } else { Some(s) };
                }
                st::hint(ui, "Se preenchido, tem prioridade sobre a fonte instalada.");
            });
        });
    }

    fn page_colors(&mut self, ui: &mut egui::Ui) {
        let w = st::col_widths(ui, &[1.0, 1.0, 1.0]);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = st::CARD_GAP;

            st::section(ui, w[0], "Teclas e texto", BODY_H, |ui| {
                st::color_row(ui, "Tecla solta", None, &mut self.theme.key_up);
                st::color_row(ui, "Tecla pressionada", None, &mut self.theme.key_down);
                st::color_row(ui, "Texto solta", Some("Texto da tecla solta"), &mut self.theme.text_up);
                st::color_row(
                    ui,
                    "Texto pressionada",
                    Some("Texto da tecla pressionada"),
                    &mut self.theme.text_down,
                );
            });

            st::section(ui, w[1], "Mouse", BODY_H, |ui| {
                st::color_row(
                    ui,
                    "Botão solto",
                    Some("Botões, roda e botões laterais"),
                    &mut self.theme.mouse_up,
                );
                st::color_row(ui, "Botão pressionado", None, &mut self.theme.mouse_down);
                st::color_row(ui, "Corpo do mouse", Some("Silhueta atrás dos botões"), &mut self.theme.mouse_body);
            });

            st::section(ui, w[2], "Fundo e bordas", BODY_H, |ui| {
                st::color_row(
                    ui,
                    "Fundo (Chroma Key)",
                    Some("Verde puro é o padrão do filtro do OBS"),
                    &mut self.theme.obs_color,
                );
                st::color_row(
                    ui,
                    "Borda solta",
                    Some("Aparece se a espessura for maior que 0"),
                    &mut self.theme.border_up,
                );
                st::color_row(ui, "Borda pressionada", None, &mut self.theme.border_down);
                ui.add_space(4.0);
                st::hint(
                    ui,
                    "O overlay é uma janela de cor sólida, como no NohBoard. No OBS: Captura de Janela (método BitBlt) e o filtro Chroma Key com a cor de fundo. Use cores de tecla opacas, senão elas se misturam com o fundo.",
                );
            });
        });
    }

    fn page_look(&mut self, ui: &mut egui::Ui) {
        let w = st::col_widths(ui, &[1.0, 1.0, 1.0]);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = st::CARD_GAP;

            st::section(ui, w[0], "Formato", BODY_H, |ui| {
                st::field_label(ui, "Raio dos cantos", None);
                st::slider_row(ui, &mut self.theme.corner_radius, 0.0..=22.0, 0.5, " px");
                ui.add_space(4.0);

                st::field_label(ui, "Espessura da borda", Some("0 = sem borda"));
                st::slider_row(ui, &mut self.theme.border_width, 0.0..=8.0, 0.5, " px");
                ui.add_space(4.0);

                let mut diff = self.theme.border_width_down.is_some();
                if st::toggle_row(ui, "Borda ao pressionar", &mut diff) {
                    self.theme.border_width_down = if diff { Some(self.theme.border_width) } else { None };
                }
                if let Some(d) = self.theme.border_width_down.as_mut() {
                    st::slider_row(ui, d, 0.0..=12.0, 0.5, " px");
                }
                st::hint(ui, "Mais grossa que a de cima dá impressão de profundidade.");
            });

            st::section(ui, w[1], "Animação", BODY_H, |ui| {
                st::field_label(ui, "Duração do fade", Some("Transição solta/pressionada"));
                st::slider_row(ui, &mut self.theme.fade_ms, 0.0..=500.0, 1.0, " ms");
                st::hint(ui, "Com 0 ms a troca é instantânea. Vale também para o tamanho do texto.");
            });

            st::section(ui, w[2], "Visuais prontos", BODY_H, |ui| {
                st::hint(
                    ui,
                    "Aplica as cores, a borda e os cantos de um visual pronto. Depois é só ajustar nos outros cartões.",
                );
                ui.add_space(4.0);
                if ui
                    .add(egui::Button::new("Estilo NohBoard").min_size(egui::vec2(ui.available_width(), 34.0)))
                    .clicked()
                {
                    self.theme.apply_nohboard_look();
                }
            });
        });
    }

    fn page_layout(&mut self, ui: &mut egui::Ui) {
        let canvas_h = (ui.available_height() - BODY_H - 130.0).clamp(160.0, 560.0);

        egui::Frame::none()
            .fill(st::SIDEBAR)
            .stroke(egui::Stroke::new(1.0_f32, st::BORDER))
            .rounding(egui::Rounding::same(16.0))
            .inner_margin(Margin::same(8.0))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                self.editor.canvas_ui(ui, canvas_h);
            });
        ui.add_space(14.0);

        let w = st::col_widths(ui, &[0.9, 1.0, 1.9]);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = st::CARD_GAP;
            st::section(ui, w[0], "Layout", BODY_H, |ui| {
                self.editor
                    .actions_ui(ui, &mut self.theme, &mut self.status, &mut self.layouts);
            });
            st::section(ui, w[1], "Ferramentas", BODY_H, |ui| {
                self.editor.tools_ui(ui);
            });
            st::section(ui, w[2], "Tecla selecionada", BODY_H, |ui| {
                self.editor.properties_ui(ui);
            });
        });
    }

    /// Coluna da esquerda: estado do salvamento e lista dos layouts.
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        st::status_card(ui, &self.status);
        ui.add_space(14.0);
        ui.label(RichText::new("Layouts").small().color(st::TEXT_DIM));
        ui.add_space(2.0);
        st::surface(ui, 8.0, |ui| {
            egui::ScrollArea::vertical()
                .id_source("layout_list")
                .max_height((ui.ctx().screen_rect().height() - 300.0).max(120.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for name in &self.layouts {
                        if st::list_item(ui, self.theme.layout == *name, name) {
                            self.theme.layout = name.clone();
                        }
                    }
                });
        });
        ui.add_space(10.0);
        st::hint(ui, "Clique num layout para ativá-lo no overlay e editá-lo na aba Layout.");
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Maximiza pelo Windows alguns quadros depois da abertura: pedir isso na criação da janela
        // (ou no 1º quadro) acabava revertido pelo eframe, que voltava ao tamanho inicial.
        if self.frames < 10 {
            self.frames += 1;
            if self.frames == 6 {
                maximize_window();
            }
            ctx.request_repaint();
        }

        let now = Instant::now();
        if now >= self.next_poll {
            self.next_poll = now + Duration::from_millis(400);
            self.poll_external();
        }
        ctx.request_repaint_after(Duration::from_millis(400));
        self.sync_preview_font(ctx);

        // Se o layout ativo mudou (lista lateral, "Criar cópia"...), o editor grava o anterior e carrega o novo
        self.editor.begin(&self.theme);

        // ---- Barra superior: marca | abas | ação ----
        egui::TopBottomPanel::top("topbar")
            .frame(egui::Frame::none().fill(st::BG).inner_margin(Margin::symmetric(24.0, 16.0)))
            .show(ctx, |ui| {
                let items = [
                    (st::Icon::Font, "Fonte"),
                    (st::Icon::Colors, "Cores"),
                    (st::Icon::Look, "Aparência"),
                    (st::Icon::Layout, "Layout"),
                ];
                let total = ui.available_width();
                let tabs_w = st::tab_bar_width(ui, &items);
                let gap = ((total - 2.0 * TOP_SIDE_W - tabs_w) / 2.0).max(8.0);
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.horizontal(|ui| {
                    st::brand(ui, TOP_SIDE_W);
                    ui.add_space(gap);
                    if let Some(i) = st::tab_bar(ui, self.tab.index(), &items) {
                        self.tab = Tab::from_index(i);
                    }
                    ui.add_space(gap);
                    if st::action_pill(ui, TOP_SIDE_W, st::Icon::Reset, "Restaurar padrão") {
                        // Mantém onde a janela está e se está travada
                        let keep = (self.theme.pos_x, self.theme.pos_y, self.theme.locked);
                        self.theme = Theme::default();
                        (self.theme.pos_x, self.theme.pos_y, self.theme.locked) = keep;
                    }
                });
            });

        // ---- Coluna lateral ----
        egui::SidePanel::left("nav")
            .exact_width(236.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(st::BG).inner_margin(Margin {
                left: 24.0,
                right: 10.0,
                top: 6.0,
                bottom: 16.0,
            }))
            .show(ctx, |ui| self.sidebar(ui));

        // ---- Conteúdo ----
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(st::BG).inner_margin(Margin {
                left: 10.0,
                right: 28.0,
                top: 6.0,
                bottom: 16.0,
            }))
            .show(ctx, |ui| {
                if self.tab == Tab::Layout {
                    self.page_layout(ui);
                } else {
                    egui::ScrollArea::vertical()
                        .id_source("page_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            // Cresce com a tela (janela maximizada), sem passar de limites razoáveis
                            let preview_h = (ui.available_height() - BODY_H - 120.0).clamp(300.0, 560.0);
                            st::layout_preview(ui, self.editor.layout(), &self.theme, preview_h);
                            ui.add_space(14.0);
                            match self.tab {
                                Tab::Font => self.page_font(ui),
                                Tab::Colors => self.page_colors(ui),
                                Tab::Look => self.page_look(ui),
                                Tab::Layout => {}
                            }
                        });
                }
            });

        // Histórico (desfazer/refazer) e salvamento automático do layout
        self.editor.end(ctx, &mut self.status);

        // Salvamento automático do tema com debounce (200 ms depois da última mudança)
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
            .with_inner_size([1280.0_f32, 820.0_f32])
            .with_min_inner_size([1100.0_f32, 700.0_f32])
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