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

/// Plis après une modification : décalés si elle est avant, supprimés si elle touche le bloc
/// (sauf une frappe sur la ligne d'en-tête).
fn shift_folds(folds: &mut Vec<(usize, usize)>, ch: &crate::buffer::Change) {
    folds.retain_mut(|(s, e)| {
        if *s > ch.line + ch.removed {
            *s = *s + ch.inserted - ch.removed;
            *e = *e + ch.inserted - ch.removed;
            true
        } else {
            ch.line > *e || (ch.line == *s && ch.removed == 0 && ch.inserted == 0)
        }
    });
}

/// Indentation affichée de la ligne, ou None si elle est vide (espaces seulement).
fn indent_of(rope: &ropey::Rope, l: usize) -> Option<usize> {
    let mut w = 0;
    for ch in rope.line(l).chars() {
        match ch {
            ' ' => w += 1,
            '\t' => w = (w / TAB + 1) * TAB,
            '\n' | '\r' => return None,
            _ => return Some(w),
        }
    }
    None
}

/// Dernière ligne du bloc qui commence à `l` : les lignes suivantes plus indentées (les lignes
/// vides au milieu comptent, celles de la fin non). None si la ligne n'ouvre pas de bloc.
pub fn block_end(rope: &ropey::Rope, l: usize) -> Option<usize> {
    fold_end(rope, l)
}

fn fold_end(rope: &ropey::Rope, l: usize) -> Option<usize> {
    let base = indent_of(rope, l)?;
    let mut end = None;
    for j in l + 1..rope.len_lines() {
        match indent_of(rope, j) {
            None => {}
            Some(i) if i > base => end = Some(j),
            Some(_) => break,
        }
    }
    end
}

/// Version rapide pour la gouttière : la prochaine ligne non vide est-elle plus indentée ?
fn foldable(rope: &ropey::Rope, l: usize) -> bool {
    let Some(base) = indent_of(rope, l) else { return false };
    (l + 1..rope.len_lines().min(l + 200)).find_map(|j| indent_of(rope, j)).is_some_and(|i| i > base)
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
    /// Blocs pliés : (ligne d'en-tête, dernière ligne masquée), triés et disjoints.
    folds: Vec<(usize, usize)>,
    /// `wrap_prefix` à jour (retour à la ligne ou pliage actifs).
    prefix_ok: bool,
    /// Position à l'écran du curseur principal à la dernière image (s'il est visible).
    pub caret_rect: Option<Rect>,
    /// Comparaison : blocs de lignes `[a, b)` colorés, triés. Un bloc vide (a == b) marque
    /// l'endroit où l'autre document a des lignes en plus.
    pub diff: Vec<(usize, usize, Color32)>,
    /// Fautes d'orthographe : plages de caractères, triées, soulignées d'une vague rouge.
    pub spell: Vec<(usize, usize)>,
    /// Longueur du texte quand `spell` a été calculé : pour décaler les fautes pendant la frappe.
    pub spell_len: usize,
    /// Lignes affichées à la dernière image (première, dernière).
    pub visible: (usize, usize),
    /// Comparaison : rangées vides (sans numéro ni texte) avant la ligne 0 puis après certaines
    /// lignes, pour garder face à face les lignes qui se correspondent dans les deux vues.
    pad: (usize, Vec<(usize, usize)>),
    /// Historique des modifications par ligne (comme Notepad++) : 0 intacte, 1 modifiée et pas
    /// encore enregistrée, 2 modifiée puis enregistrée. Vide tant que rien n'a changé.
    changed: Vec<u8>,
}

pub struct Settings<'a> {
    pub font_size: f32,
    pub wrap: bool,
    pub line_numbers: bool,
    pub theme: &'a Theme,
    /// Fermeture automatique des parenthèses et guillemets.
    pub auto_close: bool,
    pub indent_guides: bool,
    /// Espaces et tabulations visibles (points et flèches).
    pub show_ws: bool,
    pub minimap: bool,
    /// `- [ ]` dessinées en vraies cases (Markdown, texte brut).
    pub checkboxes: bool,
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
            caret_rect: None,
            diff: vec![],
            spell: vec![],
            spell_len: 0,
            visible: (0, 0),
            pad: (0, vec![]),
            changed: vec![],
            folds: vec![],
            prefix_ok: false,
        }
    }

    /// Intègre les modifications du buffer (largeurs de lignes, coloration).
    fn sync(&mut self, buf: &mut Buffer) {
        if buf.changes.is_empty() {
            return;
        }
        let mut recompute_max = false;
        self.changed.resize(self.dlen.len(), 0);
        if buf.changes.len() <= 64 {
            for ch in &buf.changes {
                let end = (ch.line + ch.removed + 1).min(self.changed.len());
                self.changed.splice(ch.line.min(end)..end, std::iter::repeat_n(1, ch.inserted + 1));
            }
        } else {
            // ponytail: beaucoup de modifications d'un coup (remplacer tout) : lignes marquées sans
            // décalage, approximatif si les modifications changent le nombre de lignes.
            let n = buf.rope.len_lines();
            self.changed.resize(n, 0);
            for ch in &buf.changes {
                for l in ch.line..(ch.line + ch.inserted + 1).min(n) {
                    self.changed[l] = 1;
                }
            }
        }
        // Rechargé depuis le disque, ou annulé jusqu'à l'état enregistré : rien n'est en attente.
        if !buf.dirty() {
            self.mark_saved();
        }
        if !self.marks.is_empty() {
            for ch in &buf.changes {
                shift_marks(&mut self.marks, ch);
            }
        }
        for ch in &buf.changes {
            shift_folds(&mut self.folds, ch);
        }
        // Fautes d'orthographe : celles des lignes modifiées tombent, les suivantes se décalent,
        // en attendant la vérification suivante (après une pause dans la frappe).
        if !self.spell.is_empty() && !buf.changes.is_empty() {
            let n = buf.rope.len_lines();
            match buf.changes.as_slice() {
                [ch] if ch.line < n => {
                    let delta = buf.len() as isize - self.spell_len as isize;
                    let a0 = buf.line_start(ch.line);
                    let new_end = buf.line_end((ch.line + ch.inserted).min(n - 1)) as isize;
                    let old_end = new_end - delta;
                    self.spell.retain_mut(|r| {
                        if r.1 <= a0 {
                            true
                        } else if r.0 as isize >= old_end {
                            *r = ((r.0 as isize + delta) as usize, (r.1 as isize + delta) as usize);
                            true
                        } else {
                            false
                        }
                    });
                }
                _ => self.spell.clear(),
            }
            self.spell_len = buf.len();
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
            self.prefix_ok = false;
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
            self.prefix_ok = false;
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
        self.ensure_rows(self.wrap_cols);
    }

/// Table des rangées nécessaire : retour à la ligne (plusieurs rangées par ligne) ou pliage
    /// (0 rangée pour une ligne masquée). Sinon, ligne = rangée.
    fn mapped(&self) -> bool {
        self.wrap_cols > 0 || !self.folds.is_empty() || self.pad.0 > 0 || !self.pad.1.is_empty()
    }

    fn total_rows(&self) -> usize {
        if self.mapped() { self.wrap_prefix.last().copied().unwrap_or(0) } else { self.dlen.len() }
    }

    /// Nombre de rangées de la ligne `l` (0 si elle est masquée par un pli).
    fn line_rows(&self, l: usize) -> usize {
        if self.mapped() { self.wrap_prefix[l + 1] - self.wrap_prefix[l] } else { 1 }
    }

    /// Première rangée de la ligne `l`.
    /// Première ligne visible : sert à faire défiler deux vues ensemble (comparaison).
    pub fn top_line(&self) -> usize {
        self.line_of_row(self.scroll_y.max(0.0) as usize).0
    }

    /// Position du défilement, de 0 (haut) à 1 (bas) : l'aperçu Markdown suit l'éditeur.
    pub fn scroll_frac(&self) -> f32 {
        let max = self.total_rows().saturating_sub(self.rows_visible);
        if max == 0 { 0.0 } else { (self.scroll_y / max as f64).clamp(0.0, 1.0) as f32 }
    }

    pub fn set_top_line(&mut self, l: usize) {
        if !self.mapped() || self.prefix_ok {
            // Même limite que l'affichage, pour que `top_line` rende ensuite cette ligne.
            let max = self.total_rows().saturating_sub(self.rows_visible);
            self.scroll_y = self.row_of_line(l.min(self.dlen.len() - 1)).min(max) as f64;
        }
    }

    fn row_of_line(&self, l: usize) -> usize {
        if self.mapped() { self.wrap_prefix[l] } else { l }
    }

    /// (ligne, index de sous-rangée) de la rangée `r`. Jamais une ligne masquée : elles n'ont
    /// aucune rangée, donc la même valeur de préfixe que la ligne visible qui suit.
    fn line_of_row(&self, r: usize) -> (usize, usize) {
        if !self.mapped() {
            return (r.min(self.dlen.len() - 1), 0);
        }
        if r < self.wrap_prefix[0] {
            return (0, 0);
        }
        let l = self.wrap_prefix.partition_point(|&p| p <= r).saturating_sub(1).min(self.dlen.len() - 1);
        (l, r - self.wrap_prefix[l])
    }

    /// Met la table des rangées à jour pour une largeur de retour à la ligne (0 = sans).
    fn ensure_rows(&mut self, cols: usize) {
        if self.wrap_cols != cols {
            self.wrap_cols = cols;
            self.prefix_ok = false;
        }
        if !self.mapped() || (self.prefix_ok && self.wrap_prefix.len() == self.dlen.len() + 1) {
            return;
        }
        self.wrap_prefix.clear();
        self.wrap_prefix.reserve(self.dlen.len() + 1);
        let (mut acc, mut f, mut p) = (self.pad.0, 0, 0);
        for (l, &w) in self.dlen.iter().enumerate() {
            self.wrap_prefix.push(acc);
            while f < self.folds.len() && self.folds[f].1 < l {
                f += 1;
            }
            let hidden = f < self.folds.len() && self.folds[f].0 < l;
            if !hidden {
                acc += if cols == 0 { 1 } else { (w as usize).div_ceil(cols).max(1) };
            }
            while p < self.pad.1.len() && self.pad.1[p].0 < l {
                p += 1;
            }
            if p < self.pad.1.len() && self.pad.1[p].0 == l {
                acc += self.pad.1[p].1;
            }
        }
        self.wrap_prefix.push(acc);
        self.prefix_ok = true;
    }

    /// Après un enregistrement : les lignes modifiées passent de « pas enregistrée » à « enregistrée ».
    pub fn mark_saved(&mut self) {
        for c in &mut self.changed {
            if *c == 1 {
                *c = 2;
            }
        }
    }

    /// Rangées vides de la comparaison : `top` avant la ligne 0, puis (ligne, nombre) après des lignes.
    pub fn set_pad(&mut self, top: usize, after: Vec<(usize, usize)>) {
        if self.pad != (top, after.clone()) {
            self.pad = (top, after);
            self.prefix_ok = false;
            self.ensure_rows(self.wrap_cols);
        }
    }

    /// Rangées de texte de la ligne `l`, sans les rangées vides de la comparaison.
    fn text_rows(&self, l: usize) -> usize {
        if self.wrap_cols == 0 { 1 } else { (self.dlen[l] as usize).div_ceil(self.wrap_cols).max(1) }
    }

    /// Rangée vide (comparaison) ?
    fn is_pad_row(&self, r: usize) -> bool {
        if !self.mapped() {
            return false;
        }
        if r < self.wrap_prefix[0] {
            return true;
        }
        let (l, sub) = self.line_of_row(r);
        self.line_rows(l) > 0 && sub >= self.text_rows(l)
    }

    /// Rangée de texte la plus proche de `r` dans le sens du déplacement.
    fn skip_pad(&self, r: usize, up: bool) -> usize {
        if !self.is_pad_row(r) {
            return r;
        }
        if r < self.wrap_prefix[0] {
            return self.wrap_prefix[0];
        }
        let (l, _) = self.line_of_row(r);
        if up || l + 1 >= self.dlen.len() { self.wrap_prefix[l] + self.text_rows(l) - 1 } else { self.wrap_prefix[l + 1] }
    }

    fn set_folds(&mut self, folds: Vec<(usize, usize)>) {
        self.folds = folds;
        self.prefix_ok = false;
        self.ensure_rows(self.wrap_cols);
    }

    fn fold_containing(&self, l: usize) -> Option<usize> {
        let i = self.folds.partition_point(|f| f.0 < l).checked_sub(1)?;
        (l <= self.folds[i].1).then_some(i)
    }

    pub fn is_folded(&self, header: usize) -> bool {
        self.folds.binary_search_by_key(&header, |f| f.0).is_ok()
    }

    /// Plie le bloc (`h`, `e`) ; les plis qu'il contient sont absorbés.
    fn add_fold(&mut self, buf: &mut Buffer, h: usize, e: usize) {
        let mut v: Vec<_> = self.folds.iter().copied().filter(|&(s, _)| s < h || s > e).collect();
        let i = v.partition_point(|f| f.0 < h);
        v.insert(i, (h, e));
        self.set_folds(v);
        // Le curseur ne doit pas rester dans une ligne masquée.
        if buf.line_of(buf.sel.head) > h && buf.line_of(buf.sel.head) <= e {
            buf.extra.clear();
            buf.sel = Sel::caret(buf.line_end(h));
        }
    }

    /// Plie le bloc qui contient la ligne `l` (ou qui commence à `l`).
    pub fn fold_at(&mut self, buf: &mut Buffer, l: usize) {
        let mut h = l;
        loop {
            if let Some(e) = fold_end(&buf.rope, h).filter(|&e| e >= l)
                && !self.is_folded(h)
            {
                return self.add_fold(buf, h, e);
            }
            // Remonte jusqu'à une ligne moins indentée que la ligne courante.
            let base = indent_of(&buf.rope, l).unwrap_or(usize::MAX);
            match (0..h).rev().find(|&j| indent_of(&buf.rope, j).is_some_and(|i| i < base)) {
                Some(j) if j < h => h = j,
                _ => return,
            }
            if self.is_folded(h) {
                return;
            }
        }
    }

    /// Déplie le bloc qui contient la ligne `l` (ou dont elle est l'en-tête).
    pub fn unfold_at(&mut self, l: usize) {
        let i = self.folds.binary_search_by_key(&l, |f| f.0).ok().or_else(|| self.fold_containing(l));
        if let Some(i) = i {
            let mut v = self.folds.clone();
            v.remove(i);
            self.set_folds(v);
        }
    }

    pub fn toggle_fold(&mut self, buf: &mut Buffer, l: usize) {
        if self.is_folded(l) {
            self.unfold_at(l);
        } else if let Some(e) = fold_end(&buf.rope, l) {
            self.add_fold(buf, l, e);
        }
    }

    /// Plie tous les blocs de premier niveau.
    pub fn fold_all(&mut self, buf: &mut Buffer) {
        let n = buf.rope.len_lines();
        let (mut v, mut l) = (vec![], 0);
        while l < n {
            match fold_end(&buf.rope, l) {
                Some(e) => {
                    v.push((l, e));
                    l = e + 1;
                }
                None => l += 1,
            }
        }
        self.set_folds(v);
        if let Some(i) = self.fold_containing(buf.line_of(buf.sel.head)).filter(|&i| self.folds[i].0 != buf.line_of(buf.sel.head)) {
            buf.extra.clear();
            buf.sel = Sel::caret(buf.line_end(self.folds[i].0));
        }
    }

    pub fn folds(&self) -> &[(usize, usize)] {
        &self.folds
    }

    /// Plis relus depuis la session : ceux qui ne tiennent plus (fichier modifié ailleurs) sont ignorés.
    pub fn restore_folds(&mut self, buf: &Buffer, folds: Vec<(usize, usize)>) {
        let n = buf.rope.len_lines();
        // Un pli n'est rétabli que s'il correspond encore exactement à un bloc du texte.
        let mut v: Vec<_> = folds.into_iter().filter(|&(s, e)| s < e && e < n && fold_end(&buf.rope, s) == Some(e)).collect();
        v.sort();
        v.dedup_by(|b, a| b.0 <= a.1); // disjoints
        self.set_folds(v);
    }

    pub fn unfold_all(&mut self) {
        self.set_folds(vec![]);
    }

    /// Rangée et colonne (relative au début de la rangée) d'une position.
    fn row_col(&self, buf: &Buffer, p: usize) -> (usize, usize, usize) {
        let l = buf.line_of(p);
        let text = buf.line_text(l);
        let d = dcol_of(&text, p - buf.line_start(l));
        if self.wrap_cols == 0 {
            return (self.row_of_line(l), d, 0);
        }
        let sub = (d / self.wrap_cols).min(self.line_rows(l).saturating_sub(1));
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

    /// Dessine l'éditeur et traite la souris et le clavier. Renvoie la zone de texte (menu clic droit).
    pub fn show(&mut self, ui: &mut egui::Ui, id: Id, buf: &mut Buffer, set: &Settings) -> egui::Response {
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
        // Colonne de pliage à droite de la gouttière.
        let fold_w = (cw * 1.6).round();
        let gutter_w = if set.line_numbers { digits as f32 * cw + cw } else { cw } + fold_w;
        let bar = 12.0;
        // Minimap à droite, si la place le permet.
        let mw = if set.minimap && full.width() - gutter_w > 520.0 { 96.0 } else { 0.0 };
        let mut text_rect = Rect::from_min_max(pos2(full.left() + gutter_w, full.top()), pos2(full.right() - bar - mw, full.bottom()));
        let show_hbar = !set.wrap && (self.max_dlen as f32 + 4.0) * cw > text_rect.width();
        if show_hbar {
            text_rect.max.y -= bar;
        }
        let cols = ((text_rect.width() - cw) / cw).floor().max(10.0) as usize;
        self.ensure_rows(if set.wrap { cols } else { 0 });
        if !set.wrap {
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
        // Le curseur est entré dans un bloc plié (flèches, recherche, aller à) : on le déplie.
        let cl = buf.line_of(buf.sel.head);
        if let Some(i) = self.fold_containing(cl).filter(|&i| self.folds[i].0 != cl) {
            let mut v = self.folds.clone();
            v.remove(i);
            self.set_folds(v);
        }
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

        self.visible = (rows.first().map_or(0, |r| r.line), rows.last().map_or(0, |r| r.line));

        // ---- Souris ----
        let geo = Geo { first, y0, row_h, cw, total, text_rect, wrap: set.wrap };
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let (pressed, down) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down()));
        let gutter_rect = Rect::from_min_max(full.min, pos2(text_rect.left(), text_rect.bottom()));
        // Clic droit hors de la sélection : le curseur va sous la souris (menu contextuel, orthographe).
        if let Some(p) = pointer.filter(|_| ui.input(|i| i.pointer.secondary_pressed()))
            && text_rect.contains(p)
            && ui.rect_contains_pointer(text_rect)
        {
            let pos = self.hit(buf, p, &rows, &geo);
            let (a, b) = buf.sel.range();
            if pos < a || pos > b {
                buf.extra.clear();
                buf.sel = Sel::caret(pos);
            }
        }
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
                if in_gutter && p.x >= gutter_rect.right() - fold_w {
                    let l = buf.line_of(pos);
                    self.toggle_fold(buf, l);
                } else if alt && !in_gutter {
                    let c = self.hit_col(buf, p, &rows, &geo);
                    self.drag = Some(Drag::Column(c.0, c.1));
                    column_select(buf, c, c);
                } else if ctrl && n == 1 && !in_gutter && let Some((_, _, url)) = link_at(buf, pos) {
                    // Ctrl+clic sur un lien : ouvert dans le navigateur (sinon : un curseur de plus).
                    let url = if url.starts_with("www.") { format!("https://{url}") } else { url };
                    let _ = std::process::Command::new("explorer").arg(url).spawn();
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

        // Rangées vides de la comparaison : hachures discrètes (des lignes qui n'existent que de l'autre côté).
        for r in first..(first + visible + 2).min(total) {
            if self.is_pad_row(r) {
                let rect = Rect::from_min_size(pos2(text_rect.left(), y0 + (r - first) as f32 * row_h), vec2(text_rect.width(), row_h));
                let stroke = Stroke::new(1.0, fg.gamma_multiply(0.08));
                let mut x = rect.left() - rect.height();
                while x < rect.right() {
                    text_painter.line_segment([pos2(x, rect.bottom()), pos2(x + rect.height(), rect.top())], stroke);
                    x += 8.0;
                }
            }
        }

        for rw in &rows {
            let ls = buf.line_start(rw.line);
            let n = rw.text.chars().count();
            let row_rect = Rect::from_min_size(pos2(text_rect.left(), rw.y), vec2(text_rect.width(), row_h));
            if rw.line == caret_line && sa == sb && buf.extra.is_empty() {
                text_painter.rect_filled(row_rect, 0.0, line_bg);
            }
            let k = self.diff.partition_point(|d| d.1 <= rw.line && d.0 < rw.line);
            for &(a, b, c) in self.diff[k..].iter().take_while(|d| d.0 <= rw.line) {
                // Bloc vide (a == b) : ce sont les rangées hachurées qui le montrent.
                if a < b && rw.line < b {
                    text_painter.rect_filled(row_rect, 0.0, c.gamma_multiply(0.22));
                }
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
            let x_at = |d: usize| rw.x + (d - rw.d0) as f32 * cw;
            // Guides d'indentation, aux colonnes 0, TAB, 2×TAB… avant le texte ; une ligne vide prend
            // l'indentation de la ligne non vide suivante, pour que les guides ne s'interrompent pas.
            if set.indent_guides && rw.d0 == 0 {
                let ind = indent_of(&buf.rope, rw.line)
                    .or_else(|| (rw.line + 1..buf.rope.len_lines().min(rw.line + 100)).find_map(|l| indent_of(&buf.rope, l)))
                    .unwrap_or(0);
                let guide = Stroke::new(1.0, fg.gamma_multiply(0.12));
                for d in (TAB..ind).step_by(TAB) {
                    let x = x_at(d).round() + 0.5;
                    text_painter.vline(x, rw.y..=rw.y + row_h, guide);
                }
            }
            if set.show_ws && n <= HUGE_LINE {
                let c = fg.gamma_multiply(0.35);
                let mut d = 0;
                for ch in rw.text.chars() {
                    let w = if ch == '\t' { (d / TAB + 1) * TAB - d } else { 1 };
                    if d >= rw.d0 + rw.cols {
                        break;
                    }
                    if d >= rw.d0 && (ch == ' ' || ch == '\t') {
                        let y = rw.y + row_h / 2.0;
                        if ch == ' ' {
                            text_painter.circle_filled(pos2(x_at(d) + cw / 2.0, y), 1.2, c);
                        } else {
                            let (x0, x1) = (x_at(d) + cw * 0.2, x_at(d + w) - cw * 0.2);
                            text_painter.hline(x0..=x1, y, Stroke::new(1.0, c));
                            text_painter.line_segment([pos2(x1 - 3.0, y - 3.0), pos2(x1, y)], Stroke::new(1.0, c));
                            text_painter.line_segment([pos2(x1 - 3.0, y + 3.0), pos2(x1, y)], Stroke::new(1.0, c));
                        }
                    }
                    d += if ch.is_ascii() { w } else { dwidth(std::iter::once(ch)) };
                }
            }
            text_painter.galley(pos2(rw.x, rw.y), rw.galley.clone(), fg);
            if set.checkboxes && rw.d0 == 0 && let Some((c, on)) = checkbox_at(&rw.text) {
                let (x0, x1) = (x_of(dcol_of(&rw.text, c)), x_of(dcol_of(&rw.text, c + 3)));
                let cover = Rect::from_x_y_ranges(x0..=x1, rw.y..=rw.y + row_h);
                text_painter.rect_filled(cover, 0.0, bg);
                if rw.line == caret_line && sa == sb && buf.extra.is_empty() {
                    text_painter.rect_filled(cover, 0.0, line_bg);
                }
                let s = (row_h * 0.62).min(x1 - x0);
                let r = Rect::from_center_size(cover.center(), vec2(s, s));
                let accent = ui.visuals().hyperlink_color;
                if on {
                    text_painter.rect_filled(r, 3.0, accent);
                    let k = s / 10.0;
                    let pts = vec![pos2(r.left() + 2.5 * k, r.center().y), pos2(r.left() + 4.3 * k, r.bottom() - 2.8 * k), pos2(r.right() - 2.2 * k, r.top() + 2.8 * k)];
                    text_painter.add(egui::Shape::line(pts, Stroke::new(1.6, bg)));
                } else {
                    text_painter.rect_stroke(r, 3.0, Stroke::new(1.3, fg.gamma_multiply(0.6)), egui::StrokeKind::Inside);
                }
            }
            // Vague rouge sous les fautes d'orthographe de la rangée.
            let k = self.spell.partition_point(|s| s.1 <= ls);
            for &(a, b) in self.spell[k..].iter().take_while(|s| s.0 < ls + n) {
                let (da, db) = (dcol_of(&rw.text, a - ls).max(rw.d0), dcol_of(&rw.text, b.min(ls + n) - ls).min(row_end_d));
                if da >= db {
                    continue;
                }
                let (x0, x1, y) = (x_of(da), x_of(db), rw.y + row_h - 2.0);
                let step = 2.0;
                let pts: Vec<Pos2> = (0..=((x1 - x0) / step) as usize).map(|i| pos2(x0 + i as f32 * step, y + if i % 2 == 0 { 0.0 } else { -1.5 })).collect();
                text_painter.add(egui::Shape::line(pts, Stroke::new(1.0, Color32::from_rgb(235, 80, 80))));
            }
        }

        // Ctrl + survol d'un lien : souligné, curseur « main ».
        if let Some(p) = ui.input(|i| i.pointer.hover_pos()).filter(|&p| ui.input(|i| i.modifiers.command) && text_rect.contains(p) && ui.rect_contains_pointer(text_rect))
            && let Some((a, b, _)) = link_at(buf, self.hit(buf, p, &rows, &geo))
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            let line = buf.line_of(a);
            let ls = buf.line_start(line);
            for rw in rows.iter().filter(|rw| rw.line == line) {
                let (da, db) = (dcol_of(&rw.text, a - ls).max(rw.d0), dcol_of(&rw.text, b - ls).min(rw.d0 + rw.cols));
                if da < db {
                    let x = |d: usize| rw.x + rw.galley.pos_from_cursor(CCursor::new(d - rw.d0)).min.x;
                    text_painter.hline(x(da)..=x(db), rw.y + row_h - 2.0, Stroke::new(1.0, ui.visuals().hyperlink_color));
                }
            }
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
        self.caret_rect = caret_rect;
        if focused {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(530));
            if let Some(r) = caret_rect {
                ui.output_mut(|o| {
                    o.ime = Some(egui::output::IMEOutput { purpose: egui::IMEPurpose::Normal, rect: text_rect, cursor_rect: r, should_interrupt_composition: false });
                });
            }
        }

        // Gouttière (fixe, ne défile pas horizontalement).
        if true {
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
        // Historique des modifications : trait orange (pas enregistré) ou vert (enregistré).
        if !self.changed.is_empty() {
            let x = gutter_rect.right() - fold_w;
            for rw in rows.iter().filter(|rw| rw.d0 == 0) {
                let c = match self.changed.get(rw.line) {
                    Some(1) => Color32::from_rgb(230, 150, 50),
                    Some(2) => Color32::from_rgb(90, 180, 100),
                    _ => continue,
                };
                painter.rect_filled(Rect::from_min_size(pos2(x + 1.0, rw.y), vec2(3.0, row_h)), 0.0, c);
            }
        }
        if set.line_numbers {
            let mut last = usize::MAX;
            for rw in &rows {
                if rw.line != last && rw.d0 == 0 {
                    let color = if rw.line == caret_line { fg } else { gutter_fg };
                    painter.text(pos2(gutter_rect.right() - fold_w, rw.y), egui::Align2::RIGHT_TOP, (rw.line + 1).to_string(), font.clone(), color);
                }
                last = rw.line;
            }
        }

        // Pliage : triangles dans la gouttière (▸ plié, toujours visible ; ▾ pliable, au survol de
        // la gouttière) et « ⋯ » après la ligne d'en-tête d'un bloc plié.
        let hover_gutter = ui.rect_contains_pointer(gutter_rect);
        let accent = ui.visuals().hyperlink_color;
        let text_painter = painter.with_clip_rect(text_rect);
        for (i, rw) in rows.iter().enumerate() {
            if rw.d0 != 0 {
                continue;
            }
            let folded = self.is_folded(rw.line);
            if !folded && !(hover_gutter && foldable(&buf.rope, rw.line)) {
                continue;
            }
            let c = pos2(gutter_rect.right() - fold_w / 2.0, rw.y + row_h / 2.0);
            let k = (row_h * 0.2).min(fold_w * 0.3);
            let pts = if folded {
                vec![pos2(c.x - k * 0.6, c.y - k), pos2(c.x + k * 0.8, c.y), pos2(c.x - k * 0.6, c.y + k)]
            } else {
                vec![pos2(c.x - k, c.y - k * 0.6), pos2(c.x + k, c.y - k * 0.6), pos2(c.x, c.y + k * 0.8)]
            };
            painter.add(egui::Shape::convex_polygon(pts, if folded { accent } else { gutter_fg }, Stroke::NONE));
            if folded && rows.get(i + 1).is_none_or(|n| n.line != rw.line) {
                let x = rw.x + rw.cols as f32 * cw + cw * 0.6;
                let r = Rect::from_min_size(pos2(x, rw.y + row_h * 0.15), vec2(cw * 2.4, row_h * 0.7));
                text_painter.rect_filled(r, 3.0, accent.gamma_multiply(0.25));
                text_painter.text(r.center(), egui::Align2::CENTER_CENTER, "⋯", font.clone(), fg);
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
        if mw > 0.0 {
            self.minimap(ui, id, buf, Rect::from_min_max(pos2(full.right() - bar - mw, full.top()), pos2(full.right() - bar, text_rect.bottom())), bg, fg, visible, max_scroll);
        }
        // Repères des différences le long de la barre de défilement.
        let n = buf.rope.len_lines().max(1) as f32;
        for &(a, b, c) in &self.diff {
            let y0 = vtrack.top() + vtrack.height() * a as f32 / n;
            let y1 = (vtrack.top() + vtrack.height() * b as f32 / n).max(y0 + 2.0);
            painter.rect_filled(Rect::from_x_y_ranges(vtrack.right() - 4.0..=vtrack.right(), y0..=y1), 0.0, c);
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
        resp
    }

    /// Minimap : deux pixels par rangée, un par colonne, aux couleurs déjà calculées de la
    /// coloration. Elle défile avec le texte quand le document ne tient pas ; un clic ou un
    /// glisser y centre la vue.
    #[allow(clippy::too_many_arguments)]
    fn minimap(&mut self, ui: &egui::Ui, id: Id, buf: &Buffer, mm: Rect, bg: Color32, fg: Color32, visible: usize, max_scroll: f64) {
        const LH: f32 = 2.0;
        let total = self.total_rows();
        let fit = (mm.height() / LH) as usize;
        let top = if total <= fit || max_scroll <= 0.0 { 0 } else { (self.scroll_y / max_scroll * (total - fit) as f64) as usize };
        let p = ui.painter().with_clip_rect(mm);
        p.rect_filled(mm, 0.0, bg);
        p.vline(mm.left(), mm.y_range(), Stroke::new(1.0, fg.gamma_multiply(0.08)));
        let r = ui.interact(mm, id.with("minimap"), Sense::click_and_drag());
        if let Some(q) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked()) {
            let row = top as f64 + ((q.y - mm.top()) / LH) as f64;
            self.scroll_y = (row - visible as f64 / 2.0).clamp(0.0, max_scroll.max(0.0));
        }
        let top = if total <= fit || max_scroll <= 0.0 { 0 } else { (self.scroll_y / max_scroll * (total - fit) as f64) as usize };
        let sy = mm.top() + (self.scroll_y as f32 - top as f32) * LH;
        let shade = if r.hovered() || r.dragged() { 0.16 } else { 0.10 };
        p.rect_filled(Rect::from_min_size(pos2(mm.left() + 1.0, sy), vec2(mm.width() - 1.0, visible as f32 * LH)), 0.0, fg.gamma_multiply(shade));
        let cols = (mm.width() - 6.0) as usize;
        for i in 0..fit.min(total.saturating_sub(top)) {
            let row = top + i;
            if self.is_pad_row(row) {
                continue;
            }
            let (line, sub) = self.line_of_row(row);
            let d0 = sub * self.wrap_cols;
            // Couleurs calculées au besoin : des lignes voisines, donc vite en cache.
            let spans = if buf.rope.line(line).len_chars() > HUGE_LINE { None } else { self.hl.as_mut().and_then(|h| h.spans(&buf.rope, line)) };
            let mut colors = spans.iter().flat_map(|v| v.iter()).flat_map(|s| std::iter::repeat_n(s.color, s.chars as usize));
            let y = mm.top() + i as f32 * LH;
            let mut run: Option<(usize, usize, Color32)> = None; // (début, fin, couleur) en colonnes
            let flush = |run: &mut Option<(usize, usize, Color32)>| {
                if let Some((a, b, c)) = run.take() {
                    let x = mm.left() + 4.0 + (a - d0) as f32;
                    p.rect_filled(Rect::from_min_size(pos2(x, y), vec2((b - a) as f32, LH - 0.5)), 0.0, c.gamma_multiply(0.75));
                }
            };
            let mut d = 0;
            for ch in buf.rope.line(line).chars().take(d0 + cols + TAB) {
                let c = colors.next().unwrap_or(fg.gamma_multiply(0.6));
                let w = if ch == '\t' { (d / TAB + 1) * TAB - d } else { 1 };
                if d >= d0 + cols || ch == '\n' {
                    break;
                }
                if d >= d0 && !ch.is_whitespace() {
                    match &mut run {
                        Some((_, b, rc)) if *b == d && *rc == c => *b = d + 1,
                        _ => {
                            flush(&mut run);
                            run = Some((d, d + 1, c));
                        }
                    }
                } else {
                    flush(&mut run);
                }
                d += w;
            }
            flush(&mut run);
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
            if self.is_pad_row(r) {
                r += 1;
                continue;
            }
            let (line, sub) = self.line_of_row(r);
            let text = Arc::new(buf.line_text(line));
            let n_chars = text.chars().count();
            let spans = if n_chars > HUGE_LINE { None } else { self.hl.as_mut().and_then(|h| h.spans(&buf.rope, line)) };
            let nrows = self.line_rows(line);
            for s in sub..nrows.min(self.text_rows(line)) {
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
        self.apply_events(ui.ctx(), buf, page, events);
    }

    /// Rejoue un événement clavier enregistré (macro), comme si l'utilisateur le tapait.
    pub fn play(&mut self, ctx: &egui::Context, buf: &mut Buffer, ev: Event) {
        self.apply_events(ctx, buf, self.rows_visible, vec![ev]);
        self.sync(buf);
    }

    fn apply_events(&mut self, ctx: &egui::Context, buf: &mut Buffer, page: usize, events: Vec<Event>) {
        let mut edited = false;
        let mut moved = false;
        let pairs = self.pairs;
        for ev in events {
            // Plusieurs événements dans la même image : la table des lignes doit suivre chaque
            // modification avant le déplacement suivant (Entrée puis flèche haut…).
            self.sync(buf);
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
                    // Ligne copiée entière : collée au-dessus de la ligne du curseur, pas en son milieu.
                    if buf.whole_line().is_some() && *LINE_CLIP.lock().unwrap() == t {
                        buf.paste_line(&t);
                    } else if !buf.extra.is_empty() && parts.len() == buf.extra.len() + 1 {
                        buf.each_sel(|b, i| b.insert(parts[i]));
                    } else {
                        buf.each_sel(|b, _| b.insert(&t));
                    }
                    edited = true;
                }
                Event::Copy if let Some(t) = buf.whole_line() => {
                    *LINE_CLIP.lock().unwrap() = t.clone();
                    ctx.copy_text(t);
                }
                Event::Cut if let Some(t) = buf.whole_line() => {
                    *LINE_CLIP.lock().unwrap() = t.clone();
                    ctx.copy_text(t);
                    buf.cut_line();
                    edited = true;
                }
                Event::Copy => {
                    let t = buf.copy_text();
                    if !t.is_empty() {
                        ctx.copy_text(t);
                    }
                }
                Event::Cut => {
                    let t = buf.copy_text();
                    if !t.is_empty() {
                        ctx.copy_text(t);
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
            self.blink = ctx.input(|i| i.time);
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
                    self.pos_at_row(buf, self.skip_pad(nr, up), want)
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

/// Adresse web autour de la position `c` d'une ligne : (début, fin) en caractères et l'adresse.
pub fn url_at(line: &str, c: usize) -> Option<(usize, usize, String)> {
    static RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r#"(?:https?://|www\.)[^\s<>"'`]+"#).unwrap());
    RE.find_iter(line).find_map(|m| {
        // Ponctuation finale : celle de la phrase, pas de l'adresse.
        let url = m.as_str().trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}']);
        let a = line[..m.start()].chars().count();
        let b = a + url.chars().count();
        (a <= c && c < b).then(|| (a, b, url.to_string()))
    })
}

/// Case à cocher en début de ligne (`- [ ]`, `* [x]`…) : colonne du `[` et état.
pub fn checkbox_at(line: &str) -> Option<(usize, bool)> {
    let i = line.len() - line.trim_start().len();
    let b = line.as_bytes().get(i..i + 6)?;
    (matches!(b[0], b'-' | b'*' | b'+') && b[1] == b' ' && b[2] == b'[' && b[4] == b']' && b[5] == b' ' && matches!(b[3], b' ' | b'x' | b'X'))
        .then(|| (line[..i].chars().count() + 2, b[3] != b' '))
}

fn link_at(buf: &Buffer, pos: usize) -> Option<(usize, usize, String)> {
    let l = buf.line_of(pos);
    let ls = buf.line_start(l);
    let text = buf.line_text(l);
    if text.len() > HUGE_LINE {
        return None;
    }
    url_at(&text, pos - ls).map(|(a, b, u)| (ls + a, ls + b, u))
}

/// Dernière ligne copiée entière (sans sélection), pour la recoller au-dessus de la ligne du curseur.
static LINE_CLIP: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Va à l'accolade, crochet ou parenthèse qui correspond à celle du curseur.
pub fn goto_brace(buf: &mut Buffer) -> bool {
    let Some((a, b)) = matching_brace(buf, buf.sel.head) else { return false };
    let to = if buf.sel.head == a || buf.sel.head == a + 1 { b } else { a };
    buf.extra.clear();
    buf.sel = Sel::caret(to);
    true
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
    fn urls_in_a_line() {
        let l = "voir https://example.com/a?b=1, ou www.rust-lang.org.";
        assert_eq!(url_at(l, 6).map(|u| u.2).as_deref(), Some("https://example.com/a?b=1"));
        assert_eq!(url_at(l, 35).map(|u| u.2).as_deref(), Some("www.rust-lang.org"));
        assert_eq!(url_at(l, 2), None);
        assert_eq!(url_at("é https://x.fr", 2).map(|u| (u.0, u.1)), Some((2, 14)));
    }

    #[test]
    fn change_history() {
        let mut buf = Buffer::new("a\nb\nc\nd");
        let mut v = View::new(&buf);
        buf.sel = Sel::caret(2);
        buf.insert("x\ny"); // ligne 1 coupée en deux
        v.sync(&mut buf);
        assert_eq!(v.changed, [0, 1, 1, 0, 0]);
        v.mark_saved();
        buf.sel = Sel::caret(buf.len());
        buf.insert("!");
        v.sync(&mut buf);
        assert_eq!(v.changed, [0, 2, 2, 0, 1]);
    }

    #[test]
    fn compare_padding_rows() {
        let buf = Buffer::new("a\nb\nc");
        let mut v = View::new(&buf);
        v.set_pad(1, vec![(0, 2)]); // une rangée vide en tête, deux après « a »
        assert_eq!(v.total_rows(), 6);
        assert_eq!((0..6).map(|r| v.is_pad_row(r)).collect::<Vec<_>>(), [true, false, true, true, false, false]);
        assert_eq!((v.line_of_row(1), v.line_of_row(4), v.line_of_row(5)), ((0, 0), (1, 0), (2, 0)));
        // Flèches : on passe d'une ligne de texte à l'autre par-dessus les rangées vides.
        assert_eq!((v.skip_pad(2, false), v.skip_pad(3, true), v.skip_pad(0, true)), (4, 1, 1));
        v.set_pad(0, vec![]);
        assert_eq!(v.total_rows(), 3);
    }

    #[test]
    fn folding() {
        let src = "//
fn a() {
    x;

    if y {
        z;
    }
}
fn b() {}
";
        let mut buf = Buffer::new(src);
        let mut v = View::new(&buf);
        v.ensure_rows(0);
        assert_eq!(fold_end(&buf.rope, 1), Some(6));
        assert_eq!(fold_end(&buf.rope, 4), Some(5));
        assert_eq!(fold_end(&buf.rope, 8), None);
        assert!(foldable(&buf.rope, 1) && !foldable(&buf.rope, 2));

        // Curseur sur « z; » : on plie le « if », puis la fonction entière.
        buf.sel = Sel::caret(buf.line_start(5) + 3);
        v.fold_at(&mut buf, 5);
        assert_eq!(v.folds, vec![(4, 5)]);
        assert_eq!(buf.line_of(buf.sel.head), 4); // ramené sur l'en-tête
        assert_eq!(v.total_rows(), 9);
        assert_eq!(v.line_of_row(5), (6, 0)); // la rangée 5 est « } » (ligne 6)
        v.fold_at(&mut buf, 2);
        assert_eq!(v.folds, vec![(1, 6)]); // le pli intérieur est absorbé
        assert_eq!((v.total_rows(), v.line_of_row(2), v.row_of_line(8)), (5, (7, 0), 3));

        // Retour à la ligne + pli : les lignes masquées n'ont aucune rangée.
        v.ensure_rows(4);
        assert_eq!(v.line_rows(3), 0);
        assert_eq!(v.line_rows(1), 2); // « fn a() { » = 8 colonnes = 2 rangées de 4

        // Une ligne ajoutée avant le bloc le décale ; une modification dedans le déplie.
        v.ensure_rows(0);
        buf.replace(0, 0, "//
", Sel::caret(0));
        v.sync(&mut buf);
        assert_eq!(v.folds, vec![(2, 7)]);
        assert_eq!(v.total_rows(), buf.rope.len_lines() - 5);
        let p = buf.line_start(5) + 4; // dans « if y { », sans changer son indentation
        buf.replace(p, p, "w", Sel::caret(p));
        v.sync(&mut buf);
        assert!(v.folds.is_empty());
        assert_eq!(v.total_rows(), buf.rope.len_lines());

        v.fold_all(&mut buf);
        assert_eq!(v.folds, vec![(2, 7)]);
        // Session relue : plis invalides, chevauchants ou hors du fichier ignorés.
        v.restore_folds(&buf, vec![(5, 3), (3, 4), (2, 7), (2, 6), (100, 200)]);
        assert_eq!(v.folds, vec![(2, 7)]);
        v.unfold_all();
        assert_eq!(v.total_rows(), buf.rope.len_lines());
    }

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
                let set = Settings { font_size: 14.0, wrap: false, line_numbers: true, theme: &th, auto_close: true, indent_guides: true, show_ws: true, minimap: true, checkboxes: true };
                let _ = view.show(ui, id, buf, &set);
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

    /// Pliage dans l'éditeur réel : clic sur le triangle, flèche bas qui saute le bloc, retour à la ligne.
    #[test]
    fn fold_by_click_and_navigate() {
        let ctx = egui::Context::default();
        let mut buf = Buffer::new("fn a() {\n    x;\n    y;\n}\nz");
        let mut view = View::new(&buf);
        let th = syntect::highlighting::Theme::default();
        let id = Id::unique("fold_test");
        let run = |events: Vec<Event>, buf: &mut Buffer, view: &mut View, wrap: bool| {
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| {
                ui.memory_mut(|mm| mm.request_focus(id));
                let set = Settings { font_size: 14.0, wrap, line_numbers: true, theme: &th, auto_close: true, indent_guides: true, show_ws: true, minimap: true, checkboxes: true };
                let _ = view.show(ui, id, buf, &set);
            });
        };
        run(vec![], &mut buf, &mut view, false);
        let font = FontId::monospace(14.0);
        let (cw, row_h) = ctx.fonts_mut(|f| (f.glyph_width(&font, ' '), f.row_height(&font)));
        let fold_w = (cw * 1.6).round();
        let p = pos2(3.0 * cw + cw + fold_w / 2.0, row_h / 2.0); // triangle de la ligne 0
        let click = |pressed| Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        run(vec![Event::PointerMoved(p), click(true), click(false)], &mut buf, &mut view, false);
        assert_eq!(view.folds, vec![(0, 2)]);
        assert_eq!(view.total_rows(), 3);
        let down = |pressed| Event::Key { key: Key::ArrowDown, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
        run(vec![down(true), down(false)], &mut buf, &mut view, false);
        assert_eq!(buf.line_of(buf.sel.head), 3); // saute les lignes masquées
        assert_eq!(view.folds, vec![(0, 2)]);
        run(vec![], &mut buf, &mut view, true); // retour à la ligne avec un pli : pas de panique
        assert_eq!(view.total_rows(), 3);
        run(vec![Event::PointerMoved(p), click(true), click(false)], &mut buf, &mut view, false);
        assert!(view.folds.is_empty());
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
                let set = Settings { font_size: 14.0, wrap, line_numbers: true, theme: &th, auto_close: true, indent_guides: true, show_ws: true, minimap: true, checkboxes: true };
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
        // 77 500 blocs pliés (5 lignes masquées sur 10).
        let n = buf.rope.len_lines();
        let t = std::time::Instant::now();
        view.set_folds((0..n / 10).map(|k| (k * 10, k * 10 + 5)).collect());
        println!("pliage de {} blocs: {:?}", n / 10, t.elapsed());
        frame(&mut buf, &mut view, false);
        let t = std::time::Instant::now();
        buf.insert("x");
        frame(&mut buf, &mut view, false);
        println!("frappe avec plis: {:?}", t.elapsed());
        view.unfold_all();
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
