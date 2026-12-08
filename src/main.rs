#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Notefast++ : un éditeur de texte inspiré de Notepad++, en Rust.
//! Texte en rope, rendu virtualisé (seules les lignes visibles sont dessinées), coloration en arrière-plan :
//! l'éditeur reste fluide sur des fichiers de plusieurs centaines de Mo.
// ponytail: pas de multi-curseur, vue scindée, macros, plugins, pliage de code ni détection
// de modification externe.

mod buffer;
mod doc;
mod editor;
mod highlight;
mod ops;
mod theme;

use buffer::Sel;
use doc::{Document, Encoding, Eol};
use eframe::egui::{
    self, Button, CentralPanel, FontId, Id, Key, KeyboardShortcut, Modifiers, Panel, Rect, RichText, ScrollArea, Sense, Stroke, TextEdit, ViewportCommand, pos2, vec2,
};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use syntect::highlighting::Theme;
use syntect::parsing::SyntaxSet;

#[derive(Clone, Copy, PartialEq)]
enum Cmd {
    New, Open, Save, SaveAs, SaveAll, Reload, Close, CloseAll, ReopenClosed, NextTab, PrevTab,
    Find, Replace, FindNext, FindPrev, GoTo, Undo, Redo, SelectAll,
    Duplicate, DeleteLine, MoveUp, MoveDown, Comment, Upper, Lower, TrimTrailing,
    ZoomIn, ZoomOut, ZoomReset, Escape,
}

const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };
const CTRL_ALT: Modifiers = Modifiers { alt: true, ..Modifiers::COMMAND };

/// Raccourcis façon Notepad++. Les plus spécifiques d'abord (egui ignore Shift/Alt en trop).
/// Annuler, couper/copier/coller, Tab, flèches… sont gérés par l'éditeur lui-même.
const SHORTCUTS: &[(Modifiers, Key, Cmd)] = &[
    (CTRL_ALT, Key::S, Cmd::SaveAs),
    (CTRL_SHIFT, Key::S, Cmd::SaveAll),
    (CTRL, Key::S, Cmd::Save),
    (CTRL, Key::N, Cmd::New),
    (CTRL, Key::O, Cmd::Open),
    (CTRL_SHIFT, Key::W, Cmd::CloseAll),
    (CTRL, Key::W, Cmd::Close),
    (CTRL_SHIFT, Key::T, Cmd::ReopenClosed),
    (CTRL_SHIFT, Key::Tab, Cmd::PrevTab),
    (CTRL, Key::Tab, Cmd::NextTab),
    (CTRL, Key::PageDown, Cmd::NextTab),
    (CTRL, Key::PageUp, Cmd::PrevTab),
    (CTRL, Key::F, Cmd::Find),
    (CTRL, Key::H, Cmd::Replace),
    (Modifiers::SHIFT, Key::F3, Cmd::FindPrev),
    (Modifiers::NONE, Key::F3, Cmd::FindNext),
    (CTRL, Key::G, Cmd::GoTo),
    (CTRL, Key::D, Cmd::Duplicate),
    (CTRL_SHIFT, Key::L, Cmd::DeleteLine),
    (CTRL_SHIFT, Key::ArrowUp, Cmd::MoveUp),
    (CTRL_SHIFT, Key::ArrowDown, Cmd::MoveDown),
    (CTRL, Key::Q, Cmd::Comment),
    (CTRL_SHIFT, Key::U, Cmd::Upper),
    (CTRL, Key::U, Cmd::Lower),
    (CTRL, Key::Plus, Cmd::ZoomIn),
    (CTRL, Key::Equals, Cmd::ZoomIn),
    (CTRL, Key::Minus, Cmd::ZoomOut),
    (CTRL, Key::Num0, Cmd::ZoomReset),
    (Modifiers::NONE, Key::Escape, Cmd::Escape),
];

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Config {
    docs: Vec<SessDoc>,
    /// Comme Notepad++ : fermer sans rien demander, les documents non enregistrés sont restaurés.
    hot_exit: bool,
    active: usize,
    recent: Vec<PathBuf>,
    font_size: f32,
    wrap: bool,
    line_numbers: bool,
    theme: String,
}

impl Default for Config {
    fn default() -> Self {
        Self { docs: vec![], hot_exit: true, active: 0, recent: vec![], font_size: 14.0, wrap: false, line_numbers: true, theme: theme::THEMES[0].0.into() }
    }
}

/// Un onglet de la session. `backup` : copie du contenu non enregistré (UTF-8, `\n`).
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct SessDoc {
    path: Option<PathBuf>,
    backup: Option<PathBuf>,
    untitled: usize,
    lang: String,
    caret: usize,
    encoding: Encoding,
    eol: Eol,
}

fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from);
    base.join("Notefast++")
}

fn config_path() -> PathBuf {
    data_dir().join("session.json")
}

#[derive(Default)]
struct Find {
    open: bool,
    replace: bool,
    focus: bool,
    what: String,
    with: String,
    case: bool,
    word: bool,
    regex: bool,
}

#[derive(Clone, Copy)]
enum FindAct { Next, Prev, Count, Replace, ReplaceAll, ReplaceAllDocs }

struct App {
    docs: Vec<Document>,
    active: usize,
    next_uid: u64,
    next_untitled: usize,
    cfg: Config,
    syntaxes: Arc<SyntaxSet>,
    themes: theme::Themes,
    /// Thème appliqué à l'interface (on ne recalcule les visuels egui qu'au changement).
    applied: Option<(Arc<Theme>, theme::Palette)>,
    langs: Vec<String>,
    find: Find,
    goto: Option<String>,
    status: String,
    closed: Vec<PathBuf>,
    title: String,
    shown_uid: u64,
    /// uid -> version du buffer déjà copiée dans la sauvegarde de secours.
    backed: HashMap<u64, u64>,
    saver: Option<std::thread::JoinHandle<()>>,
    session_sig: u64,
    last_backup: f64,
    last_disk_check: f64,
    was_focused: bool,
}

fn editor_id(uid: u64) -> Id {
    Id::unique(("editor", uid))
}

fn ask(title: &str, text: &str, buttons: MessageButtons) -> MessageDialogResult {
    MessageDialog::new().set_title(title).set_description(text).set_buttons(buttons).set_level(MessageLevel::Warning).show()
}

fn comment_prefix(lang: &str) -> Option<&'static str> {
    Some(match lang {
        "Rust" | "C" | "C++" | "C#" | "Java" | "JavaScript" | "Go" | "Scala" | "Objective-C" | "Objective-C++" | "D"
        | "Groovy" | "PHP" | "ActionScript" | "TypeScript" | "TypeScriptReact" | "Kotlin" | "Swift" | "Dart"
        | "JavaScript (Babel)" | "Protocol Buffer" | "Zig" => "//",
        "Python" | "Ruby" | "Perl" | "Bourne Again Shell (bash)" | "Shell-Unix-Generic" | "YAML" | "Makefile" | "R"
        | "Graphviz (DOT)" | "TOML" | "Tcl" | "PowerShell" | "Dockerfile" | "Nix" | "Terraform" => "#",
        "SQL" | "Lua" | "Haskell" => "--",
        "Batch File" => "REM",
        "LaTeX" | "TeX" | "Erlang" | "MATLAB" => "%",
        "Lisp" | "Clojure" | "INI" | "Assembly (x86_64)" => ";",
        _ => return None,
    })
}

impl App {
    fn new(cc: &eframe::CreationContext) -> Self {
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let cfg: Config = std::fs::read(config_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        // two-face : jeu de syntaxes de `bat` (TOML, TypeScript, PowerShell, INI, Dockerfile…).
        let syntaxes = two_face::syntax::extra_newlines();
        let mut langs: Vec<String> = syntaxes.syntaxes().iter().map(|s| s.name.clone()).collect();
        langs.sort_by_key(|l| l.to_lowercase());
        langs.dedup();
        theme::install_fonts(&cc.egui_ctx);
        let mut app = Self {
            docs: vec![],
            active: 0,
            next_uid: 1,
            next_untitled: 1,
            cfg,
            syntaxes: Arc::new(syntaxes),
            themes: theme::Themes::new(),
            applied: None,
            langs,
            find: Find::default(),
            goto: None,
            status: String::new(),
            closed: vec![],
            title: String::new(),
            shown_uid: 0,
            backed: HashMap::new(),
            saver: None,
            session_sig: 0,
            last_backup: 0.0,
            last_disk_check: 0.0,
            was_focused: true,
        };
        let active = app.cfg.active;
        for sd in std::mem::take(&mut app.cfg.docs) {
            app.restore_doc(sd);
        }
        let restored = app.docs.len();
        let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
        for p in &args {
            app.open_path(p);
        }
        if app.docs.is_empty() {
            app.new_doc();
        } else if args.is_empty() {
            app.active = active.min(restored.saturating_sub(1));
        }
        app
    }

    fn restore_doc(&mut self, sd: SessDoc) {
        let uid = self.next_uid;
        let doc = match &sd.backup {
            Some(b) => Document::restore(uid, sd.untitled, sd.path.clone(), b, sd.encoding, sd.eol).ok(),
            None => sd.path.as_deref().filter(|p| p.exists()).and_then(|p| Document::load(uid, p).ok()),
        };
        let Some(mut d) = doc else { return };
        self.next_uid += 1;
        self.next_untitled = self.next_untitled.max(sd.untitled + 1);
        d.lang = match (&d.path, sd.lang.is_empty()) {
            (Some(p), true) => self.detect_lang(p, &d.buf.line_text(0)),
            _ => sd.lang,
        };
        d.buf.sel = Sel::caret(sd.caret.min(d.buf.len()));
        d.view.scroll_to_caret = true;
        self.docs.push(d);
    }

    /// Enregistre la session (onglets, réglages) et les copies de secours des documents non
    /// enregistrés. Écriture dans un thread (la rope se clone en O(1)) ; `wait` à la fermeture.
    fn save_session(&mut self, wait: bool) {
        if let Some(h) = self.saver.take() {
            if wait {
                let _ = h.join();
            } else if !h.is_finished() {
                self.saver = Some(h);
                return;
            }
        }
        let dir = data_dir().join("backup");
        let (mut jobs, mut keep, mut docs, mut active) = (vec![], HashSet::new(), vec![], 0);
        for (i, d) in self.docs.iter().enumerate() {
            let backup = (self.cfg.hot_exit && d.dirty()).then(|| dir.join(format!("{}.txt", d.uid)));
            if d.path.is_none() && backup.is_none() {
                continue;
            }
            if let Some(b) = &backup {
                keep.insert(b.clone());
                if self.backed.insert(d.uid, d.buf.version) != Some(d.buf.version) {
                    jobs.push((b.clone(), d.buf.rope.clone()));
                }
            }
            if i <= self.active {
                active = docs.len();
            }
            let (untitled, lang, caret) = (d.untitled, d.lang.clone(), d.buf.sel.head);
            docs.push(SessDoc { path: d.path.clone(), backup, untitled, lang, caret, encoding: d.encoding, eol: d.eol });
        }
        self.cfg.docs = docs;
        self.cfg.active = active;
        let json = serde_json::to_vec_pretty(&self.cfg).unwrap();
        self.cfg.docs.clear();
        let task = move || {
            let _ = std::fs::create_dir_all(&dir);
            for (p, rope) in jobs {
                if let Ok(f) = std::fs::File::create(&p) {
                    let mut w = std::io::BufWriter::new(f);
                    for c in rope.chunks() {
                        let _ = w.write_all(c.as_bytes());
                    }
                }
            }
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                if !keep.contains(&e.path()) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            // Écriture atomique : un plantage pendant l'écriture ne corrompt pas la session.
            let p = config_path();
            let tmp = p.with_extension("tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &p);
            }
        };
        if wait {
            task();
        } else {
            self.saver = Some(std::thread::spawn(task));
        }
    }

    /// Fichiers modifiés par un autre programme : rechargés si intacts ici, sinon on demande.
    fn check_disk(&mut self) {
        for i in 0..self.docs.len() {
            if !self.docs[i].changed_on_disk() {
                continue;
            }
            let p = self.docs[i].path.clone().unwrap();
            if !p.exists() {
                let d = &mut self.docs[i];
                d.mtime = None; // on ne prévient qu'une fois
                d.buf.mark_dirty();
                self.status = format!("« {} » a été supprimé ou déplacé par un autre programme", d.title());
                continue;
            }
            let reload = !self.docs[i].dirty() || {
                self.active = i;
                let msg = format!("« {} » a été modifié par un autre programme.\n\nRecharger ? Vos modifications seront remplacées (Ctrl+Z pour revenir).", p.display());
                ask("Fichier modifié", &msg, MessageButtons::YesNo) == MessageDialogResult::Yes
            };
            let d = &mut self.docs[i];
            if !reload {
                d.mtime = doc::mtime(&p);
                continue;
            }
            self.status = match d.reload() {
                Ok(()) => format!("Rechargé : {} (modifié par un autre programme)", d.title()),
                Err(e) => format!("Rechargement impossible : {e}"),
            };
        }
    }

    fn doc(&self) -> &Document {
        &self.docs[self.active]
    }

    fn doc_mut(&mut self) -> &mut Document {
        &mut self.docs[self.active]
    }

    fn focus_editor(&self, ctx: &egui::Context) {
        ctx.memory_mut(|m| m.request_focus(editor_id(self.doc().uid)));
    }

    fn new_doc(&mut self) {
        self.docs.push(Document::new(self.next_uid, self.next_untitled));
        self.next_uid += 1;
        self.next_untitled += 1;
        self.active = self.docs.len() - 1;
    }

    fn detect_lang(&self, path: &Path, first_line: &str) -> String {
        let ps = &self.syntaxes;
        let ext = path.extension().map(|e| e.to_string_lossy().to_string());
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        ext.and_then(|e| ps.find_syntax_by_extension(&e))
            .or_else(|| ps.find_syntax_by_extension(&name))
            .or_else(|| ps.find_syntax_by_first_line(first_line))
            .map_or_else(|| "Plain Text".into(), |s| s.name.clone())
    }

    fn add_recent(&mut self, p: &Path) {
        self.cfg.recent.retain(|r| r != p);
        self.cfg.recent.insert(0, p.to_owned());
        self.cfg.recent.truncate(15);
    }

    fn open_path(&mut self, p: &Path) {
        let p = std::path::absolute(p).unwrap_or_else(|_| p.to_owned());
        if let Some(i) = self.docs.iter().position(|d| d.path.as_deref() == Some(&p)) {
            self.active = i;
            return;
        }
        match Document::load(self.next_uid, &p) {
            Ok(mut d) => {
                self.next_uid += 1;
                d.lang = self.detect_lang(&p, &d.buf.line_text(0));
                // Comme Notepad++ : un "new 1" vide et intact est remplacé.
                let replace = self.docs.get(self.active).is_some_and(|c| c.path.is_none() && !c.dirty() && c.buf.len() == 0);
                if replace {
                    self.docs[self.active] = d;
                } else {
                    self.docs.push(d);
                    self.active = self.docs.len() - 1;
                }
                self.add_recent(&p);
            }
            Err(e) => self.status = format!("Impossible d'ouvrir {} : {e}", p.display()),
        }
    }

    /// false si l'utilisateur a annulé ou si l'écriture a échoué.
    fn save(&mut self, i: usize, save_as: bool) -> bool {
        let path = match (&self.docs[i].path, save_as) {
            (Some(p), false) => p.clone(),
            _ => {
                let d = &self.docs[i];
                let mut dlg = FileDialog::new().set_file_name(d.title());
                if let Some(dir) = d.path.as_ref().and_then(|p| p.parent()) {
                    dlg = dlg.set_directory(dir);
                }
                match dlg.save_file() {
                    Some(p) => p,
                    None => return false,
                }
            }
        };
        match self.docs[i].save_to(&path) {
            Ok(()) => {
                if save_as || self.docs[i].lang == "Plain Text" {
                    self.docs[i].lang = self.detect_lang(&path, &self.docs[i].buf.line_text(0));
                }
                self.add_recent(&path);
                self.status = format!("Enregistré : {}", path.display());
                true
            }
            Err(e) => {
                ask("Erreur d'enregistrement", &e, MessageButtons::Ok);
                false
            }
        }
    }

    /// Demande quoi faire d'un document modifié. false = annuler.
    fn confirm_close(&mut self, i: usize) -> bool {
        if !self.docs[i].dirty() {
            return true;
        }
        self.active = i;
        let msg = format!("Enregistrer les modifications de « {} » ?", self.docs[i].title());
        match ask("Notefast++", &msg, MessageButtons::YesNoCancel) {
            MessageDialogResult::Yes => self.save(i, false),
            MessageDialogResult::No => true,
            _ => false,
        }
    }

    fn close(&mut self, i: usize) -> bool {
        if !self.confirm_close(i) {
            return false;
        }
        let d = self.docs.remove(i);
        if let Some(p) = d.path {
            self.closed.push(p);
        }
        if self.active > i || self.active >= self.docs.len() {
            self.active = self.active.saturating_sub(1);
        }
        if self.docs.is_empty() {
            self.new_doc();
        }
        true
    }

    /// Opération sur les lignes de la sélection (Ctrl+D, Ctrl+Q…).
    fn lines_op(&mut self, ctx: &egui::Context, f: impl FnOnce(&str, (usize, usize)) -> (String, (usize, usize))) {
        let d = self.doc_mut();
        d.buf.lines_op(f);
        d.view.scroll_to_caret = true;
        self.focus_editor(ctx);
    }

    fn regex(&mut self) -> Option<regex::Regex> {
        if self.find.what.is_empty() {
            return None;
        }
        let o = ops::SearchOpts { case: self.find.case, word: self.find.word, regex: self.find.regex };
        ops::build_regex(&self.find.what, &o).map_err(|e| self.status = format!("Regex invalide : {e}")).ok()
    }

    fn find_act(&mut self, ctx: &egui::Context, act: FindAct) {
        let Some(re) = self.regex() else {
            if self.find.what.is_empty() {
                self.open_find(ctx, false);
            }
            return;
        };
        let (with, rx) = (self.find.with.clone(), self.find.regex);
        let d = self.doc_mut();
        match act {
            FindAct::Next | FindAct::Prev => {
                let text = d.search_text();
                let (a, b) = d.buf.sel.range();
                let bytes = (d.buf.rope.char_to_byte(a), d.buf.rope.char_to_byte(b));
                match ops::find(&text, &re, bytes, matches!(act, FindAct::Next)) {
                    Some((x, y)) => {
                        // L'éditeur peint la sélection même sans focus : le focus reste dans le dialogue.
                        d.buf.sel = Sel { anchor: d.buf.rope.byte_to_char(x), head: d.buf.rope.byte_to_char(y) };
                        d.view.scroll_to_caret = true;
                        self.status.clear();
                    }
                    None => self.status = format!("Introuvable : « {} »", self.find.what),
                }
            }
            FindAct::Count => {
                let n = re.find_iter(&d.search_text()).count();
                self.status = format!("{n} occurrence(s)");
            }
            FindAct::Replace => {
                // Remplace l'occurrence sélectionnée (si c'en est une), puis passe à la suivante.
                let (a, b) = d.buf.sel.range();
                let selected = d.buf.selected();
                if a != b && re.find(&selected).is_some_and(|m| m.start() == 0 && m.end() == selected.len()) {
                    let (rep, _) = ops::replace_all(&selected, &re, &with, rx);
                    let end = a + rep.chars().count();
                    d.buf.replace(a, b, &rep, Sel::caret(end));
                }
                self.find_act(ctx, FindAct::Next);
            }
            FindAct::ReplaceAll | FindAct::ReplaceAllDocs => {
                let range = if matches!(act, FindAct::ReplaceAll) { self.active..self.active + 1 } else { 0..self.docs.len() };
                let mut total = 0;
                for d in &mut self.docs[range] {
                    let (t, n) = ops::replace_all(&d.search_text(), &re, &with, rx);
                    if n > 0 {
                        let head = d.buf.sel.head.min(t.chars().count());
                        let len = d.buf.len();
                        d.buf.replace(0, len, &t, Sel::caret(head));
                        total += n;
                    }
                }
                self.status = format!("{total} occurrence(s) remplacée(s)");
            }
        }
    }

    fn open_find(&mut self, ctx: &egui::Context, replace: bool) {
        self.find.open = true;
        self.find.replace = replace;
        self.find.focus = true;
        // L'éditeur lâche le focus dès cette image, sinon il avale la 1re frappe.
        ctx.memory_mut(|m| m.surrender_focus(editor_id(self.doc().uid)));
    }

    fn run(&mut self, ctx: &egui::Context, cmd: Cmd) {
        match cmd {
            Cmd::New => self.new_doc(),
            Cmd::Open => {
                let dir = self.doc().path.as_ref().and_then(|p| p.parent()).map(Path::to_owned);
                let dlg = dir.map_or_else(FileDialog::new, |d| FileDialog::new().set_directory(d));
                for p in dlg.pick_files().unwrap_or_default() {
                    self.open_path(&p);
                }
            }
            Cmd::Save => {
                self.save(self.active, false);
            }
            Cmd::SaveAs => {
                self.save(self.active, true);
            }
            Cmd::SaveAll => {
                for i in 0..self.docs.len() {
                    if self.docs[i].dirty() && !self.save(i, false) {
                        break;
                    }
                }
            }
            Cmd::Reload => {
                let d = self.doc();
                if d.path.is_some() {
                    if d.dirty() && ask("Recharger", "Remplacer vos modifications par le contenu du disque ? (Ctrl+Z pour revenir)", MessageButtons::YesNo) != MessageDialogResult::Yes {
                        return;
                    }
                    if let Err(e) = self.doc_mut().reload() {
                        self.status = format!("Rechargement impossible : {e}");
                    }
                }
            }
            Cmd::Close => {
                self.close(self.active);
            }
            Cmd::CloseAll => {
                while self.docs.len() > 1 || self.doc().path.is_some() || self.doc().dirty() {
                    if !self.close(self.docs.len() - 1) {
                        break;
                    }
                }
            }
            Cmd::ReopenClosed => {
                if let Some(p) = self.closed.pop() {
                    self.open_path(&p);
                }
            }
            Cmd::NextTab => self.active = (self.active + 1) % self.docs.len(),
            Cmd::PrevTab => self.active = (self.active + self.docs.len() - 1) % self.docs.len(),
            Cmd::Find | Cmd::Replace => {
                // Pré-remplit avec la sélection courante (si elle tient sur une ligne).
                let (a, b) = self.doc().buf.sel.range();
                if b > a && b - a <= 500 {
                    let s = self.doc().buf.selected();
                    if !s.contains('\n') {
                        self.find.what = s;
                    }
                }
                self.open_find(ctx, cmd == Cmd::Replace);
            }
            Cmd::FindNext => self.find_act(ctx, FindAct::Next),
            Cmd::FindPrev => self.find_act(ctx, FindAct::Prev),
            Cmd::GoTo => self.goto = Some(String::new()),
            Cmd::Undo | Cmd::Redo | Cmd::SelectAll => {
                let d = self.doc_mut();
                match cmd {
                    Cmd::Undo => d.buf.undo(),
                    Cmd::Redo => d.buf.redo(),
                    _ => d.buf.sel = Sel { anchor: 0, head: d.buf.len() },
                }
                d.view.scroll_to_caret = true;
                self.focus_editor(ctx);
            }
            Cmd::Duplicate => self.lines_op(ctx, ops::duplicate_lines),
            Cmd::DeleteLine => self.lines_op(ctx, ops::delete_lines),
            Cmd::MoveUp => self.lines_op(ctx, |s, sel| ops::move_lines(s, sel, true)),
            Cmd::MoveDown => self.lines_op(ctx, |s, sel| ops::move_lines(s, sel, false)),
            Cmd::Comment => match comment_prefix(&self.doc().lang) {
                Some(p) => self.lines_op(ctx, |s, sel| ops::toggle_comment(s, sel, p)),
                None => self.status = format!("Pas de commentaire ligne connu pour « {} »", self.doc().lang),
            },
            Cmd::Upper => self.lines_op(ctx, |s, sel| ops::map_selection(s, sel, str::to_uppercase)),
            Cmd::Lower => self.lines_op(ctx, |s, sel| ops::map_selection(s, sel, str::to_lowercase)),
            Cmd::TrimTrailing => {
                let d = self.doc_mut();
                let t = ops::trim_trailing(&d.search_text());
                if t.len() != d.buf.rope.len_bytes() {
                    let head = d.buf.sel.head.min(t.chars().count());
                    let len = d.buf.len();
                    d.buf.replace(0, len, &t, Sel::caret(head));
                }
            }
            Cmd::ZoomIn => self.cfg.font_size = (self.cfg.font_size + 1.0).min(72.0),
            Cmd::ZoomOut => self.cfg.font_size = (self.cfg.font_size - 1.0).max(6.0),
            Cmd::ZoomReset => self.cfg.font_size = 14.0,
            Cmd::Escape => {
                if self.find.open || self.goto.is_some() {
                    self.focus_editor(ctx);
                }
                self.find.open = false;
                self.goto = None;
            }
        }
    }

    fn shortcut_text(ctx: &egui::Context, cmd: Cmd) -> String {
        SHORTCUTS.iter().find(|s| s.2 == cmd).map(|&(m, k, _)| ctx.format_shortcut(&KeyboardShortcut::new(m, k))).unwrap_or_default()
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui, cmds: &mut Vec<Cmd>) {
        let ctx = ui.ctx().clone();
        let item = |ui: &mut egui::Ui, label: &str, cmd: Cmd, cmds: &mut Vec<Cmd>| {
            let sc = match cmd {
                Cmd::Undo => "Ctrl+Z".into(),
                Cmd::Redo => "Ctrl+Y".into(),
                Cmd::SelectAll => "Ctrl+A".into(),
                _ => Self::shortcut_text(&ctx, cmd),
            };
            if ui.add(Button::new(label).shortcut_text(sc)).clicked() {
                cmds.push(cmd);
            }
        };
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Fichier", |ui| {
                item(ui, "Nouveau", Cmd::New, cmds);
                item(ui, "Ouvrir…", Cmd::Open, cmds);
                ui.menu_button("Fichiers récents", |ui| {
                    let mut open = None;
                    for p in &self.cfg.recent {
                        if ui.button(p.display().to_string()).clicked() {
                            open = Some(p.clone());
                        }
                    }
                    if self.cfg.recent.is_empty() {
                        ui.label("(aucun)");
                    } else if ui.button("Vider la liste").clicked() {
                        self.cfg.recent.clear();
                    }
                    if let Some(p) = open {
                        self.open_path(&p);
                    }
                });
                item(ui, "Rouvrir le dernier fermé", Cmd::ReopenClosed, cmds);
                item(ui, "Recharger depuis le disque", Cmd::Reload, cmds);
                ui.separator();
                item(ui, "Enregistrer", Cmd::Save, cmds);
                item(ui, "Enregistrer sous…", Cmd::SaveAs, cmds);
                item(ui, "Tout enregistrer", Cmd::SaveAll, cmds);
                ui.separator();
                item(ui, "Fermer", Cmd::Close, cmds);
                item(ui, "Tout fermer", Cmd::CloseAll, cmds);
                ui.separator();
                if ui.add(Button::new("Quitter").shortcut_text("Alt+F4")).clicked() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            });
            ui.menu_button("Édition", |ui| {
                item(ui, "Annuler", Cmd::Undo, cmds);
                item(ui, "Rétablir", Cmd::Redo, cmds);
                item(ui, "Tout sélectionner", Cmd::SelectAll, cmds);
                ui.separator();
                item(ui, "Dupliquer la ligne", Cmd::Duplicate, cmds);
                item(ui, "Supprimer la ligne", Cmd::DeleteLine, cmds);
                item(ui, "Monter la ligne", Cmd::MoveUp, cmds);
                item(ui, "Descendre la ligne", Cmd::MoveDown, cmds);
                ui.separator();
                item(ui, "Commenter / décommenter", Cmd::Comment, cmds);
                item(ui, "MAJUSCULES", Cmd::Upper, cmds);
                item(ui, "minuscules", Cmd::Lower, cmds);
                item(ui, "Supprimer les espaces de fin", Cmd::TrimTrailing, cmds);
                ui.separator();
                ui.menu_button("Conversion des fins de ligne", |ui| {
                    let d = &mut self.docs[self.active];
                    for eol in Eol::ALL {
                        if ui.radio(d.eol == eol, eol.name()).clicked() && d.eol != eol {
                            d.eol = eol;
                            d.buf.mark_dirty();
                        }
                    }
                });
            });
            ui.menu_button("Recherche", |ui| {
                item(ui, "Rechercher…", Cmd::Find, cmds);
                item(ui, "Remplacer…", Cmd::Replace, cmds);
                item(ui, "Suivant", Cmd::FindNext, cmds);
                item(ui, "Précédent", Cmd::FindPrev, cmds);
                item(ui, "Aller à la ligne…", Cmd::GoTo, cmds);
            });
            ui.menu_button("Affichage", |ui| {
                ui.checkbox(&mut self.cfg.wrap, "Retour automatique à la ligne");
                ui.checkbox(&mut self.cfg.line_numbers, "Numéros de ligne");
                ui.menu_button("Thème", |ui| {
                    for (i, (name, _)) in theme::THEMES.iter().enumerate() {
                        if i == 0 || i == theme::FIRST_LIGHT {
                            ui.label(RichText::new(if i == 0 { "Sombres" } else { "Clairs" }).small().weak());
                        }
                        if ui.radio(self.cfg.theme == *name, *name).clicked() {
                            self.cfg.theme = (*name).into();
                        }
                    }
                });
                ui.separator();
                item(ui, "Zoom +", Cmd::ZoomIn, cmds);
                item(ui, "Zoom -", Cmd::ZoomOut, cmds);
                item(ui, "Zoom par défaut", Cmd::ZoomReset, cmds);
            });
            ui.menu_button("Paramètres", |ui| {
                ui.checkbox(&mut self.cfg.hot_exit, "Mémoriser les documents non enregistrés")
                    .on_hover_text("Fermer sans confirmation : les onglets non enregistrés (même « new 1 ») sont restaurés au prochain lancement, et sauvegardés toutes les 5 s en cas de plantage.");
            });
            ui.menu_button("Encodage", |ui| {
                let d = &mut self.docs[self.active];
                ui.label(RichText::new("Convertir en :").weak());
                for enc in Encoding::ALL {
                    if ui.radio(d.encoding == enc, enc.name()).clicked() && d.encoding != enc {
                        d.encoding = enc;
                        d.buf.mark_dirty();
                    }
                }
            });
            ui.menu_button("Langage", |ui| {
                let mut letter = None;
                let langs = &self.langs;
                let current = &mut self.docs[self.active].lang;
                // Regroupé par initiale, comme dans Notepad++.
                for (i, l) in langs.iter().enumerate() {
                    let c = l.chars().next().unwrap_or('?').to_ascii_uppercase();
                    if letter == Some(c) {
                        continue;
                    }
                    letter = Some(c);
                    ui.menu_button(c.to_string(), |ui| {
                        for l in langs[i..].iter().take_while(|l| l.chars().next().unwrap_or('?').to_ascii_uppercase() == c) {
                            if ui.radio(current == l, l.as_str()).clicked() {
                                *current = l.clone();
                            }
                        }
                    });
                }
            });
        });
    }

    fn pal(&self) -> theme::Palette {
        self.applied.as_ref().unwrap().1
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let (mut close, mut new) = (None, false);
        ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let font = FontId::proportional(13.5);
                let pointer = ui.input(|i| i.pointer.hover_pos());
                for (i, d) in self.docs.iter().enumerate() {
                    let active = i == self.active;
                    let color = if active { pal.fg } else { pal.muted };
                    let galley = ui.painter().layout_no_wrap(d.title(), font.clone(), color);
                    let (rect, r) = ui.allocate_exact_size(vec2(galley.size().x + 46.0, 32.0), Sense::click());
                    let p = ui.painter();
                    let bg = if active { pal.bg } else if r.hovered() { theme::mix(pal.panel, pal.fg, 0.06) } else { pal.panel };
                    p.rect_filled(rect, egui::CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 }, bg);
                    if active {
                        p.rect_filled(Rect::from_min_size(rect.min + vec2(6.0, 0.0), vec2(rect.width() - 12.0, 2.0)), 1.0, pal.accent);
                    }
                    p.galley(pos2(rect.left() + 14.0, rect.center().y - galley.size().y / 2.0), galley, color);
                    let x = Rect::from_center_size(pos2(rect.right() - 17.0, rect.center().y), vec2(18.0, 18.0));
                    let over_x = pointer.is_some_and(|q| x.contains(q));
                    if d.dirty() && !over_x {
                        p.circle_filled(x.center(), 4.0, pal.dirty);
                    } else if active || r.hovered() {
                        if over_x {
                            p.rect_filled(x, 4.0, theme::mix(bg, pal.fg, 0.15));
                        }
                        let (c, k) = (x.center(), 4.0);
                        let st = Stroke::new(1.4, if over_x { pal.fg } else { pal.muted });
                        p.line_segment([c - vec2(k, k), c + vec2(k, k)], st);
                        p.line_segment([c + vec2(-k, k), c + vec2(k, -k)], st);
                    }
                    if r.clicked() {
                        if over_x { close = Some(i) } else { self.active = i }
                    }
                    if r.middle_clicked() {
                        close = Some(i);
                    }
                    if let Some(path) = &d.path {
                        r.on_hover_text(path.display().to_string());
                    }
                }
                let (rect, r) = ui.allocate_exact_size(vec2(30.0, 32.0), Sense::click());
                if r.hovered() {
                    ui.painter().rect_filled(rect.shrink(4.0), 5.0, theme::mix(pal.panel, pal.fg, 0.10));
                }
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "+", FontId::proportional(18.0), pal.muted);
                new = r.on_hover_text("Nouveau (Ctrl+N)").clicked();
                // Double-clic dans la zone vide de la barre : nouveau document, comme Notepad++.
                let rest = ui.available_rect_before_wrap();
                new |= ui.allocate_rect(rest, Sense::click()).double_clicked();
            });
        });
        if let Some(i) = close {
            self.close(i);
        }
        if new {
            self.new_doc();
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let d = &self.docs[self.active];
        let b = &d.buf;
        let (sa, sb) = b.sel.range();
        let line = b.line_of(b.sel.head);
        let col = editor::dcol_of(&b.line_text(line), b.sel.head - b.line_start(line)) + 1;
        let sel_lines = b.line_of(sb) - b.line_of(sa) + 1;
        let size = format!("{} lignes · {}", b.rope.len_lines(), human_size(b.rope.len_bytes()));
        let progress = d.view.hl.as_ref().map(|h| h.progress(b.rope.len_lines()));
        let weak = |t: String| RichText::new(t).color(pal.muted).size(12.5);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            ui.label(weak(format!("Ln {}, Col {}", line + 1, col)));
            if sb > sa {
                ui.label(weak(format!("{} sélectionné(s), {sel_lines} ligne(s)", sb - sa)));
            }
            ui.label(weak(size));
            if let Some(p) = progress {
                if p < 1.0 {
                    ui.add(egui::ProgressBar::new(p).desired_width(90.0).desired_height(10.0).fill(pal.accent.gamma_multiply(0.7)))
                        .on_hover_text("Coloration syntaxique en arrière-plan");
                }
            }
            if !self.status.is_empty() {
                ui.label(RichText::new(&self.status).color(pal.accent).size(12.5));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let d = &mut self.docs[self.active];
                ui.menu_button(weak(d.lang.clone()), |ui| {
                    ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                        for l in &self.langs {
                            if ui.radio(d.lang == *l, l.as_str()).clicked() {
                                d.lang = l.clone();
                            }
                        }
                    });
                });
                ui.menu_button(weak(d.encoding.name().into()), |ui| {
                    for enc in Encoding::ALL {
                        if ui.radio(d.encoding == enc, enc.name()).clicked() && d.encoding != enc {
                            d.encoding = enc;
                            d.buf.mark_dirty();
                        }
                    }
                });
                ui.menu_button(weak(d.eol.name().into()), |ui| {
                    for eol in Eol::ALL {
                        if ui.radio(d.eol == eol, eol.name()).clicked() && d.eol != eol {
                            d.eol = eol;
                            d.buf.mark_dirty();
                        }
                    }
                });
                ui.label(weak(format!("{:.0} %", self.cfg.font_size / 14.0 * 100.0)));
            });
        });
    }

    fn editor(&mut self, ui: &mut egui::Ui) {
        let theme = self.applied.as_ref().unwrap().0.clone();
        let d = &mut self.docs[self.active];
        let id = editor_id(d.uid);
        // Changement d'onglet (clic, Ctrl+Tab, Ctrl+N…) : on peut taper tout de suite.
        if std::mem::replace(&mut self.shown_uid, d.uid) != d.uid {
            ui.memory_mut(|m| m.request_focus(id));
        }
        if !d.view.hl.as_ref().is_some_and(|h| h.is_for(&d.lang, &theme)) {
            d.view.hl = Some(highlight::Hl::new(self.syntaxes.clone(), theme.clone(), &d.lang));
        }
        let set = editor::Settings { font_size: self.cfg.font_size, wrap: self.cfg.wrap, line_numbers: self.cfg.line_numbers, theme: &theme };
        d.view.show(ui, id, &mut d.buf, &set);
    }

    fn windows(&mut self, ctx: &egui::Context) {
        let mut act = None;
        let mut open = self.find.open;
        let title = if self.find.replace { "Remplacer" } else { "Rechercher" };
        egui::Window::new(title).id(Id::unique("find")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            let f = &mut self.find;
            ui.horizontal(|ui| {
                ui.selectable_value(&mut f.replace, false, "Rechercher");
                ui.selectable_value(&mut f.replace, true, "Remplacer");
            });
            egui::Grid::new("find_grid").num_columns(2).show(ui, |ui| {
                ui.label("Rechercher :");
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                let r = ui.add(TextEdit::singleline(&mut f.what).id(Id::unique("find_what")).desired_width(260.0));
                if std::mem::take(&mut f.focus) {
                    r.request_focus();
                }
                if enter && (r.has_focus() || r.lost_focus()) {
                    act = Some(if ui.input(|i| i.modifiers.shift) { FindAct::Prev } else { FindAct::Next });
                    r.request_focus(); // Entrée suivante = occurrence suivante
                }
                ui.end_row();
                if f.replace {
                    ui.label("Remplacer par :");
                    ui.add(TextEdit::singleline(&mut f.with).desired_width(260.0));
                    ui.end_row();
                }
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut f.case, "Respecter la casse");
                ui.checkbox(&mut f.word, "Mot entier");
                ui.checkbox(&mut f.regex, "Expression régulière");
            });
            ui.horizontal(|ui| {
                if ui.button("◀ Précédent").clicked() {
                    act = Some(FindAct::Prev);
                }
                if ui.button("Suivant ▶").clicked() {
                    act = Some(FindAct::Next);
                }
                if ui.button("Compter").clicked() {
                    act = Some(FindAct::Count);
                }
            });
            if f.replace {
                ui.horizontal(|ui| {
                    if ui.button("Remplacer").clicked() {
                        act = Some(FindAct::Replace);
                    }
                    if ui.button("Tout remplacer").clicked() {
                        act = Some(FindAct::ReplaceAll);
                    }
                    if ui.button("Tout remplacer (tous les onglets)").clicked() {
                        act = Some(FindAct::ReplaceAllDocs);
                    }
                });
            }
            if !self.status.is_empty() {
                ui.label(RichText::new(&self.status).weak());
            }
        });
        self.find.open &= open;
        if let Some(a) = act {
            self.find_act(ctx, a);
        }

        if let Some(mut line) = self.goto.take() {
            let mut keep = true;
            let mut go = false;
            let total = self.doc().buf.rope.len_lines();
            egui::Window::new("Aller à la ligne").collapsible(false).resizable(false).open(&mut keep).show(ctx, |ui| {
                ui.label(format!("Ligne (1 - {total}) :"));
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                let r = ui.text_edit_singleline(&mut line);
                r.request_focus();
                go = enter || ui.button("Aller").clicked();
            });
            if go {
                if let Ok(n) = line.trim().parse::<usize>() {
                    let d = self.doc_mut();
                    let c = d.buf.line_start(n.clamp(1, total) - 1);
                    d.buf.sel = Sel::caret(c);
                    d.view.scroll_to_caret = true;
                    self.focus_editor(ctx);
                }
            } else if keep {
                self.goto = Some(line);
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let th = self.themes.get(&self.cfg.theme);
        if !self.applied.as_ref().is_some_and(|a| Arc::ptr_eq(&a.0, &th)) {
            let pal = theme::Palette::of(&th);
            theme::apply(&ctx, &pal);
            self.applied = Some((th, pal));
        }

        // Raccourcis consommés AVANT que l'éditeur ne voie les touches, et exécutés tout de suite
        // pour que le focus (ex. champ Rechercher) change avant que l'éditeur ne lise la frappe.
        let keys: Vec<Cmd> =
            ctx.input_mut(|i| SHORTCUTS.iter().filter(|&&(m, k, _)| i.consume_key(m, k)).map(|s| s.2).collect());
        let mut cmds = vec![];
        let zoom = ctx.input(|i| i.zoom_delta());
        if zoom > 1.0 {
            cmds.push(Cmd::ZoomIn);
        } else if zoom < 1.0 {
            cmds.push(Cmd::ZoomOut);
        }
        for c in keys {
            self.run(&ctx, c);
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        for p in dropped.iter().filter(|p| p.is_file()) {
            self.open_path(p);
        }

        let pal = self.pal();
        let bar = |m: egui::Margin| egui::Frame::NONE.fill(pal.panel).inner_margin(m);
        Panel::top("menu").frame(bar(egui::Margin::symmetric(6, 3))).show_separator_line(false).show(ui, |ui| self.menu_bar(ui, &mut cmds));
        Panel::top("tabs").frame(bar(egui::Margin { left: 6, right: 6, top: 2, bottom: 0 })).show_separator_line(false).show(ui, |ui| self.tabs(ui));
        Panel::bottom("status").frame(bar(egui::Margin::symmetric(10, 4))).show_separator_line(false).show(ui, |ui| self.status_bar(ui));
        CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.editor(ui));
        self.windows(&ctx);

        for c in cmds {
            self.run(&ctx, c);
        }

        let title = format!(
            "{}{} - Notefast++",
            if self.doc().dirty() { "*" } else { "" },
            self.doc().path.as_ref().map_or_else(|| self.doc().title(), |p| p.display().to_string())
        );
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }

        // Surveillance des fichiers : au retour dans la fenêtre, puis toutes les 2 s.
        let (now, focused) = ctx.input(|i| (i.time, i.focused));
        if focused && (!self.was_focused || now - self.last_disk_check > 2.0) {
            self.last_disk_check = now;
            self.check_disk();
        }
        self.was_focused = focused;
        // Sauvegarde de secours périodique, seulement si quelque chose a changé.
        if now - self.last_backup > 5.0 {
            self.last_backup = now;
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (self.active, self.cfg.hot_exit).hash(&mut h);
            for d in &self.docs {
                (d.uid, d.buf.version, d.dirty(), &d.path, &d.lang).hash(&mut h);
            }
            let sig = h.finish();
            if sig != self.session_sig {
                self.session_sig = sig;
                self.save_session(false);
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(2));

        if ctx.input(|i| i.viewport().close_requested()) {
            let ok = self.cfg.hot_exit || (0..self.docs.len()).all(|i| self.confirm_close(i));
            if ok {
                self.save_session(true);
            } else {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
        }
    }
}

fn human_size(n: usize) -> String {
    match n {
        0..1024 => format!("{n} o"),
        1024..1_048_576 => format!("{:.1} Ko", n as f64 / 1024.0),
        _ => format!("{:.1} Mo", n as f64 / 1_048_576.0),
    }
}

fn main() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1100.0, 750.0]).with_drag_and_drop(true).with_title("Notefast++"),
        ..Default::default()
    };
    eframe::run_native("Notefast++", opts, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
