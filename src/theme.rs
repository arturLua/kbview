#![allow(dead_code)]
//! Tema compartilhado entre o overlay (kbview) e o painel (kbview-config).
//! Arquivo: theme.json ao lado dos executáveis. Cores = [R, G, B, A] de 0.0 a 1.0.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Theme {
    // Fonte
    pub font_family: Option<String>, // None = padrão do sistema
    pub font_file: Option<String>,   // se preenchido, tem prioridade sobre a família
    pub font_weight: u16,            // 100..900 (400 = normal, 700 = negrito)
    pub font_size: f32,

    // Cores
    pub background: [f32; 4],
    pub key_up: [f32; 4],
    pub key_down: [f32; 4],
    pub text_up: [f32; 4],
    pub text_down: [f32; 4],
    pub border_up: [f32; 4],
    pub border_down: [f32; 4],
    pub mouse_body: [f32; 4], // silhueta decorativa do mouse
    pub mouse_up: [f32; 4],   // botões do mouse (e roda) soltos
    pub mouse_down: [f32; 4], // botões do mouse (e roda) pressionados

    // Aparência
    pub corner_radius: f32,
    pub fade_ms: f32,
    pub border_width: f32, // espessura da borda em pixels (0 = sem borda)
    /// Espessura da borda com a tecla pressionada (None = igual à da tecla solta).
    /// Mais grossa que a solta dá impressão de profundidade.
    pub border_width_down: Option<f32>,

    // Posição do overlay (pixels físicos, canto superior esquerdo)
    pub pos_x: i32,
    pub pos_y: i32,
    /// true = overlay ignora o mouse (click-through, não arrasta); false = arrastável.
    pub locked: bool,
    /// true = sempre acima de todas as janelas; false = janela normal (fica atrás ao clicar em outra).
    pub always_on_top: bool,
    /// Modo OBS: o overlay vira uma janela comum (sem transparência por pixel) com fundo de cor
    /// sólida. O OBS captura sem a borda amarela do WGC e o fundo sai com o filtro Chroma Key.
    pub obs_mode: bool,
    pub obs_color: [f32; 4], // cor do fundo no Modo OBS

    // Layout ativo: nome do arquivo em layouts\ (sem .json)
    pub layout: String,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            font_family: None,
            font_file: None,
            font_weight: 400,
            font_size: 16.0,
            background: [0.0, 0.0, 0.0, 0.0],
            key_up: [0.12, 0.12, 0.14, 0.70],
            key_down: [0.00, 0.67, 1.00, 0.95],
            text_up: [0.80, 0.80, 0.85, 1.00],
            text_down: [1.00, 1.00, 1.00, 1.00],
            border_up: [0.45, 0.45, 0.52, 1.00],
            border_down: [0.70, 0.90, 1.00, 1.00],
            mouse_body: [0.07, 0.07, 0.09, 0.75],
            mouse_up: [0.12, 0.12, 0.14, 0.70],
            mouse_down: [0.00, 0.67, 1.00, 0.95],
            corner_radius: 8.0,
            fade_ms: 80.0,
            border_width: 0.0,
            border_width_down: None,
            pos_x: 100,
            pos_y: 100,
            locked: false,
            always_on_top: true,
            obs_mode: false,
            obs_color: [0.0, 1.0, 0.0, 1.0],
            layout: "abnt2-completo".to_string(),
        }
    }
}

impl Theme {
    pub fn path() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("theme.json")))
            .unwrap_or_else(|| PathBuf::from("theme.json"))
    }

    pub fn load_from(path: &Path) -> Result<Theme, String> {
        let s = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        serde_json::from_str(&s).map_err(|e| e.to_string())
    }

    pub fn load() -> Result<Theme, String> {
        Self::load_from(&Self::path())
    }

    /// Cores, borda e cantos do visual "Estilo NohBoard" (não mexe em fonte, posição nem layout):
    /// teclas azul-arroxeadas com borda escura; ao pressionar, o fundo escurece e o texto fica
    /// amarelo; os botões do mouse ficam amarelos ao pressionar.
    pub fn apply_nohboard_look(&mut self) {
        let c = |r: u8, g: u8, b: u8| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0];
        self.key_up = c(54, 52, 88);
        self.key_down = c(46, 44, 75);
        self.text_up = c(18, 17, 30);
        self.text_down = c(248, 176, 12);
        self.border_up = c(38, 37, 63);
        self.border_down = c(38, 37, 63);
        self.mouse_up = c(54, 52, 88);
        self.mouse_down = c(248, 176, 12);
        self.mouse_body = c(54, 52, 88);
        self.background = [0.0, 0.0, 0.0, 0.0];
        self.border_width = 3.0;
        self.border_width_down = None;
        self.corner_radius = 0.0;
    }

    /// Relê o arquivo, aplica só a mudança pedida e grava. Usado pelo overlay para salvar
    /// posição/travamento sem pisar em outras edições feitas pelo painel.
    pub fn patch_on_disk(f: impl FnOnce(&mut Theme)) -> Result<(), String> {
        let mut t = Self::load().unwrap_or_default();
        f(&mut t);
        t.save()
    }

    /// Escrita atômica (arquivo temporário + rename): o overlay nunca lê um JSON pela metade.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::path();
        let tmp = path.with_extension("json.tmp");
        let s = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, s).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }
}