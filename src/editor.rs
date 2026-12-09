//! Composant d'édition virtualisé : seules les lignes visibles sont mises en page et peintes,
//! donc le coût d'une image ou d'une frappe ne dépend pas de la taille du fichier.
//! Défilement maison en f64 (pas de limite de précision à des millions de lignes).

use crate::buffer::{Buffer, Sel};
use crate::highlight::{Hl, Span};
use eframe::egui::{
    self, Color32, CursorIcon, Event, EventFilter, FontId, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, pos2, vec2,
    text::{CCursor, LayoutJob, LayoutSection, TextFormat},
};
use std::sync::Arc;
use syntect::highlighting::Theme;

pub const TAB: usize = 4;
const UNKNOWN: u32 = u32::MAX;
/// Au-delà, une ligne n'est pas colorée (syntect sur une ligne de plusieurs Mo gèlerait l'UI).
pub const HUGE_LINE: usize = 20_000;

fn c(c: syntect::highlighting::Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// Largeur affichée (en colonnes) d'un texte, tabulations développées.
pub fn dwidth(s: impl Iterator<Item = char>) -> usize {
    s.filter(|&c| c != '\n' && c != '\r').fold(0, |w, c| if c == '\t' { (w / TAB + 1) * TAB } else { w + 1 })
}

/// Décale les signets après une modification ; ceux des lignes supprimées remontent sur la
/// ligne de la modification.
fn shift_marks(marks: &mut Vec<usize>, ch: &crate::buffer::Change) {
    for m in marks.iter_mut() {
        if *m > ch.line + ch.removed {
            *m = *m + ch.inserted - ch.removed;
        } else if *m > ch.line {
            *m = ch.line;
        }
    }
    marks.dedup();
}

/// Largeurs affichées de toutes les lignes, en un seul passage sur les octets (bien plus rapide
/// que de découper la rope ligne par ligne).
fn measure_all(rope: &ropey::Rope) -> Vec<u32> {
    let mut v = Vec::with_capacity(rope.len_lines());
    let mut w = 0u32;
    for chunk in rope.chunks() {
        for &b in chunk.as_bytes() {
            match b {
                b'\n' => {
                    v.push(w);
                    w = 0;
                }
                b'\t' => w = (w / TAB as u32 + 1) * TAB as u32,
                b'\r' | 0x80..=0xBF => {} // \r ignoré comme dans dwidth ; octets de continuation UTF-8
                _ => w += 1,
            }
        }
    }
    v.push(w);
    v
}

/// Colonne affichée du caractère `idx` de la ligne.
pub fn dcol_of(line: &str, idx: usize) -> usize {
    dwidth(line.chars().take(idx))
}

/// Caractère le plus proche de la colonne affichée `d`.
pub fn char_of_dcol(line: &str, d: usize) -> usize {
    let mut w = 0;
    for (i, c) in line.chars().enumerate() {
        let nw = if c == '\t' { (w / TAB + 1) * TAB } else { w + 1 };
        if nw > d {
            return if d - w <= (nw - w) / 2 { i } else { i + 1 };
        }
        w = nw;
    }
    line.chars().count()
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Char,
    Word(usize, usize),
    Line(usize),
    /// Sélection en colonne (Alt+glisser) : ligne et colonne d'ancrage.
    Column(usize, usize),
}

/// Sélection rectangulaire de `a` à `h` (ligne, colonne affichée) : une sélection par ligne.
pub fn column_select(buf: &mut Buffer, a: (usize, usize), h: (usize, usize)) {
    let (l0, l1) = (a.0.min(h.0), a.0.max(h.0));
    let mut v = Vec::with_capacity(l1 - l0 + 1);
    for l in l0..=l1 {
        let t = buf.line_text(l);
        let ls = buf.line_start(l);
        v.push(Sel { anchor: ls + char_of_dcol(&t, a.1), head: ls + char_of_dcol(&t, h.1) });
    }
    buf.sel = v.remove(h.0 - l0);
    buf.extra = v;
}

/// Une rangée visible : un morceau `[d0, d1)` (en colonnes) d'une ligne, déjà mis en page.
struct Geo {
    first: usize,
    y0: f32,
    row_h: f32,
    cw: f32,
    total: usize,
    text_rect: Rect,
    wrap: bool,
}

struct Row {
    row: usize,
    cols: usize,
    line: usize,
    d0: usize,
    x: f32,
    y: f32,
    galley: Arc<egui::Galley>,
    text: Arc<String>,
}

pub struct View {
    pub hl: Option<Hl>,
    dlen: Vec<u32>,
    max_dlen: usize,
    wrap_cols: usize,
    wrap_prefix: Vec<usize>,
    scroll_y: f64,
    scroll_x: f32,
    pub scroll_to_caret: bool,
    want_col: Option<usize>,
    blink: f64,
    drag: Option<Drag>,
    last_press: (f64, Pos2, u8),
    rows_visible: usize,
    pairs: bool,
    /// Sélection en colonne au clavier (Alt+Maj+flèches) : ancre et tête (ligne, colonne).
    col: Option<((usize, usize), (usize, usize))>,
    /// Signets (numéros de ligne, triés). Suivent les lignes quand le texte change.
    pub marks: Vec<usize>,
}

pub struct Settings<'a> {
    pub font_size: f32,
    pub wrap: bool,
    pub line_numbers: bool,
    pub theme: &'a Theme,
    /// Fermeture automatique des parenthèses et guillemets.
    pub auto_close: bool,
}

impl View {
    pub fn new(buf: &Buffer) -> Self {
        let dlen = measure_all(&buf.rope);
        let max_dlen = dlen.iter().copied().max().unwrap_or(0) as usize;
        Self {
            hl: None,
            dlen,
            max_dlen,
            wrap_cols: 0,
            wrap_prefix: vec![],
            scroll_y: 0.0,
            scroll_x: 0.0,
            scroll_to_caret: true,
            want_col: None,
            blink: 0.0,
            drag: None,
            last_press: (0.0, Pos2::ZERO, 0),
            rows_visible: 40,
            pairs: true,
            col: None,
            marks: vec![],
        }
    }

    /// Intègre les modifications du buffer (largeurs de lignes, coloration).
    fn sync(&mut self, buf: &mut Buffer) {
        if buf.changes.is_empty() {
            return;
        }
        let mut recompute_max = false;
        if !self.marks.is_empty() {
            for ch in &buf.changes {
                shift_marks(&mut self.marks, ch);
            }
        }
        // Beaucoup de modifications d'un coup (multi-curseur, remplacer tout) : un seul recalcul
        // global plutôt qu'un décalage par modification (qui serait quadratique).
        if buf.changes.len() > 64 {
            let first = buf.changes.iter().map(|c| c.line).min().unwrap_or(0);
            buf.changes.clear();
            if let Some(h) = &mut self.hl {
                h.invalidate_from(first);
            }
            self.dlen.clear();
            self.max_dlen = 0;
            self.wrap_cols = 0;
        }
        for ch in buf.changes.drain(..) {
            let old_end = (ch.line + ch.removed + 1).min(self.dlen.len());
            let removed_max = self.dlen[ch.line.min(old_end)..old_end].iter().any(|&w| w as usize == self.max_dlen);
            // Les modifications sont rejouées dans l'ordre ; les lignes touchées sont marquées
            // « à mesurer » et mesurées une fois toutes les modifications appliquées.
            let new: Vec<u32> = (ch.line..=ch.line + ch.inserted).map(|_| UNKNOWN).collect();
            self.dlen.splice(ch.line.min(self.dlen.len())..old_end, new);
            recompute_max |= removed_max;
            if let Some(h) = &mut self.hl {
                h.on_change(ch);
            }
            self.wrap_cols = 0;
        }
        let n = buf.rope.len_lines();
        self.dlen.resize(n, UNKNOWN);
        for (l, w) in self.dlen.iter_mut().enumerate() {
            if *w == UNKNOWN {
                *w = dwidth(buf.rope.line(l).chars()) as u32;
                self.max_dlen = self.max_dlen.max(*w as usize);
            }
        }
        if recompute_max {
            self.max_dlen = self.dlen.iter().copied().max().unwrap_or(0) as usize;
        }
    }

    fn total_rows(&self) -> usize {
        if self.wrap_cols == 0 { self.dlen.len() } else { self.wrap_prefix.last().copied().unwrap_or(0) }
    }

    fn line_rows(&self, l: usize) -> usize {
        if self.wrap_cols == 0 { 1 } else { (self.dlen[l] as usize).div_ceil(self.wrap_cols).max(1) }
    }

    /// Première rangée de la ligne `l`.
    fn row_of_line(&self, l: usize) -> usize {
        if self.wrap_cols == 0 { l } else { self.wrap_prefix[l] }
    }

    /// (ligne, index de sous-rangée) de la rangée `r`.
    fn line_of_row(&self, r: usize) -> (usize, usize) {
        if self.wrap_cols == 0 {
            return (r.min(self.dlen.len() - 1), 0);
        }
        let l = self.wrap_prefix.partition_point(|&p| p <= r).saturating_sub(1).min(self.dlen.len() - 1);
        (l, r - self.wrap_prefix[l])
    }

    fn rebuild_wrap(&mut self, cols: usize) {
        if self.wrap_cols == cols && self.wrap_prefix.len() == self.dlen.len() + 1 {
            return;
        }
        self.wrap_cols = cols;
        self.wrap_prefix.clear();
        self.wrap_prefix.reserve(self.dlen.len() + 1);
        let mut acc = 0;
        for &w in &self.dlen {
            self.wrap_prefix.push(acc);
            acc += (w as usize).div_ceil(cols).max(1);
        }
        self.wrap_prefix.push(acc);
    }

    /// Rangée et colonne (relative au début de la rangée) d'une position.
    fn row_col(&self, buf: &Buffer, p: usize) -> (usize, usize, usize) {
        let l = buf.line_of(p);
        let text = buf.line_text(l);
        let d = dcol_of(&text, p - buf.line_start(l));
        if self.wrap_cols == 0 {
            return (l, d, 0);
        }
        let sub = (d / self.wrap_cols).min(self.line_rows(l) - 1);
        (self.row_of_line(l) + sub, d - sub * self.wrap_cols, sub * self.wrap_cols)
    }

    /// Position (caractère) à la rangée `r`, colonne relative `col`.
    fn pos_at_row(&self, buf: &Buffer, r: usize, col: usize) -> usize {
        let (l, sub) = self.line_of_row(r);
        let text = buf.line_text(l);
        let mut d = sub * self.wrap_cols + col;
        if self.wrap_cols > 0 && sub + 1 < self.line_rows(l) {
            d = d.min((sub + 1) * self.wrap_cols - 1);
        }
        buf.line_start(l) + char_of_dcol(&text, d)
    }

    pub fn show(&mut self, ui: &mut egui::Ui, id: Id, buf: &mut Buffer, set: &Settings) {
        self.sync(buf);
        self.pairs = set.auto_close;
        let font = FontId::monospace(set.font_size);
        let (cw, row_h) = ui.fonts_mut(|f| (f.glyph_width(&font, ' '), f.row_height(&font)));
        let th = &set.theme.settings;
        let bg = th.background.map_or(ui.visuals().extreme_bg_color, c);
        let fg = th.foreground.map_or(ui.visuals().text_color(), c);
        let sel_bg = th.selection.map_or(ui.visuals().selection.bg_fill, c);
        let line_bg = th.line_highlight.map_or(Color32::from_white_alpha(8), c);
        let gutter_fg = th.gutter_foreground.map_or(ui.visuals().weak_text_color(), c);

        let full = ui.available_rect_before_wrap();
        ui.allocate_rect(full, Sense::hover());
        let digits = self.dlen.len().to_string().len().max(3);
        let gutter_w = if set.line_numbers { digits as f32 * cw + cw * 2.0 } else { cw };
        let bar = 12.0;
        let mut text_rect = Rect::from_min_max(pos2(full.left() + gutter_w, full.top()), pos2(full.right() - bar, full.bottom()));
        let show_hbar = !set.wrap && (self.max_dlen as f32 + 4.0) * cw > text_rect.width();
        if show_hbar {
            text_rect.max.y -= bar;
        }
        let cols = ((text_rect.width() - cw) / cw).floor().max(10.0) as usize;
        if set.wrap {
            self.rebuild_wrap(cols);
        } else {
            self.wrap_cols = 0;
            self.scroll_x = self.scroll_x.clamp(0.0, ((self.max_dlen as f32 + 4.0) * cw - text_rect.width()).max(0.0));
        }
        let visible = (text_rect.height() / row_h).floor().max(1.0) as usize;
        self.rows_visible = visible;
        let total = self.total_rows();
        let max_scroll = total.saturating_sub(visible) as f64;

        // ---- Interaction ----
        let resp = ui.interact(text_rect, id, Sense::click_and_drag());
        let focused = ui.memory(|m| m.has_focus(id));
        if focused {
            ui.memory_mut(|m| m.set_focus_lock_filter(id, EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false, ..Default::default() }));
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Text);
            let d = ui.input(|i| i.smooth_scroll_delta);
            if ui.input(|i| i.modifiers.shift) && !set.wrap {
                self.scroll_x -= d.y + d.x;
            } else {
                self.scroll_y -= d.y as f64 / row_h as f64;
                self.scroll_x -= d.x;
            }
        }
        let now = ui.input(|i| i.time);
        if focused {
            self.keys(ui, buf, visible);
        }
        self.sync(buf);
        let total = self.total_rows();
        let max_scroll = max_scroll.max(total.saturating_sub(visible) as f64);

        // Défilement automatique vers le curseur.
        if std::mem::take(&mut self.scroll_to_caret) {
            let (r, col, _) = self.row_col(buf, buf.sel.head);
            let r = r as f64;
            let v = visible as f64;
            if r < self.scroll_y - 1.0 || r > self.scroll_y + v {
                self.scroll_y = r - (v / 2.0).floor(); // saut lointain (recherche, aller à) : centré
            } else if r < self.scroll_y {
                self.scroll_y = r;
            } else if r > self.scroll_y + v - 1.0 {
                self.scroll_y = r - v + 1.0;
            }
            if !set.wrap {
                let x = col as f32 * cw;
                if x < self.scroll_x {
                    self.scroll_x = (x - 4.0 * cw).max(0.0);
                } else if x > self.scroll_x + text_rect.width() - 2.0 * cw {
                    self.scroll_x = x - text_rect.width() + 8.0 * cw;
                }
            }
        }
        self.scroll_y = self.scroll_y.clamp(0.0, max_scroll.max(0.0));
        if !set.wrap {
            self.scroll_x = self.scroll_x.clamp(0.0, ((self.max_dlen as f32 + 4.0) * cw - text_rect.width()).max(0.0));
        }

        // ---- Rangées visibles ----
        let first = self.scroll_y.floor() as usize;
        let y0 = text_rect.top() - (self.scroll_y.fract() as f32) * row_h;
        let rows = self.layout_rows(ui, buf, first, visible + 2, y0, row_h, cw, &font, fg, text_rect, set.wrap);
        if let Some(h) = &mut self.hl {
            h.tick(&buf.rope);
            if h.progress(buf.rope.len_lines()) < 1.0 {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            }
        }

        // ---- Souris ----
        let geo = Geo { first, y0, row_h, cw, total, text_rect, wrap: set.wrap };
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let (pressed, down) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down()));
        let gutter_rect = Rect::from_min_max(full.min, pos2(text_rect.left(), text_rect.bottom()));
        if let Some(p) = pointer.filter(|_| pressed) {
            // rect_contains_pointer tient compte des calques : un clic sur un menu ou une fenêtre
            // posée au-dessus de l'éditeur ne le traverse pas.
            let in_text = text_rect.contains(p) && ui.rect_contains_pointer(text_rect);
            let in_gutter = gutter_rect.contains(p) && ui.rect_contains_pointer(gutter_rect);
            if in_text || in_gutter {
                ui.memory_mut(|m| m.request_focus(id));
                self.blink = now;
                let (t, lp, n) = self.last_press;
                let n = if now - t < 0.4 && lp.distance(p) < 4.0 { n % 3 + 1 } else { 1 };
                self.last_press = (now, p, n);
                let pos = self.hit(buf, p, &rows, &geo);
                let (shift, alt, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt, i.modifiers.command));
                self.want_col = None;
                self.col = None;
                if alt && !in_gutter {
                    let c = self.hit_col(buf, p, &rows, &geo);
                    self.drag = Some(Drag::Column(c.0, c.1));
                    column_select(buf, c, c);
                } else if ctrl && n == 1 && !in_gutter {
                    // Ctrl+clic : ajoute un curseur.
                    let old = buf.sel;
                    buf.extra.push(old);
                    buf.sel = Sel::caret(pos);
                    buf.normalize_sels();
                    self.drag = Some(Drag::Char);
                } else if in_gutter {
                    buf.extra.clear();
                    let l = buf.line_of(pos);
                    self.drag = Some(Drag::Line(l));
                    buf.sel = Sel { anchor: buf.line_start(l), head: buf.line_start((l + 1).min(buf.rope.len_lines() - 1)).max(buf.line_end(l)) };
                } else if n == 2 {
                    buf.extra.clear();
                    let (a, b) = buf.word_at(pos);
                    self.drag = Some(Drag::Word(a, b));
                    buf.sel = Sel { anchor: a, head: b };
                } else if n == 3 {
                    buf.extra.clear();
                    let l = buf.line_of(pos);
                    self.drag = Some(Drag::Line(l));
                    buf.sel = Sel { anchor: buf.line_start(l), head: if l + 1 < buf.rope.len_lines() { buf.line_start(l + 1) } else { buf.len() } };
                } else {
                    buf.extra.clear();
                    self.drag = Some(Drag::Char);
                    buf.sel = if shift { Sel { anchor: buf.sel.anchor, head: pos } } else { Sel::caret(pos) };
                }
            }
        } else if let (true, Some(p), Some(mode)) = (down, pointer, self.drag) {
            // Glisser : étend la sélection, défile si on sort de la zone.
            if p.y < text_rect.top() {
                self.scroll_y = (self.scroll_y - 1.0).max(0.0);
            } else if p.y > text_rect.bottom() {
                self.scroll_y = (self.scroll_y + 1.0).min(max_scroll.max(0.0));
            }
            if !set.wrap && p.x > text_rect.right() {
                self.scroll_x += cw * 2.0;
            } else if !set.wrap && p.x < text_rect.left() && !gutter_rect.contains(p) {
                self.scroll_x = (self.scroll_x - cw * 2.0).max(0.0);
            }
            let pos = self.hit(buf, p, &rows, &geo);
            match mode {
                Drag::Char => buf.sel.head = pos,
                Drag::Column(l, c) => {
                    let h = self.hit_col(buf, p, &rows, &geo);
                    column_select(buf, (l, c), h);
                }
                Drag::Word(a, b) => {
                    let (wa, wb) = buf.word_at(pos);
                    buf.sel = if pos < a { Sel { anchor: b, head: wa } } else { Sel { anchor: a, head: wb.max(b) } };
                }
                Drag::Line(l0) => {
                    let l = buf.line_of(pos);
                    let end = |l: usize| if l + 1 < buf.rope.len_lines() { buf.line_start(l + 1) } else { buf.len() };
                    buf.sel = if l < l0 { Sel { anchor: end(l0), head: buf.line_start(l) } } else { Sel { anchor: buf.line_start(l0), head: end(l) } };
                }
            }
            ui.ctx().request_repaint();
        } else if !down {
            self.drag = None;
        }

        // ---- Peinture ----
        let painter = ui.painter_at(full);
        painter.rect_filled(full, 0.0, bg);
        let text_painter = ui.painter_at(text_rect);
        let (sa, sb) = buf.sel.range();
        let caret_line = buf.line_of(buf.sel.head);
        let sel_color = if focused { sel_bg } else { sel_bg.gamma_multiply(0.6) };
        // Sélections visibles : la principale + les curseurs supplémentaires de l'écran (recherche
        // dichotomique, `extra` est trié) : même 1 million de curseurs ne coûtent rien à l'affichage.
        let (vis_a, vis_b) = match (rows.first(), rows.last()) {
            (Some(f), Some(l)) => (buf.line_start(f.line), buf.line_end(l.line)),
            _ => (0, 0),
        };
        let lo = buf.extra.partition_point(|s| s.range().1 < vis_a);
        let hi = buf.extra.partition_point(|s| s.range().0 <= vis_b);
        let vis: Vec<(usize, usize)> = std::iter::once(buf.sel).chain(buf.extra[lo..hi.max(lo)].iter().copied()).map(Sel::range).collect();
        // Mot sélectionné : ses autres occurrences visibles sont surlignées (« smart highlighting »).
        let smart = (buf.extra.is_empty() && sb > sa && sb - sa <= 200)
            .then(|| buf.slice(sa, sb))
            .filter(|w| w.chars().all(|c| c.is_alphanumeric() || c == '_'));

        for rw in &rows {
            let ls = buf.line_start(rw.line);
            let n = rw.text.chars().count();
            let row_rect = Rect::from_min_size(pos2(text_rect.left(), rw.y), vec2(text_rect.width(), row_h));
            if rw.line == caret_line && sa == sb && buf.extra.is_empty() {
                text_painter.rect_filled(row_rect, 0.0, line_bg);
            }
            let x_of = |dcol: usize| rw.x + rw.galley.pos_from_cursor(CCursor::new(dcol.saturating_sub(rw.d0))).min.x;
            let row_end_d = rw.d0 + rw.cols;
            let paint_range = |a: usize, b: usize, color: Color32, extend: bool| {
                let line = &rw.text;
                let (da, db) = (dcol_of(line, a.saturating_sub(ls).min(n)), dcol_of(line, b.saturating_sub(ls).min(n)));
                let (da, db) = (da.max(rw.d0), db.min(row_end_d));
                if da > db || (da == db && !extend) {
                    return;
                }
                let mut r = Rect::from_min_max(pos2(x_of(da), rw.y), pos2(x_of(db), rw.y + row_h));
                if extend {
                    r.max.x += cw * 0.6;
                }
                text_painter.rect_filled(r, 0.0, color);
            };
            for &(sa, sb) in &vis {
                if sb > sa && sb >= ls && sa <= ls + n {
                    let ends_after = sb > ls + n && row_end_d >= dwidth(rw.text.chars());
                    paint_range(sa.max(ls), sb.min(ls + n), sel_color, ends_after);
                }
            }
            if let Some(w) = &smart {
                let wl = w.chars().count();
                let chars: Vec<char> = rw.text.chars().collect();
                let wc: Vec<char> = w.chars().collect();
                let is_w = |i: usize| chars.get(i).is_some_and(|c| c.is_alphanumeric() || *c == '_');
                let mut i = 0;
                while i + wl <= chars.len() {
                    if chars[i..i + wl] == wc[..] && (i == 0 || !is_w(i - 1)) && !is_w(i + wl) && ls + i != sa {
                        paint_range(ls + i, ls + i + wl, Color32::from_rgba_unmultiplied(80, 200, 120, 60), false);
                        i += wl;
                    } else {
                        i += 1;
                    }
                }
            }
            text_painter.galley(pos2(rw.x, rw.y), rw.galley.clone(), fg);
        }

        // Accolade/parenthèse correspondante.
        if sa == sb
            && buf.extra.is_empty()
            && let Some((p, q)) = matching_brace(buf, buf.sel.head)
        {
            for pos in [p, q] {
                let line = buf.line_of(pos);
                for rw in rows.iter().filter(|rw| rw.line == line) {
                    let d = dcol_of(&rw.text, pos - buf.line_start(line));
                    if d >= rw.d0 && d < rw.d0 + rw.cols {
                        let x = rw.x + rw.galley.pos_from_cursor(CCursor::new(d - rw.d0)).min.x;
                        let r = Rect::from_min_size(pos2(x, rw.y), vec2(cw, row_h));
                        text_painter.rect_stroke(r, 2.0, Stroke::new(1.0, Color32::from_rgb(120, 180, 255)), egui::StrokeKind::Inside);
                    }
                }
            }
        }

        // Curseurs clignotants (le premier est le principal : il porte l'IME).
        let mut caret_rect = None;
        let heads = std::iter::once(buf.sel.head).chain(buf.extra[lo..hi.max(lo)].iter().map(|s| s.head));
        for head in heads {
            let (cr, ccol, cd0) = self.row_col(buf, head);
            if let Some(rw) = rows.iter().find(|rw| rw.row == cr) {
                let x = rw.x + rw.galley.pos_from_cursor(CCursor::new(ccol + cd0 - rw.d0)).min.x;
                let r = Rect::from_min_size(pos2(x - 1.0, rw.y), vec2(2.0, row_h));
                caret_rect.get_or_insert(r);
                if focused && ((now - self.blink) % 1.06) < 0.53 {
                    text_painter.rect_filled(r, 0.0, fg);
                }
            }
        }
        if focused {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(530));
            if let Some(r) = caret_rect {
                ui.output_mut(|o| {
                    o.ime = Some(egui::output::IMEOutput { purpose: egui::IMEPurpose::Normal, rect: text_rect, cursor_rect: r, should_interrupt_composition: false });
                });
            }
        }

        // Gouttière (fixe, ne défile pas horizontalement).
        if set.line_numbers || !self.marks.is_empty() {
            painter.rect_filled(gutter_rect, 0.0, bg.gamma_multiply(0.92));
        }
        if !self.marks.is_empty() {
            let accent = ui.visuals().hyperlink_color;
            let rad = (row_h * 0.22).min(cw * 0.45);
            let mut last = usize::MAX;
            for rw in &rows {
                if rw.line != last && self.marks.binary_search(&rw.line).is_ok() {
                    painter.circle_filled(pos2(gutter_rect.left() + rad + 2.0, rw.y + row_h / 2.0), rad, accent);
                }
                last = rw.line;
            }
        }
        if set.line_numbers {
            let mut last = usize::MAX;
            for rw in &rows {
                if rw.line != last && rw.d0 == 0 {
                    let color = if rw.line == caret_line { fg } else { gutter_fg };
                    painter.text(pos2(gutter_rect.right() - cw, rw.y), egui::Align2::RIGHT_TOP, (rw.line + 1).to_string(), font.clone(), color);
                }
                last = rw.line;
            }
        }

        // Barres de défilement.
        let vtrack = Rect::from_min_max(pos2(full.right() - bar, full.top()), pos2(full.right(), text_rect.bottom()));
        if max_scroll > 0.0 {
            let th_h = (vtrack.height() * visible as f32 / total as f32).max(24.0);
            let t = (self.scroll_y / max_scroll) as f32;
            let thumb = Rect::from_min_size(pos2(vtrack.left() + 2.0, vtrack.top() + t * (vtrack.height() - th_h)), vec2(bar - 4.0, th_h));
            let r = ui.interact(vtrack, id.with("vbar"), Sense::click_and_drag());
            if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked()) {
                let t = ((p.y - vtrack.top() - th_h / 2.0) / (vtrack.height() - th_h)).clamp(0.0, 1.0);
                self.scroll_y = t as f64 * max_scroll;
            }
            painter.rect_filled(thumb, 4.0, ui.visuals().widgets.inactive.bg_fill.gamma_multiply(if r.hovered() || r.dragged() { 1.6 } else { 1.0 }));
        }
        if show_hbar {
            let htrack = Rect::from_min_max(pos2(text_rect.left(), text_rect.bottom()), pos2(text_rect.right(), full.bottom()));
            let content = (self.max_dlen as f32 + 4.0) * cw;
            let tw = (htrack.width() * text_rect.width() / content).max(24.0);
            let max_x = content - text_rect.width();
            let thumb = Rect::from_min_size(pos2(htrack.left() + self.scroll_x / max_x * (htrack.width() - tw), htrack.top() + 2.0), vec2(tw, bar - 4.0));
            let r = ui.interact(htrack, id.with("hbar"), Sense::click_and_drag());
            if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked()) {
                self.scroll_x = ((p.x - htrack.left() - tw / 2.0) / (htrack.width() - tw)).clamp(0.0, 1.0) * max_x;
            }
            painter.rect_filled(thumb, 4.0, ui.visuals().widgets.inactive.bg_fill);
        }
    }

    /// Position (caractère) sous le point `p`.
    fn hit(&self, buf: &Buffer, p: Pos2, rows: &[Row], g: &Geo) -> usize {
        let r = ((p.y - g.y0) / g.row_h).floor();
        let row = if r < 0.0 { g.first.saturating_sub((-r) as usize) } else { g.first + r as usize };
        let row = row.min(g.total.saturating_sub(1));
        if let Some(rw) = rows.iter().find(|rw| rw.row == row) {
            let idx = rw.galley.cursor_from_pos(vec2(p.x - rw.x, g.row_h * 0.5)).index.0;
            return buf.line_start(rw.line) + char_of_dcol(&rw.text, rw.d0 + idx);
        }
        let x = p.x - g.text_rect.left() + if g.wrap { 0.0 } else { self.scroll_x };
        self.pos_at_row(buf, row, (x / g.cw).max(0.0).round() as usize)
    }

    /// Ligne et colonne affichée sous la souris, même au-delà de la fin de la ligne.
    fn hit_col(&self, buf: &Buffer, p: Pos2, rows: &[Row], g: &Geo) -> (usize, usize) {
        let r = ((p.y - g.y0) / g.row_h).floor();
        let row = if r < 0.0 { g.first.saturating_sub((-r) as usize) } else { g.first + r as usize };
        let row = row.min(g.total.saturating_sub(1));
        match rows.iter().find(|rw| rw.row == row) {
            Some(rw) => (rw.line, rw.d0 + ((p.x - rw.x) / g.cw).max(0.0).round() as usize),
            None => {
                let pos = self.hit(buf, p, rows, g);
                let l = buf.line_of(pos);
                (l, dcol_of(&buf.line_text(l), pos - buf.line_start(l)))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_rows(
        &mut self, ui: &egui::Ui, buf: &Buffer, first: usize, count: usize, y0: f32, row_h: f32, cw: f32, font: &FontId, fg: Color32,
        text_rect: Rect, wrap: bool,
    ) -> Vec<Row> {
        let total = self.total_rows();
        let mut rows = vec![];
        let mut r = first;
        while r < total && r < first + count {
            let (line, sub) = self.line_of_row(r);
            let text = Arc::new(buf.line_text(line));
            let n_chars = text.chars().count();
            let spans = if n_chars > HUGE_LINE { None } else { self.hl.as_mut().and_then(|h| h.spans(&buf.rope, line)) };
            let nrows = self.line_rows(line);
            for s in sub..nrows {
                if r >= first + count {
                    break;
                }
                let (d0, d1) = if wrap {
                    (s * self.wrap_cols, (s + 1) * self.wrap_cols)
                } else if n_chars > HUGE_LINE {
                    // Ligne géante : on ne met en page que la fenêtre visible.
                    let a = (self.scroll_x / cw) as usize;
                    (a.saturating_sub(8), a + (text_rect.width() / cw) as usize + 8)
                } else {
                    (0, usize::MAX)
                };
                let job = segment_job(&text, spans.as_deref().map(|v| v.as_slice()), d0, d1, font, fg);
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                let x = if wrap { text_rect.left() + cw * 0.3 } else { text_rect.left() + cw * 0.3 - self.scroll_x + d0 as f32 * cw };
                let y = y0 + (r - first) as f32 * row_h;
                let cols = galley.job.text.chars().count();
                rows.push(Row { row: r, cols, line, d0, x, y, galley, text: text.clone() });
                r += 1;
            }
        }
        rows
    }

    /// Clavier : navigation et édition.
    fn keys(&mut self, ui: &egui::Ui, buf: &mut Buffer, page: usize) {
        let events = ui.input(|i| i.events.clone());
        let mut edited = false;
        let mut moved = false;
        let pairs = self.pairs;
        for ev in events {
            match ev {
                Event::Text(t) if !t.is_empty() && t != "\n" && t != "\r" && t != "\t" => {
                    buf.each_sel(|b, _| b.type_text(&t, pairs));
                    edited = true;
                }
                Event::Ime(egui::ImeEvent::Commit(t)) if !t.is_empty() && t != "\n" && t != "\r" => {
                    buf.each_sel(|b, _| b.insert(&t));
                    edited = true;
                }
                Event::Paste(t) => {
                    let t = crate::doc::normalize_eol(t);
                    // Autant de lignes que de curseurs : une ligne par curseur (comme Sublime/VS Code).
                    let parts: Vec<&str> = t.strip_suffix('\n').unwrap_or(&t).split('\n').collect();
                    if !buf.extra.is_empty() && parts.len() == buf.extra.len() + 1 {
                        buf.each_sel(|b, i| b.insert(parts[i]));
                    } else {
                        buf.each_sel(|b, _| b.insert(&t));
                    }
                    edited = true;
                }
                Event::Copy => {
                    let t = buf.copy_text();
                    if !t.is_empty() {
                        ui.ctx().copy_text(t);
                    }
                }
                Event::Cut => {
                    let t = buf.copy_text();
                    if !t.is_empty() {
                        ui.ctx().copy_text(t);
                        buf.each_sel(|b, _| b.insert(""));
                        edited = true;
                    }
                }
                Event::Key { key, pressed: true, modifiers: m, .. }
                    if m.alt && m.shift && matches!(key, Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight) =>
                {
                    // Sélection en colonne au clavier.
                    let (anchor, mut h) = self.col.unwrap_or_else(|| {
                        let l = buf.line_of(buf.sel.head);
                        let c = dcol_of(&buf.line_text(l), buf.sel.head - buf.line_start(l));
                        ((l, c), (l, c))
                    });
                    match key {
                        Key::ArrowUp => h.0 = h.0.saturating_sub(1),
                        Key::ArrowDown => h.0 = (h.0 + 1).min(buf.rope.len_lines() - 1),
                        Key::ArrowLeft => h.1 = h.1.saturating_sub(1),
                        _ => h.1 += 1,
                    }
                    column_select(buf, anchor, h);
                    self.col = Some((anchor, h));
                    moved = true;
                }
                // Les touches de modification seules (Alt, Maj…) ne sont pas des commandes.
                Event::Key {
                    key: Key::ShiftLeft | Key::ShiftRight | Key::ControlLeft | Key::ControlRight | Key::AltLeft | Key::AltRight | Key::SuperLeft | Key::SuperRight,
                    ..
                } => {}
                Event::Key { key, pressed: true, modifiers: m, .. } => {
                    self.col = None;
                    let global = m.command && matches!(key, Key::A | Key::Z | Key::Y | Key::ArrowUp | Key::ArrowDown);
                    // Page préc./suiv. : un seul curseur (sinon la vue défilerait une fois par curseur).
                    if matches!(key, Key::PageUp | Key::PageDown) {
                        buf.extra.clear();
                    }
                    let (e, mv) = if global || buf.extra.is_empty() {
                        self.key(buf, key, m, page)
                    } else {
                        let mut r = (false, false);
                        buf.each_sel(|b, _| {
                            self.want_col = None;
                            let x = self.key(b, key, m, page);
                            r = (r.0 | x.0, r.1 | x.1);
                        });
                        r
                    };
                    edited |= e;
                    moved |= mv;
                }
                _ => {}
            }
        }
        if edited || moved {
            self.blink = ui.input(|i| i.time);
            self.scroll_to_caret = true;
        }
        if edited {
            self.want_col = None;
        }
    }

    fn key(&mut self, buf: &mut Buffer, key: Key, m: Modifiers, page: usize) -> (bool, bool) {
        let ctrl = m.command;
        let shift = m.shift;
        let set_head = |buf: &mut Buffer, p: usize| {
            if shift {
                buf.sel.head = p;
            } else {
                buf.sel = Sel::caret(p);
            }
        };
        let (a, b) = buf.sel.range();
        let head = buf.sel.head;
        match key {
            Key::ArrowLeft | Key::ArrowRight => {
                let left = key == Key::ArrowLeft;
                let p = if !shift && a != b && !ctrl {
                    if left { a } else { b }
                } else if ctrl {
                    if left { buf.word_left(head) } else { buf.word_right(head) }
                } else if left {
                    head.saturating_sub(1)
                } else {
                    (head + 1).min(buf.len())
                };
                set_head(buf, p);
                self.want_col = None;
            }
            Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown if !ctrl => {
                let (r, col, _) = self.row_col(buf, head);
                let want = *self.want_col.get_or_insert(col);
                let n = if matches!(key, Key::PageUp | Key::PageDown) { page.saturating_sub(1).max(1) } else { 1 };
                let up = matches!(key, Key::ArrowUp | Key::PageUp);
                let p = if up && r == 0 {
                    0
                } else if !up && r + 1 >= self.total_rows() {
                    buf.len()
                } else {
                    let nr = if up { r.saturating_sub(n) } else { (r + n).min(self.total_rows() - 1) };
                    if n > 1 {
                        self.scroll_y = (self.scroll_y + nr as f64 - r as f64).max(0.0);
                    }
                    self.pos_at_row(buf, nr, want)
                };
                set_head(buf, p);
            }
            Key::ArrowUp | Key::ArrowDown => {
                // Ctrl+haut/bas : fait défiler sans bouger le curseur (comme Notepad++).
                self.scroll_y = (self.scroll_y + if key == Key::ArrowUp { -1.0 } else { 1.0 }).max(0.0);
                return (false, false);
            }
            Key::Home => {
                let p = if ctrl {
                    0
                } else {
                    // « Début intelligent » : premier caractère non blanc, puis colonne 0.
                    let l = buf.line_of(head);
                    let ls = buf.line_start(l);
                    let indent = buf.line_text(l).chars().take_while(|c| c.is_whitespace()).count();
                    if head == ls + indent { ls } else { ls + indent }
                };
                set_head(buf, p);
                self.want_col = None;
            }
            Key::End => {
                let p = if ctrl { buf.len() } else { buf.line_end(buf.line_of(head)) };
                set_head(buf, p);
                self.want_col = None;
            }
            Key::A if ctrl => {
                buf.extra.clear();
                buf.sel = Sel { anchor: 0, head: buf.len() };
            }
            Key::Z if ctrl && shift => {
                buf.redo();
                return (true, true);
            }
            Key::Z if ctrl => {
                buf.undo();
                return (true, true);
            }
            Key::Y if ctrl => {
                buf.redo();
                return (true, true);
            }
            Key::Backspace => {
                if ctrl || !self.pairs || !buf.backspace_pair() {
                    buf.backspace(ctrl);
                }
                return (true, true);
            }
            Key::Delete => {
                buf.delete(ctrl);
                return (true, true);
            }
            Key::Enter => {
                // Indentation automatique : reprend celle de la ligne courante.
                let l = buf.line_of(a);
                let indent: String = buf.line_text(l).chars().take_while(|c| *c == ' ' || *c == '\t').collect();
                let indent: String = indent.chars().take(a - buf.line_start(l)).collect();
                let prev = a.checked_sub(1).and_then(|i| buf.rope.get_char(i));
                let next = buf.rope.get_char(b);
                if matches!(prev, Some('{' | '[' | '(')) {
                    // Après une ouvrante : un niveau de plus ; entre `{}` la fermante descend d'une ligne.
                    let unit = if indent.contains(' ') { "    " } else { "\t" };
                    let inner = format!("\n{indent}{unit}");
                    let pair = matches!((prev, next), (Some('{'), Some('}')) | (Some('['), Some(']')) | (Some('('), Some(')')));
                    let text = if pair { format!("{inner}\n{indent}") } else { inner.clone() };
                    let caret = a + inner.chars().count();
                    buf.replace(a, b, &text, Sel::caret(caret));
                } else {
                    buf.insert(&format!("\n{indent}"));
                }
                return (true, true);
            }
            Key::Tab if shift => {
                buf.lines_op(|s, sel| crate::ops::indent_lines(s, sel, true));
                return (true, true);
            }
            Key::Tab if !ctrl => {
                if buf.line_of(a) != buf.line_of(b) {
                    buf.lines_op(|s, sel| crate::ops::indent_lines(s, sel, false));
                } else {
                    buf.insert("\t");
                }
                return (true, true);
            }
            _ => return (false, false),
        }
        (false, true)
    }
}

/// Construit la mise en page d'un morceau `[d0, d1)` (colonnes) d'une ligne, tabulations développées.
fn segment_job(text: &str, spans: Option<&[Span]>, d0: usize, d1: usize, font: &FontId, fg: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut out = String::new();
    let mut fmt_runs: Vec<(usize, Color32, bool)> = vec![]; // (octets, couleur, italique)
    let mut span_iter = spans.unwrap_or(&[]).iter();
    let mut cur: Option<Span> = span_iter.next().copied();
    let mut left = cur.map_or(u32::MAX, |s| s.chars);
    let mut w = 0;
    for ch in text.chars() {
        if w >= d1 {
            break;
        }
        let (color, italic) = cur.map_or((fg, false), |s| (s.color, s.italic));
        let nw = if ch == '\t' { (w / TAB + 1) * TAB } else { w + 1 };
        let before = out.len();
        if ch == '\t' {
            for col in w..nw {
                if col >= d0 && col < d1 {
                    out.push(' ');
                }
            }
        } else if w >= d0 {
            out.push(ch);
        }
        let added = out.len() - before;
        if added > 0 {
            match fmt_runs.last_mut() {
                Some(r) if r.1 == color && r.2 == italic => r.0 += added,
                _ => fmt_runs.push((added, color, italic)),
            }
        }
        w = nw;
        left = left.saturating_sub(1);
        while left == 0 {
            cur = span_iter.next().copied();
            left = cur.map_or(u32::MAX, |s| s.chars);
        }
    }
    let mut pos = 0;
    for (len, color, italics) in fmt_runs {
        job.sections.push(LayoutSection::new(
            egui::text::ByteIndex(pos)..egui::text::ByteIndex(pos + len),
            TextFormat { font_id: font.clone(), color, italics, ..Default::default() },
        ));
        pos += len;
    }
    job.text = out.into();
    job.wrap.max_width = f32::INFINITY;
    job
}

/// Paire d'accolades autour du curseur ((), [], {}), recherche bornée pour rester instantanée.
fn matching_brace(buf: &Buffer, p: usize) -> Option<(usize, usize)> {
    const LIMIT: usize = 200_000;
    let at = |i: usize| (i < buf.len()).then(|| buf.rope.char(i));
    let pos = [p, p.wrapping_sub(1)].into_iter().find(|&i| at(i).is_some_and(|c| "()[]{}".contains(c)))?;
    let c = at(pos)?;
    let (open, close, fwd) = match c {
        '(' => ('(', ')', true),
        '[' => ('[', ']', true),
        '{' => ('{', '}', true),
        ')' => ('(', ')', false),
        ']' => ('[', ']', false),
        _ => ('{', '}', false),
    };
    let mut depth = 0i32;
    if fwd {
        for (k, ch) in buf.rope.chars_at(pos).take(LIMIT).enumerate() {
            depth += i32::from(ch == open) - i32::from(ch == close);
            if depth == 0 {
                return Some((pos, pos + k));
            }
        }
    } else {
        let mut it = buf.rope.chars_at(pos + 1);
        for k in 0..LIMIT.min(pos + 1) {
            let ch = it.prev()?;
            depth += i32::from(ch == close) - i32::from(ch == open);
            if depth == 0 {
                return Some((pos - k, pos));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns() {
        assert_eq!(dwidth("a\tb".chars()), 5);
        assert_eq!(dcol_of("a\tb", 2), 4);
        assert_eq!(char_of_dcol("a\tb", 4), 2);
        assert_eq!(char_of_dcol("a\tb", 2), 1);
        assert_eq!(char_of_dcol("a\tb", 3), 2);
        assert_eq!(char_of_dcol("ab", 9), 2);
    }

    #[test]
    fn segment() {
        let f = FontId::monospace(12.0);
        let j = segment_job("a\tbc", None, 2, 5, &f, Color32::WHITE);
        assert_eq!(j.text.as_str(), "  b");
        let spans = [Span { chars: 1, color: Color32::RED, italic: false }, Span { chars: 3, color: Color32::BLUE, italic: false }];
        let j = segment_job("ab\tc", Some(&spans), 0, 99, &f, Color32::WHITE);
        assert_eq!(j.text.as_str(), "ab  c");
        assert_eq!(j.sections.len(), 2);
        assert_eq!(j.sections[1].format.color, Color32::BLUE);
    }

    #[test]
    fn braces() {
        let b = Buffer::new("f(a[1]) {x}");
        assert_eq!(matching_brace(&b, 1), Some((1, 6)));
        assert_eq!(matching_brace(&b, 7), Some((1, 6)));
        assert_eq!(matching_brace(&b, 11), Some((8, 10)));
    }
}

#[cfg(test)]
mod measure {
    use super::*;

    #[test]
    fn marks_follow_edits() {
        let mut buf = Buffer::new("a\nb\nc\nd\ne");
        let mut v = View::new(&buf);
        v.marks = vec![1, 3, 4];
        buf.replace(0, 0, "x\ny\n", Sel::caret(0)); // 2 lignes insérées en tête
        v.sync(&mut buf);
        assert_eq!(v.marks, vec![3, 5, 6]);
        let (a, b) = (buf.line_start(3), buf.line_start(5)); // supprime les lignes 3 et 4
        buf.replace(a, b, "", Sel::caret(a));
        v.sync(&mut buf);
        assert_eq!(v.marks, vec![3, 4]);
    }

    #[test]
    fn measure_all_matches_dwidth() {
        let text = "a\tb\né\u{2028}x\x0C\n\n\tz\r\n日本";
        let rope = ropey::Rope::from_str(text);
        let slow: Vec<u32> = rope.lines().map(|l| dwidth(l.chars()) as u32).collect();
        assert_eq!(measure_all(&rope), slow);
        assert_eq!(rope.len_lines(), 5); // seuls les \n coupent les lignes
    }
}

#[cfg(test)]
mod input {
    use super::*;

    /// Rejoue de vrais événements egui (Alt et Maj arrivent aussi comme touches) sans fenêtre.
    #[test]
    fn alt_shift_arrows_make_a_column() {
        let ctx = egui::Context::default();
        let mut buf = Buffer::new("aa\nbb\ncc\ndd");
        let mut view = View::new(&buf);
        let th = syntect::highlighting::Theme::default();
        let id = Id::unique("input_test");
        let m = Modifiers { alt: true, shift: true, ..Default::default() };
        let key = |k: Key, pressed: bool| Event::Key { key: k, physical_key: None, pressed, repeat: false, modifiers: m };
        let run = |events: Vec<Event>, buf: &mut Buffer, view: &mut View| {
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| {
                ui.memory_mut(|mm| mm.request_focus(id));
                let set = Settings { font_size: 14.0, wrap: false, line_numbers: true, theme: &th, auto_close: true };
                view.show(ui, id, buf, &set);
            });
        };
        run(vec![], &mut buf, &mut view);
        for _ in 0..3 {
            let ev = vec![key(Key::AltLeft, true), key(Key::ShiftLeft, true), key(Key::ArrowDown, true), key(Key::ArrowDown, false), key(Key::ShiftLeft, false), key(Key::AltLeft, false)];
            run(ev, &mut buf, &mut view);
        }
        assert_eq!(buf.extra.len() + 1, 4);
        run(vec![Event::Text("x".into())], &mut buf, &mut view);
        assert_eq!(buf.text(), "xaa\nxbb\nxcc\nxdd");
    }
}

#[cfg(test)]
mod perf {
    use super::*;

    /// `cargo test --release perf -- --ignored --nocapture` : temps d'une image et d'une frappe sur ~50 Mo.
    #[test]
    #[ignore]
    fn frame_time_on_50mb() {
        let text: String = (0..775_000).map(|i| format!("    let v{i} = compute(\"item {i}\", {}); // ligne {i}\n", i * 7 % 99991)).collect();
        let mut buf = Buffer::new(&text);
        let t = std::time::Instant::now();
        let mut view = View::new(&buf);
        println!("View::new: {:?} ({} Mo, {} lignes)", t.elapsed(), text.len() >> 20, buf.rope.len_lines());
        let ps = Arc::new(two_face::syntax::extra_newlines());
        let th = Arc::new(syntect::highlighting::ThemeSet::load_defaults().themes["base16-ocean.dark"].clone());
        view.hl = Some(Hl::new(ps, th.clone(), "Rust"));
        let ctx = egui::Context::default();
        let frame = |buf: &mut Buffer, view: &mut View, wrap: bool| {
            let t = std::time::Instant::now();
            let _ = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 900.0))), ..Default::default() }, |ui| {
                let set = Settings { font_size: 14.0, wrap, line_numbers: true, theme: &th, auto_close: true };
                view.show(ui, Id::unique("e"), buf, &set);
            });
            t.elapsed()
        };
        println!("1re image: {:?}", frame(&mut buf, &mut view, false));
        println!("image suivante: {:?}", frame(&mut buf, &mut view, false));
        buf.sel = Sel::caret(buf.line_start(400_000));
        view.scroll_to_caret = true;
        println!("saut ligne 400000: {:?}", frame(&mut buf, &mut view, false));
        let mut worst = std::time::Duration::ZERO;
        for c in "hello".chars() {
            let t = std::time::Instant::now();
            buf.insert(&c.to_string());
            let f = frame(&mut buf, &mut view, false);
            worst = worst.max(t.elapsed());
            let _ = f;
        }
        println!("frappe (pire des 5): {worst:?}");
        println!("1re image en retour à la ligne: {:?}", frame(&mut buf, &mut view, true));
        let t = std::time::Instant::now();
        buf.insert("x");
        frame(&mut buf, &mut view, true);
        println!("frappe en retour à la ligne: {:?}", t.elapsed());
        // Multi-curseur : un curseur au début de chaque ligne, puis une frappe.
        let n = buf.rope.len_lines() - 1;
        buf.sel = Sel::caret(0);
        buf.extra = (1..n).map(|l| Sel::caret(buf.line_start(l))).collect();
        let t = std::time::Instant::now();
        buf.each_sel(|b, _| b.type_text("x", false));
        println!("frappe avec {n} curseurs: {:?}", t.elapsed());
        println!("image suivante: {:?}", frame(&mut buf, &mut view, false));
    }
}
