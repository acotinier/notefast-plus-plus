//! Coloration syntaxique pensée pour les gros fichiers :
//! - un thread de fond parcourt le fichier et mémorise l'état syntect toutes les `STEP` lignes ;
//! - l'UI ne colore que les lignes visibles, en repartant du point de reprise le plus proche ;
//! - au-delà de ce que le thread a déjà parcouru, on colore « au mieux » depuis un état neuf
//!   (juste sauf au milieu d'un commentaire de bloc), puis on corrige quand le thread arrive ;
//! - après une frappe, on recolore la ligne touchée et on réutilise la suite dès que l'état converge.

use crate::buffer::Change;
use eframe::egui::Color32;
use ropey::Rope;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use syntect::highlighting::{FontStyle, HighlightIterator, HighlightState, Highlighter, Theme};
use syntect::easy::ScopeRegionIterator;
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

const STEP: usize = 64;
const MAX_CACHE: usize = 20_000;

type State = (ParseState, HighlightState);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Span {
    pub chars: u32,
    pub color: Color32,
    pub italic: bool,
}

struct Entry {
    start: State,
    end: State,
    spans: Arc<Vec<Span>>,
    approx: bool,
}

#[derive(Default)]
struct Shared {
    version: u64,
    checkpoints: Vec<State>, // checkpoints[k] = état au début de la ligne k*STEP
}

// SAFETY: avec le moteur Oniguruma, `ParseState` contient une `onig::Region` (bloc mémoire C sans
// affinité de thread) qui le rend !Send. Ces états sont seulement déplacés ou clonés entre threads,
// jamais utilisés par deux threads à la fois (accès sous le Mutex, ou possession exclusive du Job).
unsafe impl Send for Shared {}
unsafe impl Send for Job {}

struct Job {
    version: u64,
    rope: Rope,
    from: usize, // index de checkpoint
    state: State,
}

pub struct Hl {
    ps: Arc<SyntaxSet>,
    theme: Arc<Theme>,
    syntax: String,
    plain: bool,
    shared: Arc<Mutex<Shared>>,
    tx: Option<Sender<Job>>,
    cache: HashMap<usize, Entry>,
    stale: HashMap<usize, Entry>,
    version: u64,
    need_job: Option<usize>,
    seen_checkpoints: usize,
}

fn syntax<'a>(ps: &'a SyntaxSet, name: &str) -> &'a SyntaxReference {
    ps.find_syntax_by_name(name).unwrap_or_else(|| ps.find_syntax_plain_text())
}

fn fresh(ps: &SyntaxSet, theme: &Theme, name: &str) -> State {
    (ParseState::new(syntax(ps, name)), HighlightState::new(&Highlighter::new(theme), ScopeStack::new()))
}

fn color_line(line: &str, state: &mut State, ps: &SyntaxSet, hl: &Highlighter) -> Vec<Span> {
    let ops = state.0.parse_line(line, ps).unwrap_or_default();
    HighlightIterator::new(&mut state.1, &ops, line, hl)
        .filter(|(_, s)| !s.is_empty())
        .map(|(st, s)| Span {
            chars: s.chars().count() as u32,
            color: Color32::from_rgb(st.foreground.r, st.foreground.g, st.foreground.b),
            italic: st.font_style.contains(FontStyle::ITALIC),
        })
        .collect()
}

fn worker(rx: Receiver<Job>, shared: Arc<Mutex<Shared>>, ps: Arc<SyntaxSet>, theme: Arc<Theme>) {
    let hl = Highlighter::new(&theme);
    let mut next = rx.recv().ok();
    while let Some(mut job) = next.take() {
        let lines = job.rope.len_lines();
        let mut line = job.from * STEP;
        let mut buf = String::new();
        while line < lines {
            // Une modification plus récente annule ce travail.
            if let Ok(j) = rx.try_recv() {
                next = Some(rx.try_iter().last().unwrap_or(j));
                break;
            }
            buf.clear();
            buf.extend(job.rope.line(line).chunks());
            let _ = color_line(&buf, &mut job.state, &ps, &hl);
            line += 1;
            if line % STEP == 0 {
                let mut s = shared.lock().unwrap();
                if s.version != job.version || s.checkpoints.len() != line / STEP {
                    break;
                }
                s.checkpoints.push(job.state.clone());
            }
        }
        if next.is_none() {
            next = rx.recv().ok();
        }
    }
}

impl Hl {
    pub fn new(ps: Arc<SyntaxSet>, theme: Arc<Theme>, syntax: &str) -> Self {
        let plain = syntax == "Plain Text";
        let start = fresh(&ps, &theme, syntax);
        Self {
            shared: Arc::new(Mutex::new(Shared { version: 0, checkpoints: vec![start] })),
            ps,
            theme,
            syntax: syntax.to_owned(),
            plain,
            tx: None,
            cache: HashMap::new(),
            stale: HashMap::new(),
            version: 0,
            need_job: Some(0),
            seen_checkpoints: 1,
        }
    }

    pub fn is_for(&self, syntax: &str, theme: &Arc<Theme>) -> bool {
        self.syntax == syntax && Arc::ptr_eq(&self.theme, theme)
    }

    /// Prend en compte des modifications du texte.
    pub fn on_change(&mut self, c: Change) {
        if self.plain {
            return;
        }
        let delta = c.inserted as isize - c.removed as isize;
        let shift = |l: usize| if l > c.line + c.removed { Some((l as isize + delta) as usize) } else { None };
        // Avant la modification : inchangé. Après : décalé et « à vérifier » (réutilisé si l'état converge).
        let mut stale: HashMap<usize, Entry> = HashMap::new();
        for (l, e) in std::mem::take(&mut self.stale) {
            if l < c.line {
                stale.insert(l, e);
            } else if let Some(n) = shift(l) {
                stale.insert(n, e);
            }
        }
        let cache = std::mem::take(&mut self.cache);
        for (l, e) in cache {
            if l < c.line {
                self.cache.insert(l, e);
            } else if let Some(n) = shift(l) {
                stale.insert(n, e);
            }
        }
        self.stale = stale;
        self.version += 1;
        let cp = c.line / STEP + 1;
        let mut s = self.shared.lock().unwrap();
        s.version = self.version;
        s.checkpoints.truncate(cp);
        self.seen_checkpoints = s.checkpoints.len();
        self.need_job = Some(s.checkpoints.len() - 1);
    }

    /// Tout ce qui suit la ligne donnée est à recolorer (modifications groupées).
    pub fn invalidate_from(&mut self, line: usize) {
        if self.plain {
            return;
        }
        self.cache.retain(|&l, _| l < line);
        self.stale.clear();
        self.version += 1;
        let mut s = self.shared.lock().unwrap();
        s.version = self.version;
        s.checkpoints.truncate(line / STEP + 1);
        self.seen_checkpoints = s.checkpoints.len();
        self.need_job = Some(s.checkpoints.len() - 1);
    }

    /// À appeler une fois par image : relance le thread si besoin, invalide les lignes approximatives.
    pub fn tick(&mut self, rope: &Rope) {
        if self.plain {
            return;
        }
        if let Some(from) = self.need_job.take() {
            let state = self.shared.lock().unwrap().checkpoints[from].clone();
            let tx = self.tx.get_or_insert_with(|| {
                let (tx, rx) = channel();
                let (sh, ps, th) = (self.shared.clone(), self.ps.clone(), self.theme.clone());
                std::thread::Builder::new().name("highlight".into()).spawn(move || worker(rx, sh, ps, th)).unwrap();
                tx
            });
            let _ = tx.send(Job { version: self.version, rope: rope.clone(), from, state });
        }
        let n = self.shared.lock().unwrap().checkpoints.len();
        if n != self.seen_checkpoints {
            self.seen_checkpoints = n;
            self.cache.retain(|&l, e| !e.approx || l >= n * STEP);
        }
        if self.cache.len() > MAX_CACHE {
            self.cache.clear();
        }
    }

    /// Part du fichier déjà parcourue par le thread (1.0 = coloration exacte partout).
/// Commentaires et chaînes des lignes `l0..=l1`, en caractères depuis le début du texte : ce
    /// que vérifie le correcteur dans du code. Analyse depuis le point de reprise le plus proche.
    pub fn prose_ranges(&self, rope: &Rope, l0: usize, l1: usize) -> Vec<(usize, usize)> {
        if self.plain {
            return vec![];
        }
        let (mut state, start) = {
            let sh = self.shared.lock().unwrap();
            // Point de reprise proche, sinon état neuf à la ligne visible : jamais tout le fichier
            // sur le fil de l'interface quand la coloration en arrière-plan n'y est pas encore.
            let k = (l0 / STEP).min(sh.checkpoints.len().saturating_sub(1));
            match sh.checkpoints.get(k) {
                Some(c) if l0 - k * STEP <= 4 * STEP => (c.clone(), k * STEP),
                _ => (fresh(&self.ps, &self.theme, &self.syntax), if l0 <= 4 * STEP { 0 } else { l0 }),
            }
        };
        let (comment, string) = (Scope::new("comment").unwrap(), Scope::new("string").unwrap());
        let regexp = Scope::new("string.regexp").unwrap();
        let mut stack = state.1.path.clone();
        let mut out: Vec<(usize, usize)> = vec![];
        let mut buf = String::new();
        for l in start..=l1.min(rope.len_lines().saturating_sub(1)) {
            buf.clear();
            buf.extend(rope.line(l).chunks());
            let ops = state.0.parse_line(&buf, &self.ps).unwrap_or_default();
            let mut at = rope.line_to_char(l);
            for (text, op) in ScopeRegionIterator::new(&ops, &buf) {
                let _ = stack.apply(op);
                let n = text.chars().count();
                let prose = stack.as_slice().iter().any(|s| (comment.is_prefix_of(*s) || string.is_prefix_of(*s)) && !regexp.is_prefix_of(*s));
                if l >= l0 && prose && n > 0 {
                    match out.last_mut() {
                        Some(last) if last.1 == at => last.1 = at + n,
                        _ => out.push((at, at + n)),
                    }
                }
                at += n;
            }
        }
        out
    }

    pub fn progress(&self, total_lines: usize) -> f32 {
        if self.plain { 1.0 } else { ((self.seen_checkpoints * STEP) as f32 / total_lines.max(1) as f32).min(1.0) }
    }

    pub fn spans(&mut self, rope: &Rope, line: usize) -> Option<Arc<Vec<Span>>> {
        if self.plain {
            return None;
        }
        if let Some(e) = self.cache.get(&line) {
            return Some(e.spans.clone());
        }
        // Point de départ : ligne déjà colorée juste au-dessus, sinon point de reprise, sinon état neuf.
        let cps = self.shared.lock().unwrap().checkpoints.len();
        let lo = line.saturating_sub(STEP);
        let (mut l, mut state, mut approx) = if let Some(k) = (lo..line).rev().find(|k| self.cache.contains_key(k)) {
            let e = &self.cache[&k];
            (k + 1, e.end.clone(), e.approx)
        } else if line / STEP < cps {
            let c = line / STEP;
            (c * STEP, self.shared.lock().unwrap().checkpoints[c].clone(), false)
        } else {
            (line, fresh(&self.ps, &self.theme, &self.syntax), true)
        };
        let hl = Highlighter::new(&self.theme);
        let mut buf = String::new();
        while l <= line {
            let e = match self.stale.remove(&l) {
                Some(e) if e.start == state => e, // l'état a convergé : rien à recalculer
                _ => {
                    buf.clear();
                    buf.extend(rope.line(l).chunks());
                    let start = state.clone();
                    let spans = Arc::new(color_line(&buf, &mut state, &self.ps, &hl));
                    Entry { start, end: state.clone(), spans, approx }
                }
            };
            approx = e.approx;
            state = e.end.clone();
            self.cache.insert(l, e);
            l += 1;
        }
        Some(self.cache[&line].spans.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;

    fn hl() -> Hl {
        let ps = Arc::new(two_face::syntax::extra_newlines());
        let th = Arc::new(syntect::highlighting::ThemeSet::load_defaults().themes["base16-mocha.dark"].clone());
        Hl::new(ps, th, "Rust")
    }

    fn all(h: &mut Hl, b: &Buffer) -> Vec<Vec<Span>> {
        (0..b.rope.len_lines()).map(|l| h.spans(&b.rope, l).unwrap().to_vec()).collect()
    }

    #[test]
    fn incremental_matches_fresh() {
        let src: String = (0..200).map(|i| format!("let x{i} = \"s\"; // c\n")).collect();
        let mut b = Buffer::new(&src);
        let mut h = hl();
        all(&mut h, &b);
        // Ouvre un commentaire de bloc à la ligne 3 : toute la suite change.
        b.sel = crate::buffer::Sel::caret(b.line_start(3));
        b.insert("/*\n");
        for c in b.changes.drain(..) {
            h.on_change(c);
        }
        let inc = all(&mut h, &b);
        assert_eq!(inc, all(&mut hl(), &b));
        b.undo();
        for c in b.changes.drain(..) {
            h.on_change(c);
        }
        assert_eq!(all(&mut h, &b), all(&mut hl(), &b));
    }
}
