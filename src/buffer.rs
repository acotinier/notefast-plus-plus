//! Texte stocké dans une rope (édition en O(log n), même sur des centaines de Mo),
//! sélection, annuler/rétablir groupé, et journal des lignes modifiées pour la vue.

use ropey::Rope;

/// Sélection en indices de caractères. `head` est le curseur, `anchor` l'autre bout.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Sel {
    pub anchor: usize,
    pub head: usize,
}

impl Sel {
    pub fn caret(p: usize) -> Self {
        Self { anchor: p, head: p }
    }
    pub fn range(self) -> (usize, usize) {
        (self.anchor.min(self.head), self.anchor.max(self.head))
    }
    pub fn is_empty(self) -> bool {
        self.anchor == self.head
    }
}

struct Edit {
    at: usize,
    removed: String,
    inserted: String,
}

struct Tx {
    id: u64,
    edits: Vec<Edit>,
    before: Sel,
    after: Sel,
    typing: bool,
    /// Frappe multi-curseur : les frappes suivantes s'y regroupent.
    multi: bool,
}

/// Lignes touchées par une modification : `removed` lignes remplacées par `inserted` à partir de `line`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub line: usize,
    pub removed: usize,
    pub inserted: usize,
}

pub struct Buffer {
    pub rope: Rope,
    /// Sélection principale (celle qui suit l'écran).
    pub sel: Sel,
    /// Curseurs supplémentaires (multi-curseur, sélection en colonne), triés et disjoints.
    pub extra: Vec<Sel>,
    undo: Vec<Tx>,
    redo: Vec<Tx>,
    next_id: u64,
    saved_id: u64,
    /// Incrémenté à chaque modification (caches de recherche, etc.).
    pub version: u64,
    /// Modifications pas encore vues par la vue (coloration, retour à la ligne).
    pub changes: Vec<Change>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Buffer {
    pub fn new(text: &str) -> Self {
        Self { rope: Rope::from_str(text), sel: Sel::default(), extra: vec![], undo: vec![], redo: vec![], next_id: 1, saved_id: 0, version: 0, changes: vec![] }
    }

    pub fn len(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn dirty(&self) -> bool {
        self.undo.last().map_or(0, |t| t.id) != self.saved_id
    }

    pub fn mark_saved(&mut self) {
        self.saved_id = self.undo.last().map_or(0, |t| t.id);
    }

    /// Force l'état « modifié » (ex. changement d'encodage ou de fin de ligne).
    pub fn mark_dirty(&mut self) {
        self.saved_id = u64::MAX;
    }

    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    pub fn slice(&self, a: usize, b: usize) -> String {
        self.rope.slice(a..b).to_string()
    }

    pub fn selected(&self) -> String {
        let (a, b) = self.sel.range();
        self.slice(a, b)
    }

    /// Toutes les sélections, dans l'ordre du texte.
    pub fn sels(&self) -> Vec<Sel> {
        let mut v: Vec<Sel> = std::iter::once(self.sel).chain(self.extra.iter().copied()).collect();
        v.sort_by_key(|s| s.range());
        v
    }

    /// Texte à copier : chaque sélection non vide, une par ligne en multi-curseur.
    pub fn copy_text(&self) -> String {
        self.sels().into_iter().filter(|s| !s.is_empty()).map(|s| {
            let (a, b) = s.range();
            self.slice(a, b)
        }).collect::<Vec<_>>().join("\n")
    }

    /// Sans sélection (un seul curseur), copier ou couper prend la ligne entière, saut de ligne
    /// compris (comme VS Code, Sublime ou Visual Studio). Rend ce texte, ou None s'il y a une sélection.
    pub fn whole_line(&self) -> Option<String> {
        (self.extra.is_empty() && self.sel.is_empty()).then(|| self.line_text(self.line_of(self.sel.head)) + "\n")
    }

    /// Coupe la ligne du curseur (voir `whole_line`) ; le curseur reste en début de la ligne suivante.
    pub fn cut_line(&mut self) {
        let l = self.line_of(self.sel.head);
        let a = self.line_start(l);
        let b = if l + 1 < self.rope.len_lines() { self.line_start(l + 1) } else { self.len() };
        // Dernière ligne sans saut de ligne final : on retire celui d'avant.
        let a = if l > 0 && !self.slice(a, b).ends_with('\n') { a - 1 } else { a };
        self.replace(a, b, "", Sel::caret(a));
    }

    /// Colle une ligne copiée entière au-dessus de la ligne du curseur, qui garde sa colonne.
    pub fn paste_line(&mut self, t: &str) {
        let a = self.line_start(self.line_of(self.sel.head));
        let n = t.chars().count();
        self.replace(a, a, t, Sel::caret(self.sel.head + n));
    }

    /// Fusionne les sélections qui se chevauchent ; garde la principale.
    pub fn normalize_sels(&mut self) {
        if self.extra.is_empty() {
            return;
        }
        let prim = self.sel;
        let mut all = self.sels();
        all.dedup_by(|b, a| {
            let ((a0, a1), (b0, b1)) = (a.range(), b.range());
            let merge = b0 < a1 || (b0 == a1 && (a0 == a1 || b0 == b1)) || (a0, a1) == (b0, b1);
            if merge {
                let fwd = a.head >= a.anchor;
                let (lo, hi) = (a0.min(b0), a1.max(b1));
                *a = if fwd { Sel { anchor: lo, head: hi } } else { Sel { anchor: hi, head: lo } };
            }
            merge
        });
        let pi = all.iter().position(|s| {
            let (a, b) = s.range();
            (a..=b).contains(&prim.head)
        }).unwrap_or(0);
        self.sel = all.remove(pi);
        self.extra = all;
    }

    /// Applique `f` à chaque sélection (multi-curseur), de la dernière à la première pour que
    /// les positions des autres restent valables. Un seul pas d'annulation pour l'ensemble.
    /// `f` reçoit le rang de la sélection dans l'ordre du texte.
    pub fn each_sel(&mut self, mut f: impl FnMut(&mut Buffer, usize)) {
        if self.extra.is_empty() {
            return f(self, 0);
        }
        let prev_multi = self.undo.last().is_some_and(|t| t.multi) && self.redo.is_empty();
        if let Some(t) = self.undo.last_mut() {
            t.typing = false;
        }
        let prim = self.sel;
        let mut all = self.sels();
        let pi = all.iter().position(|s| *s == prim).unwrap_or(0);
        self.extra.clear();
        let mark = self.undo.len();
        // De la dernière à la première : une modification ne déplace que ce qui la suit, donc
        // les positions des sélections pas encore traitées restent valables.
        let mut deltas = vec![0isize; all.len()];
        for i in (0..all.len()).rev() {
            let len0 = self.len();
            self.sel = all[i];
            f(self, i);
            all[i] = self.sel;
            deltas[i] = self.len() as isize - len0 as isize;
        }
        // Puis chaque sélection est décalée par les modifications faites avant elle : O(n),
        // même avec des centaines de milliers de curseurs.
        let mut shift = 0isize;
        for (s, d) in all.iter_mut().zip(&deltas) {
            if shift != 0 {
                *s = Sel { anchor: s.anchor.saturating_add_signed(shift), head: s.head.saturating_add_signed(shift) };
            }
            shift += d;
        }
        let typing = self.undo.len() > mark && self.undo[mark..].iter().all(|t| t.typing);
        if self.undo.len() > mark + 1 {
            let rest: Vec<Tx> = self.undo.drain(mark + 1..).collect();
            let first = &mut self.undo[mark];
            for t in rest {
                first.edits.extend(t.edits);
                first.after = t.after;
            }
        }
        if let Some(t) = self.undo.get_mut(mark) {
            t.typing = false;
            t.multi = typing;
        }
        // Frappe continue en multi-curseur : un seul pas d'annulation, comme en simple curseur.
        if typing && prev_multi && mark > 0 {
            let t = self.undo.pop().unwrap();
            let prev = self.undo.last_mut().unwrap();
            prev.edits.extend(t.edits);
            prev.after = t.after;
            prev.id = t.id;
        } else if self.undo.len() == mark && mark > 0 {
            self.undo[mark - 1].multi = false;
        }
        self.sel = all.remove(pi);
        self.extra = all;
        self.normalize_sels();
    }

    /// Texte de la ligne sans son saut de ligne.
    pub fn line_text(&self, line: usize) -> String {
        let mut s = self.rope.line(line).to_string();
        if s.ends_with('\n') {
            s.pop();
        }
        s
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.rope.line_to_char(line)
    }

    /// Fin de ligne, avant le `\n`.
    pub fn line_end(&self, line: usize) -> usize {
        let s = self.rope.line_to_char(line);
        let l = self.rope.line(line);
        s + l.len_chars() - usize::from(l.len_chars() > 0 && l.char(l.len_chars() - 1) == '\n')
    }

    pub fn line_of(&self, c: usize) -> usize {
        self.rope.char_to_line(c.min(self.len()))
    }

    fn apply(&mut self, at: usize, remove_to: usize, insert: &str) -> Edit {
        let removed = self.slice(at, remove_to);
        let line = self.rope.char_to_line(at);
        self.changes.push(Change { line, removed: removed.matches('\n').count(), inserted: insert.matches('\n').count() });
        self.rope.remove(at..remove_to);
        self.rope.insert(at, insert);
        self.version += 1;
        Edit { at, removed, inserted: insert.to_owned() }
    }

    /// Remplace `a..b` par `text` (un pas d'annulation), puis place la sélection.
    pub fn replace(&mut self, a: usize, b: usize, text: &str, after: Sel) {
        self.replace_tx(a, b, text, after, false);
    }

    fn replace_tx(&mut self, a: usize, b: usize, text: &str, after: Sel, typing: bool) {
        let before = self.sel;
        let e = self.apply(a, b, text);
        self.sel = after;
        self.redo.clear();
        // Frappe continue : regroupée en un seul pas d'annulation (comme Notepad++).
        if typing
            && let Some(t) = self.undo.last_mut()
            && t.typing
            && t.id != self.saved_id
            && t.after == before
            && t.edits.last().is_some_and(|l| l.at + l.inserted.chars().count() == e.at && e.removed.is_empty())
        {
            t.edits.push(e);
            t.after = after;
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.undo.push(Tx { id, edits: vec![e], before, after, typing, multi: false });
    }

    /// Saisie : remplace la sélection par `s`.
    pub fn insert(&mut self, s: &str) {
        let (a, b) = self.sel.range();
        let end = a + s.chars().count();
        let typing = a == b && !s.contains('\n') && s.chars().count() == 1;
        self.replace_tx(a, b, s, Sel::caret(end), typing);
    }

    /// Frappe au clavier. Avec `pairs` : `(` insère `()` et place le curseur entre les deux,
    /// une sélection est entourée, et taper un fermant déjà présent le saute.
    /// La dernière modification est une frappe au clavier (pas un collage, un remplacement…).
    pub fn typing(&self) -> bool {
        self.redo.is_empty() && self.undo.last().is_some_and(|t| t.typing)
    }

    pub fn type_text(&mut self, t: &str, pairs: bool) {
        let mut cs = t.chars();
        if let (true, Some(c), None) = (pairs, cs.next(), cs.next()) {
            let (a, b) = self.sel.range();
            let next = self.rope.get_char(b);
            let prev = a.checked_sub(1).and_then(|i| self.rope.get_char(i));
            if a == b && next == Some(c) && matches!(c, ')' | ']' | '}' | '"' | '\'' | '`') {
                self.sel = Sel::caret(a + 1);
                return;
            }
            let close = match c {
                '(' => Some(')'),
                '[' => Some(']'),
                '{' => Some('}'),
                '"' | '\'' | '`' => Some(c),
                _ => None,
            };
            if let Some(cl) = close {
                if a != b {
                    let inner = self.slice(a, b);
                    return self.replace(a, b, &format!("{c}{inner}{cl}"), Sel { anchor: a + 1, head: b + 1 });
                }
                let next_ok = next.is_none_or(|n| n.is_whitespace() || ")]},;:".contains(n));
                // Pas de paire pour l'apostrophe de « it's » ou après un guillemet.
                let prev_ok = c != cl || prev.is_none_or(|p| !p.is_alphanumeric() && p != c);
                if next_ok && prev_ok {
                    return self.replace(a, b, &format!("{c}{cl}"), Sel::caret(a + 1));
                }
            }
        }
        self.insert(t);
    }

    /// Retour arrière entre une paire vide `(|)` : supprime les deux. false si pas de paire.
    pub fn backspace_pair(&mut self) -> bool {
        let (a, b) = self.sel.range();
        if a != b || a == 0 {
            return false;
        }
        let pair = (self.rope.get_char(a - 1), self.rope.get_char(a));
        let ok = matches!(pair, (Some('('), Some(')')) | (Some('['), Some(']')) | (Some('{'), Some('}')) | (Some('"'), Some('"')) | (Some('\''), Some('\'')) | (Some('`'), Some('`')));
        if ok {
            self.replace(a - 1, a + 1, "", Sel::caret(a - 1));
        }
        ok
    }

    /// Remplace les lignes entières de la sélection (tout le document si rien n'est sélectionné)
    /// par `f(lignes)`, puis sélectionne le résultat. Pour trier, dédoublonner, joindre…
    pub fn block_op(&mut self, f: impl FnOnce(&str) -> String) {
        let (a, b) = self.sel.range();
        let (l0, mut l1) = if a == b { (0, self.rope.len_lines() - 1) } else { (self.line_of(a), self.line_of(b)) };
        // Sélection qui se termine en début de ligne : cette ligne n'en fait pas partie.
        if a != b && l1 > l0 && b == self.line_start(l1) {
            l1 -= 1;
        }
        let (start, end) = (self.line_start(l0), self.line_end(l1));
        let old = self.slice(start, end);
        let new = f(&old);
        let sel = Sel { anchor: start, head: start + new.chars().count() };
        self.replace_diff(start, &old, &new, sel);
    }

    pub fn backspace(&mut self, word: bool) {
        let (a, b) = self.sel.range();
        if a != b {
            return self.replace(a, b, "", Sel::caret(a));
        }
        if a == 0 {
            return;
        }
        let from = if word { self.word_left(a) } else { a - 1 };
        self.replace(from, a, "", Sel::caret(from));
    }

    pub fn delete(&mut self, word: bool) {
        let (a, b) = self.sel.range();
        if a != b {
            return self.replace(a, b, "", Sel::caret(a));
        }
        if a >= self.len() {
            return;
        }
        let to = if word { self.word_right(a) } else { a + 1 };
        self.replace(a, to, "", Sel::caret(a));
    }

    /// Position dans l'historique, pour `merge_undo_since`.
    pub fn undo_mark(&self) -> usize {
        self.undo.len()
    }

    /// Regroupe tout ce qui a été fait depuis `mark` en un seul pas d'annulation (macro rejouée).
    pub fn merge_undo_since(&mut self, mark: usize) {
        if self.undo.len() <= mark + 1 {
            return;
        }
        let rest: Vec<Tx> = self.undo.drain(mark + 1..).collect();
        let first = &mut self.undo[mark];
        for t in rest {
            first.edits.extend(t.edits);
            first.after = t.after;
        }
        first.typing = false;
        first.multi = false;
    }

    pub fn undo(&mut self) {
        let Some(t) = self.undo.pop() else { return };
        self.extra.clear();
        for e in t.edits.iter().rev() {
            self.apply(e.at, e.at + e.inserted.chars().count(), &e.removed);
        }
        self.sel = t.before;
        self.redo.push(t);
    }

    pub fn redo(&mut self) {
        let Some(t) = self.redo.pop() else { return };
        self.extra.clear();
        for e in &t.edits {
            self.apply(e.at, e.at + e.removed.chars().count(), &e.inserted);
        }
        self.sel = t.after;
        self.undo.push(t);
    }

    fn char_at(&self, i: usize) -> Option<char> {
        (i < self.len()).then(|| self.rope.char(i))
    }

    pub fn word_left(&self, mut p: usize) -> usize {
        while p > 0 && self.char_at(p - 1).is_some_and(|c| c.is_whitespace() && c != '\n') {
            p -= 1;
        }
        if p > 0 && self.char_at(p - 1).is_some_and(is_word) {
            while p > 0 && self.char_at(p - 1).is_some_and(is_word) {
                p -= 1;
            }
            p
        } else {
            p.saturating_sub(1)
        }
    }

    pub fn word_right(&self, mut p: usize) -> usize {
        let n = self.len();
        if self.char_at(p).is_some_and(is_word) {
            while p < n && self.char_at(p).is_some_and(is_word) {
                p += 1;
            }
        } else if p < n {
            p += 1;
        }
        while p < n && self.char_at(p).is_some_and(|c| c.is_whitespace() && c != '\n') {
            p += 1;
        }
        p
    }

    /// Mot sous la position (double-clic).
    pub fn word_at(&self, p: usize) -> (usize, usize) {
        let (mut a, mut b) = (p, p);
        while a > 0 && self.char_at(a - 1).is_some_and(is_word) {
            a -= 1;
        }
        while self.char_at(b).is_some_and(is_word) {
            b += 1;
        }
        if a == b && b < self.len() { (p, p + 1) } else { (a, b) }
    }

    /// Applique une opération de `ops` sur les lignes de la sélection (plus une ligne de contexte
    /// de chaque côté, pour monter/descendre) sans copier tout le document.
    /// Remplace tout le texte par `new` (rechargement depuis le disque) : seul le milieu qui
    /// diffère est remplacé, donc un journal qui grossit ne coûte que la partie ajoutée, et
    /// l'opération reste annulable.
    pub fn set_text(&mut self, new: &str, sel: Sel) {
        let old = self.text();
        self.replace_diff(0, &old, new, sel);
    }

    /// Remplace la zone `old` (qui commence au caractère `start`) par `new`, en ne touchant
    /// que le milieu réellement différent : annulation, recoloration et mise en page restent légères.
    fn replace_diff(&mut self, start: usize, old: &str, new: &str, sel: Sel) {
        let (o, n) = (old.as_bytes(), new.as_bytes());
        let mut pre = o.iter().zip(n).take_while(|(x, y)| x == y).count();
        while !(old.is_char_boundary(pre) && new.is_char_boundary(pre)) {
            pre -= 1;
        }
        let max = o.len().min(n.len()) - pre;
        let mut suf = o.iter().rev().zip(n.iter().rev()).take(max).take_while(|(x, y)| x == y).count();
        while !(old.is_char_boundary(o.len() - suf) && new.is_char_boundary(n.len() - suf)) {
            suf -= 1;
        }
        if pre == o.len() && pre == n.len() {
            self.sel = sel;
            return;
        }
        let a = start + old[..pre].chars().count();
        let b = a + old[pre..o.len() - suf].chars().count();
        self.replace(a, b, &new[pre..n.len() - suf], sel);
    }

    pub fn lines_op(&mut self, f: impl FnOnce(&str, (usize, usize)) -> (String, (usize, usize))) {
        let (a, b) = self.sel.range();
        let last = self.rope.len_lines() - 1;
        let l0 = self.line_of(a).saturating_sub(1);
        let l1 = (self.line_of(b) + 1).min(last);
        let (start, end) = (self.line_start(l0), self.line_end(l1));
        let region = self.slice(start, end);
        let (out, (na, nb)) = f(&region, (a - start, b - start));
        self.replace_diff(start, &region, &out, Sel { anchor: start + na, head: start + nb });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn whole_line_copy_cut_paste() {
        let mut b = Buffer::new("one\ntwo\nthree");
        b.sel = Sel::caret(5); // « t|wo »
        assert_eq!(b.whole_line().as_deref(), Some("two\n"));
        b.cut_line();
        assert_eq!((b.text().as_str(), b.sel.head), ("one\nthree", 4));
        b.paste_line("two\n");
        assert_eq!((b.text().as_str(), b.sel.head), ("one\ntwo\nthree", 8));
        b.sel = Sel::caret(b.len()); // dernière ligne, sans saut de ligne final
        b.cut_line();
        assert_eq!(b.text(), "one\ntwo");
        b.sel = Sel { anchor: 0, head: 2 };
        assert_eq!(b.whole_line(), None);
    }

    use super::*;

    #[test]
    fn multi_cursor_edit_and_undo() {
        let mut b = Buffer::new("ab\ncd\nef");
        b.sel = Sel::caret(0);
        b.extra = vec![Sel::caret(3), Sel::caret(6)];
        b.each_sel(|b, _| b.type_text("X", false));
        b.each_sel(|b, _| b.type_text("Y", false));
        assert_eq!(b.text(), "XYab\nXYcd\nXYef");
        b.undo(); // la frappe groupée s'annule d'un coup
        assert_eq!(b.text(), "ab\ncd\nef");
        b.sel = Sel::caret(0);
        b.extra = vec![Sel::caret(3), Sel::caret(6)];
        b.each_sel(|b, _| b.type_text("X", false));
        assert_eq!(b.text(), "Xab\nXcd\nXef");
        assert_eq!(b.sels(), vec![Sel::caret(1), Sel::caret(5), Sel::caret(9)]);
        b.each_sel(|b, _| b.backspace(false));
        assert_eq!(b.text(), "ab\ncd\nef");
        b.each_sel(|b, i| b.insert(&i.to_string())); // collage réparti : une ligne par curseur
        assert_eq!(b.text(), "0ab\n1cd\n2ef");
        b.undo();
        assert_eq!(b.text(), "ab\ncd\nef");
        assert!(b.extra.is_empty());
    }

    #[test]
    fn normalize_merges_overlaps() {
        let mut b = Buffer::new("hello world");
        b.sel = Sel { anchor: 0, head: 5 };
        b.extra = vec![Sel { anchor: 3, head: 8 }, Sel::caret(10), Sel::caret(10)];
        b.normalize_sels();
        assert_eq!(b.sels(), vec![Sel { anchor: 0, head: 8 }, Sel::caret(10)]);
        assert_eq!(b.copy_text(), "hello wo");
    }

    #[test]
    fn auto_pairs() {
        let mut b = Buffer::new("");
        b.type_text("(", true);
        b.type_text("x", true);
        b.type_text(")", true); // saute le fermant
        assert_eq!((b.text().as_str(), b.sel.head), ("(x)", 3));
        b.type_text("'", true);
        assert_eq!(b.text(), "(x)''");
        assert!(b.backspace_pair());
        assert_eq!(b.text(), "(x)");
        let mut b = Buffer::new("it");
        b.sel = Sel::caret(2);
        b.type_text("'", true); // apostrophe : pas de paire
        assert_eq!(b.text(), "it'");
        b.sel = Sel { anchor: 0, head: 2 };
        b.type_text("[", true); // entoure la sélection
        assert_eq!(b.text(), "[it]'");
    }

    #[test]
    fn block_op_selection() {
        let mut b = Buffer::new("c\nb\na\nz");
        b.sel = Sel { anchor: 0, head: 6 }; // c, b, a (s'arrête au début de "z")
        b.block_op(|s| crate::ops::LineOp::SortAsc.apply(s));
        assert_eq!(b.text(), "a\nb\nc\nz");
        b.sel = Sel::caret(0); // rien de sélectionné : tout le document
        b.block_op(|s| crate::ops::LineOp::SortDesc.apply(s));
        assert_eq!(b.text(), "z\nc\nb\na");
    }

    #[test]
    fn set_text_minimal() {
        let mut b = Buffer::new("héllo\nwörld\n");
        b.set_text("héllo\nwörld\nnew line\n", Sel::caret(0));
        assert_eq!(b.text(), "héllo\nwörld\nnew line\n");
        let c = b.changes.last().unwrap();
        assert_eq!((c.line, c.removed), (2, 0)); // seul l'ajout final a été inséré
        b.set_text("hallo\nwörld\nnew line\n", Sel::caret(0)); // é -> a : multi-octets
        assert_eq!(b.text(), "hallo\nwörld\nnew line\n");
        b.undo();
        assert_eq!(b.text(), "héllo\nwörld\nnew line\n");
    }

    #[test]
    fn typing_groups_and_undo() {
        let mut b = Buffer::new("");
        for c in ["a", "b", "c"] {
            b.insert(c);
        }
        b.insert("\n");
        b.insert("d");
        assert_eq!(b.text(), "abc\nd");
        assert!(b.dirty());
        b.undo();
        assert_eq!(b.text(), "abc\n");
        b.undo();
        assert_eq!(b.text(), "abc");
        b.undo();
        assert_eq!((b.text().as_str(), b.dirty()), ("", false));
        b.redo();
        assert_eq!((b.text().as_str(), b.sel), ("abc", Sel::caret(3)));
    }

    #[test]
    fn save_point_and_changes() {
        let mut b = Buffer::new("x\ny\nz");
        b.sel = Sel { anchor: 1, head: 4 };
        b.insert("Q");
        assert_eq!(b.text(), "xQz");
        assert_eq!(b.changes, vec![Change { line: 0, removed: 2, inserted: 0 }]);
        b.mark_saved();
        assert!(!b.dirty());
        b.undo();
        assert!(b.dirty());
        b.redo();
        assert!(!b.dirty());
    }

    #[test]
    fn lines_op_and_words() {
        let mut b = Buffer::new("a\nbb\ncc\nd");
        b.sel = Sel::caret(3); // dans "bb"
        b.lines_op(|s, sel| crate::ops::move_lines(s, sel, false));
        assert_eq!((b.text().as_str(), b.sel), ("a\ncc\nbb\nd", Sel::caret(6)));
        b.undo();
        assert_eq!(b.text(), "a\nbb\ncc\nd");
        let w = Buffer::new("foo_bar  baz");
        assert_eq!(w.word_right(0), 9);
        assert_eq!(w.word_left(12), 9);
        assert_eq!(w.word_left(9), 0);
        assert_eq!(w.word_at(5), (0, 7));
        assert_eq!(w.line_end(0), 12);
    }
}
