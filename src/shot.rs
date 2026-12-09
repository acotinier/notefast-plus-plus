//! Capture de code : un extrait mis en scène (fond, fenêtre, coloration au choix), exporté en
//! PNG ou copié comme image. Le rendu est fait par egui lui-même puis capturé à l'écran : mêmes
//! polices et même coloration que l'éditeur, sans moteur de rendu à part.

use eframe::egui::{self, Color32, ColorImage, FontId, Pos2, Rect, Vec2, pos2, vec2};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Theme};
use syntect::parsing::SyntaxSet;

/// Fonds prédéfinis : (nom, couleur de départ, couleur d'arrivée). Le dernier sert aux couleurs
/// personnalisées ; « Transparent » donne un PNG avec canal alpha.
pub const BACKGROUNDS: &[(&str, [u8; 3], [u8; 3])] = &[
    ("Aube", [255, 154, 158], [250, 208, 196]),
    ("Océan", [33, 147, 176], [109, 213, 237]),
    ("Violet", [142, 45, 226], [74, 0, 224]),
    ("Menthe", [17, 153, 142], [56, 239, 125]),
    ("Braise", [238, 9, 121], [255, 106, 0]),
    ("Ardoise", [35, 37, 38], [65, 67, 69]),
    ("Neige", [236, 239, 244], [216, 222, 233]),
    ("Transparent", [0, 0, 0], [0, 0, 0]),
    ("Personnalisé", [0, 0, 0], [0, 0, 0]),
];
pub const TRANSPARENT: usize = BACKGROUNDS.len() - 2;
pub const CUSTOM: usize = BACKGROUNDS.len() - 1;
/// Formats : (nom, largeur / hauteur ; 0 = libre).
pub const RATIOS: &[(&str, f32)] = &[("Libre", 0.0), ("16:9", 16.0 / 9.0), ("4:3", 4.0 / 3.0), ("1:1", 1.0), ("4:5", 0.8)];

type Line = Vec<(String, Color32, bool)>;

pub struct Shot {
    pub source: String,
    pub lang: String,
    pub theme: String,
    /// Numéro (à partir de 1) de la première ligne de l'extrait.
    pub first: usize,
    pub bg: usize,
    pub custom: [Color32; 2],
    pub padding: f32,
    pub font: f32,
    pub numbers: bool,
    pub chrome: bool,
    pub shadow: bool,
    pub dedent: bool,
    pub title: String,
    pub note: String,
    /// Largeur minimale de la fenêtre, en points (0 = au plus juste).
    pub width: f32,
    pub ratio: usize,
    /// Échelle de l'image exportée (2 = deux pixels par point, net sur les écrans denses).
    pub scale: f32,
    lines: Option<(u64, Vec<Line>)>,
    pub pending: Option<Pending>,
}

pub struct Pending {
    pub copy: bool,
    pub path: Option<PathBuf>,
    /// Image sur fond noir, gardée pour retrouver la transparence avec la passe sur fond blanc.
    black: Option<Arc<ColorImage>>,
    frames: u32,
    slot: Arc<Mutex<Option<Arc<ColorImage>>>>,
}

/// Mesures de la carte à une échelle donnée (en points, origine en haut à gauche).
struct Geo {
    size: Vec2,
    win: Rect,
    bar_h: f32,
    pad: Vec2,
    lh: f32,
    cw: f32,
    num_w: f32,
    note: Option<Arc<egui::Galley>>,
}

impl Shot {
    pub fn new(source: String, lang: String, theme: String, first: usize, title: String) -> Self {
        Self {
            source,
            lang,
            theme,
            first,
            bg: 1,
            custom: [Color32::from_rgb(40, 40, 60), Color32::from_rgb(90, 60, 140)],
            padding: 56.0,
            font: 14.0,
            numbers: false,
            chrome: true,
            shadow: true,
            dedent: true,
            title,
            note: String::new(),
            width: 0.0,
            ratio: 0,
            scale: 2.0,
            lines: None,
            pending: None,
        }
    }

    /// Texte affiché : tabulations développées, indentation commune retirée, lignes vides de
    /// fin enlevées.
    pub fn text(&self) -> String {
        let src = self.source.replace('\t', "    ");
        let lines: Vec<&str> = src.trim_end().split('\n').map(|l| l.trim_end_matches('\r')).collect();
        let cut = if self.dedent { lines.iter().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0) } else { 0 };
        lines.iter().map(|l| l.get(cut..).unwrap_or("")).collect::<Vec<_>>().join("\n")
    }

    fn highlighted(&mut self, ss: &SyntaxSet, th: &Theme) -> &Vec<Line> {
        use std::hash::{Hash, Hasher};
        let text = self.text();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&text, &self.lang, &self.theme).hash(&mut h);
        let key = h.finish();
        if self.lines.as_ref().is_none_or(|l| l.0 != key) {
            let syntax = ss.find_syntax_by_name(&self.lang).unwrap_or_else(|| ss.find_syntax_plain_text());
            let mut hl = HighlightLines::new(syntax, th);
            let fg = th.settings.foreground.map_or(Color32::from_gray(220), |c| Color32::from_rgb(c.r, c.g, c.b));
            let lines = text
                .split('\n')
                .map(|l| {
                    let line = format!("{l}\n");
                    match hl.highlight_line(&line, ss) {
                        Ok(r) => r
                            .into_iter()
                            .map(|(st, s)| (s.trim_end_matches('\n').to_string(), Color32::from_rgb(st.foreground.r, st.foreground.g, st.foreground.b), st.font_style.contains(FontStyle::ITALIC)))
                            .filter(|t| !t.0.is_empty())
                            .collect(),
                        Err(_) => vec![(l.to_string(), fg, false)],
                    }
                })
                .collect();
            self.lines = Some((key, lines));
        }
        &self.lines.as_ref().unwrap().1
    }

    fn geo(&mut self, ctx: &egui::Context, ss: &SyntaxSet, th: &Theme, s: f32) -> Geo {
        let mono = FontId::monospace(self.font * s);
        let cw = ctx.fonts_mut(|f| f.glyph_width(&mono, ' '));
        let lh = (self.font * 1.55 * s).round();
        let (first, numbers, chrome, title_empty) = (self.first, self.numbers, self.chrome, self.title.trim().is_empty());
        let lines = self.highlighted(ss, th);
        let n = lines.len();
        let cols = lines.iter().map(|l| l.iter().map(|t| t.0.chars().count()).sum::<usize>()).max().unwrap_or(0);
        let digits = (first + n).to_string().len();
        let num_w = if numbers { (digits as f32 + 2.0) * cw } else { 0.0 };
        let pad = vec2(22.0 * s, 16.0 * s);
        let bar_h = if chrome || !title_empty { 38.0 * s } else { 0.0 };
        let win_w = (num_w + cols as f32 * cw + 2.0 * pad.x).max(self.width * s).max(160.0 * s);
        let fg = th.settings.foreground.map_or(Color32::from_gray(220), |c| Color32::from_rgb(c.r, c.g, c.b));
        let note = (!self.note.trim().is_empty()).then(|| {
            let job = egui::text::LayoutJob::simple(self.note.trim().to_string(), FontId::proportional(13.0 * s), fg.gamma_multiply(0.7), win_w - 2.0 * pad.x);
            ctx.fonts_mut(|f| f.layout_job(job))
        });
        let note_h = note.as_ref().map_or(0.0, |g| g.size().y + 2.0 * pad.y);
        let win_h = bar_h + n as f32 * lh + 2.0 * pad.y + note_h;
        let p = self.padding * s;
        let mut size = vec2(win_w + 2.0 * p, win_h + 2.0 * p);
        let r = RATIOS[self.ratio].1;
        if r > 0.0 {
            if size.x / size.y < r {
                size.x = size.y * r;
            } else {
                size.y = size.x / r;
            }
        }
        let win = Rect::from_center_size((size / 2.0).to_pos2(), vec2(win_w, win_h));
        Geo { size, win, bar_h, pad, lh, cw, num_w, note }
    }

    /// Taille de la carte à l'échelle 1, en points.
    pub fn size(&mut self, ctx: &egui::Context, ss: &SyntaxSet, th: &Theme) -> Vec2 {
        self.geo(ctx, ss, th, 1.0).size
    }

    /// Dessine la carte, coin haut gauche en `o`, à l'échelle `s`. `backdrop` remplace le fond
    /// transparent (passes noire et blanche de l'export, damier de l'aperçu).
    pub fn paint(&mut self, p: &egui::Painter, ss: &SyntaxSet, th: &Theme, o: Pos2, s: f32, backdrop: Option<Color32>) -> Rect {
        let g = self.geo(p.ctx(), ss, th, s);
        let card = Rect::from_min_size(o, g.size);
        let win = g.win.translate(o.to_vec2());
        let c = |c: Option<syntect::highlighting::Color>, d: Color32| c.map_or(d, |c| Color32::from_rgb(c.r, c.g, c.b));
        let (bg, fg) = (c(th.settings.background, Color32::from_gray(30)), c(th.settings.foreground, Color32::from_gray(220)));
        let dark = crate::theme::is_dark(bg);

        // Fond : dégradé en diagonale, uni, ou transparent.
        let (a, b) = match self.bg {
            TRANSPARENT => (Color32::TRANSPARENT, Color32::TRANSPARENT),
            CUSTOM => (self.custom[0], self.custom[1]),
            i => {
                let (_, x, y) = BACKGROUNDS[i];
                (Color32::from_rgb(x[0], x[1], x[2]), Color32::from_rgb(y[0], y[1], y[2]))
            }
        };
        if self.bg == TRANSPARENT {
            if let Some(k) = backdrop {
                p.rect_filled(card, 0.0, k);
            }
        } else {
            let mid = crate::theme::mix(a, b, 0.5);
            let mut mesh = egui::Mesh::default();
            for (pt, col) in [(card.left_top(), a), (card.right_top(), mid), (card.right_bottom(), b), (card.left_bottom(), mid)] {
                mesh.colored_vertex(pt, col);
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            p.add(mesh);
        }

        let radius = (10.0 * s).round().min(255.0) as u8;
        if self.shadow {
            let sh = egui::epaint::Shadow {
                offset: [0, (14.0 * s).min(127.0) as i8],
                blur: (36.0 * s).min(255.0) as u8,
                spread: 0,
                color: Color32::from_black_alpha(if self.bg == TRANSPARENT { 70 } else { 110 }),
            };
            p.add(sh.as_shape(win, radius));
        }
        p.rect_filled(win, radius, bg);
        p.rect_stroke(win, radius, egui::Stroke::new(1.0 * s, if dark { Color32::from_white_alpha(22) } else { Color32::from_black_alpha(22) }), egui::StrokeKind::Inside);

        // Barre de titre : trois pastilles et le titre au centre.
        if g.bar_h > 0.0 {
            let y = win.top() + g.bar_h / 2.0;
            if self.chrome {
                for (k, col) in [[255, 95, 87], [254, 188, 46], [40, 200, 64]].into_iter().enumerate() {
                    p.circle_filled(pos2(win.left() + (20.0 + 20.0 * k as f32) * s, y), 6.0 * s, Color32::from_rgb(col[0], col[1], col[2]));
                }
            }
            if !self.title.trim().is_empty() {
                p.text(pos2(win.center().x, y), egui::Align2::CENTER_CENTER, self.title.trim(), FontId::proportional(13.0 * s), fg.gamma_multiply(0.6));
            }
        }

        // Code.
        let mono = FontId::monospace(self.font * s);
        let x0 = win.left() + g.pad.x;
        let y0 = win.top() + g.bar_h + g.pad.y;
        let first = self.first;
        let numbers = self.numbers;
        let lines = self.highlighted(ss, th).clone();
        for (i, line) in lines.iter().enumerate() {
            let y = y0 + i as f32 * g.lh;
            if numbers {
                p.text(pos2(x0 + g.num_w - 2.0 * g.cw, y + g.lh / 2.0), egui::Align2::RIGHT_CENTER, (first + i).to_string(), mono.clone(), fg.gamma_multiply(0.35));
            }
            let mut job = egui::text::LayoutJob::default();
            for (t, col, italic) in line {
                job.append(t, 0.0, egui::TextFormat { font_id: mono.clone(), color: *col, italics: *italic, ..Default::default() });
            }
            let gal = p.ctx().fonts_mut(|f| f.layout_job(job));
            p.galley(pos2(x0 + g.num_w, y + (g.lh - gal.size().y) / 2.0), gal, fg);
        }

        // Note sous le code, séparée par un filet.
        if let Some(gal) = g.note {
            let y = y0 + lines.len() as f32 * g.lh + g.pad.y;
            p.hline(win.left() + g.pad.x..=win.right() - g.pad.x, y, egui::Stroke::new(1.0 * s, fg.gamma_multiply(0.12)));
            p.galley(pos2(x0, y + g.pad.y), gal, fg);
        }
        card
    }

    /// Lance l'export : copie et/ou fichier PNG.
    pub fn export(&mut self, copy: bool, path: Option<PathBuf>) {
        self.pending = Some(Pending { copy, path, black: None, frames: 0, slot: Default::default() });
    }

    /// Pendant un export : la carte est dessinée au premier plan en haut à gauche, à la plus
    /// grande échelle qui tient dans la fenêtre (au plus `scale`), puis capturée. Rend l'image
    /// finie et la demande (copier, chemin) quand elle est prête.
    pub fn capture_step(&mut self, ctx: &egui::Context, ss: &SyntaxSet, th: &Theme) -> Option<(ColorImage, bool, Option<PathBuf>)> {
        let mut pd = self.pending.take()?;
        let view = ctx.content_rect();
        let size = self.size(ctx, ss, th);
        let ppp = ctx.pixels_per_point();
        let s = (self.scale / ppp).min(view.width() / size.x).min(view.height() / size.y);
        let transparent = self.bg == TRANSPARENT;
        let backdrop = transparent.then(|| if pd.black.is_none() { Color32::BLACK } else { Color32::WHITE });
        let mut card = Rect::NOTHING;
        egui::Area::new(egui::Id::unique("shot_capture")).order(egui::Order::Debug).fade_in(false).interactable(false).fixed_pos(view.min).show(ctx, |ui| {
            card = self.paint(ui.painter(), ss, th, view.min, s, backdrop);
        });
        ctx.request_repaint();
        pd.frames += 1;
        // Deux images de suite avec la carte : la capture porte sur une image où elle est peinte.
        if pd.frames == 2 {
            let slot = pd.slot.clone();
            let ctx2 = ctx.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                *slot.lock().unwrap() = Some(img);
                ctx2.request_repaint();
            })));
        }
        let Some(img) = pd.slot.lock().unwrap().take() else {
            if pd.frames < 600 {
                self.pending = Some(pd);
            }
            return None;
        };
        let img = Arc::new(img.region(&card, Some(ppp)));
        if transparent && pd.black.is_none() {
            pd.black = Some(img);
            pd.frames = 0;
            self.pending = Some(pd);
            return None;
        }
        let out = match pd.black.take() {
            Some(black) => unmix(&black, &img),
            None => (*img).clone(),
        };
        Some((out, pd.copy, pd.path))
    }
}

/// Transparence retrouvée depuis la même image sur fond noir et sur fond blanc :
/// alpha = 1 - (blanc - noir), couleur = noir / alpha.
pub fn unmix(black: &ColorImage, white: &ColorImage) -> ColorImage {
    let mut px = Vec::with_capacity(black.pixels().len() * 4);
    for (b, w) in black.pixels().iter().zip(white.pixels()) {
        let d = (w.r() as i32 - b.r() as i32 + w.g() as i32 - b.g() as i32 + w.b() as i32 - b.b() as i32) / 3;
        let a = (255 - d).clamp(0, 255);
        let un = |c: u8| if a == 0 { 0 } else { ((c as i32 * 255 + a / 2) / a).min(255) as u8 };
        px.extend_from_slice(&[un(b.r()), un(b.g()), un(b.b()), a as u8]);
    }
    ColorImage::from_rgba_unmultiplied(black.resolution(), &px)
}

pub fn save_png(img: &ColorImage, path: &std::path::Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.resolution()[0] as u32, img.resolution()[1] as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    let data: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
    w.write_image_data(&data).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedent_and_tabs() {
        let mut s = Shot::new("    fn a() {\n\t\tb();\n    }\n\n".into(), "Rust".into(), "Ocean".into(), 1, String::new());
        assert_eq!(s.text(), "fn a() {\n    b();\n}");
        s.dedent = false;
        assert_eq!(s.text(), "    fn a() {\n        b();\n    }");
    }

    #[test]
    fn transparency_from_black_and_white() {
        // Pixel opaque rouge, pixel transparent, pixel blanc à moitié transparent.
        let black = ColorImage::from_rgba_unmultiplied([3, 1], &[255, 0, 0, 255, 0, 0, 0, 255, 128, 128, 128, 255]);
        let white = ColorImage::from_rgba_unmultiplied([3, 1], &[255, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255]);
        let out = unmix(&black, &white);
        let px: Vec<[u8; 4]> = out.pixels().iter().map(|p| p.to_srgba_unmultiplied()).collect();
        assert_eq!(px[0], [255, 0, 0, 255]);
        assert_eq!(px[1][3], 0);
        assert!((px[2][3] as i32 - 128).abs() <= 1 && px[2][0] >= 250);
    }
}
