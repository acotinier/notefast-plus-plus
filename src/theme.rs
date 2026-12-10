//! Thèmes : coloration (syntect, via two-face) + interface egui accordée aux couleurs du thème.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle, Visuals};
use std::collections::HashMap;
use std::sync::Arc;
use syntect::highlighting::Theme;
use two_face::theme::EmbeddedThemeName as T;

/// (nom affiché, thème). Le premier est le thème par défaut.
pub const THEMES: &[(&str, T)] = &[
    ("Ocean", T::Base16OceanDark),
    ("One Dark", T::TwoDark),
    ("Dracula", T::Dracula),
    ("Monokai", T::MonokaiExtended),
    ("Nord", T::Nord),
    ("Catppuccin Mocha", T::CatppuccinMocha),
    ("Catppuccin Macchiato", T::CatppuccinMacchiato),
    ("Gruvbox Dark", T::GruvboxDark),
    ("Solarized Dark", T::SolarizedDark),
    ("One Half Dark", T::OneHalfDark),
    ("Snazzy", T::SublimeSnazzy),
    ("Zenburn", T::Zenburn),
    ("Coldark Dark", T::ColdarkDark),
    ("GitHub", T::Github),
    ("One Half Light", T::OneHalfLight),
    ("Catppuccin Latte", T::CatppuccinLatte),
    ("Solarized Light", T::SolarizedLight),
    ("Gruvbox Light", T::GruvboxLight),
    ("Coldark Cold", T::ColdarkCold),
];

/// Index du premier thème clair dans `THEMES` (les sombres d'abord).
pub const FIRST_LIGHT: usize = 13;

pub struct Themes {
    set: two_face::theme::EmbeddedLazyThemeSet,
    cache: HashMap<&'static str, Arc<Theme>>,
}

impl Themes {
    pub fn new() -> Self {
        Self { set: two_face::theme::extra(), cache: HashMap::new() }
    }

    /// Thème par nom affiché (inconnu → défaut). Désérialisé à la première demande seulement.
    pub fn get(&mut self, name: &str) -> Arc<Theme> {
        let &(n, t) = THEMES.iter().find(|t| t.0 == name).unwrap_or(&THEMES[0]);
        let set = &self.set;
        self.cache.entry(n).or_insert_with(|| Arc::new(set.get(t).clone())).clone()
    }
}

fn c(x: Option<syntect::highlighting::Color>, d: Color32) -> Color32 {
    x.map_or(d, |c| Color32::from_rgb(c.r, c.g, c.b))
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

pub fn is_dark(bg: Color32) -> bool {
    (0.299 * bg.r() as f32 + 0.587 * bg.g() as f32 + 0.114 * bg.b() as f32) < 128.0
}

/// Couleurs dérivées du thème, partagées par l'interface (onglets, barre d'état…).
#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub fg: Color32,
    pub panel: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub muted: Color32,
    pub dirty: Color32,
}

impl Palette {
    pub fn of(th: &Theme) -> Self {
        let s = &th.settings;
        let bg = c(s.background, Color32::from_rgb(30, 30, 30));
        let fg = c(s.foreground, Color32::from_gray(210));
        let dark = is_dark(bg);
        let panel = mix(bg, if dark { Color32::BLACK } else { Color32::from_rgb(120, 120, 140) }, if dark { 0.22 } else { 0.10 });
        // Accent : le curseur du thème s'il est coloré, sinon un bleu.
        let caret = c(s.caret, fg);
        let sat = caret.r().max(caret.g()).max(caret.b()) as i32 - caret.r().min(caret.g()).min(caret.b()) as i32;
        let accent = if sat > 60 { caret } else if dark { Color32::from_rgb(97, 175, 239) } else { Color32::from_rgb(9, 105, 218) };
        Self {
            bg,
            fg,
            panel,
            border: mix(panel, fg, 0.12),
            accent,
            muted: mix(fg, bg, 0.45),
            dirty: if dark { Color32::from_rgb(229, 192, 123) } else { Color32::from_rgb(191, 120, 0) },
        }
    }
}

/// Accorde les visuels egui (menus, fenêtres, champs) au thème de l'éditeur.
pub fn apply(ctx: &egui::Context, p: &Palette) {
    let dark = is_dark(p.bg);
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    let r = CornerRadius::same(6);
    v.panel_fill = p.panel;
    v.window_fill = if dark { mix(p.panel, p.fg, 0.05) } else { mix(p.bg, p.panel, 0.35) };
    v.text_edit_bg_color = Some(p.bg);
    // Ombres douces et larges plutôt que le liseré sombre par défaut.
    let shade = Color32::from_black_alpha(if dark { 110 } else { 38 });
    v.window_shadow = Shadow { offset: [0, 10], blur: 32, spread: 0, color: shade };
    v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: shade };
    v.faint_bg_color = mix(p.panel, p.fg, 0.04);
    v.extreme_bg_color = p.bg;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.selection.bg_fill = p.accent.gamma_multiply(if dark { 0.45 } else { 0.30 });
    v.selection.stroke = Stroke::new(1.0, p.accent); // aussi le contour d'un champ actif
    v.hyperlink_color = p.accent;
    v.override_text_color = Some(p.fg);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.panel;
    w.noninteractive.weak_bg_fill = p.panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.fg);
    for (st, t) in [(&mut w.inactive, 0.07), (&mut w.hovered, 0.16), (&mut w.active, 0.24), (&mut w.open, 0.12)] {
        st.bg_fill = mix(p.panel, p.fg, t);
        st.weak_bg_fill = mix(p.panel, p.fg, t);
        st.corner_radius = r;
        st.fg_stroke = Stroke::new(1.0, p.fg);
    }
    w.inactive.weak_bg_fill = Color32::TRANSPARENT; // boutons de menu discrets
    w.inactive.bg_stroke = Stroke::NONE;
    w.hovered.bg_stroke = Stroke::new(1.0, p.border);
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    // Thème d'egui fixé : sinon il bascule seul quand Windows passe en clair/sombre.
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.set_visuals(v);
}

pub fn is_light(name: &str) -> bool {
    THEMES.iter().position(|t| t.0 == name).is_some_and(|i| i >= FIRST_LIGHT)
}

/// Espacements et tailles de texte de l'interface, communs à tous les thèmes : plus d'air que
/// les valeurs d'egui, qui visent des outils de débogage compacts.
pub fn install_style(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| {
        let sp = &mut s.spacing;
        sp.item_spacing = egui::vec2(8.0, 6.0);
        sp.button_padding = egui::vec2(10.0, 4.0);
        sp.interact_size.y = 24.0;
        sp.menu_margin = Margin::same(6);
        sp.window_margin = Margin::same(14);
        sp.menu_spacing = 4.0;
        sp.icon_spacing = 6.0;
        sp.scroll = egui::style::ScrollStyle::floating();
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Body, FontId::proportional(13.5)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Heading, FontId::proportional(15.5)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
    });
}

/// Polices système Windows si présentes (Consolas pour le code, Segoe UI pour l'interface).
/// Elles ne sont pas embarquées : l'exe reste léger, et le rendu est natif.
pub fn install_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let dir = std::env::var_os("WINDIR").map_or_else(|| "C:\\Windows".into(), std::path::PathBuf::from).join("Fonts");
    for (name, file, fam) in [("consolas", "consola.ttf", FontFamily::Monospace), ("segoe", "segoeui.ttf", FontFamily::Proportional)] {
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            defs.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            defs.families.entry(fam).or_default().insert(0, name.into());
        }
    }
    // Repli pour les symboles absents des polices système.
    if let Ok(bytes) = std::fs::read(dir.join("seguisym.ttf")) {
        defs.font_data.insert("symbols".into(), Arc::new(FontData::from_owned(bytes)));
        for fam in [FontFamily::Monospace, FontFamily::Proportional] {
            defs.families.entry(fam).or_default().push("symbols".into());
        }
    }
    ctx.set_fonts(defs);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_themes_load_and_contrast() {
        let mut t = Themes::new();
        for (i, (name, _)) in THEMES.iter().enumerate() {
            let p = Palette::of(&t.get(name));
            assert_eq!(is_dark(p.bg), i < FIRST_LIGHT, "{name}: mal rangé");
            let lum = |c: Color32| 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
            assert!((lum(p.fg) - lum(p.bg)).abs() > 80.0, "{name}: contraste texte/fond trop faible");
        }
        assert!(Arc::ptr_eq(&t.get("Nord"), &t.get("Nord")));
    }
}

#[cfg(test)]
mod startup {
    #[test]
    #[ignore]
    fn startup_costs() {
        let t = std::time::Instant::now();
        let ss = two_face::syntax::extra_newlines();
        println!("syntaxes: {:?} ({} langages)", t.elapsed(), ss.syntaxes().len());
        let t = std::time::Instant::now();
        let mut th = super::Themes::new();
        let _ = th.get("Ocean");
        println!("thèmes: {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let ctx = eframe::egui::Context::default();
        super::install_fonts(&ctx);
        let _ = ctx.run_ui(Default::default(), |_| {});
        println!("polices + 1re image: {:?}", t.elapsed());
    }
}
