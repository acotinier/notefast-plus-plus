#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Notefast++ : un éditeur de texte inspiré de Notepad++, en Rust.
//! Texte en rope, rendu virtualisé (seules les lignes visibles sont dessinées), coloration en arrière-plan :
//! l'éditeur reste fluide sur des fichiers de plusieurs centaines de Mo.
// ponytail: pas de plugins ; macros sans la souris ; pliage par indentation ; vue scindée en deux moitiés fixes.

mod buffer;
mod calc;
mod crypt;
mod mdtable;
mod doc;
mod editor;
mod export;
mod grep;
mod highlight;
mod history;
mod i18n;
mod ops;
mod shell;
mod single;
mod spell;
mod update;
mod symbols;
mod table;
mod theme;
mod tree;
mod shot;

use buffer::Sel;
use i18n::t;
use doc::{Document, Encoding, Eol};
use eframe::egui::{
    self, Button, CentralPanel, Color32, FontId, Id, Key, KeyboardShortcut, Modifiers, Panel, Rect, RichText, ScrollArea, Sense, Stroke, TextEdit, ViewportCommand, pos2, vec2,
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

#[derive(Clone, Copy, PartialEq, Debug)]
enum Cmd {
    New, Open, Save, SaveAs, SaveAll, Reload, Close, CloseAll, ReopenClosed, NextTab, PrevTab,
    Find, Replace, FindInFiles, FindNext, FindPrev, GoTo, Undo, Redo, SelectAll,
    Duplicate, DeleteLine, MoveUp, MoveDown, Comment, Upper, Lower, TitleCase, InvertCase, TrimTrailing,
    Lines(ops::LineOp),
    ZoomIn, ZoomOut, ZoomReset, ToggleWrap, ToggleLineNumbers, ToggleAutoClose,
    SelectNext, SelectAllOcc, CursorUp, CursorDown,
    ToggleMark, NextMark, PrevMark, ClearMarks,
    Fold, Unfold, FoldAll, UnfoldAll, Split, OtherView, Symbols, Complete, Compare, NextDiff, PrevDiff, KeyBindings, Print, ExportHtml, ExportPdf,
    MacroRecord, MacroPlay, MacroPlayToEnd,
    Palette, GoAnything, Escape,
    About, CheckUpdate, Licenses, History, TableView, QuickNote, Calc, Follow, ClipHistory, Zen, Encrypt, Decrypt, Tasks, QrCode, AlignTable, OpenLog, OpenDataDir, ExportSettings, ImportSettings, CodeShot, MdPreview, HexView, OpenFolder, ToggleFolder, ColumnEditor, ToggleMinimap, ToggleWhitespace, ToggleIndentGuides, GotoBrace, InsertDate, FullScreen, AlwaysOnTop, B64Enc, B64Dec, UrlEnc, UrlDec, JsonPretty, JsonMinify,
}

impl Cmd {
    /// Toutes les commandes de la palette (Ctrl+Maj+P), dans l'ordre affiché sans filtre.
    fn all() -> Vec<Cmd> {
        use Cmd::*;
        let mut v = vec![
            New, Open, Save, SaveAs, SaveAll, Reload, Close, CloseAll, ReopenClosed, NextTab, PrevTab, Find, Replace, FindInFiles, FindNext,
            FindPrev, GoTo, GoAnything, Undo, Redo, SelectAll, Duplicate, DeleteLine, MoveUp, MoveDown, Comment, Upper, Lower,
            TitleCase, InvertCase, TrimTrailing, SelectNext, SelectAllOcc, CursorUp, CursorDown,
            ToggleMark, NextMark, PrevMark, ClearMarks, Fold, Unfold, FoldAll, UnfoldAll, Split, OtherView, Symbols, Complete, Compare, NextDiff, PrevDiff, KeyBindings, Print, ExportHtml, ExportPdf,
            MacroRecord, MacroPlay, MacroPlayToEnd, CodeShot, MdPreview, HexView, CheckUpdate, Licenses, About, History, TableView, QuickNote, Calc, Follow, ClipHistory, Zen, Encrypt, Decrypt, Tasks, QrCode, AlignTable, OpenLog, OpenDataDir, ExportSettings, ImportSettings, OpenFolder, ToggleFolder, ColumnEditor, GotoBrace, InsertDate, FullScreen, AlwaysOnTop,
            B64Enc, B64Dec, UrlEnc, UrlDec, JsonPretty, JsonMinify,
        ];
        v.extend(ops::LineOp::ALL.map(Lines));
        v.extend([ToggleWrap, ToggleLineNumbers, ToggleWhitespace, ToggleIndentGuides, ToggleMinimap, ToggleAutoClose, ZoomIn, ZoomOut, ZoomReset]);
        v
    }

    fn label(self) -> &'static str {
        use Cmd::*;
        match self {
            New => t("Nouveau"),
            Open => t("Ouvrir…"),
            Save => t("Enregistrer"),
            SaveAs => t("Enregistrer sous…"),
            SaveAll => t("Tout enregistrer"),
            Reload => t("Recharger depuis le disque"),
            Close => t("Fermer"),
            CloseAll => t("Tout fermer"),
            ReopenClosed => t("Rouvrir le dernier fermé"),
            NextTab => t("Onglet suivant"),
            PrevTab => t("Onglet précédent"),
            Find => t("Rechercher…"),
            Replace => t("Remplacer…"),
            FindInFiles => t("Rechercher dans les fichiers…"),
            FindNext => t("Rechercher le suivant"),
            FindPrev => t("Rechercher le précédent"),
            GoTo => t("Aller à la ligne…"),
            GoAnything => t("Aller à un fichier ouvert ou récent…"),
            Undo => t("Annuler"),
            Redo => t("Rétablir"),
            SelectAll => t("Tout sélectionner"),
            Duplicate => t("Dupliquer la ligne"),
            DeleteLine => t("Supprimer la ligne"),
            MoveUp => t("Monter la ligne"),
            MoveDown => t("Descendre la ligne"),
            Comment => t("Commenter / décommenter"),
            Upper => t("MAJUSCULES"),
            Lower => t("minuscules"),
            TitleCase => t("Majuscule En Début De Mot"),
            InvertCase => t("iNVERSER lA cASSE"),
            TrimTrailing => t("Supprimer les espaces de fin"),
            Lines(op) => t(op.label()),
            ZoomIn => t("Zoom +"),
            ZoomOut => t("Zoom -"),
            ZoomReset => t("Zoom par défaut"),
            ToggleWrap => t("Retour automatique à la ligne"),
            ToggleLineNumbers => t("Numéros de ligne"),
            ToggleWhitespace => t("Afficher les espaces et tabulations"),
            ToggleIndentGuides => t("Guides d'indentation"),
            ToggleMinimap => t("Minimap"),
            Symbols => t("Liste des fonctions"),
            Complete => t("Compléter le mot"),
            Compare => t("Comparer avec l'onglet précédent"),
            KeyBindings => t("Raccourcis clavier…"),
            About => t("À propos de Notefast++"),
            CheckUpdate => t("Rechercher une mise à jour"),
            Licenses => t("Licences open source…"),
            OpenLog => t("Journal des erreurs"),
            History => t("Historique du fichier…"),
            TableView => t("Vue tableau (CSV, TSV)"),
            QuickNote => t("Note rapide"),
            Calc => t("Calculer (ajoute le résultat)"),
            Follow => t("Suivre le fichier en direct (journal)"),
            ClipHistory => t("Historique du presse-papiers…"),
            Zen => t("Mode écriture"),
            Tasks => t("Tâches à faire (cases non cochées)"),
            QrCode => t("QR code du texte…"),
            AlignTable => t("Aligner le tableau Markdown"),
            Encrypt => t("Chiffrer avec un mot de passe…"),
            Decrypt => t("Retirer le mot de passe"),
            OpenDataDir => t("Ouvrir le dossier des réglages"),
            ExportSettings => t("Exporter les réglages…"),
            ImportSettings => t("Importer des réglages…"),
            Print => t("Imprimer…"),
            ExportHtml => t("Exporter en HTML…"),
            ExportPdf => t("Exporter en PDF…"),
            NextDiff => t("Différence suivante"),
            PrevDiff => t("Différence précédente"),
            ToggleAutoClose => t("Fermeture automatique des parenthèses et guillemets"),
            SelectNext => t("Ajouter l'occurrence suivante à la sélection"),
            SelectAllOcc => t("Sélectionner toutes les occurrences"),
            CursorUp => t("Ajouter un curseur au-dessus"),
            CursorDown => t("Ajouter un curseur en dessous"),
            ToggleMark => t("Poser / retirer un signet"),
            NextMark => t("Signet suivant"),
            PrevMark => t("Signet précédent"),
            ClearMarks => t("Effacer tous les signets"),
            Fold => t("Plier le bloc"),
            Unfold => t("Déplier le bloc"),
            FoldAll => t("Tout plier"),
            UnfoldAll => t("Tout déplier"),
            Split => t("Vue scindée (deux onglets côte à côte)"),
            OtherView => t("Aller à l'autre vue"),
            MacroRecord => t("Macro : démarrer / arrêter l'enregistrement"),
            MacroPlay => t("Macro : rejouer"),
            MacroPlayToEnd => t("Macro : rejouer jusqu'à la fin du fichier"),
            Palette => t("Palette de commandes…"),
            Escape => t("Fermer le dialogue"),
            GotoBrace => t("Aller à l'accolade correspondante"),
            ColumnEditor => t("Édition en colonne…"),
            OpenFolder => t("Ouvrir un dossier…"),
            CodeShot => t("Capture de code…"),
            MdPreview => t("Aperçu Markdown"),
            HexView => t("Vue hexadécimale"),
            ToggleFolder => t("Panneau dossier"),
            InsertDate => t("Insérer la date et l'heure"),
            FullScreen => t("Plein écran"),
            AlwaysOnTop => t("Toujours au premier plan"),
            B64Enc => t("Encoder en Base64"),
            B64Dec => t("Décoder le Base64"),
            UrlEnc => t("Encoder pour une URL (%XX)"),
            UrlDec => t("Décoder une URL (%XX)"),
            JsonPretty => t("Mettre en forme le JSON"),
            JsonMinify => t("Compacter le JSON"),
        }
    }
}

const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };
const CTRL_ALT: Modifiers = Modifiers { alt: true, ..Modifiers::COMMAND };

/// Raccourcis façon Notepad++. Les plus spécifiques d'abord (egui ignore Shift/Alt en trop).
/// Annuler, couper/copier/coller, Tab, flèches… sont gérés par l'éditeur lui-même.
/// Raccourcis en vigueur : ceux de `SHORTCUTS`, remplacés par ceux que l'utilisateur a choisis.
static KEYMAP: std::sync::RwLock<Vec<(Modifiers, Key, Cmd)>> = std::sync::RwLock::new(Vec::new());

fn keymap() -> std::sync::RwLockReadGuard<'static, Vec<(Modifiers, Key, Cmd)>> {
    KEYMAP.read().unwrap()
}

/// Commandes qu'on peut associer à un raccourci, par nom (`format!("{cmd:?}")`).
fn cmd_by_name(name: &str) -> Option<Cmd> {
    Cmd::all().into_iter().chain([Cmd::Palette, Cmd::GoAnything]).find(|c| format!("{c:?}") == name)
}

/// « Ctrl+Alt+Shift+F7 » : forme enregistrée dans la config, indépendante de la langue.
fn key_string(m: Modifiers, k: Key) -> String {
    let mut s = String::new();
    for (on, n) in [(m.command || m.ctrl, "Ctrl+"), (m.alt, "Alt+"), (m.shift, "Shift+")] {
        if on {
            s += n;
        }
    }
    s + k.name()
}

fn parse_shortcut(s: &str) -> Option<(Modifiers, Key)> {
    let mut parts: Vec<&str> = s.split('+').map(str::trim).collect();
    // « Ctrl++ » : la touche est le « + ».
    if s.ends_with("++") {
        parts.truncate(parts.len() - 2);
        parts.push("+");
    }
    let key = Key::from_name(parts.pop()?)?;
    let mut m = Modifiers::NONE;
    for p in parts {
        match p.to_lowercase().as_str() {
            "ctrl" | "cmd" => m.command = true,
            "alt" => m.alt = true,
            "shift" | "maj" => m.shift = true,
            _ => return None,
        }
    }
    Some((m, key))
}

/// Recalcule `KEYMAP`. Un raccourci personnalisé l'emporte sur le raccourci par défaut de sa
/// commande et sur tout autre usage de la même combinaison ; "" retire le raccourci.
fn set_keymap(custom: &std::collections::BTreeMap<String, String>) {
    *KEYMAP.write().unwrap() = build_keymap(custom);
}

fn build_keymap(custom: &std::collections::BTreeMap<String, String>) -> Vec<(Modifiers, Key, Cmd)> {
    let custom: Vec<(Cmd, Option<(Modifiers, Key)>)> = custom.iter().filter_map(|(n, sc)| Some((cmd_by_name(n)?, parse_shortcut(sc)))).collect();
    let mut v: Vec<(Modifiers, Key, Cmd)> =
        SHORTCUTS.iter().copied().filter(|&(m, k, c)| !custom.iter().any(|&(cc, sc)| cc == c || sc == Some((m, k)))).collect();
    v.extend(custom.iter().filter_map(|&(c, sc)| sc.map(|(m, k)| (m, k, c))));
    // egui ignore Maj/Alt en trop : les combinaisons les plus précises d'abord.
    v.sort_by_key(|(m, _, _)| std::cmp::Reverse(m.shift as u8 + m.alt as u8));
    v
}

const SHORTCUTS: &[(Modifiers, Key, Cmd)] = &[
    (CTRL_ALT, Key::S, Cmd::SaveAs),
    (CTRL_ALT, Key::T, Cmd::TableView),
    (CTRL_ALT, Key::N, Cmd::QuickNote),
    (CTRL_ALT, Key::L, Cmd::Follow),
    (CTRL_ALT, Key::K, Cmd::Tasks),
    (CTRL_ALT, Key::Q, Cmd::QrCode),
    (CTRL_SHIFT, Key::V, Cmd::ClipHistory),
    (CTRL_SHIFT, Key::S, Cmd::SaveAll),
    (CTRL, Key::S, Cmd::Save),
    (CTRL, Key::N, Cmd::New),
    (CTRL_SHIFT, Key::O, Cmd::Symbols),
    (CTRL, Key::O, Cmd::Open),
    (CTRL_SHIFT, Key::W, Cmd::CloseAll),
    (CTRL, Key::W, Cmd::Close),
    (CTRL_SHIFT, Key::T, Cmd::ReopenClosed),
    (CTRL_SHIFT, Key::Tab, Cmd::PrevTab),
    (CTRL, Key::Tab, Cmd::NextTab),
    (CTRL, Key::PageDown, Cmd::NextTab),
    (CTRL, Key::PageUp, Cmd::PrevTab),
    (CTRL_SHIFT, Key::P, Cmd::Palette),
    (CTRL, Key::Space, Cmd::Complete),
    (CTRL, Key::P, Cmd::GoAnything),
    (CTRL, Key::J, Cmd::Lines(ops::LineOp::Join)),
    (Modifiers { alt: true, shift: true, ..Modifiers::COMMAND }, Key::F, Cmd::Unfold),
    (CTRL_ALT, Key::F, Cmd::Fold),
    (Modifiers { alt: true, shift: true, ..Modifiers::NONE }, Key::Num0, Cmd::UnfoldAll),
    (Modifiers::ALT, Key::Num0, Cmd::FoldAll),
    (CTRL_SHIFT, Key::F, Cmd::FindInFiles),
    (CTRL, Key::F, Cmd::Find),
    (CTRL_ALT, Key::H, Cmd::History),
    (CTRL_SHIFT, Key::H, Cmd::HexView),
    (CTRL, Key::H, Cmd::Replace),
    (Modifiers::ALT, Key::F3, Cmd::SelectAllOcc),
    (Modifiers::SHIFT, Key::F3, Cmd::FindPrev),
    (Modifiers::NONE, Key::F3, Cmd::FindNext),
    (CTRL_SHIFT, Key::R, Cmd::MacroRecord),
    (CTRL, Key::R, Cmd::MacroPlay),
    (CTRL, Key::Backslash, Cmd::Split),
    (Modifiers::NONE, Key::F8, Cmd::OtherView),
    (CTRL_ALT, Key::C, Cmd::Compare),
    (Modifiers::SHIFT, Key::F7, Cmd::PrevDiff),
    (Modifiers::NONE, Key::F7, Cmd::NextDiff),
    (CTRL, Key::F2, Cmd::ToggleMark),
    (Modifiers::SHIFT, Key::F2, Cmd::PrevMark),
    (Modifiers::NONE, Key::F2, Cmd::NextMark),
    (CTRL, Key::G, Cmd::GoTo),
    (CTRL, Key::B, Cmd::GotoBrace),
    (CTRL_SHIFT, Key::E, Cmd::ToggleFolder),
    (CTRL_SHIFT, Key::K, Cmd::CodeShot),
    (Modifiers::NONE, Key::F1, Cmd::About),
    (CTRL_SHIFT, Key::M, Cmd::MdPreview),
    (Modifiers::ALT, Key::C, Cmd::ColumnEditor),
    (Modifiers::NONE, Key::F5, Cmd::InsertDate),
    (Modifiers::NONE, Key::F9, Cmd::Calc),
    (Modifiers::SHIFT, Key::F11, Cmd::Zen),
    (Modifiers::NONE, Key::F11, Cmd::FullScreen),
    (CTRL_SHIFT, Key::D, Cmd::SelectNext),
    (CTRL, Key::D, Cmd::Duplicate),
    (CTRL_SHIFT, Key::L, Cmd::DeleteLine),
    (CTRL_ALT, Key::ArrowUp, Cmd::CursorUp),
    (CTRL_ALT, Key::ArrowDown, Cmd::CursorDown),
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

/// Comparaison de deux onglets, affichés côte à côte (ancien à gauche).
struct Compare {
    old: u64,
    new: u64,
    /// Versions comparées : on recalcule quand l'un des deux change.
    versions: (u64, u64),
    at: f64,
    hunks: Vec<(std::ops::Range<usize>, std::ops::Range<usize>)>,
    /// Premières lignes visibles (ancien, nouveau) à l'image précédente.
    tops: (usize, usize),
}

enum Update {
    None,
    /// Recherche demandée à la main, et pas de version plus récente.
    Latest,
    Available(update::Release),
    Installing(String),
    Installed(PathBuf),
    Failed(String),
}

#[derive(Default)]
struct KeysUi {
    open: bool,
    filter: String,
    /// Commande qui attend sa nouvelle combinaison de touches.
    capture: Option<Cmd>,
}

/// Liste de complétion ouverte sous le curseur.
struct Complete {
    uid: u64,
    /// Début du mot complété (indice de caractère).
    start: usize,
    /// Mots candidats pour le préfixe de départ ; filtrés au fil de la frappe.
    words: Vec<String>,
    shown: Vec<String>,
    sel: usize,
}

#[derive(Default)]
struct Syms {
    /// (uid, version, langage) du document analysé.
    key: (u64, u64, String),
    at: f64,
    list: Vec<symbols::Sym>,
    filter: String,
}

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
    /// Mode écriture : nombre de mots visé (0 : aucun).
    word_goal: usize,
    /// Suivre Windows : `theme` en mode sombre, `theme_light` en mode clair.
    auto_theme: bool,
    theme_light: String,
    auto_close: bool,
    /// "fr", "en" ou "" (langue de Windows).
    ui_lang: String,
    symbols: bool,
    /// Vue scindée : part de la largeur donnée au panneau de gauche.
    split: f32,
    /// Raccourcis personnalisés : nom de commande -> « Ctrl+Shift+K » ("" : aucun).
    keys: std::collections::BTreeMap<String, String>,
    /// Orthographe : "" (langue de l'interface), "off", ou une langue Windows (« fr-FR »).
    spell: String,
    /// Chercher une nouvelle version au lancement.
    check_updates: bool,
    /// Fenêtre à la dernière fermeture : position (bord extérieur) et taille intérieure en points, puis pixels par point.
    window: Option<[f32; 5]>,
    maximized: bool,
    on_top: bool,
    indent_guides: bool,
    show_ws: bool,
    minimap: bool,
    md_preview: bool,
    /// Orthographe aussi dans les commentaires et les chaînes du code.
    spell_code: bool,
    /// Panneau dossier : sa racine, et s'il est affiché.
    folder: Option<PathBuf>,
    folder_open: bool,
    /// Enregistrer les fichiers modifiés (qui ont un chemin) quand la fenêtre perd le focus.
    auto_save: bool,
    trim_on_save: bool,
    final_newline: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { docs: vec![], hot_exit: true, active: 0, recent: vec![], font_size: 14.0, wrap: false, line_numbers: true, theme: theme::THEMES[0].0.into(), word_goal: 0, auto_theme: false, theme_light: "GitHub".into(), auto_close: true, ui_lang: String::new(), symbols: false, split: 0.5, keys: Default::default(), spell: String::new(), check_updates: true, window: None, maximized: false, on_top: false, indent_guides: true, show_ws: false, minimap: true, md_preview: true, spell_code: true, folder: None, folder_open: false, auto_save: false, trim_on_save: false, final_newline: false }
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
    marks: Vec<usize>,
    folds: Vec<(usize, usize)>,
}

/// Mode portable : un fichier « portable » (ou portable.txt) à côté de l'exe garde les réglages,
/// la session et le journal dans le dossier « settings » voisin, pas dans %APPDATA%.
fn portable_dir() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    ["portable", "portable.txt"].iter().any(|f| dir.join(f).is_file()).then(|| dir.join("settings"))
}

fn data_dir() -> PathBuf {
    // Les tests n'écrivent jamais dans les vrais réglages.
    if cfg!(test) {
        return std::env::temp_dir().join(format!("notefast_test_data_{}", std::process::id()));
    }
    portable_dir().unwrap_or_else(|| std::env::var_os("APPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from).join("Notefast++"))
}

fn log_path() -> PathBuf {
    data_dir().join("notefast.log")
}

/// Ajoute une ligne datée au journal des erreurs (plantages, fichiers illisibles…).
/// Au-delà de 1 Mo, l'ancien journal devient notefast.log.old.
fn log(msg: &str) {
    if cfg!(test) {
        return;
    }
    let p = log_path();
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > 1 << 20) {
        let _ = std::fs::rename(&p, p.with_extension("log.old"));
    }
    let _ = std::fs::create_dir_all(data_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "[{}] {} {}", local_time(), env!("CARGO_PKG_VERSION"), msg.trim_end());
    }
}

/// Le message d'erreur affiché dans la barre d'état, aussi gardé dans le journal.
fn logged(msg: String) -> String {
    log(&msg);
    msg
}

/// Ce qu'on n'exporte pas : la session (onglets, fenêtre, dossier), propre à chaque poste.
const SESSION_KEYS: [&str; 8] = ["docs", "active", "recent", "window", "maximized", "folder", "folder_open", "split"];

fn settings_json(cfg: &Config) -> String {
    let mut v = serde_json::to_value(cfg).unwrap_or_default();
    if let Some(m) = v.as_object_mut() {
        m.retain(|k, _| !SESSION_KEYS.contains(&k.as_str()));
    }
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// Les réglages du fichier par-dessus les actuels ; la session ne change pas.
fn merge_settings(cfg: &Config, text: &str) -> Result<Config, String> {
    let new: serde_json::Map<String, serde_json::Value> = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let mut v = serde_json::to_value(cfg).map_err(|e| e.to_string())?;
    let m = v.as_object_mut().ok_or("?")?;
    let mut n = 0;
    for (k, val) in new {
        if !SESSION_KEYS.contains(&k.as_str()) && m.contains_key(&k) {
            m.insert(k, val);
            n += 1;
        }
    }
    if n == 0 {
        return Err(t("ce n'est pas un fichier de réglages Notefast++").into());
    }
    serde_json::from_value(v).map_err(|e| e.to_string())
}

fn config_path() -> PathBuf {
    data_dir().join("session.json")
}

/// Édition en colonne (Alt+C, comme Notepad++) : un texte ou des nombres à chaque curseur.
struct ColumnUi {
    text: String,
    numbers: bool,
    start: String,
    step: String,
    zeros: bool,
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
    /// Onglet « Dans les fichiers ».
    files: bool,
    dir: String,
    filters: String,
}

/// Où mène un résultat : un onglet ouvert (même sans nom) ou un fichier sur disque.
#[derive(Clone)]
enum Loc {
    Doc(u64),
    File(PathBuf),
}

enum Row {
    File(String, usize),
    Hit(Loc, grep::Hit),
}

/// Panneau des résultats (« Tout lister » et recherche dans les fichiers).
#[derive(Default)]
struct Results {
    open: bool,
    title: String,
    rows: Vec<Row>,
    hits: usize,
    files: usize,
    rx: Option<std::sync::mpsc::Receiver<grep::Msg>>,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    scanned: Option<usize>,
    truncated: bool,
}

/// Palette : commandes (Ctrl+Maj+P) ou fichiers (Ctrl+P, « :123 » = aller à la ligne).
#[derive(Default)]
struct PaletteUi {
    open: bool,
    files: bool,
    query: String,
    sel: usize,
    focus: bool,
}

#[derive(Clone)]
enum PalItem {
    Cmd(Cmd),
    Theme(&'static str),
    Lang(String),
    Tab(usize),
    File(PathBuf),
    Line(usize),
}

/// Une étape de macro : une commande (Ctrl+D…) ou un événement clavier de l'éditeur.
#[derive(Clone, Debug)]
enum Step {
    Cmd(Cmd),
    Ev(egui::Event),
}

impl Cmd {
    /// Commandes d'édition rejouables. Les dialogues, onglets et fichiers ne s'enregistrent pas.
    fn recordable(self) -> bool {
        use Cmd::*;
        matches!(
            self,
            FindNext | FindPrev | Duplicate | DeleteLine | MoveUp | MoveDown | Comment | Upper | Lower | TitleCase | InvertCase
                | TrimTrailing | Lines(_) | SelectNext | CursorUp | CursorDown | ToggleMark | NextMark | PrevMark
        )
    }
}

#[derive(Clone, Copy)]
enum TabAct {
    Close,
    CloseOthers,
    CloseRight,
    CopyPath,
    CopyName,
    Reveal,
    OtherView,
}

#[derive(Clone, Copy)]
enum FindAct { Next, Prev, Count, SelectAll, ListAll, InFiles, Replace, ReplaceAll, ReplaceAllDocs }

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
    results: Results,
    palette: PaletteUi,
    goto: Option<String>,
    column: Option<ColumnUi>,
    tree: tree::Tree,
    shot: Option<shot::Shot>,
    shot_open: bool,
    /// Aperçu Markdown : (onglet, version du texte), le texte, le cache du rendu.
    md: ((u64, u64), String),
    md_cache: egui_commonmark::CommonMarkCache,
    /// Langages des blocs de code du Markdown, leurs rendus coloriés, et le défilement de
    /// l'aperçu (position de l'éditeur suivie, hauteur défilable).
    md_tags: Vec<String>,
    md_jobs: MdJobs,
    md_scroll: (f32, f32),
    /// Export PDF en cours (navigateur sans fenêtre) : son message de fin.
    pdf: Option<std::sync::mpsc::Receiver<String>>,
    /// Onglets affichés en hexadécimal, et les octets du texte non enregistré (onglet, version).
    hex: std::collections::HashSet<u64>,
    /// Onglets affichés en tableau (CSV/TSV), avec leur découpage.
    table: HashMap<u64, TableView>,
    hex_bytes: ((u64, u64), Arc<Vec<u8>>),
    hex_edit: HashMap<u64, HexEdit>,
    about: bool,
    /// Fenêtre des licences : ouverte, et son texte (préparé à la première ouverture).
    licenses: Option<Vec<String>>,
    /// Fenêtre « Historique du fichier » : le fichier et ses versions.
    hist: Option<(PathBuf, Vec<(PathBuf, String, u64)>)>,
    about_icon: Option<egui::TextureHandle>,
    status: String,
    /// (message, heure d'apparition) : les messages d'état s'effacent après quelques secondes.
    status_seen: (String, f64),
    closed: Vec<PathBuf>,
    title: String,
    shown_uid: u64,
    /// Vue scindée : l'onglet affiché dans le panneau qui n'a pas le focus.
    other: Option<u64>,
    /// Le panneau actif est celui de droite.
    active_right: bool,
    recording: Option<Vec<Step>>,
    macro_steps: Vec<Step>,
    complete: Option<Complete>,
    /// Onglet actif à l'écran : la ligne sous la barre d'onglets s'interrompt sous lui.
    tab_rect: Option<Rect>,
    focused: bool,
    /// Fichiers suivis en direct (journaux), par onglet.
    follow: HashMap<u64, Follow>,
    /// Derniers textes copiés ou collés (en mémoire seulement), le plus récent d'abord.
    clips: Vec<String>,
    /// Choix dans l'historique du presse-papiers : (filtre, ligne choisie, focus à donner).
    clip_pick: Option<(String, usize, bool)>,
    /// Mode écriture : plein écran, rien que le texte. (onglet, version, mots) en cache.
    zen: bool,
    /// QR code affiché : (modules par côté, cases noires) ou erreur.
    qr: Option<Result<(usize, Vec<bool>), String>>,
    zen_words: (u64, u64, usize),
    /// Fenêtre du mot de passe, et fichiers chiffrés de la session en attente du leur.
    pw: Option<PwUi>,
    pw_wait: Vec<PathBuf>,
    /// Intégration à l'Explorateur, lue dans le registre à la première ouverture du menu.
    shell: Option<shell::State>,
    update: Update,
    /// Résultats des fils de mise à jour (vérification, installation).
    update_rx: Option<std::sync::mpsc::Receiver<Update>>,
    /// Exe à relancer une fois la fenêtre fermée (mise à jour installée).
    relaunch: Option<PathBuf>,
    /// Correcteur de Windows pour la langue choisie (None : dictionnaire absent).
    speller: Option<(String, Option<spell::Speller>)>,
    /// Ce que montre la vague rouge : (uid, version, lignes visibles) par document.
    spell_seen: HashMap<u64, (u64, (usize, usize), String)>,
    /// Frappe en cours : (onglet, version, depuis) ; l'orthographe attend une pause.
    spell_wait: Option<(u64, u64, std::time::Instant)>,
    /// Menu contextuel sur une faute : (début, fin, mot, suggestions).
    spell_menu: Option<(usize, usize, String, Vec<String>)>,
    keys_ui: KeysUi,
    compare: Option<Compare>,
    syms: Syms,
    /// uid -> version du buffer déjà copiée dans la sauvegarde de secours.
    backed: HashMap<u64, u64>,
    saver: Option<std::thread::JoinHandle<()>>,
    session_sig: u64,
    last_backup: f64,
    last_disk_check: f64,
    was_focused: bool,
    /// Fichiers transmis par une autre copie lancée ensuite (double-clic dans l'Explorateur).
    ipc: Option<std::sync::mpsc::Receiver<Vec<PathBuf>>>,
    /// Ctrl+Alt+N pressé n'importe où dans Windows.
    hotkey: Option<std::sync::mpsc::Receiver<()>>,
    /// false si une autre copie détient la session : on n'y touche pas (ni restauration, ni écriture).
    session: bool,
    _lock: Option<std::fs::File>,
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
    fn new(cc: &eframe::CreationContext, start: single::Start, args: Vec<PathBuf>) -> Self {
        Self::with_ctx(&cc.egui_ctx, start, args)
    }

    /// Sans eframe : utilisé aussi par les tests, qui font tourner l'application sans fenêtre.
    fn with_ctx(ctx: &egui::Context, start: single::Start, args: Vec<PathBuf>) -> Self {
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let cfg: Config = std::fs::read(config_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        i18n::set(&cfg.ui_lang);
        set_keymap(&cfg.keys);
        if !cfg!(test) && std::env::var_os("NOTEFAST_SNAPSHOT").is_none() {
            std::thread::spawn(|| shell::refresh(t("Modifier avec Notefast++")));
        }
        let update_rx = (cfg.check_updates && !cfg!(test) && std::env::var_os("NOTEFAST_SNAPSHOT").is_none()).then(|| {
            let (tx, rx) = std::sync::mpsc::channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                if let Some(r) = update::check(env!("CARGO_PKG_VERSION")) {
                    let _ = tx.send(Update::Available(r));
                    ctx.request_repaint();
                }
            });
            rx
        });
        // two-face : jeu de syntaxes de `bat` (TOML, TypeScript, PowerShell, INI, Dockerfile…).
        let syntaxes = two_face::syntax::extra_newlines();
        let mut langs: Vec<String> = syntaxes.syntaxes().iter().map(|s| s.name.clone()).collect();
        langs.sort_by_key(|l| l.to_lowercase());
        langs.dedup();
        theme::install_fonts(ctx);
        theme::install_style(ctx);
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
            results: Results::default(),
            palette: PaletteUi::default(),
            goto: None,
            column: None,
            tree: tree::Tree::default(),
            shot: None,
            shot_open: false,
            md: ((0, u64::MAX), String::new()),
            md_cache: Default::default(),
            md_tags: vec![],
            md_jobs: Default::default(),
            md_scroll: (-1.0, 0.0),
            pdf: None,
            hex: Default::default(),
            table: HashMap::new(),
            hex_bytes: ((0, u64::MAX), Default::default()),
            hex_edit: HashMap::new(),
            about: false,
            licenses: None,
            hist: None,
            about_icon: None,
            status: String::new(),
            status_seen: (String::new(), 0.0),
            closed: vec![],
            title: String::new(),
            shown_uid: 0,
            other: None,
            active_right: false,
            recording: None,
            macro_steps: vec![],
            complete: None,
            tab_rect: None,
            focused: true,
            follow: HashMap::new(),
            clips: vec![],
            clip_pick: None,
            zen: false,
            qr: None,
            zen_words: (0, u64::MAX, 0),
            pw: None,
            pw_wait: vec![],
            shell: None,
            update: Update::None,
            update_rx,
            relaunch: None,
            speller: None,
            spell_seen: HashMap::new(),
            spell_wait: None,
            spell_menu: None,
            keys_ui: KeysUi::default(),
            compare: None,
            syms: Syms::default(),
            backed: HashMap::new(),
            saver: None,
            session_sig: 0,
            last_backup: 0.0,
            last_disk_check: 0.0,
            was_focused: true,
            ipc: None,
            hotkey: None,
            session: true,
            _lock: None,
        };
        match start {
            single::Start::Primary { _lock, rx, wake } => {
                *wake.lock().unwrap() = Some(ctx.clone());
                app.ipc = Some(rx);
                app._lock = Some(_lock);
                if !cfg!(test) && std::env::var_os("NOTEFAST_SNAPSHOT").is_none() {
                    match global_hotkey(ctx.clone()) {
                        Some(rx) => app.hotkey = Some(rx),
                        None => app.status = t("Ctrl+Alt+N est déjà pris par un autre programme : la note rapide reste dans le menu Fichier").into(),
                    }
                }
            }
            _ => app.session = false,
        }
        let active = app.cfg.active;
        let sess = std::mem::take(&mut app.cfg.docs);
        if app.session {
            for sd in sess {
                app.restore_doc(sd);
            }
        }
        let restored = app.docs.len();
        for p in &args {
            app.open_path(p);
        }
        if app.docs.is_empty() {
            app.new_doc();
        } else if args.is_empty() {
            app.active = active.min(restored.saturating_sub(1));
        }
        if std::fs::remove_file(data_dir().join("crashed")).is_ok() {
            app.status = t("Notefast++ s'est arrêté sur une erreur la dernière fois : détails dans ? > Journal des erreurs").into();
        }
        app
    }

    fn restore_doc(&mut self, sd: SessDoc) {
        if sd.backup.is_none() && let Some(p) = sd.path.as_ref().filter(|p| crypt::is_encrypted_file(p)) {
            return self.pw_wait.push(p.clone());
        }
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
        let n = d.buf.rope.len_lines();
        d.view.marks = sd.marks.into_iter().filter(|&m| m < n).collect();
        d.view.marks.sort();
        d.view.marks.dedup();
        d.view.restore_folds(&d.buf, sd.folds);
        d.view.scroll_to_caret = true;
        self.docs.push(d);
    }

    /// Enregistre la session (onglets, réglages) et les copies de secours des documents non
    /// enregistrés. Écriture dans un thread (la rope se clone en O(1)) ; `wait` à la fermeture.
    fn save_session(&mut self, wait: bool) {
        if !self.session {
            return;
        }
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
            let backup = (self.cfg.hot_exit && d.dirty() && d.password.is_none()).then(|| dir.join(format!("{}.txt", d.uid)));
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
            let (marks, folds) = (d.view.marks.clone(), d.view.folds().to_vec());
            docs.push(SessDoc { path: d.path.clone(), backup, untitled, lang, caret, encoding: d.encoding, eol: d.eol, marks, folds });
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
                self.status = tf!("« {} » a été supprimé ou déplacé par un autre programme", "“{}” was deleted or moved by another program", d.title());
                continue;
            }
            let reload = !self.docs[i].dirty() || {
                self.active = i;
                let msg = tf!("« {} » a été modifié par un autre programme.\n\nRecharger ? Vos modifications seront remplacées (Ctrl+Z pour revenir).", "“{}” was changed by another program.\n\nReload it? Your changes will be replaced (Ctrl+Z to undo).", p.display());
                ask(t("Fichier modifié"), &msg, MessageButtons::YesNo) == MessageDialogResult::Yes
            };
            let d = &mut self.docs[i];
            if !reload {
                d.mtime = doc::mtime(&p);
                continue;
            }
            self.status = match d.reload() {
                Ok(()) => tf!("Rechargé : {} (modifié par un autre programme)", "Reloaded: {} (changed by another program)", d.title()),
                Err(e) => logged(tf!("Rechargement impossible : {e}", "Could not reload: {e}")),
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
        if crypt::is_encrypted_file(&p) {
            self.pw = Some(PwUi { open: Some(p), ..Default::default() });
            return;
        }
        match Document::load(self.next_uid, &p) {
            Ok(d) => self.add_loaded(d, &p),
            Err(e) => self.status = logged(tf!("Impossible d'ouvrir {} : {e}", "Could not open {}: {e}", p.display())),
        }
    }

    fn add_loaded(&mut self, mut d: Document, p: &Path) {
        {
            {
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
                self.add_recent(p);
            }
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
        let (trim, nl) = (self.cfg.trim_on_save, self.cfg.final_newline);
        let b = &mut self.docs[i].buf;
        let text = b.text();
        let mut clean = if trim { ops::trim_trailing(&text) } else { text.clone() };
        if nl && !clean.is_empty() && !clean.ends_with('\n') {
            clean.push('\n');
        }
        if clean != text {
            let head = b.sel.head.min(clean.chars().count());
            let len = b.len();
            b.extra.clear();
            b.replace(0, len, &clean, Sel::caret(head));
        }
        let saved = self.docs[i].save_to(&path);
        if saved.is_ok() {
            self.docs[i].view.mark_saved();
        }
        match saved {
            Ok(()) => {
                if save_as || self.docs[i].lang == "Plain Text" {
                    self.docs[i].lang = self.detect_lang(&path, &self.docs[i].buf.line_text(0));
                }
                self.add_recent(&path);
                if !cfg!(test) && !path.starts_with(data_dir()) {
                    if let Err(e) = history::snapshot(&data_dir(), &path, &stamp()) {
                        log(&format!("history {} : {e}", path.display()));
                    }
                }
                self.status = tf!("Enregistré : {}", "Saved: {}", path.display());
                true
            }
            Err(e) => {
                log(&format!("{} : {e}", path.display()));
                ask(t("Erreur d'enregistrement"), &e, MessageButtons::Ok);
                false
            }
        }
    }

    /// Demande quoi faire d'un document modifié. false = annuler.
    fn confirm_close(&mut self, i: usize) -> bool {
        if !self.confirm_hex(i) {
            return false;
        }
        if !self.docs[i].dirty() {
            return true;
        }
        self.active = i;
        let msg = tf!("Enregistrer les modifications de « {} » ?", "Save changes to “{}”?", self.docs[i].title());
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

    /// Outil de conversion sur la sélection, ou sur tout le document s'il n'y en a pas.
    fn convert(&mut self, ctx: &egui::Context, f: fn(&str) -> Option<String>, what: &str) {
        let d = self.doc_mut();
        let (mut a, mut b) = d.buf.sel.range();
        if a == b {
            (a, b) = (0, d.buf.len());
        }
        match f(&d.buf.slice(a, b)) {
            Some(out) => {
                let n = out.chars().count();
                d.buf.extra.clear();
                d.buf.replace(a, b, &out, Sel { anchor: a, head: a + n });
                d.view.scroll_to_caret = true;
                self.focus_editor(ctx);
            }
            None => self.status = tf!("{} invalide", "Invalid {}", what),
        }
    }

    fn regex(&mut self) -> Option<regex::Regex> {
        if self.find.what.is_empty() {
            return None;
        }
        let o = ops::SearchOpts { case: self.find.case, word: self.find.word, regex: self.find.regex };
        ops::build_regex(&self.find.what, &o).map_err(|e| self.status = tf!("Regex invalide : {e}", "Invalid regex: {e}")).ok()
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
                    None => self.status = tf!("Introuvable : « {} »", "Not found: “{}”", self.find.what),
                }
            }
            FindAct::Count => {
                let n = re.find_iter(&d.search_text()).count();
                self.status = tf!("{n} occurrence(s)", "{n} match(es)");
            }
            FindAct::SelectAll => {
                let text = d.search_text();
                let n = select_matches(d, re.find_iter(&text).map(|m| (m.start(), m.end())));
                self.status = tf!("{n} occurrence(s) sélectionnée(s)", "{n} match(es) selected");
                self.focus_editor(ctx);
            }
            FindAct::ListAll => {
                let hits = grep::hits_in(&d.search_text(), &re);
                let (uid, name) = (d.uid, d.title());
                let what = self.find.what.clone();
                self.new_results(tf!("« {what} » dans {name}", "“{what}” in {name}"));
                let r = &mut self.results;
                r.files = usize::from(!hits.is_empty());
                r.hits = hits.len();
                r.rows.push(Row::File(name, hits.len()));
                r.rows.extend(hits.into_iter().map(|h| Row::Hit(Loc::Doc(uid), h)));
                r.scanned = Some(1);
            }
            FindAct::InFiles => {
                let dir = PathBuf::from(self.find.dir.trim());
                if !dir.is_dir() {
                    self.status = tf!("Dossier introuvable : {}", "Folder not found: {}", dir.display());
                    return;
                }
                self.new_results(tf!("« {} » dans {}", "“{}” in {}", self.find.what, dir.display()));
                let wake = ctx.clone();
                let cancel = self.results.cancel.clone();
                self.results.rx = Some(grep::start(dir, self.find.filters.clone(), re, cancel, move || wake.request_repaint()));
                self.find.open = false;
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
                self.status = tf!("{total} occurrence(s) remplacée(s)", "{total} match(es) replaced");
            }
        }
    }

    /// Rejoue la macro une fois, ou jusqu'à la fin du fichier (s'arrête dès qu'une passe
    /// n'avance plus, pour ne jamais boucler indéfiniment).
    fn play_macro(&mut self, ctx: &egui::Context, to_end: bool) {
        if self.recording.is_some() || self.macro_steps.is_empty() {
            self.status = t("Aucune macro : Ctrl+Maj+R pour en enregistrer une").into();
            return;
        }
        let steps = self.macro_steps.clone();
        let mut runs = 0;
        let mark = self.doc().buf.undo_mark();
        // Presse-papiers de la lecture : un Ctrl+V rejoué colle ce que la macro vient de copier
        // dans cette passe, pas le texte copié pendant l'enregistrement.
        let mut clip: Option<String> = None;
        loop {
            let before = (self.doc().buf.line_of(self.doc().buf.sel.head), self.doc().buf.sel.head);
            for st in &steps {
                match st {
                    Step::Cmd(c) => self.run(ctx, *c),
                    Step::Ev(e) => {
                        let d = self.doc_mut();
                        let e = match e {
                            egui::Event::Copy | egui::Event::Cut => {
                                clip = Some(d.buf.copy_text()).filter(|t| !t.is_empty()).or(clip);
                                e.clone()
                            }
                            egui::Event::Paste(_) if clip.is_some() => egui::Event::Paste(clip.clone().unwrap()),
                            _ => e.clone(),
                        };
                        d.view.play(ctx, &mut d.buf, e);
                    }
                }
            }
            runs += 1;
            let b = &self.doc().buf;
            let after = (b.line_of(b.sel.head), b.sel.head);
            if !to_end || after <= before || b.sel.head >= b.len() || runs >= 1_000_000 {
                break;
            }
        }
        // Une seule annulation (Ctrl+Z) défait toute la lecture.
        self.doc_mut().buf.merge_undo_since(mark);
        if to_end {
            self.status = tf!("Macro rejouée {runs} fois", "Macro played {runs} time(s)");
        }
        self.doc_mut().view.scroll_to_caret = true;
    }

    /// Captures pour la documentation et les vérifications visuelles (docs/snapshot.py) :
    /// NOTEFAST_CMDS="Split,Palette" exécute des commandes au démarrage, puis
    /// NOTEFAST_SNAPSHOT=fichier écrit l'image (« largeur hauteur\n » + RGBA) et ferme.
    fn snapshot(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
        static STATE: AtomicU8 = AtomicU8::new(0);
        static DONE: AtomicBool = AtomicBool::new(false);
        let Some(path) = std::env::var_os("NOTEFAST_SNAPSHOT") else { return };
        ctx.request_repaint();
        let t = ctx.input(|i| i.time);
        match STATE.load(Relaxed) {
            0 if t > 0.5 => {
                let wanted = std::env::var("NOTEFAST_CMDS").unwrap_or_default();
                for name in wanted.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                    if let Some(c) = Cmd::all().into_iter().chain([Cmd::Palette, Cmd::GoAnything]).find(|c| format!("{c:?}") == name) {
                        self.run(ctx, c);
                    }
                }
                STATE.store(1, Relaxed);
            }
            1 if t > 2.5 => {
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                    let mut out = format!("{} {}\n", img.width(), img.height()).into_bytes();
                    for px in img.pixels() {
                        out.extend_from_slice(&px.to_array());
                    }
                    let _ = std::fs::write(&path, out);
                    DONE.store(true, Relaxed);
                })));
                STATE.store(2, Relaxed);
            }
            2 if DONE.load(Relaxed) => ctx.send_viewport_cmd(ViewportCommand::Close),
            _ => {}
        }
    }

    /// Vide le panneau des résultats (et arrête une recherche en cours).
    fn new_results(&mut self, title: String) {
        self.results.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        self.results = Results { open: true, title, ..Default::default() };
    }

    /// Ouvre un résultat : l'onglet ou le fichier, occurrence sélectionnée.
    fn goto_hit(&mut self, ctx: &egui::Context, loc: Loc, h: &grep::Hit) {
        match loc {
            Loc::Doc(uid) => match self.docs.iter().position(|d| d.uid == uid) {
                Some(i) => self.active = i,
                None => return self.status = t("Cet onglet a été fermé").into(),
            },
            Loc::File(p) => {
                self.open_path(&p);
                // Échec d'ouverture (fichier supprimé…) : ne pas déplacer le curseur d'un autre onglet.
                if self.doc().path.as_deref() != Some(std::path::absolute(&p).unwrap_or(p).as_path()) {
                    return;
                }
            }
        }
        let d = self.doc_mut();
        if h.line >= d.buf.rope.len_lines() {
            return;
        }
        let text = d.buf.line_text(h.line);
        let col = |b: usize| if text.is_char_boundary(b.min(text.len())) { text[..b.min(text.len())].chars().count() } else { 0 };
        let ls = d.buf.line_start(h.line);
        d.buf.extra.clear();
        d.buf.sel = Sel { anchor: ls + col(h.start), head: ls + col(h.end) };
        d.view.scroll_to_caret = true;
        self.focus_editor(ctx);
    }

    fn results_ui(&mut self, ui: &mut egui::Ui) {
        let mut goto = None;
        let pal = self.pal();
        let r = &mut self.results;
        ui.horizontal(|ui| {
            ui.label(RichText::new(&r.title).strong());
            let found = tf!("{} ligne{} dans {} fichier{}", "{} line{} in {} file{}", r.hits, if r.hits > 1 { "s" } else { "" }, r.files, if r.files > 1 { "s" } else { "" });
            match r.scanned {
                Some(_) if r.truncated => ui.label(RichText::new(tf!("{found} — résultats tronqués, précisez la recherche", "{found} — results truncated, narrow the search")).color(pal.dirty)),
                Some(n) => ui.label(RichText::new(tf!("{found} (sur {n})", "{found} ({n} files searched)")).weak()),
                None => {
                    ui.spinner();
                    ui.label(RichText::new(found).weak())
                }
            };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Button::new("✕").frame(false)).on_hover_text(t("Fermer les résultats")).clicked() {
                    r.open = false;
                    r.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                if r.scanned.is_none() && ui.button(t("Arrêter")).clicked() {
                    r.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            });
        });
        let font = FontId::monospace(13.0);
        let row_h = ui.fonts_mut(|f| f.row_height(&font)) + 2.0;
        ScrollArea::both().auto_shrink(false).show_rows(ui, row_h, r.rows.len(), |ui, range| {
            for row in &r.rows[range] {
                match row {
                    Row::File(name, n) => {
                        ui.label(RichText::new(format!("{name}  ({n})")).font(font.clone()).color(pal.accent));
                    }
                    Row::Hit(loc, h) => {
                        let mut job = egui::text::LayoutJob::default();
                        let fmt = |c: Color32, bg: Color32| egui::TextFormat { font_id: font.clone(), color: c, background: bg, ..Default::default() };
                        job.append(&format!("{:>7}  ", h.line + 1), 0.0, fmt(pal.muted, Color32::TRANSPARENT));
                        let t = h.text.replace('\t', " ");
                        job.append(&t[..h.start], 0.0, fmt(pal.fg, Color32::TRANSPARENT));
                        job.append(&t[h.start..h.end], 0.0, fmt(pal.fg, pal.accent.gamma_multiply(0.45)));
                        job.append(&t[h.end..], 0.0, fmt(pal.fg, Color32::TRANSPARENT));
                        job.wrap.max_rows = 1;
                        let resp = ui.add(egui::Label::new(job).sense(Sense::click()).extend());
                        if resp.hovered() {
                            ui.painter().rect_filled(resp.rect, 0.0, pal.fg.gamma_multiply(0.06));
                        }
                        if resp.clicked() {
                            goto = Some((loc.clone(), h.clone()));
                        }
                    }
                }
            }
        });
        if let Some((loc, h)) = goto {
            self.goto_hit(ui.ctx(), loc, &h);
        }
    }

    fn toggle_compare(&mut self) {
        if let Some(c) = self.compare.take() {
            for d in self.docs.iter_mut().filter(|d| d.uid == c.old || d.uid == c.new) {
                d.view.diff.clear();
                d.view.set_pad(0, vec![]);
            }
            return self.status = t("Comparaison terminée").into();
        }
        if self.docs.len() < 2 {
            return self.status = t("Ouvrez un deuxième onglet à comparer").into();
        }
        // L'onglet de l'autre vue s'il y en a une, sinon celui de gauche (ou de droite pour le premier).
        let new = self.doc().uid;
        let old = self.other.unwrap_or_else(|| self.docs[if self.active == 0 { 1 } else { self.active - 1 }].uid);
        (self.other, self.active_right) = (Some(old), true);
        self.compare = Some(Compare { old, new, versions: (u64::MAX, u64::MAX), at: f64::MIN, hunks: vec![], tops: (0, 0) });
    }

    /// Recalcule les différences quand l'un des deux documents a changé (au plus 3 fois par seconde).
    fn update_compare(&mut self, now: f64) {
        let Some(c) = &self.compare else { return };
        let (Some(o), Some(n)) = (self.docs.iter().position(|d| d.uid == c.old), self.docs.iter().position(|d| d.uid == c.new)) else {
            for d in &mut self.docs {
                d.view.diff.clear();
                d.view.set_pad(0, vec![]);
            }
            return self.compare = None;
        };
        let versions = (self.docs[o].buf.version, self.docs[n].buf.version);
        if versions == c.versions || now - c.at < 0.3 {
            return;
        }
        let hunks = ops::line_diff(&self.docs[o].buf.text(), &self.docs[n].buf.text());
        let (add, del, chg) = (Color32::from_rgb(80, 200, 120), Color32::from_rgb(235, 90, 90), Color32::from_rgb(230, 170, 60));
        let side = |old: bool| {
            hunks.iter().map(|(a, b)| {
                let (mine, theirs) = if old { (a, b) } else { (b, a) };
                let c = if theirs.is_empty() { if old { del } else { add } } else { chg };
                (mine.start, mine.end, c)
            }).collect::<Vec<_>>()
        };
        (self.docs[o].view.diff, self.docs[n].view.diff) = (side(true), side(false));
        // Lignes vides du côté le plus court de chaque bloc : les lignes qui suivent restent face à face.
        let (mut pad_o, mut pad_n) = ((0, vec![]), (0, vec![]));
        for (a, b) in &hunks {
            let (pad, end, k) = if a.len() < b.len() { (&mut pad_o, a.end, b.len() - a.len()) } else { (&mut pad_n, b.end, a.len() - b.len()) };
            match (k, end) {
                (0, _) => {}
                (k, 0) => pad.0 += k,
                (k, e) => pad.1.push((e - 1, k)),
            }
        }
        self.docs[o].view.set_pad(pad_o.0, pad_o.1);
        self.docs[n].view.set_pad(pad_n.0, pad_n.1);
        self.status = match hunks.len() {
            0 => t("Fichiers identiques").into(),
            k => tf!("{k} différence{} (F7 : suivante)", "{k} difference{} (F7: next)", if k > 1 { "s" } else { "" }),
        };
        self.compare = Some(Compare { versions, at: now, hunks, ..self.compare.take().unwrap() });
    }

    /// Comparaison : le côté qui a défilé entraîne l'autre, ligne pour ligne d'après les blocs.
    fn sync_compare_scroll(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.compare else { return };
        let (Some(o), Some(n)) = (self.docs.iter().position(|d| d.uid == c.old), self.docs.iter().position(|d| d.uid == c.new)) else { return };
        let tops = (self.docs[o].view.top_line(), self.docs[n].view.top_line());
        let (hunks, prev) = (c.hunks.clone(), c.tops);
        let tops = if tops.0 != prev.0 && tops.1 == prev.1 {
            let l = ops::map_line(&hunks, tops.0, true);
            self.docs[n].view.set_top_line(l);
            (tops.0, self.docs[n].view.top_line())
        } else if tops.1 != prev.1 {
            let l = ops::map_line(&hunks, tops.1, false);
            self.docs[o].view.set_top_line(l);
            (self.docs[o].view.top_line(), tops.1)
        } else {
            return;
        };
        self.compare.as_mut().unwrap().tops = tops;
        ctx.request_repaint();
    }

    /// F7 / Maj+F7 : place les deux documents sur le bloc de différences suivant ou précédent.
    fn goto_diff(&mut self, next: bool) {
        let Some(c) = &self.compare else { return };
        let me = self.doc().uid;
        if me != c.old && me != c.new {
            return;
        }
        let mine = |h: &(std::ops::Range<usize>, std::ops::Range<usize>)| if me == c.old { h.0.start } else { h.1.start };
        let line = self.doc().buf.line_of(self.doc().buf.sel.head);
        let h = if next { c.hunks.iter().find(|h| mine(h) > line) } else { c.hunks.iter().rev().find(|h| mine(h) < line) };
        let Some((a, b)) = h.cloned() else { return self.status = t("Pas d'autre différence").into() };
        for d in self.docs.iter_mut() {
            let l = if d.uid == c.old { a.start } else if d.uid == c.new { b.start } else { continue };
            let p = d.buf.line_start(l.min(d.buf.rope.len_lines() - 1));
            d.buf.extra.clear();
            d.buf.sel = Sel::caret(p);
            d.view.scroll_to_caret = true;
        }
    }

    /// Fenêtre des raccourcis : la prochaine touche (avec ses modificateurs) devient le
    /// raccourci de la commande choisie. Échap annule.
    fn capture_key(&mut self, ctx: &egui::Context) {
        let Some(cmd) = self.keys_ui.capture else { return };
        let Some((m, k)) = ctx.input_mut(|i| {
            let hit = i.events.iter().find_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*modifiers, *key)),
                _ => None,
            });
            if hit.is_some() {
                i.events.clear();
            }
            hit
        }) else {
            return;
        };
        self.keys_ui.capture = None;
        if k == Key::Escape && m.is_none() {
            return;
        }
        let m = Modifiers { command: m.command || m.ctrl, ctrl: false, mac_cmd: false, ..m };
        self.cfg.keys.insert(format!("{cmd:?}"), key_string(m, k));
        set_keymap(&self.cfg.keys);
    }

    fn keys_window(&mut self, ctx: &egui::Context) {
        if !self.keys_ui.open {
            return;
        }
        let mut open = true;
        let mut changed = false;
        let pal = self.pal();
        egui::Window::new(t("Raccourcis clavier")).open(&mut open).collapsible(false).default_size([520.0, 560.0]).pivot(egui::Align2::CENTER_TOP).default_pos(pos2(ctx.content_rect().center().x, 64.0)).show(ctx, |ui| {
            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0, pal.border);
            let k = &mut self.keys_ui;
            ui.horizontal(|ui| {
                ui.add(TextEdit::singleline(&mut k.filter).hint_text(t("Filtrer")).desired_width(240.0));
                if ui.add_enabled(!self.cfg.keys.is_empty(), Button::new(t("Tout réinitialiser"))).clicked() {
                    self.cfg.keys.clear();
                    changed = true;
                }
            });
            ui.label(RichText::new(t("Cliquez sur un raccourci puis tapez la nouvelle combinaison (Échap : annuler).")).weak().small());
            ui.separator();
            let f = k.filter.to_lowercase();
            let map = keymap().clone();
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                egui::Grid::new("keys").num_columns(3).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
                    for c in Cmd::all().into_iter().chain([Cmd::Palette, Cmd::GoAnything]) {
                        let sc = map.iter().find(|s| s.2 == c).map(|&(m, k, _)| format_shortcut(m, k)).unwrap_or_default();
                        if !f.is_empty() && !c.label().to_lowercase().contains(&f) && !sc.to_lowercase().contains(&f) {
                            continue;
                        }
                        let name = format!("{c:?}");
                        let custom = self.cfg.keys.contains_key(&name);
                        ui.label(if custom { RichText::new(c.label()).color(pal.accent) } else { RichText::new(c.label()) });
                        let text = if k.capture == Some(c) { t("Tapez une combinaison…").to_string() } else if sc.is_empty() { "—".into() } else { sc };
                        if ui.add(Button::new(RichText::new(text).monospace()).min_size(vec2(150.0, 0.0))).clicked() {
                            k.capture = Some(c);
                        }
                        ui.horizontal(|ui| {
                            if custom && ui.small_button("↺").on_hover_text(t("Raccourci par défaut")).clicked() {
                                self.cfg.keys.remove(&name);
                                changed = true;
                            }
                            if !sc_is_empty(&map, c) && ui.small_button("✕").on_hover_text(t("Retirer le raccourci")).clicked() {
                                self.cfg.keys.insert(name, String::new());
                                changed = true;
                            }
                        });
                        ui.end_row();
                    }
                });
            });
        });
        if changed {
            set_keymap(&self.cfg.keys);
        }
        if !open {
            self.keys_ui = KeysUi::default();
        }
    }

    /// Mot à gauche du curseur : (début, texte).
    fn word_before_caret(&self) -> (usize, String) {
        let b = &self.doc().buf;
        let head = b.sel.head;
        let from = head.saturating_sub(100);
        let before: Vec<char> = b.rope.slice(from..head).chars().collect();
        let n = before.iter().rev().take_while(|c| c.is_alphanumeric() || **c == '_').count();
        (head - n, before[before.len() - n..].iter().collect())
    }

    /// Ctrl+Espace : complète avec les mots du document (comme Notepad++). Un seul candidat est
    /// inséré tout de suite ; sinon une liste s'ouvre sous le curseur.
    fn start_completion(&mut self) {
        let (start, prefix) = self.word_before_caret();
        if prefix.is_empty() {
            return self.complete = None;
        }
        let b = &self.doc().buf;
        // ponytail: 4 Mo de texte autour du curseur au plus, pour rester instantané sur un gros fichier.
        let n = b.rope.len_chars();
        let (a, z) = (b.sel.head.saturating_sub(1 << 21), (b.sel.head + (1 << 21)).min(n));
        let words = ops::completions(&b.rope.slice(a..z).to_string(), &prefix);
        match words.len() {
            0 => self.status = t("Aucun mot à compléter").into(),
            1 => self.accept_completion(start, &words[0]),
            _ => self.complete = Some(Complete { uid: self.doc().uid, start, shown: words.clone(), words, sel: 0 }),
        }
    }

    fn accept_completion(&mut self, start: usize, word: &str) {
        self.complete = None;
        let b = &mut self.doc_mut().buf;
        let end = start + word.chars().count();
        b.extra.clear();
        b.replace(start, b.sel.head, word, Sel::caret(end));
        self.doc_mut().view.scroll_to_caret = true;
    }

    /// Liste ouverte : suit la frappe, et prend les flèches, Entrée, Tab avant l'éditeur.
    fn completion_keys(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.complete else { return };
        let (start, prefix) = self.word_before_caret();
        if c.uid != self.doc().uid || start != c.start || prefix.is_empty() {
            return self.complete = None;
        }
        let c = self.complete.as_mut().unwrap();
        let low = prefix.to_lowercase();
        let shown: Vec<String> = c.words.iter().filter(|w| w.len() > prefix.len() && w.to_lowercase().starts_with(&low)).cloned().collect();
        if shown != c.shown {
            (c.shown, c.sel) = (shown, 0);
        }
        if c.shown.is_empty() {
            return self.complete = None;
        }
        let n = c.shown.len();
        let (up, down, ok) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Tab),
            )
        });
        c.sel = if up { (c.sel + n - 1) % n } else if down { (c.sel + 1) % n } else { c.sel };
        if ok {
            let (s, w) = (c.start, c.shown[c.sel].clone());
            self.accept_completion(s, &w);
        }
    }

    fn completion_ui(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.complete else { return };
        let Some(r) = self.doc().view.caret_rect else { return };
        let pal = self.pal();
        let mut pick = None;
        egui::Area::new(Id::unique("complete")).fixed_pos(r.left_bottom() + vec2(0.0, 2.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(4.0).show(ui, |ui| {
                ui.set_min_width(160.0);
                ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    for (k, w) in c.shown.iter().enumerate() {
                        let txt = RichText::new(w).font(FontId::monospace(13.0)).color(if k == c.sel { pal.accent } else { pal.fg });
                        let resp = ui.add(egui::Button::selectable(k == c.sel, txt).frame_when_inactive(false));
                        if k == c.sel {
                            resp.scroll_to_me(None);
                        }
                        if resp.clicked() {
                            pick = Some(w.clone());
                        }
                    }
                });
            });
        });
        if let Some(w) = pick {
            let s = c.start;
            self.accept_completion(s, &w);
            self.focus_editor(ctx);
        }
    }

    /// Liste des fonctions du document actif, recalculée quand il change (au plus 2 fois par seconde).
/// Capture de code : aperçu à gauche, réglages à droite, export en bas des réglages.
    fn shot_ui(&mut self, ctx: &egui::Context) {
        let Some(mut sh) = self.shot.take() else { return };
        let ss = self.syntaxes.clone();
        let th = self.themes.get(&sh.theme);
        if sh.pending.is_some() {
            if let Some((img, copy, path)) = sh.capture_step(ctx, &ss, &th) {
                let [w, h] = img.resolution();
                let mut msg = vec![];
                if copy {
                    ctx.copy_image(img.clone());
                    msg.push(tf!("image copiée ({w} × {h})", "image copied ({w} × {h})"));
                }
                if let Some(p) = path {
                    msg.push(match shot::save_png(&img, &p) {
                        Ok(()) => tf!("enregistrée : {}", "saved: {}", p.display()),
                        Err(e) => tf!("erreur d'enregistrement : {e}", "could not save: {e}"),
                    });
                }
                self.status = msg.join(" · ");
            }
        }
        if !self.shot_open {
            self.shot = sh.pending.is_some().then_some(sh);
            return;
        }
        let pal = self.pal();
        let mut open = true;
        let (mut copy, mut save) = (false, false);
        let langs = &self.langs;
        let status = self.status.clone();
        let view = ctx.content_rect();
        let wsize = [1040.0f32.min(view.width() - 40.0), 640.0f32.min(view.height() - 110.0)];
        egui::Window::new(t("Capture de code")).open(&mut open).collapsible(false).resizable(true).default_size(wsize).show(ctx, |ui| {
            dialog_look(ui, &pal);
            let avail = ui.available_size();
            ui.horizontal_top(|ui| {
                // Aperçu, sur un damier pour voir la transparence.
                let (rect, _) = ui.allocate_exact_size(vec2((avail.x - 300.0).max(300.0), avail.y.max(420.0)), Sense::hover());
                let p = ui.painter_at(rect);
                let k = 10.0;
                for (i, y) in (0..(rect.height() / k).ceil() as usize).map(|i| (i, rect.top() + i as f32 * k)) {
                    for (j, x) in (0..(rect.width() / k).ceil() as usize).map(|j| (j, rect.left() + j as f32 * k)) {
                        let c = if (i + j) % 2 == 0 { Color32::from_gray(60) } else { Color32::from_gray(80) };
                        p.rect_filled(Rect::from_min_size(pos2(x, y), vec2(k, k)), 0.0, c);
                    }
                }
                let size = sh.size(ctx, &ss, &th);
                let s = (rect.width() / size.x).min(rect.height() / size.y).min(1.0) * 0.96;
                sh.paint(&p, &ss, &th, rect.center() - size * s / 2.0, s, None);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.set_width(280.0);
                    ScrollArea::vertical().max_height(avail.y.max(420.0)).show(ui, |ui| {
                        let label = |ui: &mut egui::Ui, s: &str| ui.label(RichText::new(s).color(pal.muted).small());
                        label(ui, t("Thème"));
                        egui::ComboBox::from_id_salt("shot_theme").width(260.0).selected_text(&sh.theme).show_ui(ui, |ui| {
                            for (n, _) in theme::THEMES {
                                ui.selectable_value(&mut sh.theme, n.to_string(), *n);
                            }
                        });
                        label(ui, t("Langage"));
                        egui::ComboBox::from_id_salt("shot_lang").width(260.0).selected_text(&sh.lang).show_ui(ui, |ui| {
                            for l in langs {
                                ui.selectable_value(&mut sh.lang, l.clone(), l.as_str());
                            }
                        });
                        label(ui, t("Fond"));
                        ui.horizontal_wrapped(|ui| {
                            for (i, (name, a, b)) in shot::BACKGROUNDS.iter().enumerate() {
                                let (r, resp) = ui.allocate_exact_size(vec2(44.0, 28.0), Sense::click());
                                let p = ui.painter();
                                match i {
                                    shot::TRANSPARENT => {
                                        p.rect_filled(r, 6.0, Color32::from_gray(200));
                                        p.rect_filled(Rect::from_min_max(r.min, r.center()), 0.0, Color32::from_gray(140));
                                        p.rect_filled(Rect::from_min_max(r.center(), r.max), 0.0, Color32::from_gray(140));
                                    }
                                    shot::CUSTOM => {
                                        p.rect_filled(Rect::from_min_max(r.min, pos2(r.center().x, r.max.y)), 0.0, sh.custom[0]);
                                        p.rect_filled(Rect::from_min_max(pos2(r.center().x, r.min.y), r.max), 0.0, sh.custom[1]);
                                    }
                                    _ => {
                                        p.rect_filled(Rect::from_min_max(r.min, pos2(r.center().x, r.max.y)), 0.0, Color32::from_rgb(a[0], a[1], a[2]));
                                        p.rect_filled(Rect::from_min_max(pos2(r.center().x, r.min.y), r.max), 0.0, Color32::from_rgb(b[0], b[1], b[2]));
                                    }
                                }
                                let on = sh.bg == i;
                                p.rect_stroke(r, 6.0, Stroke::new(if on { 2.0 } else { 1.0 }, if on { pal.accent } else { pal.border }), egui::StrokeKind::Outside);
                                if resp.on_hover_text(t(name)).clicked() {
                                    sh.bg = i;
                                }
                            }
                        });
                        if sh.bg == shot::CUSTOM {
                            ui.horizontal(|ui| {
                                egui::color_picker::color_edit_button_srgba(ui, &mut sh.custom[0], egui::color_picker::Alpha::Opaque);
                                egui::color_picker::color_edit_button_srgba(ui, &mut sh.custom[1], egui::color_picker::Alpha::Opaque);
                                label(ui, t("début → fin du dégradé"));
                            });
                        }
                        ui.add_space(4.0);
                        ui.add(egui::Slider::new(&mut sh.padding, 0.0..=160.0).text(t("Marge")).suffix(" pt"));
                        ui.add(egui::Slider::new(&mut sh.font, 9.0..=28.0).text(t("Texte")).suffix(" pt"));
                        ui.add(egui::Slider::new(&mut sh.width, 0.0..=1600.0).text(t("Largeur min.")).suffix(" pt"))
                            .on_hover_text(t("0 : au plus juste autour du code"));
                        ui.horizontal(|ui| {
                            label(ui, t("Format"));
                            for (i, (n, _)) in shot::RATIOS.iter().enumerate() {
                                ui.selectable_value(&mut sh.ratio, i, t(n));
                            }
                        });
                        ui.checkbox(&mut sh.chrome, t("Barre de fenêtre (pastilles)"));
                        ui.checkbox(&mut sh.shadow, t("Ombre"));
                        ui.checkbox(&mut sh.dedent, t("Retirer l'indentation commune"));
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut sh.numbers, t("Numéros de ligne à partir de"));
                            ui.add_enabled(sh.numbers, egui::DragValue::new(&mut sh.first).range(1..=usize::MAX));
                        });
                        label(ui, t("Titre"));
                        ui.add(TextEdit::singleline(&mut sh.title).desired_width(260.0));
                        label(ui, t("Note sous le code"));
                        ui.add(TextEdit::multiline(&mut sh.note).desired_rows(2).desired_width(260.0));
                        ui.separator();
                        ui.horizontal(|ui| {
                            label(ui, t("Résolution"));
                            for k in [1.0, 2.0, 3.0] {
                                ui.selectable_value(&mut sh.scale, k, format!("{k}×"));
                            }
                        });
                        ui.horizontal(|ui| {
                            copy = primary(ui, &pal, t("Copier l'image")).clicked();
                            save = ui.button(t("Enregistrer en PNG…")).clicked();
                        });
                        if !status.is_empty() {
                            label(ui, &status);
                        }
                    });
                });
            });
        });
        // Captures du README : export automatique vers ce fichier.
        static AUTO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if let Some(p) = std::env::var_os("NOTEFAST_SHOT_PNG").filter(|_| !AUTO.swap(true, std::sync::atomic::Ordering::Relaxed)) {
            sh.note = std::env::var("NOTEFAST_SHOT_NOTE").unwrap_or_default();
            sh.numbers = true;
            sh.bg = std::env::var("NOTEFAST_SHOT_BG").ok().and_then(|v| v.parse().ok()).unwrap_or(sh.bg);
            sh.export(false, Some(p.into()));
        }
        if copy {
            sh.export(true, None);
        }
        if save {
            let name = format!("{}.png", sh.title.trim().trim_end_matches(|c: char| c != '.' && !c.is_alphanumeric()).replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_"));
            if let Some(p) = FileDialog::new().set_file_name(if name == ".png" { "code.png".into() } else { name }).add_filter("PNG", &["png"]).save_file() {
                sh.export(false, Some(p));
            }
        }
        self.shot_open = open;
        self.shot = Some(sh);
    }

/// Aperçu du Markdown de l'onglet actif, refait seulement quand le texte change.
    fn md_ui(&mut self, ui: &mut egui::Ui) {
        let d = self.doc();
        let key = (d.uid, d.buf.version);
        let base = d.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf);
        let frac = d.view.scroll_frac();
        if self.md.0 != key {
            self.md = (key, self.doc().buf.text());
            self.md_tags = fence_tags(&self.md.1);
        }
        // Blocs de code coloriés comme dans l'éditeur, pour chaque langage présent dans le document.
        let theme = self.applied.as_ref().unwrap().0.clone();
        let fns: Vec<(String, Box<egui_commonmark::RenderCodeBlockFn>)> = self
            .md_tags
            .iter()
            .filter(|t| self.syntaxes.find_syntax_by_token(t).is_some())
            .map(|t| {
                let (ss, th, jobs, tag) = (self.syntaxes.clone(), theme.clone(), self.md_jobs.clone(), t.clone());
                let f: Box<egui_commonmark::RenderCodeBlockFn> = Box::new(move |ui: &mut egui::Ui, code: String| md_code(ui, &ss, &tag, &th, &jobs, &code));
                (t.clone(), f)
            })
            .collect();
        let mut viewer = egui_commonmark::CommonMarkViewer::new().render_html_fn(Some(&md_html));
        for (t, f) in &fns {
            viewer = viewer.render_codeblock_fn(t.clone(), Some(f.as_ref()));
        }
        if self.md.1.len() > 512 << 10 {
            // ponytail: très gros Markdown : seules les parties visibles sont dessinées, sans suivre l'éditeur.
            viewer.show_scrollable(egui::Id::unique(("md", key.0)), ui, &mut self.md_cache, &egui_commonmark::CommonMarkScrollOptions::default().viewport_cache(true), &self.md.1);
        } else {
            // L'aperçu suit l'éditeur quand celui-ci défile ; on peut aussi le faire défiler seul.
            let mut area = ScrollArea::vertical().id_salt(("md", key.0)).auto_shrink(false);
            if (frac - self.md_scroll.0).abs() > 1e-4 {
                area = area.vertical_scroll_offset(frac * self.md_scroll.1);
            }
            let out = area.show(ui, |ui| viewer.show(ui, &mut self.md_cache, &self.md.1));
            self.md_scroll = (frac, (out.content_size.y - out.inner_rect.height()).max(0.0));
        }
        if self.md_jobs.borrow().len() > 400 {
            self.md_jobs.borrow_mut().clear();
        }
        // Les liens cliqués reviennent à la fenêtre : adresses web au navigateur, fichiers voisins dans un onglet.
        let urls: Vec<String> = ui.ctx().output_mut(|o| {
            let mut urls = vec![];
            o.commands.retain(|c| match c {
                egui::OutputCommand::OpenUrl(u) => {
                    urls.push(u.url.clone());
                    false
                }
                _ => true,
            });
            urls
        });
        for u in urls {
            if let Some(path) = md_link(&u, base.as_deref()) {
                match path {
                    Ok(web) => _ = std::process::Command::new("explorer").arg(web).spawn(),
                    Err(file) => self.open_path(&file),
                }
            }
        }
    }

/// Octets du fichier, 16 par ligne : position, hexadécimal, caractères.
    /// Fichier enregistré : lu sur le disque, seulement les lignes visibles (un fichier énorme
    /// s'affiche tout de suite), et modifiable octet par octet (remplacement, Ctrl+S écrit les
    /// octets changés à leur place). Sinon : le texte tel qu'il serait enregistré, en lecture seule.
    fn hex_ui(&mut self, ui: &mut egui::Ui, i: usize) {
        use std::io::{Read, Seek};
        let pal = self.pal();
        let d = &self.docs[i];
        let disk = d.path.clone().filter(|p| !d.dirty() && p.is_file());
        let uid = d.uid;
        if disk.is_none() && self.hex_bytes.0 != (d.uid, d.buf.version) {
            let b = doc::encode_rope(&d.buf.rope, d.eol, d.encoding).unwrap_or_default();
            self.hex_bytes = ((d.uid, d.buf.version), Arc::new(b));
        }
        let mem = self.hex_bytes.1.clone();
        let len = disk.as_ref().map_or(mem.len() as u64, |p| std::fs::metadata(p).map_or(0, |m| m.len()));
        let font = egui::FontId::monospace(self.cfg.font_size);
        let (cw, row_h) = ui.fonts_mut(|f| (f.glyph_width(&font, '0'), f.row_height(&font)));
        let mut file = disk.as_ref().and_then(|p| std::fs::File::open(p).ok());
        let read = |file: &mut Option<std::fs::File>, start: u64, n: usize| -> Vec<u8> {
            match file.as_mut() {
                Some(f) => {
                    let mut buf = vec![0; n];
                    let got = f.seek(std::io::SeekFrom::Start(start)).and_then(|_| f.read(&mut buf)).unwrap_or(0);
                    buf.truncate(got);
                    buf
                }
                None => mem[(start as usize).min(mem.len())..(start as usize + n).min(mem.len())].to_vec(),
            }
        };
        let editable = disk.is_some() && len > 0;
        let he = self.hex_edit.entry(uid).or_default();
        let id = Id::unique(("hexview", uid));
        egui::Frame::NONE.fill(pal.bg).inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            let info = match (editable, he.patches.is_empty()) {
                (false, _) if disk.is_some() => tf!("Lecture seule · {} octets", "Read-only · {} bytes", len),
                (false, _) => tf!("Lecture seule · {} octets · texte non enregistré, encodé comme à l'enregistrement", "Read-only · {} bytes · unsaved text, encoded as it would be saved", len),
                (true, true) => tf!("{} octets · tapez pour remplacer, Tab : hexadécimal ↔ caractères", "{} bytes · type to overwrite, Tab: hex ↔ characters", len),
                (true, false) => tf!("{} octets · {} modifié(s) : Ctrl+S pour écrire dans le fichier, Ctrl+Z pour annuler", "{} bytes · {} changed: Ctrl+S writes them to the file, Ctrl+Z undoes", len, he.patches.len()),
            };
            ui.label(RichText::new(info).color(if he.patches.is_empty() { pal.muted } else { pal.accent }).small());
            ui.add_space(4.0);
            // Clavier : seulement quand la vue a le focus (clic dedans, ou à l'ouverture).
            let focused = ui.memory(|m| m.has_focus(id));
            let visible_rows = ((ui.available_height() / row_h) as u64).max(1);
            if focused && editable {
                let evs = ui.input(|inp| inp.events.clone());
                for ev in evs {
                    match ev {
                        egui::Event::Key { key, pressed: true, modifiers, .. } => {
                            let to = match key {
                                Key::ArrowLeft => Some(he.cur.saturating_sub(1)),
                                Key::ArrowRight => Some(he.cur + 1),
                                Key::ArrowUp => Some(he.cur.saturating_sub(16)),
                                Key::ArrowDown => Some(he.cur + 16),
                                Key::PageUp => Some(he.cur.saturating_sub(16 * visible_rows)),
                                Key::PageDown => Some(he.cur + 16 * visible_rows),
                                Key::Home if modifiers.command => Some(0),
                                Key::End if modifiers.command => Some(len),
                                Key::Home => Some(he.cur / 16 * 16),
                                Key::End => Some(he.cur / 16 * 16 + 15),
                                _ => None,
                            };
                            if let Some(to) = to {
                                he.move_to(to, len);
                            } else if key == Key::Tab {
                                he.ascii ^= true;
                                he.low = false;
                            } else if key == Key::Z && modifiers.command {
                                he.undo();
                            }
                        }
                        egui::Event::Text(t) => {
                            for c in t.chars() {
                                let orig = read(&mut file, he.cur, 1).first().copied().unwrap_or(0);
                                he.type_char(c, orig, len);
                            }
                        }
                        _ => {}
                    }
                }
                // Tab et les flèches restent dans la vue.
                ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false }));
            }
            let rows = len.div_ceil(16) as usize;
            // show_rows compte l'espacement entre éléments dans la hauteur d'une ligne.
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut area = ScrollArea::both().id_salt(("hex", uid)).auto_shrink(false);
            if std::mem::take(&mut he.scroll) {
                let row = (he.cur / 16) as f32;
                let (top, h) = (he.view.0, he.view.1);
                if row * row_h < top || (row + 1.0) * row_h > top + h {
                    area = area.vertical_scroll_offset((row * row_h - h / 2.0).max(0.0));
                }
            }
            let out = area.show_rows(ui, row_h, rows, |ui, range| {
                let start = range.start as u64 * 16;
                let n = ((range.end - range.start) * 16).min((len - start.min(len)) as usize);
                let mut chunk = read(&mut file, start, n);
                let changed = he.overlay(start, &mut chunk);
                let (rect, _) = ui.allocate_exact_size(vec2(cw * 78.0, row_h * (range.end - range.start) as f32), Sense::hover());
                let resp = ui.interact(rect, id, Sense::click());
                if resp.clicked() {
                    resp.request_focus();
                    if let Some(p) = resp.interact_pointer_pos() {
                        let row = start + ((p.y - rect.top()) / row_h) as u64 * 16;
                        let col = (p.x - rect.left()) / cw;
                        let (byte, ascii) = match col {
                            c if c >= 60.0 => (((c - 61.0).max(0.0) as u64).min(15), true),
                            c => {
                                // Colonnes hexadécimales : 3 caractères par octet, un espace de plus au milieu.
                                let x = (c - 10.0).max(0.0) - if c >= 34.0 { 1.0 } else { 0.0 };
                                (((x / 3.0) as u64).min(15), false)
                            }
                        };
                        he.move_to(row + byte, len);
                        he.ascii = ascii;
                    }
                }
                let p = ui.painter();
                let hex_col = |b: usize| 10.0 + b as f32 * 3.0 + if b >= 8 { 1.0 } else { 0.0 };
                for (k, row) in chunk.chunks(16).enumerate() {
                    let y = rect.top() + k as f32 * row_h;
                    let at = |col: f32| pos2(rect.left() + col * cw, y);
                    p.text(at(0.0), egui::Align2::LEFT_TOP, format!("{:08X}", start + k as u64 * 16), font.clone(), pal.muted);
                    for (j, &b) in row.iter().enumerate() {
                        let off = start + (k * 16 + j) as u64;
                        if off == he.cur && editable {
                            // Curseur : la case active est pleine, l'autre colonne seulement soulignée.
                            let fill = pal.accent.gamma_multiply(if focused { 0.35 } else { 0.15 });
                            let (main, other) = if he.ascii { (61.0 + j as f32, hex_col(j)) } else { (hex_col(j), 61.0 + j as f32) };
                            let w = if he.ascii { 1.0 } else { 2.0 };
                            p.rect_filled(Rect::from_min_size(at(main), vec2(cw * w, row_h)), 2.0, fill);
                            if !he.ascii && he.low {
                                p.rect_filled(Rect::from_min_size(at(main + 1.0) + vec2(0.0, row_h - 2.0), vec2(cw, 2.0)), 0.0, pal.accent);
                            }
                            let ow = if he.ascii { 2.0 } else { 1.0 };
                            p.rect_filled(Rect::from_min_size(at(other) + vec2(0.0, row_h - 2.0), vec2(cw * ow, 2.0)), 0.0, pal.accent);
                        }
                        let col = if changed.contains(&off) { pal.accent } else { pal.fg };
                        p.text(at(hex_col(j)), egui::Align2::LEFT_TOP, format!("{b:02X}"), font.clone(), col);
                        let ch = if (0x20..0x7f).contains(&b) { b as char } else { '.' };
                        p.text(at(61.0 + j as f32), egui::Align2::LEFT_TOP, ch.to_string(), font.clone(), if changed.contains(&off) { pal.accent } else { pal.muted });
                    }
                }
            });
            he.view = (out.state.clamped_offset().y, out.inner_rect.height());
            if he.focus {
                he.focus = false;
                ui.memory_mut(|m| m.request_focus(id));
            }
        });
    }

    /// Écrit les octets modifiés de la vue hexadécimale à leur place dans le fichier, puis relit
    /// le document. false si l'écriture a échoué (rien n'est perdu : les octets restent en attente).
    fn hex_save(&mut self, i: usize) -> bool {
        use std::io::{Seek, Write};
        let uid = self.docs[i].uid;
        let Some(path) = self.docs[i].path.clone() else { return false };
        let Some(he) = self.hex_edit.get_mut(&uid).filter(|h| !h.patches.is_empty()) else { return true };
        let res = std::fs::OpenOptions::new().write(true).open(&path).and_then(|mut f| {
            for &(off, b) in &he.patches {
                f.seek(std::io::SeekFrom::Start(off))?;
                f.write_all(&[b])?;
            }
            f.flush()
        });
        match res {
            Ok(()) => {
                let n = he.patches.len();
                he.patches.clear();
                if let Err(e) = self.docs[i].reload() {
                    self.status = logged(tf!("Rechargement impossible : {e}", "Could not reload: {e}"));
                } else {
                    self.status = tf!("{n} octet(s) écrit(s) dans {}", "{n} byte(s) written to {}", path.display());
                }
                true
            }
            Err(e) => {
                self.status = tf!("Échec de l'écriture : {e}", "Could not write: {e}");
                false
            }
        }
    }

    /// Octets modifiés en hexadécimal et pas encore écrits : les écrire, les abandonner ou
    /// annuler (false).
    fn confirm_hex(&mut self, i: usize) -> bool {
        let uid = self.docs[i].uid;
        if self.hex_edit.get(&uid).is_none_or(|h| h.patches.is_empty()) {
            return true;
        }
        self.active = i;
        let msg = tf!("Écrire les octets modifiés dans « {} » ?", "Write the changed bytes to “{}”?", self.docs[i].title());
        match ask("Notefast++", &msg, MessageButtons::YesNoCancel) {
            MessageDialogResult::Yes => self.hex_save(i),
            MessageDialogResult::No => {
                self.hex_edit.remove(&uid);
                true
            }
            _ => false,
        }
    }

/// À propos : nom, version, auteur, licence, liens ; mise à jour, informations, licences tierces.
    /// Note rapide (Ctrl+Alt+N, même depuis un autre programme) : affiche la fenêtre sur la note,
    /// ou, si on y est déjà, l'enregistre et réduit la fenêtre.
    fn quick_note(&mut self, ctx: &egui::Context, global: bool) {
        let p = quick_note_path();
        let on_it = self.doc().path.as_deref() == Some(p.as_path());
        if global && on_it && self.focused {
            if self.doc().dirty() {
                self.save(self.active, false);
            }
            return ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        if !p.exists() {
            let _ = std::fs::create_dir_all(data_dir());
            let _ = std::fs::write(&p, "");
        }
        self.open_path(&p);
        self.cfg.recent.retain(|r| *r != p);
        if self.doc().path.as_deref() == Some(p.as_path()) {
            let end = self.doc().buf.len();
            self.doc_mut().buf.sel = Sel::caret(end);
            self.doc_mut().view.scroll_to_caret = true;
        }
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        self.focus_editor(ctx);
    }

    /// Journaux suivis : lignes d'erreur en rouge et d'avertissement en orange (seules les
    /// lignes nouvelles sont lues), et filtre affiché dans le panneau des résultats.
    fn update_follow(&mut self) {
        let (red, amber) = (Color32::from_rgb(235, 90, 90), Color32::from_rgb(230, 170, 60));
        let compared = self.compare.as_ref().map(|c| [c.old, c.new]).unwrap_or_default();
        let uids: Vec<u64> = self.follow.keys().copied().collect();
        for uid in uids {
            let Some(i) = self.docs.iter().position(|d| d.uid == uid) else {
                self.follow.remove(&uid);
                continue;
            };
            let f = self.follow.get_mut(&uid).unwrap();
            let d = &mut self.docs[i];
            if f.version != d.buf.version && !compared.contains(&uid) {
                let n = d.buf.rope.len_lines();
                if n < f.lines {
                    (f.lines, f.errors, f.warns) = (0, 0, 0); // fichier vidé ou remplacé : on relit tout
                    d.view.diff.clear();
                }
                // ponytail: la dernière ligne lue est relue (elle a pu grandir) ; journal réécrit au milieu non vu.
                let from = f.lines.saturating_sub(1);
                d.view.diff.retain(|r| r.0 < from);
                for r in &mut d.view.diff {
                    r.1 = r.1.min(from);
                }
                for l in from..n {
                    let low = d.buf.line_text(l).to_lowercase();
                    let c = if ["error", "fatal", "exception", "panic", "critical", "échec", "erreur"].iter().any(|w| low.contains(w)) {
                        red
                    } else if low.contains("warn") || low.contains("attention") {
                        amber
                    } else {
                        continue;
                    };
                    match d.view.diff.last_mut() {
                        Some(last) if last.1 == l && last.2 == c => last.1 = l + 1,
                        _ => d.view.diff.push((l, l + 1, c)),
                    }
                }
                let count = |c: Color32| d.view.diff.iter().filter(|r| r.2 == c).map(|r| r.1 - r.0).sum();
                (f.errors, f.warns) = (count(red), count(amber));
                (f.lines, f.version) = (n, d.buf.version);
            }
            // Filtre : les lignes qui le contiennent, dans le panneau des résultats.
            if i == self.active && !f.filter.is_empty() && f.shown != (d.buf.version, f.filter.clone()) {
                f.shown = (d.buf.version, f.filter.clone());
                let Ok(re) = regex::RegexBuilder::new(&regex::escape(&f.filter)).case_insensitive(true).build() else { continue };
                let what = f.filter.clone();
                let hits = grep::hits_in(&d.search_text(), &re);
                let name = d.title();
                self.new_results(tf!("Lignes contenant « {what} » dans {name}", "Lines containing “{what}” in {name}"));
                let r = &mut self.results;
                (r.files, r.hits) = (usize::from(!hits.is_empty()), hits.len());
                r.rows.push(Row::File(name, hits.len()));
                r.rows.extend(hits.into_iter().map(|h| Row::Hit(Loc::Doc(uid), h)));
                r.scanned = Some(1);
            }
        }
    }

    fn follow_bar(&mut self, ui: &mut egui::Ui, i: usize) {
        let uid = self.docs[i].uid;
        let pal = self.pal();
        let Some(f) = self.follow.get_mut(&uid) else { return };
        let mut stop = false;
        egui::Frame::NONE.fill(pal.panel).inner_margin(egui::Margin::symmetric(10, 4)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("● Suivi en direct")).color(pal.accent).strong());
                ui.label(RichText::new(tf!("{} erreur(s)", "{} error(s)", f.errors)).color(if f.errors > 0 { Color32::from_rgb(235, 90, 90) } else { pal.muted }));
                ui.label(RichText::new(tf!("{} avertissement(s)", "{} warning(s)", f.warns)).color(if f.warns > 0 { Color32::from_rgb(230, 170, 60) } else { pal.muted }));
                ui.add(TextEdit::singleline(&mut f.filter).hint_text(t("Filtrer les lignes…")).desired_width(220.0));
                if ui.button(t("Arrêter le suivi")).clicked() {
                    stop = true;
                }
            });
        });
        if stop {
            self.follow.remove(&uid);
            self.docs[i].view.diff.clear();
        }
    }

    /// Ce qui est copié dans Notefast++ ou collé depuis un autre programme.
    fn remember_clips(&mut self, ctx: &egui::Context) {
        let copied: Vec<String> = ctx.output(|o| o.commands.iter().filter_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None }).collect());
        let pasted: Vec<String> = ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Paste(t) = e { Some(t.clone()) } else { None }).collect());
        for t in copied.into_iter().chain(pasted) {
            if t.trim().is_empty() || t.len() > 1 << 20 {
                continue;
            }
            self.clips.retain(|c| *c != t);
            self.clips.insert(0, t);
            self.clips.truncate(20);
        }
    }

    fn clip_ui(&mut self, ctx: &egui::Context) {
        let Some((query, sel, focus)) = &mut self.clip_pick else { return };
        let q = query.to_lowercase();
        let items: Vec<usize> = (0..self.clips.len()).filter(|&i| self.clips[i].to_lowercase().contains(&q)).collect();
        let mut chosen = None;
        egui::Area::new(Id::unique("clips")).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 70.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(8).corner_radius(8).show(ui, |ui| {
                ui.set_width(600.0);
                let (down, up, enter) = ui.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::Enter)));
                let r = ui.add(TextEdit::singleline(query).hint_text(t("Historique du presse-papiers : filtrer…")).desired_width(f32::INFINITY).margin(vec2(8.0, 6.0)));
                if std::mem::take(focus) {
                    r.request_focus();
                }
                if r.changed() {
                    *sel = 0;
                }
                if down {
                    *sel = (*sel + 1).min(items.len().saturating_sub(1));
                }
                if up {
                    *sel = sel.saturating_sub(1);
                }
                for (k, &i) in items.iter().enumerate() {
                    let c = &self.clips[i];
                    let first: String = c.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().chars().take(80).collect();
                    let more = c.lines().count();
                    let label = if more > 1 { tf!("{first}   (+{} lignes)", "{first}   (+{} lines)", more - 1) } else { first };
                    let b = ui.add(Button::selectable(k == *sel, label).min_size(vec2(ui.available_width(), 0.0)));
                    if b.clicked() || enter && k == *sel {
                        chosen = Some(i);
                    }
                }
                if items.is_empty() {
                    ui.label(RichText::new(t("Aucun texte ne correspond")).weak());
                }
            });
        });
        if let Some(i) = chosen {
            let text = self.clips[i].clone();
            self.clip_pick = None;
            let ins = doc::normalize_eol(text.clone());
            self.doc_mut().buf.each_sel(|b, _| b.insert(&ins));
            self.doc_mut().view.scroll_to_caret = true;
            ctx.copy_text(text);
            self.focus_editor(ctx);
        }
    }

    /// Aligne le tableau Markdown autour du curseur ; `tab` : Some(true) cellule suivante
    /// (une ligne neuve après la dernière), Some(false) précédente. false hors d'un tableau.
    fn md_table(&mut self, i: usize, tab: Option<bool>) -> bool {
        let b = &mut self.docs[i].buf;
        let l = b.line_of(b.sel.head);
        if !mdtable::is_row(&b.line_text(l)) {
            return false;
        }
        let (mut first, mut last) = (l, l);
        while first > 0 && mdtable::is_row(&b.line_text(first - 1)) {
            first -= 1;
        }
        while last + 1 < b.rope.len_lines() && mdtable::is_row(&b.line_text(last + 1)) {
            last += 1;
        }
        let mut lines: Vec<String> = (first..=last).map(|k| b.line_text(k)).collect();
        let (r, c) = (l - first, mdtable::cell_at(&lines[l - first], b.sel.head - b.line_start(l)));
        let (a, z) = (b.line_start(first), b.line_end(last));
        let (mut out, mut w) = mdtable::align(&lines);
        let (mut r, mut c) = (r, c.min(w.len() - 1));
        match tab {
            Some(true) if c + 1 < w.len() => c += 1,
            Some(true) => {
                (r, c) = (r + 1, 0);
                while r < out.len() && mdtable::is_sep_line(&out[r]) {
                    r += 1;
                }
                if r == out.len() {
                    lines.push("|".repeat(w.len() + 1));
                    (out, w) = mdtable::align(&lines);
                }
            }
            Some(false) if c > 0 => c -= 1,
            Some(false) => {
                let mut k = r;
                while k > 0 {
                    k -= 1;
                    if !mdtable::is_sep_line(&out[k]) {
                        (r, c) = (k, w.len() - 1);
                        break;
                    }
                }
            }
            None => {}
        }
        // Le contenu de la cellule visée est sélectionné, prêt à être remplacé.
        let row_start: usize = out[..r].iter().map(|s| s.chars().count() + 1).sum();
        let s = a + row_start + mdtable::cell_start(&w, c);
        let len = mdtable::cells(&out[r]).get(c).map_or(0, |x| x.chars().count());
        b.replace(a, z, &out.join("\n"), Sel { anchor: s, head: s + len });
        self.docs[i].view.scroll_to_caret = true;
        true
    }

    /// Cases non cochées des onglets ouverts et des fichiers récents, dans les résultats.
    fn tasks(&mut self) {
        let re = regex::Regex::new(r"(?m)^[ \t]*[-*+] \[ \] .*").unwrap();
        self.new_results(t("Tâches à faire").into());
        let mut open = HashSet::new();
        let mut found: Vec<(String, Vec<(Loc, grep::Hit)>)> = vec![];
        for d in &mut self.docs {
            open.extend(d.path.clone());
            let hits = grep::hits_in(&d.search_text(), &re);
            if !hits.is_empty() {
                let uid = d.uid;
                found.push((d.title(), hits.into_iter().map(|h| (Loc::Doc(uid), h)).collect()));
            }
        }
        for p in self.cfg.recent.iter().filter(|p| !open.contains(*p)) {
            let small = std::fs::metadata(p).is_ok_and(|m| m.len() <= 5 << 20);
            if !small || crypt::is_encrypted_file(p) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(p) else { continue };
            let hits = grep::hits_in(&text, &re);
            if !hits.is_empty() {
                found.push((p.display().to_string(), hits.into_iter().map(|h| (Loc::File(p.clone()), h)).collect()));
            }
        }
        let r = &mut self.results;
        r.files = found.len();
        for (name, hits) in found {
            r.hits += hits.len();
            r.rows.push(Row::File(name, hits.len()));
            r.rows.extend(hits.into_iter().map(|(l, h)| Row::Hit(l, h)));
        }
        r.scanned = Some(r.files);
        if r.hits == 0 {
            self.status = t("Aucune case à cocher en attente (onglets ouverts et fichiers récents)").into();
        }
    }

    fn qr_ui(&mut self, ctx: &egui::Context) {
        let Some(qr) = &self.qr else { return };
        let pal = self.pal();
        let mut open = true;
        egui::Window::new(t("QR code")).id(Id::unique("qr")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            dialog_look(ui, &pal);
            match qr {
                Ok((n, dark)) => {
                    // Marge blanche de 4 modules autour : exigée par les lecteurs.
                    let m = ((360.0 / (n + 8) as f32).floor()).max(2.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(m * (n + 8) as f32, m * (n + 8) as f32), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(rect, 4.0, Color32::WHITE);
                    for (k, _) in dark.iter().enumerate().filter(|x| *x.1) {
                        let (x, y) = ((k % n + 4) as f32, (k / n + 4) as f32);
                        p.rect_filled(Rect::from_min_size(rect.min + vec2(x * m, y * m), vec2(m, m)), 0.0, Color32::BLACK);
                    }
                    ui.label(RichText::new(t("Visez-le avec l'appareil photo du téléphone.")).color(pal.muted));
                }
                Err(e) => {
                    ui.label(RichText::new(e).color(pal.dirty));
                }
            }
        });
        if !open || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.qr = None;
        }
    }

    fn set_zen(&mut self, ctx: &egui::Context, on: bool) {
        self.zen = on;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(on));
        self.focus_editor(ctx);
    }

    /// Mode écriture : le texte seul, centré, avec le nombre de mots (et un objectif).
    fn zen_ui(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let full = ui.available_rect_before_wrap();
        let cw = ui.fonts_mut(|f| f.glyph_width(&FontId::monospace(self.cfg.font_size), '0'));
        let w = (cw * 84.0 + 60.0).min(full.width());
        let r = Rect::from_center_size(full.center(), vec2(w, (full.height() - 70.0).max(100.0)));
        ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| self.show_doc(ui, self.active));
        let d = &self.docs[self.active];
        if (self.zen_words.0, self.zen_words.1) != (d.uid, d.buf.version) {
            let n = if d.buf.rope.len_bytes() <= 20 << 20 { d.buf.text().split_whitespace().count() } else { 0 };
            self.zen_words = (d.uid, d.buf.version, n);
        }
        let words = self.zen_words.2;
        let goal = &mut self.cfg.word_goal;
        egui::Area::new(Id::unique("zen_words")).anchor(egui::Align2::RIGHT_BOTTOM, vec2(-24.0, -14.0)).show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tf!("{words} mots", "{words} words")).color(pal.muted));
                if *goal > 0 {
                    let p = (words as f32 / *goal as f32).min(1.0);
                    ui.add(egui::ProgressBar::new(p).desired_width(120.0).desired_height(6.0).fill(if p >= 1.0 { Color32::from_rgb(80, 200, 120) } else { pal.accent }));
                }
                ui.add(egui::DragValue::new(goal).speed(50).range(0..=1_000_000).prefix(t("objectif : "))).on_hover_text(t("Nombre de mots visé (0 : aucun). Glisser ou double-cliquer pour changer."));
            });
        });
        egui::Area::new(Id::unique("zen_hint")).anchor(egui::Align2::LEFT_BOTTOM, vec2(24.0, -14.0)).show(ui.ctx(), |ui| {
            ui.label(RichText::new(t("Échap ou Maj+F11 : quitter le mode écriture")).color(pal.muted).small());
        });
    }

    fn pw_ui(&mut self, ctx: &egui::Context) {
        let pal = self.pal();
        let Some(p) = &self.pw else { return };
        let name = match (&p.open, p.set) {
            (Some(path), _) => path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            (None, Some(uid)) => self.docs.iter().find(|d| d.uid == uid).map_or_else(String::new, Document::title),
            _ => String::new(),
        };
        let setting = p.open.is_none();
        let p = self.pw.as_mut().unwrap();
        let (mut ok, mut cancel) = (false, false);
        let title = if setting { tf!("Chiffrer {}", "Encrypt {}", name) } else { tf!("Mot de passe de {}", "Password for {}", name) };
        egui::Window::new(title).id(Id::unique("password")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            dialog_look(ui, &pal);
            ui.set_width(380.0);
            if setting {
                ui.label(t("Le fichier sera enregistré chiffré (AES-256). Sans le mot de passe, il est illisible : personne ne peut le retrouver."));
                ui.add_space(6.0);
            }
            let r = ui.add(TextEdit::singleline(&mut p.a).password(true).hint_text(t("Mot de passe")).desired_width(f32::INFINITY));
            if std::mem::take(&mut p.focus) {
                r.request_focus();
            }
            let enter = |r: &egui::Response| r.lost_focus() && r.ctx.input(|i| i.key_pressed(Key::Enter));
            ok |= !setting && enter(&r);
            if setting {
                let r2 = ui.add(TextEdit::singleline(&mut p.b).password(true).hint_text(t("Confirmer le mot de passe")).desired_width(f32::INFINITY));
                ok |= enter(&r2);
            }
            if !p.err.is_empty() {
                ui.label(RichText::new(&p.err).color(pal.dirty));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ok |= primary(ui, &pal, "OK").clicked();
                cancel |= ui.button(t("Fermer")).clicked();
            });
        });
        if cancel {
            self.pw = None;
            return;
        }
        if !ok {
            return;
        }
        let p = self.pw.as_mut().unwrap();
        if let Some(path) = p.open.clone() {
            match Document::load_with(self.next_uid, &path, Some(&p.a)) {
                Ok(d) => {
                    self.pw = None;
                    self.add_loaded(d, &path);
                }
                Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                    p.err = t("Mot de passe incorrect (ou fichier abîmé)").into();
                    p.a.clear();
                    p.focus = true;
                }
                Err(e) => {
                    self.pw = None;
                    self.status = logged(tf!("Impossible d'ouvrir {} : {e}", "Could not open {}: {e}", path.display()));
                }
            }
        } else if let Some(uid) = p.set {
            if p.a.is_empty() {
                p.err = t("Choisissez un mot de passe").into();
            } else if p.a != p.b {
                p.err = t("Les deux mots de passe sont différents").into();
                p.b.clear();
            } else {
                let pw = std::mem::take(&mut p.a);
                self.pw = None;
                let Some(i) = self.docs.iter().position(|d| d.uid == uid) else { return };
                self.docs[i].password = Some(pw);
                self.docs[i].buf.mark_dirty();
                self.active = i;
                if self.save(i, false) {
                    self.status = t("Fichier chiffré et enregistré").into();
                }
            }
        }
    }

    fn table_ui(&mut self, ui: &mut egui::Ui, i: usize) {
        let pal = self.pal();
        ui.painter().rect_filled(ui.max_rect(), 0.0, pal.bg);
        let font = egui::FontId::monospace(self.cfg.font_size);
        let (cw, row_h) = ui.fonts_mut(|f| (f.glyph_width(&font, '0'), f.row_height(&font) + 6.0));
        let d = &self.docs[i];
        let uid = d.uid;
        let Some(tv) = self.table.get_mut(&uid) else { return };
        if tv.version != d.buf.version {
            let text = d.buf.text();
            let ext = d.path.as_ref().and_then(|p| p.extension()).map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
            tv.sep = table::detect(text.lines().next().unwrap_or(""), &ext);
            tv.rows = table::parse(&text, tv.sep);
            tv.version = d.buf.version;
            let ncol = tv.rows.iter().map(Vec::len).max().unwrap_or(0);
            tv.widths = (0..ncol)
                .map(|c| {
                    let n = tv.rows.iter().take(5000).filter_map(|r| r.get(c)).map(|x| x.text.lines().next().unwrap_or("").chars().count()).max().unwrap_or(0);
                    n.clamp(3, 40) as f32 * cw + 16.0
                })
                .collect();
            tv.resort();
        }
        let dark = theme::is_dark(pal.bg);
        let color = |c: usize| theme::mix(COL_COLORS[c % COL_COLORS.len()], pal.fg, if dark { 0.15 } else { 0.45 });
        let num_w = (tv.rows.len().max(1).ilog10() + 1) as f32 * cw + 16.0;
        let total_w = num_w + tv.widths.iter().sum::<f32>();
        // Colonne sous l'abscisse x (relative au début de la ligne).
        let col_at = |widths: &[f32], x: f32| {
            let mut left = num_w;
            widths.iter().position(|w| {
                left += w;
                x < left
            })
        };
        let mut commit = None;
        let sep_names = [(',', t("virgule")), (';', t("point-virgule")), ('\t', t("tabulation"))];
        let sep_name = sep_names.iter().find(|s| s.0 == tv.sep).map_or("?", |s| s.1);
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.label(RichText::new(tf!(
                "{} lignes · séparateur : {} · clic sur un en-tête pour trier, double-clic sur une cellule pour la modifier",
                "{} rows · separator: {} · click a header to sort, double-click a cell to edit it",
                tv.rows.len().saturating_sub(1),
                sep_name
            )).color(pal.muted).small());
        });
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        egui::ScrollArea::horizontal().id_salt(("table_h", uid)).auto_shrink(false).show(ui, |ui| {
            let paint_row = |ui: &egui::Ui, rect: Rect, row: &[table::Cell], num: String, header: bool, sort: Option<(usize, bool)>, widths: &[f32]| {
                let p = ui.painter_at(rect);
                p.text(pos2(rect.left() + num_w - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, num, font.clone(), pal.muted);
                let mut x = rect.left() + num_w;
                for (c, w) in widths.iter().enumerate() {
                    let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(*w, rect.height()));
                    p.vline(x, rect.y_range(), egui::Stroke::new(1.0, pal.border));
                    if let Some(v) = row.get(c) {
                        let mut s = v.text.lines().next().unwrap_or("").to_string();
                        if v.text.contains('\n') {
                            s.push_str(" ⏎");
                        }
                        if header && let Some((_, asc)) = sort.filter(|s| s.0 == c) {
                            s.push_str(if asc { " ▲" } else { " ▼" });
                        }
                        let col = if header { pal.accent } else { color(c) };
                        ui.painter_at(cell.shrink2(vec2(6.0, 0.0))).text(pos2(x + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, s, font.clone(), col);
                    }
                    x += w;
                }
            };
            if let Some(head) = tv.rows.first() {
                let (rect, resp) = ui.allocate_exact_size(vec2(total_w, row_h), egui::Sense::click());
                ui.painter().rect_filled(rect, 0.0, pal.panel);
                paint_row(ui, rect, head, String::new(), true, tv.sort, &tv.widths);
                if resp.clicked()
                    && let Some(c) = resp.interact_pointer_pos().and_then(|p| col_at(&tv.widths, p.x - rect.left()))
                {
                    tv.sort = match tv.sort {
                        Some((s, true)) if s == c => Some((c, false)),
                        Some((s, false)) if s == c => None,
                        _ => Some((c, true)),
                    };
                    tv.resort();
                }
                resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            egui::ScrollArea::vertical().id_salt(("table_v", uid)).auto_shrink(false).show_rows(ui, row_h, tv.order.len(), |ui, range| {
                for k in range {
                    let r = tv.order[k];
                    let (rect, resp) = ui.allocate_exact_size(vec2(total_w, row_h), egui::Sense::click());
                    if k % 2 == 1 {
                        ui.painter().rect_filled(rect, 0.0, theme::mix(pal.bg, pal.fg, 0.035));
                    }
                    paint_row(ui, rect, &tv.rows[r], r.to_string(), false, None, &tv.widths);
                    if resp.double_clicked()
                        && let Some(c) = resp.interact_pointer_pos().and_then(|p| col_at(&tv.widths, p.x - rect.left()))
                        && let Some(cell) = tv.rows[r].get(c)
                    {
                        tv.edit = Some((r, c, cell.text.clone(), true));
                    }
                    if let Some((er, ec, s, first)) = &mut tv.edit
                        && *er == r
                    {
                        let x = rect.left() + num_w + tv.widths[..*ec].iter().sum::<f32>();
                        let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(tv.widths[*ec].max(160.0), row_h));
                        let te = ui.put(cell, egui::TextEdit::singleline(s).font(font.clone()).margin(vec2(6.0, 2.0)));
                        if std::mem::take(first) {
                            te.request_focus();
                        } else if te.lost_focus() {
                            let keep = !ui.input(|i| i.key_pressed(Key::Escape));
                            let c = &tv.rows[*er][*ec];
                            if keep && *s != c.text {
                                commit = Some((c.a, c.b, table::quote(s, tv.sep)));
                            }
                            tv.edit = None;
                        }
                    }
                }
            });
        });
        if let Some((a, b, s)) = commit {
            self.docs[i].buf.replace(a, b, &s, Sel::caret(a));
        }
    }

    fn history_ui(&mut self, ctx: &egui::Context) {
        let Some((file, list)) = &self.hist else { return };
        let (file, pal) = (file.clone(), self.pal());
        let mut open = true;
        let mut act = None;
        let name = file.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        egui::Window::new(tf!("Historique de {}", "History of {}", name)).id(Id::unique("history")).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            dialog_look(ui, &pal);
            ui.set_min_width(460.0);
            if list.is_empty() {
                ui.label(t("Aucune version pour l'instant : une copie est gardée à chaque enregistrement."));
            }
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                for (i, (_, when, size)) in list.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(when).monospace());
                        ui.label(RichText::new(tf!("{:.1} Ko", "{:.1} KB", *size as f64 / 1024.0)).color(pal.muted).small());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(t("Restaurer")).on_hover_text(t("Remplace le texte de l'onglet par cette version (Ctrl+Z pour revenir)")).clicked() {
                                act = Some((i, 2));
                            }
                            if ui.button(t("Comparer")).on_hover_text(t("Ouvre cette version à côté du fichier, différences surlignées")).clicked() {
                                act = Some((i, 1));
                            }
                            if ui.button(t("Ouvrir")).clicked() {
                                act = Some((i, 0));
                            }
                        });
                    });
                }
            });
            ui.label(RichText::new(t("Les 50 dernières versions, gardées dans le dossier des réglages.")).color(pal.muted).small());
        });
        if !open {
            self.hist = None;
        }
        let Some((i, what)) = act else { return };
        let snap = self.hist.as_ref().unwrap().1[i].0.clone();
        self.history_act(&file, &snap, what);
    }

    /// 0 : ouvrir la version dans un onglet, 1 : la comparer au fichier, 2 : la restaurer.
    fn history_act(&mut self, file: &Path, snap: &Path, what: u8) {
        let snap = snap.to_path_buf();
        let Some(cur) = self.docs.iter().position(|d| d.path.as_deref() == Some(file)) else { return };
        let uid = self.docs[cur].uid;
        if what == 2 {
            match Document::load_with(0, &snap, self.docs[cur].password.as_deref()) {
                Ok(v) => {
                    self.active = cur;
                    let text = v.buf.text();
                    self.doc_mut().buf.set_text(&text, Sel::caret(0));
                    self.status = t("Version restaurée : Ctrl+S pour la garder, Ctrl+Z pour revenir").into();
                }
                Err(e) => self.status = logged(tf!("Impossible d'ouvrir {} : {e}", "Could not open {}: {e}", snap.display())),
            }
            return;
        }
        self.open_path(&snap);
        self.cfg.recent.retain(|p| p != &snap);
        if what == 1 {
            let old = self.doc().uid;
            if self.compare.is_some() {
                self.toggle_compare();
            }
            self.active = self.docs.iter().position(|d| d.uid == uid).unwrap_or(cur);
            self.other = Some(old);
            self.toggle_compare();
        }
        self.hist = None;
    }

    fn about_ui(&mut self, ctx: &egui::Context) {
        if !self.about {
            return;
        }
        let pal = self.pal();
        let icon = self
            .about_icon
            .get_or_insert_with(|| {
                let img = egui::ColorImage::from_rgba_unmultiplied([64, 64], include_bytes!("../assets/icon_64.rgba"));
                ctx.load_texture("about_icon", img, egui::TextureOptions::LINEAR)
            })
            .clone();
        let mut open = true;
        let mut cmds = vec![];
        egui::Window::new(t("À propos de Notefast++")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            dialog_look(ui, &pal);
            ui.set_width(400.0);
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                ui.add(egui::Image::new(&icon).fit_to_exact_size(vec2(64.0, 64.0)));
                ui.add_space(4.0);
                ui.label(RichText::new("Notefast++").size(24.0).strong().color(pal.fg));
                ui.label(RichText::new(tf!("Version {} (64 bits)", "Version {} (64-bit)", env!("CARGO_PKG_VERSION"))).color(pal.muted));
                ui.add_space(8.0);
                ui.label(t("Un éditeur de texte et de code rapide et natif pour Windows, inspiré de Notepad++, écrit en Rust."));
                ui.add_space(8.0);
                ui.label(RichText::new(tf!("Créé par {}", "Created by {}", AUTHOR)).strong());
                ui.label(RichText::new(tf!("© 2026 {} · Licence MIT", "© 2026 {} · MIT License", AUTHOR)).color(pal.muted).small());
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    // Centrer une rangée de liens : largeur connue d'avance à peu près.
                    ui.add_space((ui.available_width() - 330.0).max(0.0) / 2.0);
                    for (label, url) in [(t("Site"), REPO_URL.to_string()), (t("Notes de version"), release_url()), (t("Signaler un problème"), format!("{REPO_URL}/issues/new"))] {
                        if ui.link(label).on_hover_text(&url).clicked() {
                            open_url(&url);
                        }
                    }
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add_space((ui.available_width() - 390.0).max(0.0) / 2.0);
                    if primary(ui, &pal, t("Rechercher une mise à jour")).clicked() {
                        cmds.push(Cmd::CheckUpdate);
                    }
                    if ui.button(t("Copier les informations")).on_hover_text(t("Version, Windows, installation : utile pour signaler un problème")).clicked() {
                        ui.ctx().copy_text(debug_info());
                        cmds.push(Cmd::Escape);
                    }
                    if ui.button(t("Licences…")).clicked() {
                        cmds.push(Cmd::Licenses);
                    }
                });
                ui.add_space(8.0);
                ui.label(RichText::new(t("Construit avec Rust, egui, syntect et ropey, et d'autres composants open source.")).color(pal.muted).small());
            });
        });
        if cmds.contains(&Cmd::Escape) {
            self.status = t("Informations copiées").into();
        }
        for c in cmds.into_iter().filter(|&c| c != Cmd::Escape) {
            self.run(ctx, c);
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            open = false;
        }
        self.about = open && self.about;
    }

    /// Licences des composants open source compilés dans l'exe, et des syntaxes et thèmes intégrés.
    fn licenses_ui(&mut self, ctx: &egui::Context) {
        let Some(lines) = &self.licenses else { return };
        let pal = self.pal();
        let mut open = true;
        let view = ctx.content_rect();
        let size = [760.0f32.min(view.width() - 40.0), 560.0f32.min(view.height() - 110.0)];
        egui::Window::new(t("Licences open source")).open(&mut open).collapsible(false).resizable(true).default_size(size).show(ctx, |ui| {
            dialog_look(ui, &pal);
            ui.label(RichText::new(t("Notefast++ est distribué sous licence MIT. Il contient les composants suivants, avec leurs licences :")).color(pal.muted));
            ui.add_space(6.0);
            let font = egui::FontId::monospace(12.0);
            let row_h = ui.fonts_mut(|f| f.row_height(&font));
            ui.spacing_mut().item_spacing.y = 0.0;
            ScrollArea::both().auto_shrink(false).show_rows(ui, row_h, lines.len(), |ui, range| {
                for l in &lines[range] {
                    ui.add(egui::Label::new(RichText::new(l).font(font.clone()).color(pal.fg)).extend());
                }
            });
        });
        if !open || ctx.input(|i| i.key_pressed(Key::Escape)) && !self.about {
            self.licenses = None;
        }
    }

    fn folder_ui(&mut self, ui: &mut egui::Ui, root: &Path) {
        let pal = self.pal();
        ui.horizontal(|ui| {
            let name = root.file_name().map_or_else(|| root.display().to_string(), |n| n.to_string_lossy().into_owned());
            ui.label(RichText::new(name).strong()).on_hover_text(root.display().to_string());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if icon_button(ui, &pal, Icon::Close).on_hover_text(t("Fermer")).clicked() {
                    self.cfg.folder_open = false;
                }
                if icon_button(ui, &pal, Icon::Folder).on_hover_text(Cmd::OpenFolder.label()).clicked() {
                    self.run(ui.ctx(), Cmd::OpenFolder);
                }
            });
        });
        ui.separator();
        let active = self.doc().path.clone();
        let act = ScrollArea::both().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            self.tree.ui(ui, root, active.as_deref(), pal.muted, pal.accent)
        }).inner;
        match act {
            Some(tree::Act::Open(p)) => {
                self.open_path(&p);
                self.focus_editor(ui.ctx());
            }
            Some(tree::Act::Reveal(p)) => _ = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn(),
            Some(tree::Act::CopyPath(p)) => ui.ctx().copy_text(p.display().to_string()),
            None => {}
        }
    }

    fn symbols_ui(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let now = ui.input(|i| i.time);
        let d = &self.docs[self.active];
        let key = (d.uid, d.buf.version, d.lang.clone());
        let s = &mut self.syms;
        if s.key != key {
            if s.key.0 != key.0 || s.key.2 != key.2 || now - s.at > 0.5 {
                // ponytail: copie et balayage du texte entier ; au-delà de 20 Mo on s'abstient.
                s.list = if d.buf.rope.len_bytes() > 20 << 20 { vec![] } else { symbols::extract(&d.buf.rope.to_string(), &d.lang) };
                (s.key, s.at) = (key, now);
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
            }
        }
        let caret = d.buf.line_of(d.buf.sel.head);
        let uid = d.uid;
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("Liste des fonctions")).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Button::new("✕").frame(false)).on_hover_text(t("Fermer")).clicked() {
                    self.cfg.symbols = false;
                }
            });
        });
        let s = &mut self.syms;
        let fr = ui.add(egui::TextEdit::singleline(&mut s.filter).id(Id::unique("sym_filter")).hint_text(t("Filtrer")).desired_width(f32::INFINITY));
        let f = s.filter.to_lowercase();
        let shown: Vec<&symbols::Sym> = s.list.iter().filter(|y| f.is_empty() || y.name.to_lowercase().contains(&f)).collect();
        if s.list.is_empty() {
            let msg = if symbols::supported(&self.docs[self.active].lang) { t("Aucune fonction trouvée") } else { t("Langage non pris en charge") };
            ui.label(RichText::new(msg).weak());
        }
        // Le symbole qui contient le curseur : le dernier qui commence avant lui.
        let here = shown.iter().rposition(|y| y.line <= caret);
        let enter = fr.lost_focus() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let mut goto = enter.then(|| shown.first().map(|y| (*y).clone())).flatten();
        let font = FontId::monospace(13.0);
        let row_h = ui.fonts_mut(|f| f.row_height(&font)) + 4.0;
        let min_depth = shown.iter().map(|y| y.depth).min().unwrap_or(0);
        ScrollArea::vertical().auto_shrink(false).show_rows(ui, row_h, shown.len(), |ui, range| {
            for k in range {
                let y = shown[k];
                let mut job = egui::text::LayoutJob::default();
                let fmt = |c: Color32| egui::TextFormat { font_id: font.clone(), color: c, ..Default::default() };
                let indent = " ".repeat((y.depth - min_depth).min(16) / if y.kind == symbols::Kind::Heading { 1 } else { 2 } * 2);
                job.append(&format!("{indent}{} ", y.kind.icon()), 0.0, fmt(pal.muted));
                job.append(&y.name, 0.0, fmt(if Some(k) == here { pal.accent } else { pal.fg }));
                job.wrap.max_rows = 1;
                let resp = ui.add(egui::Label::new(job).sense(Sense::click()).truncate().extend());
                if Some(k) == here {
                    ui.painter().rect_filled(resp.rect, 2.0, pal.accent.gamma_multiply(0.12));
                } else if resp.hovered() {
                    ui.painter().rect_filled(resp.rect, 2.0, pal.fg.gamma_multiply(0.06));
                }
                if resp.on_hover_text(tf!("Ligne {}", "Line {}", y.line + 1)).clicked() {
                    goto = Some(y.clone());
                }
            }
        });
        if let Some(y) = goto {
            // Les colonnes de goto_hit sont en octets dans la ligne, comme `col`.
            let h = grep::Hit { line: y.line, start: y.col, end: y.col + y.name.len(), text: String::new() };
            self.goto_hit(ui.ctx(), Loc::Doc(uid), &h);
            self.syms.filter.clear();
        }
    }

    /// Intègre les résultats arrivés depuis le fil de recherche.
    fn poll_results(&mut self) {
        let r = &mut self.results;
        let Some(rx) = &r.rx else { return };
        let msgs: Vec<grep::Msg> = rx.try_iter().collect();
        for msg in msgs {
            match msg {
                grep::Msg::File(p, hits) => {
                    r.files += 1;
                    r.hits += hits.len();
                    r.rows.push(Row::File(p.display().to_string(), hits.len()));
                    r.rows.extend(hits.into_iter().map(|h| Row::Hit(Loc::File(p.clone()), h)));
                }
                grep::Msg::Done { files, truncated } => (r.scanned, r.truncated) = (Some(files), truncated),
            }
        }
        if r.scanned.is_some() {
            r.rx = None;
        }
    }

    fn open_find(&mut self, ctx: &egui::Context, replace: bool) {
        self.find.open = true;
        self.find.files = false;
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
                // Vue hexadécimale avec des octets modifiés : ce sont eux qu'on écrit.
                if self.hex_edit.get(&self.doc().uid).is_some_and(|h| !h.patches.is_empty()) {
                    self.hex_save(self.active);
                } else {
                    self.save(self.active, false);
                }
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
                    if d.dirty() && ask(t("Recharger"), t("Remplacer vos modifications par le contenu du disque ? (Ctrl+Z pour revenir)"), MessageButtons::YesNo) != MessageDialogResult::Yes {
                        return;
                    }
                    if let Err(e) = self.doc_mut().reload() {
                        self.status = logged(tf!("Rechargement impossible : {e}", "Could not reload: {e}"));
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
            Cmd::FindInFiles => {
                self.run(ctx, Cmd::Find);
                self.find.files = true;
                if self.find.dir.is_empty() {
                    let dir = self.doc().path.as_ref().and_then(|p| p.parent()).map(Path::to_owned).or_else(|| std::env::current_dir().ok());
                    self.find.dir = dir.map(|d| d.display().to_string()).unwrap_or_default();
                }
            }
            Cmd::FindNext => self.find_act(ctx, FindAct::Next),
            Cmd::FindPrev => self.find_act(ctx, FindAct::Prev),
            Cmd::GoTo => self.goto = Some(String::new()),
            Cmd::ColumnEditor => self.column = Some(ColumnUi { text: String::new(), numbers: false, start: "1".into(), step: "1".into(), zeros: false }),
            Cmd::GotoBrace => {
                let d = self.doc_mut();
                if editor::goto_brace(&mut d.buf) {
                    d.view.scroll_to_caret = true;
                }
            }
            Cmd::InsertDate => {
                let now = local_time();
                let d = self.doc_mut();
                d.buf.each_sel(|b, _| b.insert(&now));
                d.view.scroll_to_caret = true;
            }
            Cmd::FullScreen => {
                let on = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!on));
            }
            Cmd::AlwaysOnTop => {
                self.cfg.on_top ^= true;
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if self.cfg.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
            }
            Cmd::B64Enc => self.convert(ctx, ops::convert::base64_encode, "Base64"),
            Cmd::B64Dec => self.convert(ctx, ops::convert::base64_decode, "Base64"),
            Cmd::UrlEnc => self.convert(ctx, ops::convert::url_encode, "URL"),
            Cmd::UrlDec => self.convert(ctx, ops::convert::url_decode, "URL"),
            Cmd::JsonPretty => self.convert(ctx, ops::convert::json_pretty, "JSON"),
            Cmd::JsonMinify => self.convert(ctx, ops::convert::json_minify, "JSON"),
            Cmd::Undo if self.hex.contains(&self.doc().uid) => {
                let uid = self.doc().uid;
                if let Some(h) = self.hex_edit.get_mut(&uid) {
                    h.undo();
                }
            }
            Cmd::Undo | Cmd::Redo | Cmd::SelectAll => {
                let d = self.doc_mut();
                d.buf.extra.clear();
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
                None => self.status = tf!("Pas de commentaire ligne connu pour « {} »", "No known line comment for “{}”", self.doc().lang),
            },
            Cmd::Upper => self.lines_op(ctx, |s, sel| ops::map_selection(s, sel, str::to_uppercase)),
            Cmd::Lower => self.lines_op(ctx, |s, sel| ops::map_selection(s, sel, str::to_lowercase)),
            Cmd::TitleCase => self.lines_op(ctx, |s, sel| ops::map_selection(s, sel, ops::title_case)),
            Cmd::InvertCase => self.lines_op(ctx, |s, sel| ops::map_selection(s, sel, ops::invert_case)),
            Cmd::Lines(op) => {
                let d = self.doc_mut();
                d.buf.block_op(|s| op.apply(s));
                d.view.scroll_to_caret = true;
                self.focus_editor(ctx);
            }
            Cmd::Split => {
                if self.other.take().is_none() {
                    if self.docs.len() < 2 {
                        self.new_doc();
                        self.active = self.docs.len() - 2;
                    }
                    self.other = Some(self.docs[(self.active + 1) % self.docs.len()].uid);
                    self.active_right = false;
                }
            }
            Cmd::OtherView => {
                if let Some(i) = self.other.and_then(|u| self.docs.iter().position(|d| d.uid == u)) {
                    self.active = i;
                }
            }
            Cmd::MacroRecord => match self.recording.take() {
                Some(steps) => {
                    self.status = tf!("Macro enregistrée ({} étapes) : Ctrl+R pour la rejouer", "Macro recorded ({} steps): Ctrl+R to play it", steps.len());
                    self.macro_steps = steps;
                }
                None => {
                    self.recording = Some(vec![]);
                    self.status = t("Enregistrement de la macro… (Ctrl+Maj+R pour arrêter)").into();
                    self.focus_editor(ctx);
                }
            },
            Cmd::MacroPlay => self.play_macro(ctx, false),
            Cmd::MacroPlayToEnd => self.play_macro(ctx, true),
            Cmd::ToggleWrap => self.cfg.wrap ^= true,
            Cmd::ToggleLineNumbers => self.cfg.line_numbers ^= true,
            Cmd::ToggleWhitespace => self.cfg.show_ws ^= true,
            Cmd::ToggleIndentGuides => self.cfg.indent_guides ^= true,
            Cmd::ToggleMinimap => self.cfg.minimap ^= true,
            Cmd::MdPreview => self.cfg.md_preview ^= true,
            Cmd::About => self.about = true,
            Cmd::Licenses => self.licenses = Some(licenses_text()),
            Cmd::History => match self.doc().path.clone() {
                Some(p) => self.hist = Some((p.clone(), history::list(&data_dir(), &p))),
                None => self.status = t("L'historique d'un fichier commence à son premier enregistrement").into(),
            },
            Cmd::OpenLog => {
                if log_path().is_file() {
                    self.open_path(&log_path());
                } else {
                    self.status = t("Journal vide : aucune erreur enregistrée").into();
                }
            }
            Cmd::OpenDataDir => {
                let _ = std::fs::create_dir_all(data_dir());
                let _ = std::process::Command::new("explorer").arg(data_dir()).spawn();
            }
            Cmd::ExportSettings => {
                if let Some(p) = FileDialog::new().set_file_name("notefast-settings.json").add_filter("JSON", &["json"]).save_file() {
                    self.status = match std::fs::write(&p, settings_json(&self.cfg)) {
                        Ok(()) => tf!("Réglages exportés : {}", "Settings exported: {}", p.display()),
                        Err(e) => logged(tf!("Échec de l'écriture : {e}", "Could not write: {e}")),
                    };
                }
            }
            Cmd::ImportSettings => {
                if let Some(p) = FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                    match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| merge_settings(&self.cfg, &s)) {
                        Ok(c) => {
                            self.cfg = c;
                            i18n::set(&self.cfg.ui_lang);
                            set_keymap(&self.cfg.keys);
                            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if self.cfg.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
                            self.status = t("Réglages importés").into();
                        }
                        Err(e) => self.status = tf!("Import impossible : {e}", "Could not import: {e}"),
                    }
                }
            }
            Cmd::CheckUpdate => {
                let (tx, rx) = std::sync::mpsc::channel();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(update::check(env!("CARGO_PKG_VERSION")).map_or(Update::Latest, Update::Available));
                    ctx.request_repaint();
                });
                self.update_rx = Some(rx);
                self.status = t("Recherche d'une mise à jour…").into();
            }
            Cmd::QuickNote => self.quick_note(ctx, false),
            Cmd::Follow => {
                let uid = self.doc().uid;
                if self.follow.remove(&uid).is_some() {
                    self.doc_mut().view.diff.clear();
                    self.status = t("Suivi arrêté").into();
                } else if self.doc().path.is_none() {
                    self.status = t("Seul un fichier enregistré peut être suivi").into();
                } else {
                    self.follow.insert(uid, Follow { version: u64::MAX, ..Default::default() });
                    let d = self.doc_mut();
                    d.buf.sel = Sel::caret(d.buf.len());
                    d.view.scroll_to_caret = true;
                }
            }
            Cmd::ClipHistory => {
                if self.clips.is_empty() {
                    self.status = t("Rien de copié pour l'instant").into();
                } else {
                    self.clip_pick = Some((String::new(), 0, true));
                }
            }
            Cmd::Zen => self.set_zen(ctx, !self.zen),
            Cmd::Tasks => self.tasks(),
            Cmd::QrCode => {
                let d = self.doc();
                let (a, b) = d.buf.sel.range();
                let text = if a < b { d.buf.slice(a, b) } else { d.buf.text() };
                self.qr = Some(match qrcode::QrCode::new(text.trim().as_bytes()) {
                    Ok(q) => Ok((q.width(), q.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect())),
                    Err(_) => Err(t("Texte trop long pour un QR code (environ 2 900 caractères au plus)").into()),
                });
            }
            Cmd::AlignTable => {
                if !self.md_table(self.active, None) {
                    self.status = t("Le curseur n'est pas dans un tableau Markdown").into();
                }
            }
            Cmd::Encrypt => {
                let uid = self.doc().uid;
                self.pw = Some(PwUi { set: Some(uid), ..Default::default() });
            }
            Cmd::Decrypt => {
                if self.doc_mut().password.take().is_some() {
                    self.doc_mut().buf.mark_dirty();
                    self.status = t("Mot de passe retiré : Ctrl+S écrit le fichier en clair").into();
                }
            }
            Cmd::Calc => {
                let b = &mut self.doc_mut().buf;
                let (a, e) = b.sel.range();
                // La sélection, ou le calcul en fin de ligne avant le curseur (« Total : 12*3 »).
                let (from, end) = if e > a { (a, e) } else { (b.line_start(b.line_of(e)), e) };
                let text = b.slice(from, end);
                let expr = if e > a { text.as_str() } else { calc::tail_expr(&text) };
                self.status = match calc::eval(expr) {
                    Some(v) => {
                        let r = calc::format(v, expr.contains(',') && !expr.contains('.'));
                        let ins = if text.trim_end().ends_with('=') { format!(" {r}") } else { format!(" = {r}") };
                        b.replace(end, end, &ins, Sel::caret(end + ins.chars().count()));
                        format!("= {r}")
                    }
                    None => t("Pas de calcul reconnu : sélectionnez-le, ou placez le curseur à la fin de la ligne").into(),
                };
            }
            Cmd::TableView => {
                let uid = self.doc().uid;
                if self.table.remove(&uid).is_some() {
                    self.focus_editor(ctx);
                } else {
                    self.table.insert(uid, TableView { version: u64::MAX, ..Default::default() });
                }
            }
            Cmd::HexView => {
                let uid = self.doc().uid;
                if self.hex.contains(&uid) {
                    if self.confirm_hex(self.active) {
                        self.hex.remove(&uid);
                        self.hex_edit.remove(&uid);
                        self.focus_editor(ctx);
                    }
                } else {
                    self.hex.insert(uid);
                    self.hex_edit.entry(uid).or_default().focus = true;
                }
            }
            Cmd::ToggleAutoClose => self.cfg.auto_close ^= true,
            Cmd::Complete => self.start_completion(),
            Cmd::Compare => self.toggle_compare(),
            Cmd::KeyBindings => self.keys_ui.open = true,
            Cmd::Print | Cmd::ExportHtml | Cmd::ExportPdf => self.export(ctx, cmd),
            Cmd::NextDiff | Cmd::PrevDiff => self.goto_diff(cmd == Cmd::NextDiff),
            Cmd::CodeShot => {
                // La sélection, sinon le bloc (fonction…) qui commence sur la ligne du curseur, sinon le document.
                let d = self.doc();
                let b = &d.buf;
                let (mut sa, mut sb) = b.sel.range();
                if sa == sb {
                    let l = b.line_of(b.sel.head);
                    match editor::block_end(&b.rope, l) {
                        Some(e) => {
                            // La ligne qui ferme le bloc (« } », « ) »…) en fait partie.
                            let close = e + 1 < b.rope.len_lines() && b.line_text(e + 1).trim_start().starts_with(['}', ')', ']']);
                            (sa, sb) = (b.line_start(l), b.line_end(if close { e + 1 } else { e }));
                        }
                        None => (sa, sb) = (0, b.len()),
                    }
                }
                let first = b.line_of(sa) + 1;
                let mut sh = shot::Shot::new(b.slice(sa, sb), d.lang.clone(), self.theme_name(ctx).to_string(), first, d.title());
                if let Some(prev) = &self.shot {
                    // Réglages repris de la capture précédente.
                    (sh.bg, sh.custom, sh.padding, sh.font, sh.numbers, sh.chrome, sh.shadow, sh.ratio, sh.scale, sh.width) =
                        (prev.bg, prev.custom, prev.padding, prev.font, prev.numbers, prev.chrome, prev.shadow, prev.ratio, prev.scale, prev.width);
                }
                self.shot = Some(sh);
                self.shot_open = true;
            }
            Cmd::OpenFolder => {
                let mut dlg = FileDialog::new();
                if let Some(d) = self.cfg.folder.clone().or_else(|| self.doc().path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf))) {
                    dlg = dlg.set_directory(d);
                }
                if let Some(d) = dlg.pick_folder() {
                    self.find.dir = d.display().to_string();
                    self.cfg.folder = Some(d);
                    self.cfg.folder_open = true;
                    self.tree.refresh();
                }
            }
            Cmd::ToggleFolder => {
                if self.cfg.folder.is_none() {
                    return self.run(ctx, Cmd::OpenFolder);
                }
                self.cfg.folder_open ^= true;
            }
            Cmd::Symbols => {
                self.cfg.symbols ^= true;
                if self.cfg.symbols {
                    ctx.memory_mut(|m| m.request_focus(Id::unique("sym_filter")));
                } else {
                    self.focus_editor(ctx);
                }
            }
            Cmd::Palette | Cmd::GoAnything => {
                self.palette = PaletteUi { open: true, files: cmd == Cmd::GoAnything, focus: true, ..Default::default() };
                ctx.memory_mut(|m| m.surrender_focus(editor_id(self.doc().uid)));
            }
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
            Cmd::SelectNext => {
                let d = self.doc_mut();
                let (a, b) = d.buf.sel.range();
                if a == b {
                    let (wa, wb) = d.buf.word_at(a);
                    d.buf.sel = Sel { anchor: wa, head: wb };
                } else {
                    let needle = d.buf.slice(a, b);
                    let text = d.search_text();
                    let from = d.buf.rope.char_to_byte(d.buf.sels().last().map_or(b, |s| s.range().1));
                    let hit = text[from..].find(&needle).map(|i| i + from).or_else(|| text.find(&needle));
                    if let Some(x) = hit {
                        let ca = d.buf.rope.byte_to_char(x);
                        let new = Sel { anchor: ca, head: ca + needle.chars().count() };
                        if !d.buf.sels().iter().any(|s| s.range() == new.range()) {
                            let old = d.buf.sel;
                            d.buf.extra.push(old);
                            d.buf.sel = new;
                            d.buf.normalize_sels();
                        }
                    }
                }
                d.view.scroll_to_caret = true;
                self.focus_editor(ctx);
            }
            Cmd::SelectAllOcc => {
                let d = self.doc_mut();
                let (mut a, mut b) = d.buf.sel.range();
                if a == b {
                    (a, b) = d.buf.word_at(a);
                }
                if a < b {
                    let needle = d.buf.slice(a, b);
                    let text = d.search_text();
                    let n = select_matches(d, text.match_indices(needle.as_str()).map(|(i, m)| (i, i + m.len())));
                    self.status = tf!("{n} occurrence(s) sélectionnée(s)", "{n} match(es) selected");
                }
                self.focus_editor(ctx);
            }
            Cmd::ToggleMark => {
                let d = self.doc_mut();
                let l = d.buf.line_of(d.buf.sel.head);
                match d.view.marks.binary_search(&l) {
                    Ok(i) => _ = d.view.marks.remove(i),
                    Err(i) => d.view.marks.insert(i, l),
                }
            }
            Cmd::NextMark | Cmd::PrevMark => {
                let d = self.doc_mut();
                let l = d.buf.line_of(d.buf.sel.head);
                let m = &d.view.marks;
                // Boucle : après le dernier signet on revient au premier.
                let target = if cmd == Cmd::NextMark {
                    m.iter().find(|&&x| x > l).or(m.first())
                } else {
                    m.iter().rev().find(|&&x| x < l).or(m.last())
                };
                match target.copied() {
                    Some(t) => {
                        let p = d.buf.line_start(t);
                        d.buf.extra.clear();
                        d.buf.sel = Sel::caret(p);
                        d.view.scroll_to_caret = true;
                    }
                    None => self.status = t("Aucun signet (Ctrl+F2 pour en poser un)").into(),
                }
            }
            Cmd::ClearMarks => self.doc_mut().view.marks.clear(),
            Cmd::Fold | Cmd::Unfold | Cmd::FoldAll | Cmd::UnfoldAll => {
                let d = self.doc_mut();
                let l = d.buf.line_of(d.buf.sel.head);
                match cmd {
                    Cmd::Fold => d.view.fold_at(&mut d.buf, l),
                    Cmd::Unfold => d.view.unfold_at(l),
                    Cmd::FoldAll => d.view.fold_all(&mut d.buf),
                    _ => d.view.unfold_all(),
                }
                d.view.scroll_to_caret = true;
            }
            Cmd::CursorUp | Cmd::CursorDown => {
                let d = self.doc_mut();
                let up = cmd == Cmd::CursorUp;
                let sels = d.buf.sels();
                let s = if up { sels[0] } else { sels[sels.len() - 1] };
                let l = d.buf.line_of(s.head);
                let target = if up { l.checked_sub(1) } else { (l + 1 < d.buf.rope.len_lines()).then_some(l + 1) };
                if let Some(t) = target {
                    let col = editor::dcol_of(&d.buf.line_text(l), s.head - d.buf.line_start(l));
                    let p = d.buf.line_start(t) + editor::char_of_dcol(&d.buf.line_text(t), col);
                    let old = d.buf.sel;
                    d.buf.extra.push(old);
                    d.buf.sel = Sel::caret(p);
                    d.buf.normalize_sels();
                    d.view.scroll_to_caret = true;
                }
                self.focus_editor(ctx);
            }
            Cmd::Escape => {
                self.complete = None;
                self.doc_mut().buf.extra.clear();
                // egui retire le focus sur Échap : on le rend à l'éditeur.
                self.focus_editor(ctx);
                self.find.open = false;
                self.palette.open = false;
                if self.zen && self.clip_pick.is_none() && self.doc().buf.extra.is_empty() && self.complete.is_none() {
                    self.set_zen(ctx, false);
                }
                self.clip_pick = None;
                self.goto = None;
            }
        }
    }

    fn shortcut_text(ctx: &egui::Context, cmd: Cmd) -> String {
        keymap().iter().find(|s| s.2 == cmd).map(|&(m, k, _)| ctx.format_shortcut(&KeyboardShortcut::new(m, k))).unwrap_or_default()
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui, cmds: &mut Vec<Cmd>) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(t("Fichier"), |ui| {
                item(ui, Cmd::New, cmds);
                item(ui, Cmd::Open, cmds);
                item(ui, Cmd::OpenFolder, cmds);
                ui.menu_button(t("Fichiers récents"), |ui| {
                    let mut open = None;
                    for p in &self.cfg.recent {
                        if ui.button(p.display().to_string()).clicked() {
                            open = Some(p.clone());
                        }
                    }
                    if self.cfg.recent.is_empty() {
                        ui.label(t("(aucun)"));
                    } else if ui.button(t("Vider la liste")).clicked() {
                        self.cfg.recent.clear();
                    }
                    if let Some(p) = open {
                        self.open_path(&p);
                    }
                });
                item(ui, Cmd::ReopenClosed, cmds);
                item(ui, Cmd::Reload, cmds);
                item(ui, Cmd::History, cmds);
                item(ui, Cmd::QuickNote, cmds);
                let enc = self.doc().password.is_some();
                item(ui, if enc { Cmd::Decrypt } else { Cmd::Encrypt }, cmds);
                ui.separator();
                item(ui, Cmd::Save, cmds);
                item(ui, Cmd::SaveAs, cmds);
                item(ui, Cmd::SaveAll, cmds);
                ui.separator();
                item(ui, Cmd::ExportHtml, cmds);
                item(ui, Cmd::ExportPdf, cmds);
                item(ui, Cmd::Print, cmds);
                ui.separator();
                item(ui, Cmd::Close, cmds);
                item(ui, Cmd::CloseAll, cmds);
                ui.separator();
                if ui.add(Button::new(t("Quitter")).shortcut_text("Alt+F4")).clicked() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            });
            ui.menu_button(t("Édition"), |ui| {
                item(ui, Cmd::Undo, cmds);
                item(ui, Cmd::Redo, cmds);
                item(ui, Cmd::SelectAll, cmds);
                item(ui, Cmd::ClipHistory, cmds);
                item(ui, Cmd::QrCode, cmds);
                item(ui, Cmd::AlignTable, cmds);
                item(ui, Cmd::Calc, cmds);
                ui.separator();
                item(ui, Cmd::Duplicate, cmds);
                item(ui, Cmd::DeleteLine, cmds);
                item(ui, Cmd::MoveUp, cmds);
                item(ui, Cmd::MoveDown, cmds);
                ui.separator();
                item(ui, Cmd::Comment, cmds);
                ui.menu_button("Macro", |ui| {
                    for c in [Cmd::MacroRecord, Cmd::MacroPlay, Cmd::MacroPlayToEnd] {
                        item(ui, c, cmds);
                    }
                });
                ui.menu_button(t("Multi-curseur"), |ui| {
                    for c in [Cmd::SelectNext, Cmd::SelectAllOcc, Cmd::CursorUp, Cmd::CursorDown, Cmd::ColumnEditor] {
                        item(ui, c, cmds);
                    }
                    ui.separator();
                    ui.label(RichText::new(t("Ctrl+clic : ajouter un curseur
Alt+glisser ou Alt+Maj+flèches : sélection en colonne
Échap : revenir à un seul curseur")).small().weak());
                });
                ui.menu_button(t("Casse"), |ui| {
                    for c in [Cmd::Upper, Cmd::Lower, Cmd::TitleCase, Cmd::InvertCase] {
                        item(ui, c, cmds);
                    }
                });
                ui.menu_button(t("Lignes"), |ui| {
                    for op in ops::LineOp::ALL {
                        item(ui, Cmd::Lines(op), cmds);
                    }
                    item(ui, Cmd::TrimTrailing, cmds);
                });
                ui.menu_button(t("Convertir"), |ui| {
                    for c in [Cmd::B64Enc, Cmd::B64Dec, Cmd::UrlEnc, Cmd::UrlDec, Cmd::JsonPretty, Cmd::JsonMinify] {
                        item(ui, c, cmds);
                    }
                    ui.separator();
                    ui.label(RichText::new(t("Sur la sélection, ou tout le document s'il n'y en a pas.")).small().weak());
                });
                item(ui, Cmd::InsertDate, cmds);
                item(ui, Cmd::CodeShot, cmds);
                ui.separator();
                ui.menu_button(t("Conversion des fins de ligne"), |ui| {
                    let d = &mut self.docs[self.active];
                    for eol in Eol::ALL {
                        if ui.radio(d.eol == eol, eol.name()).clicked() && d.eol != eol {
                            d.eol = eol;
                            d.buf.mark_dirty();
                        }
                    }
                });
            });
            ui.menu_button(t("Recherche"), |ui| {
                item(ui, Cmd::Find, cmds);
                item(ui, Cmd::Replace, cmds);
                item(ui, Cmd::FindInFiles, cmds);
                item(ui, Cmd::Tasks, cmds);
                item(ui, Cmd::FindNext, cmds);
                item(ui, Cmd::FindPrev, cmds);
                item(ui, Cmd::GoTo, cmds);
                item(ui, Cmd::GotoBrace, cmds);
                item(ui, Cmd::GoAnything, cmds);
                ui.menu_button(t("Signets"), |ui| {
                    for c in [Cmd::ToggleMark, Cmd::NextMark, Cmd::PrevMark, Cmd::ClearMarks] {
                        item(ui, c, cmds);
                    }
                });
                ui.separator();
                item(ui, Cmd::Palette, cmds);
            });
            ui.menu_button(t("Affichage"), |ui| {
                let mut split = self.other.is_some();
                if ui.checkbox(&mut split, t("Vue scindée")).on_hover_text(App::shortcut_text(ui.ctx(), Cmd::Split)).changed() {
                    cmds.push(Cmd::Split);
                }
                ui.checkbox(&mut self.cfg.wrap, t("Retour automatique à la ligne"));
                ui.checkbox(&mut self.cfg.line_numbers, t("Numéros de ligne"));
                ui.checkbox(&mut self.cfg.indent_guides, Cmd::ToggleIndentGuides.label());
                ui.checkbox(&mut self.cfg.minimap, Cmd::ToggleMinimap.label());
                let mut follow = self.follow.contains_key(&self.doc().uid);
                if ui.checkbox(&mut follow, Cmd::Follow.label()).on_hover_text(App::shortcut_text(ui.ctx(), Cmd::Follow)).changed() {
                    cmds.push(Cmd::Follow);
                }
                let mut table = self.table.contains_key(&self.doc().uid);
                if ui.checkbox(&mut table, Cmd::TableView.label()).on_hover_text(App::shortcut_text(ui.ctx(), Cmd::TableView)).changed() {
                    cmds.push(Cmd::TableView);
                }
                let mut hex = self.hex.contains(&self.doc().uid);
                if ui.checkbox(&mut hex, Cmd::HexView.label()).on_hover_text(App::shortcut_text(ui.ctx(), Cmd::HexView)).changed() {
                    cmds.push(Cmd::HexView);
                }
                ui.checkbox(&mut self.cfg.md_preview, Cmd::MdPreview.label()).on_hover_text(App::shortcut_text(ui.ctx(), Cmd::MdPreview));
                ui.checkbox(&mut self.cfg.show_ws, Cmd::ToggleWhitespace.label()).on_hover_text(App::shortcut_text(ui.ctx(), Cmd::ToggleWhitespace));
                let mut folder = self.cfg.folder_open && self.cfg.folder.is_some();
                if ui.checkbox(&mut folder, Cmd::ToggleFolder.label()).on_hover_text(App::shortcut_text(ui.ctx(), Cmd::ToggleFolder)).changed() {
                    cmds.push(Cmd::ToggleFolder);
                }
                ui.checkbox(&mut self.cfg.symbols, Cmd::Symbols.label()).on_hover_text(App::shortcut_text(ui.ctx(), Cmd::Symbols));
                item(ui, Cmd::Compare, cmds);
                ui.menu_button(t("Pliage"), |ui| {
                    for c in [Cmd::Fold, Cmd::Unfold, Cmd::FoldAll, Cmd::UnfoldAll] {
                        item(ui, c, cmds);
                    }
                });
                ui.menu_button(t("Thème"), |ui| {
                    let mut auto = self.cfg.auto_theme;
                    let r = ui.checkbox(&mut auto, t("Suivre Windows (clair / sombre)"));
                    if r.on_hover_text(t("Un thème sombre et un thème clair : cochez-en un de chaque ci-dessous.")).changed() {
                        self.cfg.auto_theme = auto;
                        if auto && theme::is_light(&self.cfg.theme) {
                            self.cfg.theme_light = std::mem::replace(&mut self.cfg.theme, theme::THEMES[0].0.into());
                        }
                    }
                    for (i, (name, _)) in theme::THEMES.iter().enumerate() {
                        if i == 0 || i == theme::FIRST_LIGHT {
                            ui.label(RichText::new(if i == 0 { t("Sombres") } else { t("Clairs") }).small().weak());
                        }
                        let on = self.cfg.theme == *name || self.cfg.auto_theme && self.cfg.theme_light == *name;
                        if ui.radio(on, *name).clicked() {
                            self.set_theme(name);
                        }
                    }
                });
                ui.separator();
                item(ui, Cmd::ZoomIn, cmds);
                item(ui, Cmd::ZoomOut, cmds);
                item(ui, Cmd::ZoomReset, cmds);
                ui.separator();
                item(ui, Cmd::FullScreen, cmds);
                item(ui, Cmd::Zen, cmds);
                let mut top = self.cfg.on_top;
                if ui.checkbox(&mut top, Cmd::AlwaysOnTop.label()).changed() {
                    cmds.push(Cmd::AlwaysOnTop);
                }
            });
            ui.menu_button(t("Paramètres"), |ui| {
                ui.checkbox(&mut self.cfg.auto_close, Cmd::ToggleAutoClose.label());
                ui.menu_button(t("Enregistrement"), |ui| {
                    ui.checkbox(&mut self.cfg.auto_save, t("Enregistrer automatiquement en quittant la fenêtre"))
                        .on_hover_text(t("Les fichiers déjà enregistrés une fois ; les autres restent gardés par la session."));
                    ui.checkbox(&mut self.cfg.trim_on_save, t("Supprimer les espaces de fin en enregistrant"));
                    ui.checkbox(&mut self.cfg.final_newline, t("Terminer le fichier par un saut de ligne"));
                });
                item(ui, Cmd::KeyBindings, cmds);
                ui.checkbox(&mut self.cfg.check_updates, t("Rechercher les mises à jour au lancement"));
                ui.menu_button(t("Intégration à Windows"), |ui| {
                    let st = *self.shell.get_or_insert_with(shell::state);
                    let (mut menu, mut open_with) = (st.menu, st.open_with);
                    if ui.checkbox(&mut menu, t("« Modifier avec Notefast++ » dans le clic droit de l'Explorateur")).changed() {
                        if !shell::set_menu(menu, t("Modifier avec Notefast++")) {
                            self.status = t("Impossible de modifier le registre").into();
                        }
                        self.shell = None;
                    }
                    let r = ui.checkbox(&mut open_with, t("Proposer Notefast++ dans « Ouvrir avec » (texte et code)"));
                    if r.on_hover_text(shell::EXTS.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" ")).changed() {
                        if !shell::set_open_with(open_with) {
                            self.status = t("Impossible de modifier le registre").into();
                        }
                        self.shell = None;
                    }
                    ui.separator();
                    if ui.button(t("Choisir les applications par défaut…")).clicked() {
                        shell::open_default_apps();
                        ui.close();
                    }
                    ui.label(RichText::new(t("Windows demande de choisir soi-même l'application par défaut d'un type de fichier.")).weak().small());
                });
                ui.menu_button(t("Orthographe"), |ui| {
                    for (code, name) in [("", t("Langue de l'interface")), ("fr-FR", "Français"), ("en-US", "English"), ("en-GB", "English (UK)"), ("off", t("Désactivée"))] {
                        if ui.radio(self.cfg.spell == code, name).clicked() {
                            self.cfg.spell = code.into();
                        }
                    }
                    ui.separator();
                    ui.checkbox(&mut self.cfg.spell_code, t("Commentaires et chaînes du code"));
                    ui.label(RichText::new(t("Texte brut, Markdown, LaTeX… : les dictionnaires de Windows.")).weak().small());
                });
                ui.menu_button(t("Langue de l'interface"), |ui| {
                    for (code, name) in [("", t("Automatique")), ("fr", "Français"), ("en", "English")] {
                        if ui.radio(self.cfg.ui_lang == code, name).clicked() {
                            self.cfg.ui_lang = code.into();
                            i18n::set(code);
                        }
                    }
                });
                ui.checkbox(&mut self.cfg.hot_exit, t("Mémoriser les documents non enregistrés"))
                    .on_hover_text(t("Fermer sans confirmation : les onglets non enregistrés (même « new 1 ») sont restaurés au prochain lancement, et sauvegardés toutes les 5 s en cas de plantage."));
                ui.separator();
                item(ui, Cmd::ExportSettings, cmds);
                item(ui, Cmd::ImportSettings, cmds);
                item(ui, Cmd::OpenDataDir, cmds);
            });
            ui.menu_button(t("Encodage"), |ui| {
                let d = &mut self.docs[self.active];
                ui.label(RichText::new(t("Convertir en :")).weak());
                for enc in Encoding::ALL {
                    if ui.radio(d.encoding == enc, enc.name()).clicked() && d.encoding != enc {
                        d.encoding = enc;
                        d.buf.mark_dirty();
                    }
                }
            });
            ui.menu_button(t("Langage"), |ui| {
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
            ui.menu_button("?", |ui| {
                item(ui, Cmd::KeyBindings, cmds);
                item(ui, Cmd::Palette, cmds);
                ui.separator();
                item(ui, Cmd::CheckUpdate, cmds);
                for (label, url) in [(t("Notes de version"), release_url()), (t("Signaler un problème…"), format!("{REPO_URL}/issues/new")), (t("Site de Notefast++"), REPO_URL.into())] {
                    if ui.button(label).clicked() {
                        open_url(&url);
                        ui.close();
                    }
                }
                item(ui, Cmd::OpenLog, cmds);
                ui.separator();
                item(ui, Cmd::Licenses, cmds);
                item(ui, Cmd::About, cmds);
            });
        });
    }

    /// Le thème affiché : en mode « Suivre Windows », celui du mode clair ou sombre en cours.
    fn theme_name(&self, ctx: &egui::Context) -> &str {
        if self.cfg.auto_theme && ctx.system_theme() == Some(egui::Theme::Light) { &self.cfg.theme_light } else { &self.cfg.theme }
    }

    fn set_theme(&mut self, name: &str) {
        if self.cfg.auto_theme && theme::is_light(name) {
            self.cfg.theme_light = name.into();
        } else {
            self.cfg.theme = name.into();
        }
    }

    fn pal(&self) -> theme::Palette {
        self.applied.as_ref().unwrap().1
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let (mut close, mut new, mut tab_act) = (None, false, None);
        let (mut rects, mut dragged) = (vec![], None);
        ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let font = FontId::proportional(13.5);
                let pointer = ui.input(|i| i.pointer.hover_pos());
                for (i, d) in self.docs.iter().enumerate() {
                    let active = i == self.active;
                    let color = if active { pal.fg } else { pal.muted };
                    let galley = ui.painter().layout_no_wrap(if d.password.is_some() { format!("🔒 {}", d.title()) } else { d.title() }, font.clone(), color);
                    // Identifiant lié au document, pas à la position : le glisser suit l'onglet déplacé.
                    let (_, rect) = ui.allocate_space(vec2(galley.size().x + 46.0, 32.0));
                    let r = ui.interact(rect, Id::unique(("tab", d.uid)), Sense::click_and_drag());
                    rects.push(rect);
                    if r.dragged() {
                        dragged = Some(i);
                    }
                    let p = ui.painter();
                    let bg = if active { pal.bg } else if r.hovered() { theme::mix(pal.panel, pal.fg, 0.06) } else { pal.panel };
                    p.rect_filled(rect, egui::CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 }, bg);
                    if active {
                        p.rect_filled(Rect::from_min_size(rect.min + vec2(6.0, 0.0), vec2(rect.width() - 12.0, 2.0)), 1.0, pal.accent);
                        self.tab_rect = Some(rect.intersect(ui.clip_rect()));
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
                    let r = match &d.path {
                        Some(path) => r.on_hover_text(path.display().to_string()),
                        None => r,
                    };
                    r.context_menu(|ui| {
                        let mut b = |ui: &mut egui::Ui, label: &str, act: TabAct, enabled: bool| {
                            if ui.add_enabled(enabled, Button::new(label)).clicked() {
                                tab_act = Some((i, act));
                                ui.close();
                            }
                        };
                        let file = d.path.is_some();
                        b(ui, t("Fermer"), TabAct::Close, true);
                        b(ui, t("Fermer les autres onglets"), TabAct::CloseOthers, true);
                        b(ui, t("Fermer les onglets à droite"), TabAct::CloseRight, true);
                        ui.separator();
                        b(ui, t("Copier le chemin complet"), TabAct::CopyPath, file);
                        b(ui, t("Copier le nom du fichier"), TabAct::CopyName, true);
                        b(ui, t("Afficher dans l'Explorateur"), TabAct::Reveal, file);
                        ui.separator();
                        b(ui, t("Afficher dans l'autre vue"), TabAct::OtherView, true);
                    });
                }
                let (rect, r) = ui.allocate_exact_size(vec2(30.0, 32.0), Sense::click());
                if r.hovered() {
                    ui.painter().rect_filled(rect.shrink(4.0), 5.0, theme::mix(pal.panel, pal.fg, 0.10));
                }
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "+", FontId::proportional(18.0), pal.muted);
                new = r.on_hover_text(t("Nouveau (Ctrl+N)")).clicked();
                // Double-clic dans la zone vide de la barre : nouveau document, comme Notepad++.
                let rest = ui.available_rect_before_wrap();
                new |= ui.allocate_rect(rest, Sense::click()).double_clicked();
            });
        });
        // Glisser un onglet : il change de place dès que le pointeur passe le milieu d'un voisin.
        if let (Some(i), Some(x)) = (dragged, ui.input(|inp| inp.pointer.interact_pos()).map(|p| p.x)) {
            let j = if x < rects[i].left() {
                rects.iter().position(|r| x < r.center().x).unwrap_or(i)
            } else if x > rects[i].right() {
                rects.iter().rposition(|r| x > r.center().x).unwrap_or(i)
            } else {
                i
            };
            if j != i {
                let uid = self.docs[self.active].uid;
                let d = self.docs.remove(i);
                self.docs.insert(j, d);
                self.active = self.docs.iter().position(|d| d.uid == uid).unwrap_or(0);
            }
        }
        if let Some(i) = close {
            self.close(i);
        }
        if new {
            self.new_doc();
        }
        if let Some((i, act)) = tab_act {
            self.tab_action(ui.ctx(), i, act);
        }
    }

    fn tab_action(&mut self, ctx: &egui::Context, i: usize, act: TabAct) {
        let path = self.docs[i].path.clone();
        match act {
            TabAct::Close => _ = self.close(i),
            // De droite à gauche : les indices restant à fermer ne bougent pas.
            TabAct::CloseOthers | TabAct::CloseRight => {
                let keep = self.docs[i].uid;
                let from = if matches!(act, TabAct::CloseRight) { i + 1 } else { 0 };
                for j in (from..self.docs.len()).rev() {
                    if self.docs[j].uid != keep && !self.close(j) {
                        break; // l'utilisateur a annulé
                    }
                }
                if let Some(k) = self.docs.iter().position(|d| d.uid == keep) {
                    self.active = k;
                }
            }
            TabAct::CopyPath => ctx.copy_text(path.map(|p| p.display().to_string()).unwrap_or_default()),
            TabAct::CopyName => ctx.copy_text(self.docs[i].title()),
            TabAct::Reveal => {
                if let Some(p) = path {
                    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
                }
            }
            TabAct::OtherView => {
                if self.docs.len() < 2 {
                    self.new_doc();
                }
                if i == self.active {
                    self.active = (i + 1) % self.docs.len();
                }
                self.other = Some(self.docs[i].uid);
            }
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
        let n = b.rope.len_lines();
        let size = tf!("{n} ligne{} · {}", "{n} line{} · {}", if n > 1 { "s" } else { "" }, human_size(b.rope.len_bytes()));
        let b_lines = b.rope.len_lines();
        let cursors = b.extra.len() + 1;
        let words = if sb > sa && sb - sa <= 1_000_000 { b.slice(sa, sb).split_whitespace().count() } else { 0 };
        let progress = d.view.hl.as_ref().map(|h| h.progress(b.rope.len_lines()));
        let nums = (sb > sa && sb - sa <= 200_000)
            .then(|| {
                let mut s = b.slice(sa, sb);
                for x in &b.extra {
                    let (p, q) = x.range();
                    s.push('\n');
                    s += &b.slice(p, q);
                }
                calc::numbers(&s)
            })
            .flatten();
        let weak = |t: String| RichText::new(t).color(pal.muted).size(12.5);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            if self.recording.is_some() {
                ui.label(RichText::new("● REC").color(Color32::from_rgb(230, 70, 70)).size(12.5).strong())
                    .on_hover_text(t("Enregistrement de macro : Ctrl+Maj+R pour arrêter"));
            }
            if ui.add(egui::Label::new(weak(format!("Ln {}, Col {}", line + 1, col))).sense(Sense::click())).on_hover_text(t("Aller à la ligne (Ctrl+G)")).clicked() {
                self.goto = Some(String::new());
            }
            if cursors > 1 {
                ui.label(weak(tf!("{cursors} curseurs", "{cursors} cursors")));
            } else if sb > sa {
                ui.label(weak(tf!("{} sélectionné(s), {words} mot(s), {sel_lines} ligne(s)", "{} selected, {words} word(s), {sel_lines} line(s)", sb - sa)));
            }
            // Une colonne de nombres sélectionnée : somme et moyenne, comme dans un tableur.
            if let Some(v) = nums {
                let sum: f64 = v.iter().sum();
                let (min, max) = v.iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
                let f = |x: f64| calc::format(x, false);
                let l = ui.add(egui::Label::new(RichText::new(tf!("Σ {} · moy. {} · {} nombres", "Σ {} · avg {} · {} numbers", f(sum), f(sum / v.len() as f64), v.len())).color(pal.accent).size(12.5)).sense(Sense::click()));
                if l.on_hover_text(tf!("min {} · max {} — clic : copier la somme", "min {} · max {} — click: copy the sum", f(min), f(max))).clicked() {
                    ui.ctx().copy_text(f(sum));
                }
            }
            ui.label(weak(size));
            // Seulement sur les gros fichiers : ailleurs la coloration finit en quelques ms (pas de clignotement).
            if let Some(p) = progress.filter(|_| b_lines > 50_000) {
                if p < 1.0 {
                    ui.add(egui::ProgressBar::new(p).desired_width(90.0).desired_height(10.0).fill(pal.accent.gamma_multiply(0.7)))
                        .on_hover_text(t("Coloration syntaxique en arrière-plan"));
                }
            }
            if !self.status.is_empty() {
                ui.label(RichText::new(&self.status).color(pal.accent).size(12.5));
            }
            self.update_badge(ui);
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
        let uid = self.docs[self.active].uid;
        // L'onglet choisi est celui de l'autre panneau (clic dans ce panneau, clic sur son onglet,
        // F8…) : le focus y passe, et l'onglet précédent reste affiché là où il était.
        if self.other == Some(uid) {
            self.other = Some(self.shown_uid).filter(|&u| self.docs.iter().any(|d| d.uid == u) && u != uid);
            self.active_right ^= true;
        }
        let other = self.other.and_then(|u| self.docs.iter().position(|d| d.uid == u));
        if other.is_none() {
            self.other = None;
        }
        // Changement d'onglet (clic, Ctrl+Tab, Ctrl+N…) : on peut taper tout de suite.
        if std::mem::replace(&mut self.shown_uid, uid) != uid {
            ui.memory_mut(|m| m.request_focus(editor_id(uid)));
        }
        let Some(o) = other else {
            return self.show_doc(ui, self.active);
        };
        let full = ui.available_rect_before_wrap();
        let lo = full.left() + 120.0;
        let mid = (full.left() + full.width() * self.cfg.split).clamp(lo, (full.right() - 120.0).max(lo)).round();
        let left = Rect::from_min_max(full.min, pos2(mid - 1.0, full.max.y));
        let right = Rect::from_min_max(pos2(mid + 1.0, full.min.y), full.max);
        let (a, b) = if self.active_right { (o, self.active) } else { (self.active, o) };
        for (i, r) in [(a, left), (b, right)] {
            ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| self.show_doc(ui, i));
        }
        let pal = self.pal();
        // Séparateur : glisser pour redimensionner, double-clic pour revenir à la moitié.
        let grip = ui.interact(Rect::from_x_y_ranges(mid - 4.0..=mid + 4.0, full.y_range()), Id::unique("split_grip"), Sense::click_and_drag());
        let grip = grip.on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal);
        if let Some(p) = grip.interact_pointer_pos().filter(|_| grip.dragged()) {
            self.cfg.split = ((p.x - full.left()) / full.width()).clamp(0.1, 0.9);
        }
        if grip.double_clicked() {
            self.cfg.split = 0.5;
        }
        let line = if grip.hovered() || grip.dragged() { pal.accent } else { pal.border };
        ui.painter().vline(mid, full.y_range(), Stroke::new(2.0, line));
        // Le panneau actif est marqué d'un liseré en haut.
        let act = if self.active_right { right } else { left };
        ui.painter().hline(act.x_range(), act.top() + 1.0, Stroke::new(2.0, pal.accent));
        self.sync_compare_scroll(ui.ctx());
        // Clic dans l'autre panneau : il prend le focus (pris en compte à l'image suivante).
        if ui.memory(|m| m.has_focus(editor_id(self.docs[o].uid))) {
            self.active = o;
            ui.ctx().request_repaint();
        }
    }

    fn show_doc(&mut self, ui: &mut egui::Ui, i: usize) {
        if self.hex.contains(&self.docs[i].uid) {
            return self.hex_ui(ui, i);
        }
        if self.table.contains_key(&self.docs[i].uid) {
            return self.table_ui(ui, i);
        }
        self.follow_bar(ui, i);
        let theme = self.applied.as_ref().unwrap().0.clone();
        let d = &mut self.docs[i];
        if !d.view.hl.as_ref().is_some_and(|h| h.is_for(&d.lang, &theme)) {
            d.view.hl = Some(highlight::Hl::new(self.syntaxes.clone(), theme.clone(), &d.lang));
        }
        let zen = self.zen;
        let prose = is_markdown(&d.lang) || d.lang == "Plain Text";
        let uid = d.uid;
        // Tab / Maj+Tab dans un tableau Markdown : aligner et passer à la cellule suivante.
        let md = is_markdown(&d.lang) && d.buf.extra.is_empty() && mdtable::is_row(&d.buf.line_text(d.buf.line_of(d.buf.sel.head)));
        if md && ui.memory(|m| m.has_focus(editor_id(uid))) {
            let (back, fwd) = ui.input_mut(|i| (i.consume_key(Modifiers::SHIFT, Key::Tab), i.consume_key(Modifiers::NONE, Key::Tab)));
            if back || fwd {
                self.md_table(i, Some(fwd));
            }
        }
        let d = &mut self.docs[i];
        let set = editor::Settings { checkboxes: prose, font_size: self.cfg.font_size, wrap: self.cfg.wrap || zen, line_numbers: self.cfg.line_numbers && !zen, theme: &theme, auto_close: self.cfg.auto_close, indent_guides: self.cfg.indent_guides && !zen, show_ws: self.cfg.show_ws, minimap: self.cfg.minimap && !zen };
        let uid = d.uid;
        let resp = d.view.show(ui, editor_id(uid), &mut d.buf, &set);
        if prose && resp.clicked() && !ui.input(|i| i.modifiers.any()) {
            toggle_checkbox(d);
        }
        // Clic droit dans l'autre panneau de la vue scindée : les commandes visent ce document.
        if resp.secondary_clicked() && i != self.active {
            self.active = i;
        }
        self.check_spelling(i);
        if self.spell_wait.is_some_and(|w| w.2.elapsed() < std::time::Duration::from_millis(300)) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(310));
        }
        if resp.secondary_clicked() {
            let d = &self.docs[i];
            let h = d.buf.sel.head;
            self.spell_menu = d.view.spell.iter().find(|s| s.0 <= h && h <= s.1).and_then(|&(a, b)| {
                let w = d.buf.slice(a, b);
                let sug = self.speller.as_ref()?.1.as_ref()?.suggest(&w);
                Some((a, b, w, sug))
            });
        }
        let mut cmds = vec![];
        let mut fix = None;
        let spell_menu = self.spell_menu.clone();
        resp.context_menu(|ui| {
            ui.set_min_width(220.0);
            if let Some((a, b, w, sug)) = &spell_menu {
                if sug.is_empty() {
                    ui.label(RichText::new(t("Aucune suggestion")).weak());
                }
                for s in sug {
                    if ui.button(RichText::new(s).strong()).clicked() {
                        fix = Some((*a, *b, Some(s.clone())));
                    }
                }
                if ui.button(tf!("Ajouter « {w} » au dictionnaire", "Add \"{w}\" to Dictionary")).clicked() {
                    fix = Some((*a, *b, None));
                }
                ui.separator();
            }
            item(ui, Cmd::Undo, &mut cmds);
            item(ui, Cmd::Redo, &mut cmds);
            ui.separator();
            for (label, sc, vc) in [
                (t("Couper"), "Ctrl+X", ViewportCommand::RequestCut),
                (t("Copier"), "Ctrl+C", ViewportCommand::RequestCopy),
                (t("Coller"), "Ctrl+V", ViewportCommand::RequestPaste),
            ] {
                if ui.add(Button::new(label).shortcut_text(sc)).clicked() {
                    // Le presse-papiers passe par la fenêtre : l'éditeur reçoit l'événement à l'image suivante.
                    ui.memory_mut(|m| m.request_focus(editor_id(uid)));
                    ui.ctx().send_viewport_cmd(vc);
                }
            }
            item(ui, Cmd::SelectAll, &mut cmds);
            ui.separator();
            for c in [Cmd::Comment, Cmd::Duplicate, Cmd::Upper, Cmd::Lower] {
                item(ui, c, &mut cmds);
            }
            ui.separator();
            for c in [Cmd::ToggleMark, Cmd::Fold, Cmd::SelectAllOcc] {
                item(ui, c, &mut cmds);
            }
            ui.separator();
            item(ui, Cmd::CodeShot, &mut cmds);
            item(ui, Cmd::QrCode, &mut cmds);
        });
        let ctx = ui.ctx().clone();
        match fix {
            Some((a, b, Some(s))) => {
                let n = s.chars().count();
                self.docs[i].buf.replace(a, b, &s, Sel::caret(a + n));
                self.focus_editor(&ctx);
            }
            Some((a, b, None)) => {
                let w = self.docs[i].buf.slice(a, b);
                if let Some((_, Some(sp))) = &self.speller {
                    sp.add(&w);
                }
                self.spell_seen.clear();
                self.focus_editor(&ctx);
            }
            None => {}
        }
        for c in cmds {
            self.run(&ctx, c);
            self.focus_editor(&ctx);
        }
    }

    /// Imprimer : la page HTML coloriée (thème clair) s'ouvre dans le navigateur, qui lance
    /// l'impression. Exporter : la même page aux couleurs du thème, enregistrée où l'on veut.
    fn export(&mut self, ctx: &egui::Context, cmd: Cmd) {
        let (print, pdf) = (cmd == Cmd::Print, cmd == Cmd::ExportPdf);
        let browser = chromium();
        if pdf && browser.is_none() {
            // Ni Edge ni Chrome : l'impression du navigateur propose « Enregistrer en PDF ».
            self.export(ctx, Cmd::Print);
            return self.status = t("Edge ou Chrome introuvable : choisissez « Enregistrer en PDF » dans l'impression").into();
        }
        let d = self.doc();
        if d.buf.rope.len_bytes() > 20 << 20 {
            return self.status = t("Fichier trop gros pour l'impression (20 Mo au plus)").into();
        }
        let title = d.path.as_ref().map_or_else(|| d.title(), |p| p.display().to_string());
        // Sur papier, un thème clair quel que soit celui de l'éditeur.
        let theme = if print || pdf { self.themes.get("GitHub") } else { self.applied.as_ref().unwrap().0.clone() };
        let d = self.doc();
        let html = if is_markdown(&d.lang) {
            export::markdown(&d.buf.text(), &title, d.path.as_deref().and_then(Path::parent), print)
        } else {
            export::html(&d.buf.text(), &title, &self.syntaxes, &d.lang, &theme, print)
        };
        let dest = if print {
            Some(std::env::temp_dir().join(format!("notefast-print-{}.html", d.uid)))
        } else {
            let (ext, filter, exts): (_, _, &[&str]) = if pdf { ("pdf", "PDF", &["pdf"]) } else { ("html", "HTML", &["html", "htm"]) };
            let name = format!("{}.{ext}", d.title());
            let dlg = FileDialog::new().set_file_name(&name).add_filter(filter, exts);
            match d.path.as_ref().and_then(|p| p.parent()) {
                Some(dir) => dlg.set_directory(dir),
                None => dlg,
            }
            .save_file()
        };
        let Some(dest) = dest else { return };
        if let (true, Some(exe)) = (pdf, browser) {
            let page = std::env::temp_dir().join(format!("notefast-pdf-{}.html", d.uid));
            let (tx, rx) = std::sync::mpsc::channel();
            self.pdf = Some(rx);
            self.status = t("Export PDF en cours…").into();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let msg = match std::fs::write(&page, html).map_err(|e| e.to_string()).and_then(|()| print_pdf(&exe, &page, &dest)) {
                    Ok(()) => {
                        let _ = std::process::Command::new("explorer").arg(&dest).spawn();
                        tf!("Exporté : {}", "Exported: {}", dest.display())
                    }
                    Err(e) => logged(tf!("Échec de l'export PDF : {e}", "PDF export failed: {e}")),
                };
                let _ = std::fs::remove_file(&page);
                let _ = tx.send(msg);
                ctx.request_repaint();
            });
            return;
        }
        match std::fs::write(&dest, html) {
            Ok(()) if print => {
                let _ = std::process::Command::new("explorer").arg(&dest).spawn();
                self.status = t("Impression ouverte dans le navigateur").into();
            }
            Ok(()) => self.status = tf!("Exporté : {}", "Exported: {}", dest.display()),
            Err(e) => self.status = logged(tf!("Échec de l'écriture : {e}", "Could not write: {e}")),
        }
    }

    fn update_badge(&mut self, ui: &mut egui::Ui) {
        if let Some(u) = self.update_rx.as_ref().and_then(|rx| rx.try_iter().last()) {
            if let Update::Installed(exe) = &u {
                // Fermeture normale (session enregistrée), puis relance par `frame`.
                self.relaunch = Some(exe.clone());
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }
            self.update = u;
        }
        let pal = self.pal();
        let badge = |text: String| RichText::new(text).color(Color32::WHITE).size(12.5).strong();
        if matches!(self.update, Update::Latest) {
            self.status = tf!("Notefast++ {} est à jour", "Notefast++ {} is up to date", env!("CARGO_PKG_VERSION"));
            self.update = Update::None;
        }
        match &self.update {
            Update::None | Update::Latest | Update::Installed(_) => {}
            Update::Available(r) => {
                let b = ui.add(Button::new(badge(tf!("Mise à jour {} disponible", "Update to {} available", r.version))).fill(pal.accent).corner_radius(8.0));
                let b = b.on_hover_text(t("Télécharger, installer et relancer (les onglets sont conservés)"));
                if b.clicked() {
                    let (r, (tx, rx), ctx) = (r.clone(), std::sync::mpsc::channel(), ui.ctx().clone());
                    std::thread::spawn(move || {
                        let _ = tx.send(match update::install(&r) {
                            Ok(exe) => Update::Installed(exe),
                            Err(e) => Update::Failed(logged(e)),
                        });
                        ctx.request_repaint();
                    });
                    self.update_rx = Some(rx);
                    self.update = Update::Installing(self.update_version());
                }
            }
            Update::Installing(v) => {
                ui.spinner();
                ui.label(RichText::new(tf!("Téléchargement de la version {v}…", "Downloading version {v}…")).color(pal.accent).size(12.5));
            }
            Update::Failed(e) => {
                let l = ui.label(RichText::new(t("Mise à jour impossible")).color(pal.dirty).size(12.5));
                l.on_hover_text(e.as_str());
            }
        }
    }

    fn update_version(&self) -> String {
        match &self.update {
            Update::Available(r) => r.version.clone(),
            _ => String::new(),
        }
    }

    /// Langue du correcteur : celle choisie, sinon celle de l'interface.
    fn spell_lang(&self) -> Option<String> {
        match self.cfg.spell.as_str() {
            "off" => None,
            "" => Some(if i18n::en() { "en-US" } else { "fr-FR" }.into()),
            l => Some(l.into()),
        }
    }

    /// Souligne les fautes des lignes affichées, pour les documents en texte (pas le code).
    fn check_spelling(&mut self, i: usize) {
        let d = &self.docs[i];
        let prose = spell::is_prose(&d.lang);
        let Some(lang) = self.spell_lang().filter(|_| prose || self.cfg.spell_code && d.view.hl.is_some()) else {
            if !d.view.spell.is_empty() {
                self.docs[i].view.spell.clear();
            }
            return;
        };
        let key = (d.buf.version, d.view.visible, format!("{lang}{prose}"));
        if self.spell_seen.get(&d.uid) == Some(&key) {
            return;
        }
        // Pendant la frappe, on vérifie après 300 ms de pause : relire les commentaires à chaque
        // touche coûtait ~25 ms. Les fautes déjà trouvées suivent le texte (View).
        if d.buf.typing() && self.spell_seen.get(&d.uid).is_some_and(|k| k.1 == key.1 && k.2 == key.2) {
            match self.spell_wait {
                Some((u, v, t)) if (u, v) == (d.uid, d.buf.version) => {
                    if t.elapsed() < std::time::Duration::from_millis(300) {
                        return;
                    }
                }
                _ => return self.spell_wait = Some((d.uid, d.buf.version, std::time::Instant::now())),
            }
        }
        if self.speller.as_ref().is_none_or(|s| s.0 != lang) {
            self.speller = Some((lang.clone(), spell::Speller::new(&lang)));
        }
        let Some((_, Some(sp))) = &self.speller else {
            self.status = tf!("Dictionnaire {lang} absent de Windows", "Windows has no {lang} dictionary");
            self.spell_seen.insert(d.uid, key);
            return;
        };
        let (l0, l1) = d.view.visible;
        let l1 = l1.min(l0 + 300).min(d.buf.rope.len_lines() - 1);
        let (a, b) = (d.buf.line_start(l0), d.buf.line_start(l1) + d.buf.rope.line(l1).len_chars());
        let errs = match (prose, &d.view.hl) {
            (true, _) | (_, None) => sp.errors(&d.buf.slice(a, b)).into_iter().map(|(x, y)| (a + x, a + y)).collect(),
            // Code : seulement les commentaires et les chaînes, sans les identifiants qu'ils citent.
            (false, Some(hl)) => {
                let mut errs = vec![];
                for (ra, rb) in hl.prose_ranges(&d.buf.rope, l0, l1) {
                    let text: Vec<char> = d.buf.slice(ra, rb).chars().collect();
                    for (x, y) in sp.errors(&text.iter().collect::<String>()) {
                        let (mut s, mut e) = (x, y);
                        while s > 0 && !text[s - 1].is_whitespace() && !"\"'`".contains(text[s - 1]) {
                            s -= 1;
                        }
                        while e < text.len() && !text[e].is_whitespace() && !"\"'`".contains(text[e]) {
                            e += 1;
                        }
                        if !spell::looks_like_code(&text[s..e].iter().collect::<String>()) {
                            errs.push((ra + x, ra + y));
                        }
                    }
                }
                errs
            }
        };
        let uid = d.uid;
        self.docs[i].view.spell = errs;
        self.docs[i].view.spell_len = self.docs[i].buf.len();
        self.spell_seen.insert(uid, key);
    }

    fn palette_items(&self) -> Vec<(String, String, PalItem)> {
        let q = self.palette.query.trim();
        if self.palette.files {
            if let Some(n) = q.strip_prefix(':').and_then(|n| n.trim().parse::<usize>().ok()) {
                return vec![(tf!("Aller à la ligne {n}", "Go to line {n}"), String::new(), PalItem::Line(n))];
            }
            let mut v: Vec<_> = self.docs.iter().enumerate().map(|(i, d)| {
                let hint = d.path.as_ref().map_or_else(|| t("non enregistré").into(), |p| p.display().to_string());
                (d.title(), hint, PalItem::Tab(i))
            }).collect();
            for p in self.cfg.recent.iter().filter(|p| !self.docs.iter().any(|d| d.path.as_ref() == Some(*p))) {
                let name = p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
                v.push((name, p.display().to_string(), PalItem::File(p.clone())));
            }
            return v;
        }
        let ctx_sc = |c: Cmd| keymap().iter().find(|s| s.2 == c).map(|&(m, k, _)| format_shortcut(m, k)).unwrap_or_default();
        let mut v: Vec<_> = Cmd::all().into_iter().map(|c| (c.label().to_string(), ctx_sc(c), PalItem::Cmd(c))).collect();
        v.extend(theme::THEMES.iter().map(|(n, _)| (tf!("Thème : {n}", "Theme: {n}"), String::new(), PalItem::Theme(n))));
        v.extend(self.langs.iter().map(|l| (tf!("Langage : {l}", "Language: {l}"), String::new(), PalItem::Lang(l.clone()))));
        v
    }

    fn palette_ui(&mut self, ctx: &egui::Context) {
        if !self.palette.open {
            return;
        }
        let mut items = self.palette_items();
        let q = self.palette.query.trim().to_string();
        if !q.is_empty() && !q.starts_with(':') {
            let mut scored: Vec<_> = items.into_iter().filter_map(|it| ops::fuzzy(&q, &it.0).map(|s| (s, it))).collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0));
            items = scored.into_iter().map(|x| x.1).collect();
        }
        let pal = self.pal();
        let mut chosen = None;
        let p = &mut self.palette;
        egui::Area::new(Id::unique("palette")).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 70.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(8).corner_radius(8).show(ui, |ui| {
                ui.set_width(600.0);
                let (down, up, enter) = ui.input_mut(|i| {
                    (i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::Enter))
                });
                let hint = if p.files { t("Fichier ouvert ou récent…   (:123 pour aller à une ligne)") } else { t("Commande, thème ou langage…") };
                let r = ui.add(TextEdit::singleline(&mut p.query).id(Id::unique("palette_q")).hint_text(hint).desired_width(f32::INFINITY).font(egui::TextStyle::Body).margin(vec2(8.0, 6.0)));
                if std::mem::take(&mut p.focus) {
                    r.request_focus();
                }
                if r.changed() {
                    p.sel = 0;
                }
                let n = items.len().min(300);
                if n > 0 {
                    if down { p.sel = (p.sel + 1) % n }
                    if up { p.sel = (p.sel + n - 1) % n }
                }
                p.sel = p.sel.min(n.saturating_sub(1));
                ui.add_space(4.0);
                ScrollArea::vertical().max_height(420.0).min_scrolled_height((n as f32 * 30.0).min(420.0)).auto_shrink([false, true]).show(ui, |ui| {
                    for (i, (label, hint, item)) in items.iter().take(n).enumerate() {
                        let selected = i == p.sel;
                        let resp = ui.add(
                            Button::new(RichText::new(label).size(14.0))
                                .shortcut_text(RichText::new(hint).color(pal.muted).size(12.0))
                                .fill(if selected { pal.accent.gamma_multiply(0.30) } else { Color32::TRANSPARENT })
                                .frame_when_inactive(selected)
                                .min_size(vec2(ui.available_width(), 26.0)),
                        );
                        if selected && (up || down) {
                            resp.scroll_to_me(None);
                        }
                        if resp.clicked() {
                            chosen = Some(item.clone());
                        }
                    }
                    if n == 0 {
                        ui.label(RichText::new(t("Aucun résultat")).color(pal.muted));
                    }
                });
                if enter {
                    chosen = items.get(p.sel).map(|x| x.2.clone());
                }
            });
        });
        let Some(item) = chosen else { return };
        self.palette.open = false;
        self.focus_editor(ctx);
        match item {
            PalItem::Cmd(c) => self.run(ctx, c),
            PalItem::Theme(t) => self.set_theme(t),
            PalItem::Lang(l) => self.doc_mut().lang = l,
            PalItem::Tab(i) => self.active = i,
            PalItem::File(p) => self.open_path(&p),
            PalItem::Line(n) => {
                let d = self.doc_mut();
                let total = d.buf.rope.len_lines();
                d.buf.sel = Sel::caret(d.buf.line_start(n.clamp(1, total) - 1));
                d.view.scroll_to_caret = true;
            }
        }
    }

    fn windows(&mut self, ctx: &egui::Context) {
        self.palette_ui(ctx);
        self.shot_ui(ctx);
        self.about_ui(ctx);
        self.clip_ui(ctx);
        self.qr_ui(ctx);
        self.pw_ui(ctx);
        self.history_ui(ctx);
        self.licenses_ui(ctx);
        let mut act = None;
        let mut open = self.find.open;
        // En haut à droite, sous les onglets, comme dans la plupart des éditeurs (déplaçable par le fond).
        let top_right = pos2(ctx.content_rect().right() - 24.0, 72.0);
        let pal = self.pal();
        if open {
            egui::Window::new("find").id(Id::unique("find")).title_bar(false).collapsible(false).resizable(false).pivot(egui::Align2::RIGHT_TOP).default_pos(top_right).show(ctx, |ui| {
                dialog_look(ui, &pal);
                let f = &mut self.find;
                ui.horizontal(|ui| {
                    let cur = if f.files { 2 } else if f.replace { 1 } else { 0 };
                    match segmented(ui, &pal, &[t("Rechercher"), t("Remplacer"), t("Dans les fichiers")], cur) {
                        Some(0) => (f.replace, f.files) = (false, false),
                        Some(1) => (f.replace, f.files) = (true, false),
                        Some(_) => f.files = true,
                        None => {}
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, &pal, Icon::Close).on_hover_text(t("Fermer (Échap)")).clicked() {
                            open = false;
                        }
                    });
                });
                ui.add_space(2.0);
                const W: f32 = 300.0;
                ui.horizontal(|ui| {
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    let r = ui.add(TextEdit::singleline(&mut f.what).id(Id::unique("find_what")).hint_text(t("Rechercher")).desired_width(W).margin(egui::vec2(8.0, 5.0)));
                    if std::mem::take(&mut f.focus) {
                        r.request_focus();
                    }
                    if enter && (r.has_focus() || r.lost_focus()) {
                        act = Some(if f.files { FindAct::InFiles } else if ui.input(|i| i.modifiers.shift) { FindAct::Prev } else { FindAct::Next });
                        r.request_focus(); // Entrée suivante = occurrence suivante
                    }
                    ui.spacing_mut().item_spacing.x = 3.0;
                    toggle(ui, &pal, "Aa", &mut f.case, t("Respecter la casse"));
                    toggle(ui, &pal, "ab", &mut f.word, t("Mot entier"));
                    toggle(ui, &pal, ".*", &mut f.regex, t("Expression régulière"));
                });
                if f.files {
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(&mut f.dir).hint_text(t("Dossier")).desired_width(W).margin(egui::vec2(8.0, 5.0)));
                        if icon_button(ui, &pal, Icon::Folder).on_hover_text(t("Choisir un dossier")).clicked()
                            && let Some(d) = FileDialog::new().set_directory(&f.dir).pick_folder()
                        {
                            f.dir = d.display().to_string();
                        }
                    });
                    ui.add(TextEdit::singleline(&mut f.filters).hint_text(t("tous   (ex. *.rs *.toml)")).desired_width(W).margin(egui::vec2(8.0, 5.0)));
                } else if f.replace {
                    ui.add(TextEdit::singleline(&mut f.with).hint_text(t("Remplacer par")).desired_width(W).margin(egui::vec2(8.0, 5.0)));
                }
                ui.add_space(2.0);
                if f.files {
                    ui.horizontal(|ui| {
                        if primary(ui, &pal, t("Tout rechercher")).clicked() {
                            act = Some(FindAct::InFiles);
                        }
                        ui.label(RichText::new(t(".git, target, node_modules… sont ignorés")).color(pal.muted).small());
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if icon_button(ui, &pal, Icon::Up).on_hover_text(t("Précédent (Maj+Entrée)")).clicked() {
                            act = Some(FindAct::Prev);
                        }
                        if icon_button(ui, &pal, Icon::Down).on_hover_text(t("Suivant (Entrée)")).clicked() {
                            act = Some(FindAct::Next);
                        }
                        ui.add_space(6.0);
                        if ui.button(t("Compter")).clicked() {
                            act = Some(FindAct::Count);
                        }
                        if ui.button(t("Tout sélectionner")).on_hover_text(t("Un curseur par occurrence (multi-curseur)")).clicked() {
                            act = Some(FindAct::SelectAll);
                        }
                        if ui.button(t("Tout lister")).on_hover_text(t("Lignes trouvées dans un panneau en bas")).clicked() {
                            act = Some(FindAct::ListAll);
                        }
                    });
                    if f.replace {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if ui.button(t("Remplacer")).clicked() {
                                act = Some(FindAct::Replace);
                            }
                            if primary(ui, &pal, t("Tout remplacer")).clicked() {
                                act = Some(FindAct::ReplaceAll);
                            }
                            if ui.button(t("Dans tous les onglets")).on_hover_text(t("Tout remplacer (tous les onglets)")).clicked() {
                                act = Some(FindAct::ReplaceAllDocs);
                            }
                        });
                    }
                }
                if !self.status.is_empty() {
                    ui.label(RichText::new(&self.status).color(pal.muted).small());
                }
            });
        }
        self.find.open &= open;
        if let Some(a) = act {
            self.find_act(ctx, a);
        }

        if let Some(mut c) = self.column.take() {
            let (mut keep, mut go) = (true, false);
            let pal = self.pal();
            egui::Window::new(t("Édition en colonne")).collapsible(false).resizable(false).open(&mut keep).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 90.0)).show(ctx, |ui| {
                dialog_look(ui, &pal);
                ui.label(RichText::new(t("À chaque curseur, ou sinon à la colonne du curseur sur chaque ligne jusqu'à la fin.")).color(pal.muted).small());
                ui.radio_value(&mut c.numbers, false, t("Texte"));
                ui.add_enabled(!c.numbers, TextEdit::singleline(&mut c.text).desired_width(260.0));
                ui.radio_value(&mut c.numbers, true, t("Nombres"));
                ui.add_enabled_ui(c.numbers, |ui| {
                    egui::Grid::new("col_nums").num_columns(2).show(ui, |ui| {
                        ui.label(t("Premier :"));
                        ui.add(TextEdit::singleline(&mut c.start).desired_width(80.0));
                        ui.end_row();
                        ui.label(t("Pas :"));
                        ui.add(TextEdit::singleline(&mut c.step).desired_width(80.0));
                        ui.end_row();
                    });
                    ui.checkbox(&mut c.zeros, t("Zéros devant (007, 008…)"));
                });
                go = ui.input(|i| i.key_pressed(Key::Enter)) || primary(ui, &pal, t("Insérer")).clicked();
            });
            if go {
                let (start, step) = (c.start.trim().parse::<i64>(), c.step.trim().parse::<i64>());
                let d = self.doc_mut();
                if d.buf.extra.is_empty() {
                    let b = &mut d.buf;
                    let l = b.line_of(b.sel.head);
                    let col = editor::dcol_of(&b.line_text(l), b.sel.head - b.line_start(l));
                    let last = b.rope.len_lines() - 1;
                    editor::column_select(b, (l, col), (last, col));
                }
                let n = d.buf.extra.len() + 1;
                let vals = match (c.numbers, start, step) {
                    (false, ..) => vec![c.text.clone(); n],
                    (true, Ok(a), Ok(s)) => ops::column_numbers(n, a, s, c.zeros),
                    _ => vec![],
                };
                if vals.is_empty() {
                    self.status = t("Nombre invalide").into();
                    self.column = Some(c);
                } else {
                    d.buf.each_sel(|b, i| b.insert(&vals[i]));
                    d.view.scroll_to_caret = true;
                    self.focus_editor(ctx);
                }
            } else if keep {
                self.column = Some(c);
            }
        }

        if let Some(mut line) = self.goto.take() {
            let mut keep = true;
            let mut go = false;
            let total = self.doc().buf.rope.len_lines();
            let pal = self.pal();
            egui::Window::new(t("Aller à la ligne")).collapsible(false).resizable(false).open(&mut keep).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 90.0)).show(ctx, |ui| {
                dialog_look(ui, &pal);
                ui.label(tf!("Ligne (1 - {total}) :", "Line (1 - {total}):"));
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                let r = ui.text_edit_singleline(&mut line);
                r.request_focus();
                go = enter || ui.button(t("Aller")).clicked();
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
        self.frame(ui);
    }
}

impl App {
    fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let name = self.theme_name(&ctx).to_string();
        let th = self.themes.get(&name);
        if !self.applied.as_ref().is_some_and(|a| Arc::ptr_eq(&a.0, &th)) {
            let pal = theme::Palette::of(&th);
            theme::apply(&ctx, &pal);
            self.applied = Some((th, pal));
        }

        // Raccourcis consommés AVANT que l'éditeur ne voie les touches, et exécutés tout de suite
        // pour que le focus (ex. champ Rechercher) change avant que l'éditeur ne lise la frappe.
        self.capture_key(&ctx);
        self.completion_keys(&ctx);
        let keys: Vec<Cmd> =
            ctx.input_mut(|i| keymap().iter().filter(|&&(m, k, _)| i.consume_key(m, k)).map(|s| s.2).collect());
        let mut cmds = vec![];
        let zoom = ctx.input(|i| i.zoom_delta());
        if zoom > 1.0 {
            cmds.push(Cmd::ZoomIn);
        } else if zoom < 1.0 {
            cmds.push(Cmd::ZoomOut);
        }
        // Macro : on enregistre les commandes d'édition, puis ce que l'éditeur va recevoir.
        let editing = ctx.memory(|m| m.has_focus(editor_id(self.doc().uid)));
        if let Some(rec) = &mut self.recording {
            rec.extend(keys.iter().filter(|c| c.recordable()).map(|&c| Step::Cmd(c)));
            if editing {
                ctx.input(|i| {
                    rec.extend(i.events.iter().filter(|e| match e {
                        egui::Event::Key { pressed, .. } => *pressed,
                        egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Copy | egui::Event::Cut => true,
                        egui::Event::Ime(egui::ImeEvent::Commit(_)) => true,
                        _ => false,
                    }).cloned().map(Step::Ev));
                });
            }
        }
        for c in keys {
            self.run(&ctx, c);
        }
        let forwarded: Vec<PathBuf> = self.ipc.as_ref().map(|rx| rx.try_iter().flatten().collect()).unwrap_or_default();
        if !forwarded.is_empty() {
            for p in &forwarded {
                self.open_path(p);
            }
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        if self.hotkey.as_ref().is_some_and(|rx| rx.try_iter().count() > 0) {
            self.quick_note(&ctx, true);
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        for p in dropped.iter().filter(|p| p.is_file()) {
            self.open_path(p);
        }

        let pal = self.pal();
        let bar = |m: egui::Margin| egui::Frame::NONE.fill(pal.panel).inner_margin(m);
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        if std::mem::replace(&mut self.focused, focused) && !focused {
            let note = quick_note_path();
            for i in 0..self.docs.len() {
                // La note rapide s'enregistre toujours seule ; les autres avec l'option.
                let mine = self.docs[i].path.as_ref().is_some_and(|p| self.cfg.auto_save || *p == note);
                if self.docs[i].dirty() && mine {
                    self.save(i, false);
                }
            }
        }
        // Taille et position, retrouvées au prochain lancement (pas celles d'une fenêtre réduite
        // ou agrandie : on garde la taille « normale » et on note seulement l'agrandissement).
        let (outer, inner, max, min) = ctx.input(|i| {
            let v = i.viewport();
            (v.outer_rect, v.inner_rect, v.maximized.unwrap_or(false), v.minimized.unwrap_or(false))
        });
        if !min && std::env::var_os("NOTEFAST_SNAPSHOT").is_none() {
            self.cfg.maximized = max;
            if let (false, Some(o), Some(r)) = (max, outer, inner) {
                self.cfg.window = Some([o.min.x, o.min.y, r.width(), r.height(), ctx.pixels_per_point()]);
            }
        }
        let zen = self.zen;
        if !zen {
        Panel::top("menu").frame(bar(egui::Margin::symmetric(6, 3))).show_separator_line(false).show(ui, |ui| self.menu_bar(ui, &mut cmds));
        self.tab_rect = None;
        let tb = Panel::top("tabs").frame(bar(egui::Margin { left: 6, right: 6, top: 2, bottom: 0 })).show_separator_line(false).show(ui, |ui| self.tabs(ui)).response.rect;
        let line = Stroke::new(1.0, pal.border);
        let y = tb.bottom() - 0.5;
        match self.tab_rect.filter(|r| r.width() > 0.0) {
            Some(a) => {
                ui.painter().hline(tb.left()..=a.left(), y, line);
                ui.painter().hline(a.right()..=tb.right(), y, line);
            }
            None => _ = ui.painter().hline(tb.x_range(), y, line),
        }
        let st = Panel::bottom("status").frame(bar(egui::Margin::symmetric(10, 5))).show_separator_line(false).show(ui, |ui| self.status_bar(ui));
        ui.painter().hline(st.response.rect.x_range(), st.response.rect.top(), Stroke::new(1.0, pal.border));
        }
        self.poll_results();
        if let Some(m) = self.pdf.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.status = m;
            self.pdf = None;
        }
        if self.results.open && !zen {
            Panel::bottom("results").resizable(true).default_size(220.0).min_size(80.0).frame(bar(egui::Margin::symmetric(8, 4))).show(ui, |ui| self.results_ui(ui));
        }
        if let (true, false, Some(root)) = (self.cfg.folder_open, zen, self.cfg.folder.clone()) {
            Panel::left("folder").resizable(true).default_size(230.0).min_size(140.0).frame(bar(egui::Margin::symmetric(6, 4))).show(ui, |ui| self.folder_ui(ui, &root));
        }
        if self.cfg.md_preview && !zen && is_markdown(&self.doc().lang) {
            let fr = egui::Frame::NONE.fill(pal.bg).inner_margin(egui::Margin::symmetric(18, 10));
            Panel::right("md").resizable(true).default_size(ui.available_width() * 0.45).min_size(200.0).frame(fr).show(ui, |ui| self.md_ui(ui));
        }
        if self.cfg.symbols && !zen {
            Panel::right("symbols").resizable(true).default_size(240.0).min_size(140.0).frame(bar(egui::Margin::symmetric(6, 4))).show(ui, |ui| self.symbols_ui(ui));
        }
        self.update_compare(ui.input(|i| i.time));
        self.update_follow();
        if zen {
            CentralPanel::default().frame(egui::Frame::NONE.fill(pal.bg)).show(ui, |ui| self.zen_ui(ui));
        } else {
            CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.editor(ui));
        }
        self.windows(&ctx);
        self.completion_ui(&ctx);
        self.keys_window(&ctx);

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

        self.snapshot(&ctx);

        // Surveillance des fichiers : au retour dans la fenêtre, puis toutes les 2 s.
        let (now, focused) = ctx.input(|i| (i.time, i.focused));
        if self.status != self.status_seen.0 {
            self.status_seen = (self.status.clone(), now);
        } else if !self.status.is_empty() && now - self.status_seen.1 > 6.0 && !self.find.open {
            self.status.clear();
        }
        let fast = !self.follow.is_empty();
        if focused && (!self.was_focused || now - self.last_disk_check > 2.0) || fast && now - self.last_disk_check > 0.5 {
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
                (d.uid, d.buf.version, d.dirty(), &d.path, &d.lang, &d.view.marks, d.view.folds()).hash(&mut h);
            }
            let sig = h.finish();
            if sig != self.session_sig {
                self.session_sig = sig;
                self.save_session(false);
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(if self.follow.is_empty() { 2000 } else { 500 }));
        self.remember_clips(&ctx);
        if self.pw.is_none() && let Some(p) = self.pw_wait.pop() {
            self.pw = Some(PwUi { open: Some(p), ..Default::default() });
        }

        if ctx.input(|i| i.viewport().close_requested()) {
            // Les octets modifiés en hexadécimal ne sont pas gardés par la session : toujours demander.
            // Un fichier chiffré modifié n'est pas gardé par la session (pas de copie en clair) : demander.
            let hot = self.cfg.hot_exit && self.session;
            let ok = (0..self.docs.len()).all(|i| self.confirm_hex(i)) && (0..self.docs.len()).all(|i| hot && self.docs[i].password.is_none() || self.confirm_close(i));
            if ok {
                self.save_session(true);
                if let Some(exe) = self.relaunch.take() {
                    update::relaunch(&exe);
                }
            } else {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                if self.relaunch.take().is_some() {
                    self.status = t("Mise à jour installée : elle prendra effet au prochain lancement").into();
                }
            }
        }
    }
}

/// Remplace les sélections par les correspondances (octets dans le texte) ; renvoie leur nombre.
fn select_matches(d: &mut Document, matches: impl Iterator<Item = (usize, usize)>) -> usize {
    let prim = d.buf.sel.head;
    let r = &d.buf.rope;
    let sels: Vec<Sel> = matches.take(1_000_000).map(|(a, b)| Sel { anchor: r.byte_to_char(a), head: r.byte_to_char(b) }).collect();
    let n = sels.len();
    if n > 0 {
        let pi = sels.iter().position(|s| s.range().1 >= prim).unwrap_or(0);
        let mut sels = sels;
        d.buf.sel = sels.remove(pi);
        d.buf.extra = sels;
        d.view.scroll_to_caret = true;
    }
    n
}

/// Entrée de menu : libellé, raccourci, et la commande est ajoutée à `cmds` au clic.
/// Dialogues : boutons pleins et champs bordés (sans bordure, ils se fondent dans la fenêtre
/// des thèmes sombres ; les menus gardent leurs boutons transparents).
fn dialog_look(ui: &mut egui::Ui, pal: &theme::Palette) {
    let w = &mut ui.visuals_mut().widgets;
    w.inactive.weak_bg_fill = theme::mix(pal.panel, pal.fg, 0.08);
    w.inactive.bg_stroke = Stroke::new(1.0, pal.border);
    w.hovered.weak_bg_fill = theme::mix(pal.panel, pal.fg, 0.15);
}

/// Bouton de l'action principale, à la couleur d'accent.
fn primary(ui: &mut egui::Ui, pal: &theme::Palette, label: &str) -> egui::Response {
    let fg = if theme::is_dark(pal.accent) { Color32::WHITE } else { Color32::from_gray(15) };
    ui.add(Button::new(RichText::new(label).color(fg)).fill(pal.accent).stroke(Stroke::NONE))
}

/// Choix exclusif en pastilles (« Rechercher | Remplacer | Dans les fichiers »). Rend l'index cliqué.
fn segmented(ui: &mut egui::Ui, pal: &theme::Palette, labels: &[&str], cur: usize) -> Option<usize> {
    let font = FontId::proportional(13.0);
    let galleys: Vec<_> = labels.iter().map(|l| ui.painter().layout_no_wrap(l.to_string(), font.clone(), pal.fg)).collect();
    let w: f32 = galleys.iter().map(|g| g.size().x + 22.0).sum::<f32>() + 4.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
    let dark = theme::is_dark(pal.bg);
    let (well, on) = if dark { (pal.bg, theme::mix(pal.panel, pal.fg, 0.16)) } else { (theme::mix(pal.panel, pal.fg, 0.07), pal.bg) };
    ui.painter().rect_filled(rect, 7.0, well);
    let mut x = rect.left() + 2.0;
    let mut hit = None;
    for (i, g) in galleys.into_iter().enumerate() {
        let seg = Rect::from_min_size(pos2(x, rect.top() + 2.0), vec2(g.size().x + 22.0, rect.height() - 4.0));
        let r = ui.interact(seg, Id::unique(("seg", i)), Sense::click());
        if i == cur {
            ui.painter().rect_filled(seg, 5.0, on);
            if !dark {
                ui.painter().rect_stroke(seg, 5.0, Stroke::new(1.0, pal.border), egui::StrokeKind::Inside);
            }
        } else if r.hovered() {
            ui.painter().rect_filled(seg, 5.0, theme::mix(pal.panel, pal.fg, 0.12));
        }
        let color = if i == cur { pal.fg } else { pal.muted };
        ui.painter().galley(pos2(seg.left() + 11.0, seg.center().y - g.size().y / 2.0), g, color);
        if r.clicked() {
            hit = Some(i);
        }
        x += seg.width();
    }
    hit
}

/// Bascule compacte (« Aa », « ab », « .* ») : accent quand elle est active.
fn toggle(ui: &mut egui::Ui, pal: &theme::Palette, text: &str, on: &mut bool, tip: &str) {
    let (rect, r) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let p = ui.painter();
    if *on {
        p.rect_filled(rect, 6.0, pal.accent.gamma_multiply(0.28));
        p.rect_stroke(rect, 6.0, Stroke::new(1.0, pal.accent), egui::StrokeKind::Inside);
    } else if r.hovered() {
        p.rect_filled(rect, 6.0, theme::mix(pal.panel, pal.fg, 0.12));
    }
    let color = if *on { pal.fg } else { pal.muted };
    p.text(rect.center(), egui::Align2::CENTER_CENTER, text, FontId::monospace(12.5), color);
    if r.on_hover_text(tip).clicked() {
        *on ^= true;
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Up,
    Down,
    Close,
    Folder,
}

/// Petit bouton à icône dessinée (pas de glyphe : le rendu ne dépend pas des polices).
fn icon_button(ui: &mut egui::Ui, pal: &theme::Palette, icon: Icon) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let p = ui.painter();
    if r.hovered() {
        p.rect_filled(rect, 6.0, theme::mix(pal.panel, pal.fg, 0.12));
    }
    let st = Stroke::new(1.5, if r.hovered() { pal.fg } else { pal.muted });
    let c = rect.center();
    match icon {
        Icon::Up | Icon::Down => {
            let s = if matches!(icon, Icon::Up) { -1.0 } else { 1.0 };
            p.line_segment([c - vec2(0.0, 5.0 * s), c + vec2(0.0, 5.0 * s)], st);
            p.line_segment([c + vec2(-4.0, 1.0 * s), c + vec2(0.0, 5.0 * s)], st);
            p.line_segment([c + vec2(4.0, 1.0 * s), c + vec2(0.0, 5.0 * s)], st);
        }
        Icon::Close => {
            let k = 4.5;
            p.line_segment([c - vec2(k, k), c + vec2(k, k)], st);
            p.line_segment([c + vec2(-k, k), c + vec2(k, -k)], st);
        }
        Icon::Folder => {
            let b = Rect::from_center_size(c + vec2(0.0, 1.0), vec2(14.0, 10.0));
            p.rect_stroke(b, 2.0, st, egui::StrokeKind::Middle);
            p.line_segment([b.left_top() + vec2(1.0, -2.0), b.left_top() + vec2(5.0, -2.0)], st);
        }
    }
    r
}

fn quick_note_path() -> PathBuf {
    data_dir().join("quicknote.md")
}

/// Ctrl+Alt+N dans tout Windows, tant que Notefast++ tourne : un message par appui.
/// None si la combinaison est déjà prise par un autre programme.
fn global_hotkey(ctx: egui::Context) -> Option<std::sync::mpsc::Receiver<()>> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, VK_N};
    use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
    let (tx, rx) = std::sync::mpsc::channel();
    let (ok_tx, ok_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        // Enregistré par ce fil : c'est sa file de messages qui reçoit WM_HOTKEY.
        let ok = RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_N.0 as u32).is_ok();
        let _ = ok_tx.send(ok);
        let mut msg = MSG::default();
        while ok && GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_HOTKEY {
                if tx.send(()).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        }
    });
    ok_rx.recv_timeout(std::time::Duration::from_secs(2)).ok().filter(|&ok| ok).map(|_| rx)
}

/// État d'un journal suivi en direct.
#[derive(Default)]
struct Follow {
    version: u64,
    /// Lignes déjà classées (erreur, avertissement).
    lines: usize,
    errors: usize,
    warns: usize,
    filter: String,
    /// (version, filtre) déjà affichés dans les résultats.
    shown: (u64, String),
}

/// Fenêtre du mot de passe : ouvrir un fichier chiffré (`open`) ou chiffrer un onglet (`set`).
#[derive(Default)]
struct PwUi {
    open: Option<PathBuf>,
    set: Option<u64>,
    a: String,
    b: String,
    err: String,
    focus: bool,
}

/// Couleurs des colonnes de la vue tableau (mêlées au texte du thème pour rester lisibles).
const COL_COLORS: [Color32; 6] = [
    Color32::from_rgb(97, 175, 239),
    Color32::from_rgb(229, 160, 80),
    Color32::from_rgb(130, 190, 100),
    Color32::from_rgb(198, 120, 221),
    Color32::from_rgb(70, 180, 190),
    Color32::from_rgb(224, 108, 117),
];

/// Vue tableau d'un onglet : découpage du texte (refait quand il change), largeurs, tri (vue
/// seulement : le fichier garde son ordre) et cellule en cours de modification.
#[derive(Default)]
struct TableView {
    version: u64,
    sep: char,
    rows: Vec<Vec<table::Cell>>,
    widths: Vec<f32>,
    /// (colonne, croissant)
    sort: Option<(usize, bool)>,
    /// Lignes affichées sous l'en-tête, dans l'ordre du tri.
    order: Vec<usize>,
    /// (ligne, colonne, texte, focus à donner)
    edit: Option<(usize, usize, String, bool)>,
}

impl TableView {
    fn resort(&mut self) {
        self.order = (1..self.rows.len()).collect();
        if let Some((c, asc)) = self.sort {
            let rows = &self.rows;
            let key = |r: usize| rows[r].get(c).map_or("", |x| x.text.as_str());
            self.order.sort_by(|&x, &y| {
                let o = table::cmp(key(x), key(y));
                if asc { o } else { o.reverse() }
            });
        }
    }
}

/// Pour les noms de fichier (pas de « : » sous Windows) : « 2026-12-10 15h30m12s ».
fn stamp() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}h{:02}m{:02}s", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Date et heure locales, « 2026-12-09 15:42 » (triable, comprise partout).
fn local_time() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

fn item(ui: &mut egui::Ui, cmd: Cmd, cmds: &mut Vec<Cmd>) {
    let sc = match cmd {
        Cmd::Undo => "Ctrl+Z".into(),
        Cmd::Redo => "Ctrl+Y".into(),
        Cmd::SelectAll => "Ctrl+A".into(),
        _ => App::shortcut_text(ui.ctx(), cmd),
    };
    if ui.add(Button::new(cmd.label()).shortcut_text(sc)).clicked() {
        cmds.push(cmd);
    }
}

fn sc_is_empty(map: &[(Modifiers, Key, Cmd)], c: Cmd) -> bool {
    !map.iter().any(|s| s.2 == c)
}

fn format_shortcut(m: Modifiers, k: Key) -> String {
    let mut s = String::new();
    if m.command || m.ctrl {
        s += "Ctrl+";
    }
    if m.alt {
        s += "Alt+";
    }
    if m.shift {
        s += if i18n::en() { "Shift+" } else { "Maj+" };
    }
    s + k.symbol_or_name()
}

fn human_size(n: usize) -> String {
    match n {
        0..1024 => tf!("{n} o", "{n} B"),
        1024..1_048_576 => tf!("{:.1} Ko", "{:.1} KB", n as f64 / 1024.0),
        _ => tf!("{:.1} Mo", "{:.1} MB", n as f64 / 1_048_576.0),
    }
}

/// Le haut de la fenêtre (barre de titre) est-il visible sur l'un des écrans ? En pixels.
fn on_screen(x: f32, y: f32, w: f32) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};
    // ponytail: rectangle englobant tous les écrans ; un trou entre deux écrans de tailles
    // différentes passe pour visible.
    let m = |i| unsafe { GetSystemMetrics(i) } as f32;
    let (vx, vy, vw, vh) = (m(SM_XVIRTUALSCREEN), m(SM_YVIRTUALSCREEN), m(SM_CXVIRTUALSCREEN), m(SM_CYVIRTUALSCREEN));
    x + w - 100.0 > vx && x + 100.0 < vx + vw && y >= vy - 10.0 && y + 40.0 < vy + vh
}

/// Bloc HTML d'un Markdown (fréquent dans les README) : son texte sans les balises, en titre
/// pour <h1>…<h3>. ponytail: pas de moteur HTML ; les images n'apparaissent pas.
fn md_html(ui: &mut egui::Ui, html: &str) {
    let text = strip_tags(html);
    if text.is_empty() {
        return;
    }
    let lower = html.to_lowercase();
    match ["<h1", "<h2", "<h3"].iter().any(|h| lower.contains(h)) {
        true => _ = ui.heading(text),
        false => _ = ui.label(text),
    }
}

fn strip_tags(html: &str) -> String {
    let html = html.replace("<br>", "\n").replace("<br/>", "\n").replace("<br />", "\n");
    let (mut out, mut tag) = (String::new(), false);
    for c in html.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    let out = out.replace("&nbsp;", "\u{a0}").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&");
    out.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// Edge ou Chrome, qui savent imprimer une page en PDF sans fenêtre.
fn chromium() -> Option<PathBuf> {
    [
        ("ProgramFiles(x86)", r"Microsoft\Edge\Application\msedge.exe"),
        ("ProgramFiles", r"Microsoft\Edge\Application\msedge.exe"),
        ("ProgramFiles", r"Google\Chrome\Application\chrome.exe"),
        ("ProgramFiles(x86)", r"Google\Chrome\Application\chrome.exe"),
        ("LOCALAPPDATA", r"Google\Chrome\Application\chrome.exe"),
    ]
    .iter()
    .filter_map(|(var, rel)| Some(PathBuf::from(std::env::var_os(var)?).join(rel)))
    .find(|p| p.is_file())
}

/// La page HTML en PDF, sans en-tête ni pied de page du navigateur.
fn print_pdf(exe: &Path, page: &Path, out: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // Profil à part : sinon la commande rejoint un navigateur déjà ouvert et ne fait rien.
    let profile = std::env::temp_dir().join("notefast-pdf-profile");
    let _ = std::fs::remove_file(out);
    let st = std::process::Command::new(exe)
        .args(["--headless", "--disable-gpu", "--no-first-run", "--no-pdf-header-footer", "--print-to-pdf-no-header"])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(format!("--print-to-pdf={}", out.display()))
        .arg(format!("file:///{}", page.display().to_string().replace('\\', "/")))
        .creation_flags(0x0800_0000)
        .status()
        .map_err(|e| e.to_string())?;
    match out.metadata() {
        Ok(m) if m.len() > 0 => Ok(()),
        _ => Err(format!("{st}")),
    }
}

/// Édition d'un fichier dans la vue hexadécimale : curseur, et octets remplacés pas encore écrits
/// (dans l'ordre : le dernier l'emporte, Ctrl+Z retire le dernier).
#[derive(Default)]
struct HexEdit {
    cur: u64,
    /// Deuxième chiffre hexadécimal de l'octet en cours.
    low: bool,
    /// Curseur dans la colonne des caractères.
    ascii: bool,
    patches: Vec<(u64, u8)>,
    /// Faire voir le curseur ; position et hauteur de la vue à l'image précédente.
    scroll: bool,
    view: (f32, f32),
    focus: bool,
}

impl HexEdit {
    fn move_to(&mut self, off: u64, len: u64) {
        self.cur = off.min(len.saturating_sub(1));
        self.low = false;
        self.scroll = true;
    }

    fn byte(&self, off: u64, orig: u8) -> u8 {
        self.patches.iter().rev().find(|p| p.0 == off).map_or(orig, |p| p.1)
    }

    /// Une touche tapée : un chiffre hexadécimal (ou un caractère dans la colonne de droite)
    /// remplace l'octet sous le curseur. `orig` : sa valeur dans le fichier.
    fn type_char(&mut self, c: char, orig: u8, len: u64) {
        let cur = self.byte(self.cur, orig);
        if self.ascii {
            if (' '..='~').contains(&c) {
                self.patches.push((self.cur, c as u8));
                self.move_to(self.cur + 1, len);
            }
        } else if let Some(v) = c.to_digit(16) {
            let v = v as u8;
            let b = if self.low { (cur & 0xF0) | v } else { (v << 4) | (cur & 0x0F) };
            self.patches.push((self.cur, b));
            if self.low {
                self.move_to(self.cur + 1, len);
            } else {
                self.low = true;
            }
        }
    }

    fn undo(&mut self) {
        if let Some((off, _)) = self.patches.pop() {
            self.cur = off;
            self.low = false;
            self.scroll = true;
        }
    }

    /// Applique les octets modifiés à `chunk` (lu à partir de `start`) ; renvoie leurs positions.
    fn overlay(&self, start: u64, chunk: &mut [u8]) -> HashSet<u64> {
        let mut changed = HashSet::new();
        for &(off, b) in &self.patches {
            if off >= start && off < start + chunk.len() as u64 {
                chunk[(off - start) as usize] = b;
                changed.insert(off);
            }
        }
        changed
    }
}

type MdJobs = std::rc::Rc<std::cell::RefCell<HashMap<u64, egui::text::LayoutJob>>>;

/// Langages des blocs ```rust (mot d'ouverture, et l'étiquette complète si elle en a plusieurs).
fn fence_tags(text: &str) -> Vec<String> {
    let mut tags = std::collections::BTreeSet::new();
    for l in text.lines() {
        let l = l.trim_start();
        if let Some(info) = l.strip_prefix("```").or_else(|| l.strip_prefix("~~~")) {
            let info = info.trim().trim_start_matches(['`', '~']);
            if let Some(first) = info.split([' ', ',', '{']).next().filter(|w| !w.is_empty()) {
                tags.insert(first.to_string());
                tags.insert(info.to_string());
            }
        }
    }
    tags.into_iter().collect()
}

/// Un bloc de code de l'aperçu Markdown, colorié par syntect ; le rendu est gardé tant que le
/// code, le langage, le thème et la taille ne changent pas.
fn md_code(ui: &mut egui::Ui, ss: &SyntaxSet, tag: &str, th: &Theme, jobs: &MdJobs, code: &str) {
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let col = |c: syntect::highlighting::Color| Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a);
    let mut h = std::hash::DefaultHasher::new();
    (tag, code, &th.name, font.size.to_bits()).hash(&mut h);
    let key = h.finish();
    let job = jobs
        .borrow_mut()
        .entry(key)
        .or_insert_with(|| {
            let syntax = ss.find_syntax_by_token(tag.split([' ', ',', '{']).next().unwrap_or(tag)).unwrap_or_else(|| ss.find_syntax_plain_text());
            let fg = th.settings.foreground.map_or(Color32::GRAY, col);
            let mut hl = syntect::easy::HighlightLines::new(syntax, th);
            let mut job = egui::text::LayoutJob::default();
            for line in syntect::util::LinesWithEndings::from(code.trim_end_matches('\n')) {
                match hl.highlight_line(line, ss) {
                    Ok(r) => r.into_iter().for_each(|(st, t)| job.append(t, 0.0, egui::TextFormat::simple(font.clone(), col(st.foreground)))),
                    Err(_) => job.append(line, 0.0, egui::TextFormat::simple(font.clone(), fg)),
                }
            }
            job
        })
        .clone();
    let bg = th.settings.background.map_or(Color32::from_gray(30), col);
    egui::Frame::NONE.fill(bg).corner_radius(6).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ScrollArea::horizontal().id_salt(("mdcode", key)).show(ui, |ui| ui.add(egui::Label::new(job).extend()));
    });
}

const REPO_URL: &str = "https://github.com/acotinier/notefast-plus-plus";
const AUTHOR: &str = "Alexis (acotinier)";

fn release_url() -> String {
    format!("{REPO_URL}/releases/tag/v{}", env!("CARGO_PKG_VERSION"))
}

/// Adresse web dans le navigateur par défaut.
fn open_url(url: &str) {
    if url.starts_with("https://") {
        let _ = std::process::Command::new("explorer").arg(url).spawn();
    }
}

/// Copiée depuis « À propos » pour signaler un problème : version, Windows, type d'installation.
fn debug_info() -> String {
    use std::os::windows::process::CommandExt;
    let reg = |v: &str| {
        std::process::Command::new("reg")
            .args(["query", r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "/v", v])
            .creation_flags(0x0800_0000)
            .output()
            .ok()
            .and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().last().map(String::from))
            .unwrap_or_default()
    };
    let installed = std::env::current_exe().ok().zip(std::env::var_os("LOCALAPPDATA")).is_some_and(|(e, l)| e.starts_with(PathBuf::from(l).join("Programs")));
    format!(
        "Notefast++ {} (64-bit, {})\nWindows {} (build {})\nInterface: {}",
        env!("CARGO_PKG_VERSION"),
        if installed { "installed" } else if portable_dir().is_some() { "portable mode" } else { "standalone exe" },
        reg("DisplayVersion"),
        reg("CurrentBuild"),
        if i18n::en() { "English" } else { "Français" },
    )
}

/// Le fichier des licences (assets/licenses.py), puis celles des syntaxes et thèmes de two-face.
fn licenses_text() -> Vec<String> {
    let mut s = include_str!("../assets/third-party.txt").to_string();
    let ack = two_face::acknowledgement::listing();
    for l in ack.for_syntaxes().iter().chain(ack.for_themes()) {
        s += &format!("\n{}\n\nSyntax and theme definitions bundled by two-face: {}\n\n{}\n", "=".repeat(78), l.rel_path.display(), l.text.trim());
    }
    s.lines().map(String::from).collect()
}

/// Clic sur une case `[ ]` / `[x]` en début de ligne (le clic y a posé le curseur) : la coche.
fn toggle_checkbox(d: &mut Document) {
    let b = &mut d.buf;
    if !b.sel.is_empty() || !b.extra.is_empty() {
        return;
    }
    let h = b.sel.head;
    let l = b.line_of(h);
    let ls = b.line_start(l);
    let Some((c, on)) = editor::checkbox_at(&b.line_text(l)) else { return };
    if (ls + c..=ls + c + 3).contains(&h) {
        b.replace(ls + c + 1, ls + c + 2, if on { " " } else { "x" }, Sel::caret(h));
    }
}

fn is_markdown(lang: &str) -> bool {
    lang.to_lowercase().starts_with("markdown")
}

/// Lien de l'aperçu Markdown : Ok(adresse web) pour le navigateur, Err(fichier) à ouvrir dans un
/// onglet (relatif au document, sans ancre). Rien d'autre : un lien ne lance pas de programme.
fn md_link(url: &str, base: Option<&Path>) -> Option<Result<String, PathBuf>> {
    let lower = url.to_lowercase();
    if ["http://", "https://", "mailto:"].iter().any(|s| lower.starts_with(s)) {
        return Some(Ok(url.to_string()));
    }
    if url.starts_with('#') || lower.contains(':') && !lower.starts_with("file:") {
        return None;
    }
    let rel = url.trim_start_matches("file:///").split(['#', '?']).next()?.replace("%20", " ");
    let p = base.map_or_else(|| PathBuf::from(&rel), |b| b.join(&rel));
    p.is_file().then_some(Err(p))
}

fn main() -> eframe::Result {
    // Appelé par l'installeur : intégration à l'Explorateur, puis on quitte sans fenêtre.
    match std::env::args().nth(1).as_deref() {
        Some("--register") => {
            // Langue choisie dans l'éditeur s'il a déjà servi, sinon celle de Windows.
            let cfg: Config = std::fs::read(config_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            i18n::set(&cfg.ui_lang);
            let what = std::env::args().nth(2).unwrap_or_default();
            if what.contains("menu") {
                shell::set_menu(true, t("Modifier avec Notefast++"));
            }
            if what.contains("openwith") {
                shell::set_open_with(true);
            }
            return Ok(());
        }
        // Version, puis on quitte sans fenêtre (installeurs, winget). Programme fenêtré : on
        // s'attache à la console qui l'a lancé pour y écrire.
        Some("--version" | "-v") => {
            unsafe {
                let _ = windows::Win32::System::Console::AttachConsole(windows::Win32::System::Console::ATTACH_PARENT_PROCESS);
            }
            println!("Notefast++ {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--unregister") => {
            shell::set_menu(false, "");
            shell::set_open_with(false);
            return Ok(());
        }
        _ => {}
    }
    // Un plantage laisse sa trace dans le journal, et un mot au prochain lancement.
    std::panic::set_hook(Box::new(|info| {
        log(&format!("PANIC {info}"));
        let _ = std::fs::write(data_dir().join("crashed"), "");
    }));
    update::on_start();
    let mut viewport = egui::ViewportBuilder::default()
        .with_icon(Arc::new(egui::IconData { rgba: include_bytes!("../assets/icon_64.rgba").to_vec(), width: 64, height: 64 }))
        .with_inner_size([1100.0, 750.0])
        .with_drag_and_drop(true)
        .with_title("Notefast++");
    // Fenêtre comme à la dernière fermeture, si elle tombe encore sur un écran branché.
    let cfg: Config = std::fs::read(config_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if let Some([x, y, w, h, _]) = cfg.window.filter(|&[x, y, w, h, ppp]| w >= 300.0 && h >= 200.0 && on_screen(x * ppp, y * ppp, w * ppp)) {
        viewport = viewport.with_position([x, y]).with_inner_size([w, h]);
    }
    if cfg.maximized {
        viewport = viewport.with_maximized(true);
    }
    if cfg.on_top {
        viewport = viewport.with_always_on_top();
    }
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let start = single::start(&data_dir(), &args);
    if matches!(start, single::Start::Forwarded) {
        return Ok(());
    }
    // OpenGL d'abord. Sans pilote graphique (Windows Server, machine virtuelle, bureau à distance),
    // Windows n'offre qu'OpenGL 1.1, trop ancien : Direct3D 12 prend le relais.
    // NOTEFAST_SOFTWARE_GL=1 provoque ce cas, pour l'essayer sur un poste normal.
    let mut opts = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Glow, ..Default::default() };
    if std::env::var_os("NOTEFAST_SOFTWARE_GL").is_some() {
        opts.glow_options.hardware_acceleration = eframe::egui_glow::HardwareAcceleration::Off;
        // Et Direct3D sans la carte graphique, comme sur un serveur.
        if let eframe::egui_wgpu::WgpuSetup::CreateNew(c) = &mut opts.wgpu_options.wgpu_setup {
            c.native_adapter_selector = Some(Arc::new(|all, _| {
                let a = all.iter().find(|a| a.get_info().device_type == wgpu::DeviceType::Cpu).ok_or("pas de rendu logiciel")?;
                log(&format!("Rendu : {}", a.get_info().name));
                Ok(a.clone())
            }));
        }
    }
    // Pris par le premier moteur qui arrive à créer l'application.
    let init = std::cell::RefCell::new(Some((start, args)));
    let run = |opts| {
        eframe::run_native("Notefast++", opts, Box::new(|cc| {
            let (start, args) = init.borrow_mut().take().ok_or("application déjà créée")?;
            Ok(Box::new(App::new(cc, start, args)))
        }))
    };
    let Err(gl) = run(opts.clone()) else { return Ok(()) };
    log(&format!("OpenGL : {gl}"));
    if init.borrow().is_none() {
        return Err(gl); // l'application tournait déjà : ce n'est pas un problème de démarrage
    }
    opts.renderer = eframe::Renderer::Wgpu;
    let Err(dx) = run(opts) else { return Ok(()) };
    log(&format!("Direct3D 12 : {dx}"));
    i18n::set(&cfg.ui_lang);
    let msg = tf!(
        "Impossible d'ouvrir la fenêtre : ni OpenGL 2 ni Direct3D 12 ne fonctionnent sur ce poste.\n\nOpenGL : {gl}\nDirect3D 12 : {dx}",
        "Could not open the window: neither OpenGL 2 nor Direct3D 12 works on this computer.\n\nOpenGL: {gl}\nDirect3D 12: {dx}"
    );
    MessageDialog::new().set_title("Notefast++").set_description(msg).set_level(MessageLevel::Error).show();
    Err(dx)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// egui ignore Maj/Alt en trop : un raccourci doit précéder ses variantes moins spécifiques.
    #[test]
    #[ignore = "lance Edge ou Chrome"]
    fn pdf_through_the_browser() {
        let Some(exe) = chromium() else { return };
        let dir = std::env::temp_dir();
        let (page, out) = (dir.join("nf_test.html"), dir.join("nf_test.pdf"));
        let ss = two_face::syntax::extra_newlines();
        let th = &syntect::highlighting::ThemeSet::load_defaults().themes["InspiredGitHub"];
        std::fs::write(&page, export::html(include_str!("tree.rs"), "tree.rs", &ss, "Rust", th, false)).unwrap();
        print_pdf(&exe, &page, &out).unwrap();
        assert!(std::fs::read(&out).unwrap().starts_with(b"%PDF"));
    }

    #[test]
    fn settings_export_import() {
        let mut a = Config { font_size: 18.0, theme: "GitHub".into(), recent: vec![PathBuf::from("a.txt")], ..Default::default() };
        a.keys.insert("Save".into(), "Ctrl+Shift+S".into());
        let json = settings_json(&a);
        assert!(json.contains("font_size") && json.contains("Ctrl+Shift+S"));
        assert!(!json.contains("recent") && !json.contains("\"docs\""), "{json}");
        // Sur un autre poste : les réglages arrivent, la session reste celle du poste.
        let b = Config { recent: vec![PathBuf::from("b.txt")], split: 0.3, ..Default::default() };
        let c = merge_settings(&b, &json).unwrap();
        assert_eq!((c.font_size, c.theme.as_str(), c.keys["Save"].as_str()), (18.0, "GitHub", "Ctrl+Shift+S"));
        assert_eq!((c.recent, c.split), (vec![PathBuf::from("b.txt")], 0.3));
        // Un fichier partiel ne touche qu'à ce qu'il contient ; un autre JSON est refusé.
        assert_eq!(merge_settings(&b, r#"{"wrap": true}"#).unwrap().font_size, 14.0);
        assert!(merge_settings(&b, r#"{"name": "x"}"#).is_err());
        assert!(merge_settings(&b, "pas du json").is_err());
    }

    #[test]
    fn about_and_licenses() {
        let lic = licenses_text();
        assert!(lic.len() > 1000);
        for c in ["egui ", "syntect ", "ropey ", "Oniguruma", "UBUNTU FONT LICENCE", "two-face"] {
            assert!(lic.iter().any(|l| l.contains(c)), "{c}");
        }
        // Le fichier suit Cargo.lock : la version d'egui qui y figure est celle compilée.
        let lock = include_str!("../Cargo.lock");
        let egui = lock.split("name = \"egui\"\nversion = \"").nth(1).unwrap().split('"').next().unwrap();
        assert!(lic.iter().any(|l| l.starts_with(&format!("egui {egui} - "))), "assets/third-party.txt : relancer assets/licenses.py");
        assert!(debug_info().starts_with(&format!("Notefast++ {}", env!("CARGO_PKG_VERSION"))));
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        app.run(&ctx, Cmd::About);
        app.run(&ctx, Cmd::Licenses);
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))), ..Default::default() };
        let _ = ctx.run_ui(input, |ui| app.frame(ui));
        assert!(app.about && app.licenses.is_some());
    }

    #[test]
    fn history_compare_and_restore() {
        let root = std::env::temp_dir().join(format!("notefast_histui_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let f = root.join("notes.txt");
        std::fs::write(&f, "un\ndeux\n").unwrap();
        history::snapshot(&root, &f, "2026-12-10 10h00m00s").unwrap();
        std::fs::write(&f, "un\nDEUX\ntrois\n").unwrap();
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![f.clone()]);
        let snap = history::list(&root, &f)[0].0.clone();
        app.history_act(&f, &snap, 1);
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))), ..Default::default() };
        let _ = ctx.run_ui(input, |ui| app.frame(ui));
        assert_eq!(app.doc().path.as_deref(), Some(f.as_path()), "le fichier reste actif, la version à côté");
        let other = app.docs.iter().find(|d| Some(d.uid) == app.other).unwrap();
        assert_eq!(other.title(), "notes (2026-12-10 10h00m00s).txt");
        assert!(app.compare.is_some() && !app.doc().view.diff.is_empty());
        assert!(!app.cfg.recent.contains(&snap));
        app.history_act(&f, &snap, 2);
        assert_eq!(app.doc().buf.text(), "un\ndeux\n");
        app.run(&ctx, Cmd::Undo);
        assert_eq!(app.doc().buf.text(), "un\nDEUX\ntrois\n");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn table_view_sorts_and_edits_cells() {
        let dir = std::env::temp_dir().join(format!("notefast_table_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("prix.csv");
        std::fs::write(&f, "nom;prix\npomme;2,5\n\"poire; bio\";10\nkiwi;9\n").unwrap();
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![f.clone()]);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| app.frame(ui));
        };
        frame(&mut app, vec![egui::Event::Key { key: Key::T, physical_key: None, pressed: true, repeat: false, modifiers: CTRL_ALT }]);
        frame(&mut app, vec![]);
        let uid = app.doc().uid;
        let tv = &app.table[&uid];
        assert_eq!((tv.sep, tv.rows.len(), tv.rows[2][0].text.as_str()), (';', 4, "poire; bio"));
        let tv = app.table.get_mut(&uid).unwrap();
        tv.sort = Some((1, false));
        tv.resort();
        assert_eq!(tv.order, [2, 3, 1], "10, 9, 2,5 : tri numérique décroissant");
        // Modifier une cellule : le texte du fichier change, entre guillemets s'il le faut.
        tv.edit = Some((3, 0, String::new(), true));
        frame(&mut app, vec![]);
        frame(&mut app, vec![egui::Event::Text("kiwi; gold".into())]);
        frame(&mut app, vec![egui::Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        frame(&mut app, vec![]);
        assert_eq!(app.doc().buf.text(), "nom;prix\npomme;2,5\n\"poire; bio\";10\n\"kiwi; gold\";9\n");
        assert_eq!(app.table[&uid].rows[3][0].text, "kiwi; gold", "découpage refait");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quick_note_opens_at_the_end_and_saves_itself() {
        let p = quick_note_path();
        std::fs::create_dir_all(data_dir()).unwrap();
        std::fs::write(&p, "idée 1\n").unwrap();
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        let frame = |app: &mut App, focused: bool| {
            let mut input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))), ..Default::default() };
            input.viewports.insert(egui::ViewportId::ROOT, egui::ViewportInfo { focused: Some(focused), ..Default::default() });
            let _ = ctx.run_ui(input, |ui| app.frame(ui));
        };
        frame(&mut app, true);
        app.run(&ctx, Cmd::QuickNote);
        assert_eq!(app.doc().path.as_deref(), Some(p.as_path()));
        assert_eq!(app.doc().buf.sel.head, "idée 1\n".chars().count(), "curseur à la fin");
        assert!(!app.cfg.recent.contains(&p));
        app.doc_mut().buf.insert("idée 2");
        frame(&mut app, true);
        frame(&mut app, false); // la fenêtre perd le focus : enregistrée, même sans l'option
        assert!(!app.cfg.auto_save);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "idée 1\nidée 2");
        // Raccourci global alors qu'on est déjà dessus : enregistrer et réduire.
        app.doc_mut().buf.insert("!");
        frame(&mut app, true);
        app.quick_note(&ctx, true);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "idée 1\nidée 2!");
        let _ = std::fs::remove_dir_all(data_dir());
    }

    /// `cargo test --release perf_app -- --ignored --nocapture` : l'application entière
    /// (panneaux, barre d'état, recherche) sur un fichier d'environ 100 Mo.
    #[test]
    #[ignore]
    fn perf_app() {
        use std::time::Instant;
        let ms = |t: Instant| format!("{:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
        let path = std::env::temp_dir().join(format!("notefast_perf_{}.rs", std::process::id()));
        let text: String = (0..1_500_000).map(|i| format!("    let v{i} = compute(\"item {i}\", {}); // ligne {i} 12,5 + 3\n", i * 7 % 99991)).collect();
        std::fs::write(&path, &text).unwrap();
        println!("fichier : {} Mo, {} lignes", text.len() >> 20, 1_500_000);
        drop(text);
        let ctx = egui::Context::default();
        let t = Instant::now();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        println!("App::with_ctx (démarrage) : {}", ms(t));
        let frame = |app: &mut App| {
            let t = Instant::now();
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))), ..Default::default() };
            let out = ctx.run_ui(input, |ui| app.frame(ui));
            let ui_t = t.elapsed();
            let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
            (ui_t, t.elapsed())
        };
        let show = |what: &str, (u, all): (std::time::Duration, std::time::Duration)| {
            println!("{what} : interface {:.1} ms, + maillage {:.1} ms", u.as_secs_f64() * 1000.0, all.as_secs_f64() * 1000.0)
        };
        show("1re image (vide)", frame(&mut app));
        let t = Instant::now();
        app.open_path(&path);
        println!("ouverture : {}", ms(t));
        show("1re image du fichier", frame(&mut app));
        let mut worst = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        for _ in 0..20 {
            worst = worst.max(frame(&mut app));
        }
        show("image au repos (pire de 20)", worst);
        // Sélection de ~150 000 caractères : somme des nombres dans la barre d'état.
        let a = app.doc().buf.line_start(1000);
        app.doc_mut().buf.sel = Sel { anchor: a, head: a + 150_000 };
        frame(&mut app);
        let mut worst = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        for _ in 0..10 {
            worst = worst.max(frame(&mut app));
        }
        show("image avec 150 000 caractères sélectionnés (pire de 10)", worst);
        app.doc_mut().buf.sel = Sel::caret(app.doc().buf.line_start(1_400_000));
        app.doc_mut().view.scroll_to_caret = true;
        show("saut vers la fin", frame(&mut app));
        let mut worst = std::time::Duration::ZERO;
        for c in "abcde".chars() {
            let t = Instant::now();
            app.doc_mut().buf.insert(&c.to_string());
            frame(&mut app);
            worst = worst.max(t.elapsed());
        }
        println!("frappe + image (pire de 5) : {:.1} ms", worst.as_secs_f64() * 1000.0);
        app.find.what = "item 3".into();
        let t = Instant::now();
        app.find_act(&ctx, FindAct::Prev);
        println!("recherche vers le haut depuis la fin : {}", ms(t));
        let t = Instant::now();
        app.find_act(&ctx, FindAct::Next);
        println!("recherche vers le bas : {}", ms(t));
        let t = Instant::now();
        app.find_act(&ctx, FindAct::Count);
        println!("compter les occurrences : {}  ({})", ms(t), app.status);
        let t = Instant::now();
        app.find_act(&ctx, FindAct::ListAll);
        println!("tout lister : {}", ms(t));
        show("image avec les résultats", frame(&mut app));
        let mut worst = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        for _ in 0..10 {
            worst = worst.max(frame(&mut app));
        }
        show("image avec les résultats (pire de 10)", worst);
        app.results.open = false;
        app.doc_mut().buf.sel = Sel::caret(app.doc().buf.line_start(1_400_000));
        for spell in [true, false] {
            app.cfg.spell_code = spell;
            frame(&mut app);
            let mut worst = std::time::Duration::ZERO;
            for c in "abcde".chars() {
                let t = Instant::now();
                app.doc_mut().buf.type_text(&c.to_string(), false);
                frame(&mut app);
                worst = worst.max(t.elapsed());
            }
            println!("frappe + image, orthographe du code {spell} (pire de 5) : {:.1} ms", worst.as_secs_f64() * 1000.0);
        }
        let t = Instant::now();
        app.run(&ctx, Cmd::SelectAll);
        frame(&mut app);
        println!("tout sélectionner + image : {}", ms(t));
        let t = Instant::now();
        let ok = app.save(app.active, false);
        println!("enregistrement : {} ({ok})", ms(t));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn checkboxes_tables_tasks_and_qr() {
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        app.doc_mut().lang = "Markdown".into();
        // Case : un clic dans `[ ]` la coche, un autre la décoche ; ailleurs, rien.
        app.doc_mut().buf.set_text("  - [ ] pain\n- [x] lait", Sel::caret(5));
        toggle_checkbox(app.doc_mut());
        assert_eq!(app.doc().buf.text(), "  - [x] pain\n- [x] lait");
        toggle_checkbox(app.doc_mut());
        assert_eq!(app.doc().buf.text(), "  - [ ] pain\n- [x] lait");
        app.doc_mut().buf.sel = Sel::caret(10);
        toggle_checkbox(app.doc_mut());
        assert_eq!(app.doc().buf.text(), "  - [ ] pain\n- [x] lait");
        // Tâches : les cases non cochées seulement.
        app.run(&ctx, Cmd::Tasks);
        assert_eq!(app.results.hits, 1);
        // Tableau : Tab aligne et sélectionne la cellule suivante ; après la dernière, une ligne neuve.
        app.doc_mut().buf.set_text("x\n|a|bb|\n|-|-|\n|ccc|d|\ny", Sel::caret(3));
        assert!(app.md_table(0, Some(true)));
        let d = app.doc();
        assert_eq!(d.buf.text(), "x\n| a   | bb  |\n| --- | --- |\n| ccc | d   |\ny");
        assert_eq!(d.buf.slice(d.buf.sel.anchor, d.buf.sel.head), "bb");
        assert!(app.md_table(0, Some(true)));
        assert_eq!(app.doc().buf.slice(app.doc().buf.sel.anchor, app.doc().buf.sel.head), "ccc", "saute la ligne de tirets");
        let end = app.doc().buf.text().find("d ").unwrap();
        app.doc_mut().buf.sel = Sel::caret(end);
        assert!(app.md_table(0, Some(true)));
        assert_eq!(app.doc().buf.text(), "x\n| a   | bb  |\n| --- | --- |\n| ccc | d   |\n|     |     |\ny");
        assert!(app.md_table(0, Some(false)));
        assert_eq!(app.doc().buf.slice(app.doc().buf.sel.anchor, app.doc().buf.sel.head), "d");
        app.doc_mut().buf.sel = Sel::caret(0);
        assert!(!app.md_table(0, None));
        // QR code de la sélection, et texte trop long.
        app.doc_mut().buf.set_text("https://example.com", Sel::caret(0));
        app.run(&ctx, Cmd::QrCode);
        assert!(app.qr.as_ref().is_some_and(|q| q.as_ref().is_ok_and(|(n, d)| *n >= 21 && d.len() == n * n)));
        app.doc_mut().buf.set_text(&"x".repeat(5000), Sel::caret(0));
        app.run(&ctx, Cmd::QrCode);
        assert!(app.qr.as_ref().is_some_and(|q| q.is_err()));
    }

    #[test]
    fn encrypt_follow_clips_and_zen() {
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        let frame = |app: &mut App| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| app.frame(ui));
        };
        let dir = std::env::temp_dir().join(format!("notefast_crypt_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Chiffrement : le fichier sur disque ne contient pas le texte ; l'ouvrir demande le mot de passe.
        let p = dir.join("secret.txt");
        app.doc_mut().buf.set_text("code 1234", Sel::caret(0));
        app.doc_mut().path = Some(p.clone());
        app.run(&ctx, Cmd::Encrypt);
        let pw = app.pw.as_mut().unwrap();
        (pw.a, pw.b) = ("mdp".into(), "mdp".into());
        let uid = app.doc().uid;
        app.docs[0].password = Some("mdp".into());
        assert!(app.save(0, false));
        let raw = std::fs::read(&p).unwrap();
        assert!(crypt::is_encrypted(&raw) && !raw.windows(4).any(|w| w == b"1234"));
        assert_eq!(Document::load_with(9, &p, Some("mdp")).unwrap().buf.text(), "code 1234");
        assert!(Document::load_with(9, &p, Some("non")).is_err());
        app.pw = None;
        app.docs.retain(|d| d.uid != uid);
        app.open_path(&p);
        assert!(app.pw.as_ref().is_some_and(|w| w.open.is_some()), "mot de passe demandé");
        // Journal suivi : erreurs et avertissements colorés, même les lignes ajoutées ensuite.
        let log = dir.join("app.log");
        std::fs::write(&log, "info ok\nERROR boom\nwarn: lent\n").unwrap();
        app.pw = None;
        app.open_path(&log);
        app.run(&ctx, Cmd::Follow);
        frame(&mut app);
        let f = &app.follow[&app.doc().uid];
        assert_eq!((f.errors, f.warns), (1, 1));
        app.doc_mut().buf.insert("Fatal: fin\n");
        frame(&mut app);
        assert_eq!(app.follow[&app.doc().uid].errors, 2);
        app.run(&ctx, Cmd::Follow);
        assert!(app.follow.is_empty() && app.doc().view.diff.is_empty());
        // Presse-papiers : ce qui est copié est gardé, le plus récent d'abord, sans doublon.
        for s in ["un", "deux", "un"] {
            ctx.copy_text(s.into());
            app.remember_clips(&ctx);
        }
        assert_eq!(app.clips, ["un", "deux"]);
        // Mode écriture : s'affiche sans planter, Échap en sort.
        app.run(&ctx, Cmd::Zen);
        frame(&mut app);
        assert!(app.zen);
        app.run(&ctx, Cmd::Escape);
        assert!(!app.zen);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f9_appends_the_result() {
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        app.doc_mut().buf.set_text("Total : 12*3", Sel::caret(12));
        app.run(&ctx, Cmd::Calc);
        assert_eq!(app.doc().buf.text(), "Total : 12*3 = 36");
        app.doc_mut().buf.set_text("2,5 × 4 =\nx", Sel { anchor: 0, head: 9 });
        app.run(&ctx, Cmd::Calc);
        assert_eq!(app.doc().buf.text(), "2,5 × 4 = 10\nx");
        app.doc_mut().buf.set_text("bonjour", Sel::caret(7));
        app.run(&ctx, Cmd::Calc);
        assert_eq!(app.doc().buf.text(), "bonjour");
    }

    #[test]
    fn auto_theme_follows_windows() {
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        app.set_theme("Nord");
        app.cfg.auto_theme = true;
        app.set_theme("GitHub"); // clair : rangé à part, le sombre reste
        assert_eq!((app.cfg.theme.as_str(), app.cfg.theme_light.as_str()), ("Nord", "GitHub"));
        for (sys, want, dark) in [(egui::Theme::Light, "GitHub", false), (egui::Theme::Dark, "Nord", true)] {
            let input = egui::RawInput { system_theme: Some(sys), screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| app.frame(ui));
            assert_eq!(app.theme_name(&ctx), want);
            assert_eq!(theme::is_dark(app.pal().bg), dark);
            assert_eq!(ctx.global_style().visuals.dark_mode, dark, "egui suit le thème choisi, pas Windows");
        }
    }

    #[test]
    fn hex_editing() {
        let mut h = HexEdit::default();
        // « 4 », « 1 » : l'octet 0 devient 0x41, le curseur passe au suivant.
        h.type_char('4', 0x00, 10);
        assert_eq!((h.cur, h.low, h.byte(0, 0)), (0, true, 0x40));
        h.type_char('1', 0x00, 10);
        assert_eq!((h.cur, h.byte(0, 0)), (1, 0x41));
        h.type_char('z', 0x00, 10);
        assert_eq!(h.patches.len(), 2);
        h.ascii = true;
        h.type_char('B', 0x00, 10);
        assert_eq!((h.cur, h.byte(1, 0)), (2, b'B'));
        let mut chunk = [0u8; 4];
        assert_eq!(h.overlay(0, &mut chunk), HashSet::from([0, 1]));
        assert_eq!(chunk, [0x41, b'B', 0, 0]);
        h.undo();
        assert_eq!((h.cur, h.byte(1, 7)), (1, 7));
        h.move_to(99, 10);
        assert_eq!(h.cur, 9);
    }

    /// Ctrl+S dans la vue hexadécimale écrit les octets à leur place, sans toucher au reste.
    #[test]
    fn hex_typing_and_ctrl_s() {
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        let p = std::env::temp_dir().join(format!("nf_hexk_{}.bin", std::process::id()));
        std::fs::write(&p, b"abc").unwrap();
        app.open_path(&p);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))), events, ..Default::default() };
            let _ = ctx.run_ui(input, |ui| app.frame(ui));
        };
        frame(&mut app, vec![]);
        app.run(&ctx, Cmd::HexView);
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        frame(&mut app, vec![egui::Event::Text("4F".into())]);
        let key = |key, command| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: if command { Modifiers::COMMAND } else { Modifiers::NONE } };
        frame(&mut app, vec![key(Key::Tab, false), egui::Event::Text("Z".into())]);
        frame(&mut app, vec![key(Key::S, true)]);
        assert_eq!(std::fs::read(&p).unwrap(), b"OZc");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn hex_save_writes_in_place() {
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        let p = std::env::temp_dir().join(format!("nf_hex_{}.bin", std::process::id()));
        std::fs::write(&p, b"Hello, world").unwrap();
        app.open_path(&p);
        let uid = app.doc().uid;
        app.hex.insert(uid);
        app.hex_edit.entry(uid).or_default().patches = vec![(0, b'J'), (7, b'W')];
        assert!(app.hex_save(app.active));
        assert_eq!(std::fs::read(&p).unwrap(), b"Jello, World");
        assert_eq!(app.doc().buf.text(), "Jello, World");
        assert!(app.hex_edit[&uid].patches.is_empty());
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn markdown_fence_tags() {
        let md = "# T\n```rust\nfn a() {}\n```\n  ~~~py title=x\nprint()\n~~~\n```\nplain\n```\n";
        assert_eq!(fence_tags(md), ["py", "py title=x", "rust"]);
    }

    #[test]
    fn html_in_markdown() {
        assert_eq!(strip_tags("<p align=\"center\">\nA fast<br>editor &amp; more\n</p>"), "A fast\neditor & more");
        assert_eq!(strip_tags("<p><img src=\"a.png\" alt=\"x\"></p>"), "");
    }

    #[test]
    fn markdown_links() {
        let dir = std::env::temp_dir().join(format!("nf_md_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("b.md"), "x").unwrap();
        assert_eq!(md_link("https://a.b/c", Some(&dir)), Some(Ok("https://a.b/c".into())));
        assert_eq!(md_link("b.md#part", Some(&dir)), Some(Err(dir.join("b.md"))));
        assert_eq!(md_link("missing.md", Some(&dir)), None);
        assert_eq!(md_link("C:/Windows/System32/calc.exe", Some(&dir)), None);
        assert_eq!(md_link("#anchor", Some(&dir)), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shortcuts_most_specific_first() {
        let map: Vec<_> = SHORTCUTS.to_vec();
        for (i, &(m1, k1, c1)) in map.iter().enumerate() {
            for &(m2, k2, c2) in &map[i + 1..] {
                let more_specific = k1 == k2 && m1 != m2 && m2.command == m1.command && (!m1.shift || m2.shift) && (!m1.alt || m2.alt);
                assert!(!more_specific, "{c2:?} ({m2:?}) doit précéder {c1:?} ({m1:?})");
            }
        }
    }

    #[test]
    fn custom_shortcuts() {
        assert_eq!(parse_shortcut("Ctrl+Shift+F7"), Some((CTRL_SHIFT, Key::F7)));
        assert_eq!(parse_shortcut("Ctrl++"), Some((CTRL, Key::Plus)));
        assert_eq!(parse_shortcut(&key_string(CTRL_ALT, Key::Backslash)), Some((CTRL_ALT, Key::Backslash)));
        assert_eq!(parse_shortcut("Hyper+X"), None);
        // Ctrl+D passe de Dupliquer à Comparer ; Dupliquer n'a plus de raccourci ; Ctrl+F2 retiré.
        let custom = [("Compare", "Ctrl+D"), ("ToggleMark", "")].map(|(a, b)| (a.to_string(), b.to_string())).into();
        let map = build_keymap(&custom);
        let of = |c: Cmd| map.iter().filter(|s| s.2 == c).map(|s| (s.0, s.1)).collect::<Vec<_>>();
        assert_eq!(of(Cmd::Compare), [(CTRL, Key::D)]);
        assert!(of(Cmd::Duplicate).is_empty() && of(Cmd::ToggleMark).is_empty());
        assert_eq!(of(Cmd::SelectNext), [(CTRL_SHIFT, Key::D)]);
        // Ctrl+Maj+D reste avant Ctrl+D (sinon Ctrl+D l'avalerait).
        let pos = |m, k| map.iter().position(|s| (s.0, s.1) == (m, k)).unwrap();
        assert!(pos(CTRL_SHIFT, Key::D) < pos(CTRL, Key::D));
    }

    /// Macro enregistrée au clavier puis rejouée jusqu'à la fin du fichier : ajoute « ; » à
    /// chaque ligne (Fin, « ; », flèche bas), et Ctrl+D (commande) est rejoué aussi.
    #[test]
    fn macro_record_and_play_to_end() {
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| app.frame(ui));
        };
        let key = |k: Key, m: Modifiers| vec![
            egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m },
            egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: m },
        ];
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        frame(&mut app, vec![egui::Event::Text("a".into())]);
        frame(&mut app, key(Key::Enter, Modifiers::NONE));
        frame(&mut app, vec![egui::Event::Text("b".into())]);
        frame(&mut app, key(Key::Enter, Modifiers::NONE));
        frame(&mut app, vec![egui::Event::Text("c".into())]);
        frame(&mut app, key(Key::Home, CTRL));
        assert_eq!(app.doc().buf.text(), "a\nb\nc");

        frame(&mut app, key(Key::R, CTRL_SHIFT)); // début d'enregistrement
        frame(&mut app, key(Key::End, Modifiers::NONE));
        frame(&mut app, vec![egui::Event::Text(";".into())]);
        frame(&mut app, key(Key::ArrowDown, Modifiers::NONE));
        frame(&mut app, key(Key::R, CTRL_SHIFT)); // fin
        assert!(app.recording.is_none());
        assert_eq!(app.macro_steps.len(), 3);
        assert_eq!(app.doc().buf.text(), "a;\nb\nc");

        frame(&mut app, key(Key::R, CTRL)); // une fois
        assert_eq!(app.doc().buf.text(), "a;\nb;\nc");
        app.run(&ctx, Cmd::MacroPlayToEnd);
        assert_eq!(app.doc().buf.text(), "a;\nb;\nc;");
        app.doc_mut().buf.undo(); // toute la lecture d'un coup
        assert_eq!(app.doc().buf.text(), "a;\nb;\nc");
        app.doc_mut().buf.redo();
        assert_eq!(app.doc().buf.text(), "a;\nb;\nc;");

        // Une commande d'édition enregistrée (Ctrl+D) est rejouée.
        frame(&mut app, key(Key::R, CTRL_SHIFT));
        frame(&mut app, key(Key::D, CTRL));
        frame(&mut app, key(Key::R, CTRL_SHIFT));
        frame(&mut app, key(Key::R, CTRL));
        assert_eq!(app.doc().buf.text(), "a;\nb;\nc;\nc;\nc;");
    }

    /// Copier puis coller dans une macro : la lecture colle ce qu'elle vient de copier.
    #[test]
    fn macro_paste_uses_text_copied_during_playback() {
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| app.frame(ui));
        };
        let key = |k: Key, m: Modifiers| vec![
            egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m },
            egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: m },
        ];
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        app.doc_mut().buf.insert("aa\nbb\ncc");
        app.doc_mut().buf.sel = Sel::caret(0);
        frame(&mut app, vec![]);
        frame(&mut app, key(Key::R, CTRL_SHIFT));
        frame(&mut app, key(Key::End, Modifiers::SHIFT));
        frame(&mut app, vec![egui::Event::Copy]);
        frame(&mut app, key(Key::End, Modifiers::NONE));
        frame(&mut app, vec![egui::Event::Paste("aa".into())]); // ce que Windows colle à l'enregistrement
        frame(&mut app, key(Key::ArrowDown, Modifiers::NONE));
        frame(&mut app, key(Key::Home, Modifiers::NONE));
        frame(&mut app, key(Key::R, CTRL_SHIFT));
        assert_eq!(app.doc().buf.text(), "aaaa\nbb\ncc");
        frame(&mut app, key(Key::R, CTRL));
        assert_eq!(app.doc().buf.text(), "aaaa\nbbbb\ncc");
    }

    #[test]
    fn tab_menu_close_others_and_right() {
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        while app.docs.len() < 5 {
            app.new_doc();
        }
        let uids: Vec<u64> = app.docs.iter().map(|d| d.uid).collect();
        app.tab_action(&ctx, 2, TabAct::CloseRight);
        assert_eq!(app.docs.iter().map(|d| d.uid).collect::<Vec<_>>(), uids[..3]);
        app.tab_action(&ctx, 1, TabAct::CloseOthers);
        assert_eq!(app.docs.iter().map(|d| d.uid).collect::<Vec<_>>(), [uids[1]]);
        assert_eq!(app.active, 0);
        app.tab_action(&ctx, 0, TabAct::OtherView); // un seul onglet : un nouveau est créé
        assert_eq!(app.docs.len(), 2);
        assert_eq!(app.other, Some(uids[1]));
    }

    /// Glisser le premier onglet tout à droite : il passe en dernier et reste l'onglet actif.
    #[test]
    fn drag_tab_to_reorder() {
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        while app.docs.len() < 3 {
            app.new_doc();
        }
        app.active = 0;
        let uids: Vec<u64> = app.docs.iter().map(|d| d.uid).collect();
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| app.frame(ui));
        };
        frame(&mut app, vec![]);
        let c = app.tab_rect.unwrap().center();
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(&mut app, vec![egui::Event::PointerMoved(c), button(c, true)]);
        for x in [c.x + 20.0, c.x + 150.0, c.x + 300.0, c.x + 400.0] {
            frame(&mut app, vec![egui::Event::PointerMoved(pos2(x, c.y))]);
        }
        frame(&mut app, vec![button(pos2(c.x + 400.0, c.y), false)]);
        assert_eq!(app.docs.iter().map(|d| d.uid).collect::<Vec<_>>(), [uids[1], uids[2], uids[0]]);
        assert_eq!(app.doc().uid, uids[0]);
    }

    /// Comparaison : l'onglet précédent à gauche, couleurs sur les lignes qui diffèrent, F7 pour
    /// aller d'un bloc à l'autre, recalcul après une modification, Ctrl+Alt+C pour finir.
    #[test]
    fn compare_tabs() {
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| app.frame(ui));
        };
        let key = |k: Key, m: Modifiers| vec![
            egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m },
            egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: m },
        ];
        frame(&mut app, vec![]);
        app.doc_mut().buf.set_text("a\nb\nc\nd\ne\nf", Sel::default());
        app.new_doc();
        app.doc_mut().buf.set_text("a\nB\nc\nd\nf\ng", Sel::default());
        let (old, new) = (app.docs[0].uid, app.docs[1].uid);
        frame(&mut app, key(Key::C, CTRL_ALT));
        frame(&mut app, vec![]);
        assert_eq!((app.other, app.doc().uid), (Some(old), new));
        let lines = |app: &App, i: usize| app.docs[i].view.diff.iter().map(|d| (d.0, d.1)).collect::<Vec<_>>();
        assert_eq!(lines(&app, 0), [(1, 2), (4, 5), (6, 6)]);
        assert_eq!(lines(&app, 1), [(1, 2), (4, 4), (5, 6)]);
        frame(&mut app, key(Key::F7, Modifiers::NONE));
        frame(&mut app, key(Key::F7, Modifiers::NONE));
        let line = |app: &App, i: usize| app.docs[i].buf.line_of(app.docs[i].buf.sel.head);
        assert_eq!((line(&app, 0), line(&app, 1)), (4, 4));
        frame(&mut app, key(Key::F7, Modifiers::SHIFT));
        assert_eq!((line(&app, 0), line(&app, 1)), (1, 1));
        // Défilement synchronisé : 3 lignes ajoutées en tête à droite, la gauche suit décalée.
        let long: String = (0..300).map(|i| format!("l{i}\n")).collect();
        app.docs[0].buf.set_text(&long, Sel::default());
        app.doc_mut().buf.set_text(&format!("x\ny\nz\n{long}"), Sel::default());
        app.compare.as_mut().unwrap().at = f64::MIN;
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        app.docs[1].view.set_top_line(103);
        frame(&mut app, vec![]);
        assert_eq!(app.docs[0].view.top_line(), 100);
        app.docs[0].view.set_top_line(50);
        frame(&mut app, vec![]);
        assert_eq!(app.docs[1].view.top_line(), 53);
        // Le document de droite devient identique : plus aucune différence.
        app.doc_mut().buf.set_text(&long, Sel::default());
        app.compare.as_mut().unwrap().at = f64::MIN;
        frame(&mut app, vec![]);
        assert!(lines(&app, 0).is_empty() && lines(&app, 1).is_empty());
        frame(&mut app, key(Key::C, CTRL_ALT));
        assert!(app.compare.is_none());
    }

    /// Orthographe : fautes soulignées en texte brut, rien dans du code, rien si désactivée.
    #[test]
    fn spelling_underlines_prose_only() {
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        let frame = |app: &mut App| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| app.frame(ui));
        };
        app.cfg.spell = "en-US".into();
        let d = app.doc_mut();
        d.lang = "Plain Text".into();
        d.buf.set_text("Helo world\nfine line\nan errror", Sel::default());
        frame(&mut app);
        assert_eq!(app.doc().view.spell, [(0, 4), (24, 30)]);
        // Frappe : pas de nouvelle vérification tout de suite, les fautes suivantes se décalent.
        app.doc_mut().buf.sel = Sel::caret(11);
        app.doc_mut().buf.type_text("x", false);
        frame(&mut app);
        assert_eq!(app.doc().view.spell, [(0, 4), (25, 31)]);
        assert!(app.spell_wait.is_some());
        std::thread::sleep(std::time::Duration::from_millis(320));
        frame(&mut app);
        assert_eq!(app.doc().view.spell, [(0, 4), (11, 16), (25, 31)], "« xfine » vérifié après la pause");
        app.cfg.spell_code = false;
        app.doc_mut().lang = "Rust".into();
        frame(&mut app);
        assert!(app.doc().view.spell.is_empty());
        // Dans du code : le commentaire et la chaîne, pas les identifiants.
        app.cfg.spell_code = true;
        app.doc_mut().buf.set_text("// a commnet about fooBar\nlet wrnog = \"a strng\";", Sel::default());
        frame(&mut app);
        frame(&mut app);
        assert_eq!(app.doc().view.spell, [(5, 12), (41, 46)]);
        app.doc_mut().lang = "Plain Text".into();
        app.cfg.spell = "off".into();
        frame(&mut app);
        assert!(app.doc().view.spell.is_empty());
    }

    /// Ctrl+Espace : liste des mots du document, flèche bas, Entrée ; puis un mot unique est
    /// inséré directement, et la frappe filtre la liste.
    #[test]
    fn word_completion() {
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| app.frame(ui));
        };
        let key = |k: Key, m: Modifiers| vec![
            egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m },
            egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: m },
        ];
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        frame(&mut app, vec![egui::Event::Text("foobar food fo".into())]);
        frame(&mut app, key(Key::Space, CTRL));
        frame(&mut app, vec![]);
        assert_eq!(app.complete.as_ref().unwrap().shown, ["foobar", "food"]);
        frame(&mut app, key(Key::ArrowDown, Modifiers::NONE));
        frame(&mut app, key(Key::Enter, Modifiers::NONE));
        assert_eq!(app.doc().buf.text(), "foobar food food");
        assert!(app.complete.is_none());
        frame(&mut app, vec![egui::Event::Text(" foo".into())]);
        frame(&mut app, key(Key::Space, CTRL));
        frame(&mut app, vec![egui::Event::Text("b".into())]);
        frame(&mut app, vec![]);
        assert_eq!(app.complete.as_ref().unwrap().shown, ["foobar"]);
        frame(&mut app, key(Key::Tab, Modifiers::NONE));
        assert_eq!(app.doc().buf.text(), "foobar food food foobar");
        frame(&mut app, vec![egui::Event::Text(" foob".into())]);
        frame(&mut app, key(Key::Space, CTRL)); // un seul candidat : inséré tout de suite
        assert_eq!(app.doc().buf.text(), "foobar food food foobar foobar");
    }

    /// Liste des fonctions : Ctrl+Maj+O, filtre tapé, Entrée saute au premier symbole retenu.
    #[test]
    fn symbol_list_filter_and_jump() {
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| app.frame(ui));
        };
        let key = |k: Key, m: Modifiers| vec![
            egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m },
            egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: m },
        ];
        frame(&mut app, vec![]);
        let d = app.doc_mut();
        d.lang = "Rust".into();
        d.buf.set_text("fn alpha() {}\n\nstruct Beta;\nfn gamma() {}\n", Sel::default());
        frame(&mut app, key(Key::O, CTRL_SHIFT));
        frame(&mut app, vec![]);
        assert_eq!(app.syms.list.len(), 3);
        frame(&mut app, vec![egui::Event::Text("gam".into())]);
        frame(&mut app, key(Key::Enter, Modifiers::NONE));
        let b = &app.doc().buf;
        assert_eq!(b.line_of(b.sel.head), 3);
        assert_eq!(b.selected(), "gamma");
        assert!(app.syms.filter.is_empty());
    }

    /// Vue scindée dans l'application complète, sans fenêtre : clic dans le panneau de droite,
    /// frappe, puis F8 pour revenir à gauche.
    #[test]
    fn split_view_focus_follows_clicks() {
        let ctx = egui::Context::default();
        let mut app = App::with_ctx(&ctx, single::Start::Standalone, vec![]);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))), ..Default::default() };
            let _ = ctx.run_ui(input, |ui| app.frame(ui));
        };
        let text = |t: &str| vec![egui::Event::Text(t.into())];
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        frame(&mut app, text("gauche"));
        let left = app.doc().uid;
        app.run(&ctx, Cmd::Split);
        assert_eq!(app.docs.len(), 2);
        frame(&mut app, vec![]);
        let p = pos2(750.0, 350.0);
        let click = |pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(&mut app, vec![egui::Event::PointerMoved(p), click(true), click(false)]);
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        assert!(app.active_right);
        assert_eq!(app.other, Some(left));
        frame(&mut app, text("droite"));
        let by_uid = |app: &App, u: u64| app.docs.iter().find(|d| d.uid == u).unwrap().buf.text();
        assert_eq!(by_uid(&app, left), "gauche");
        assert_eq!(app.doc().buf.text(), "droite");
        app.run(&ctx, Cmd::OtherView);
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        frame(&mut app, text("!"));
        assert_eq!(by_uid(&app, left), "gauche!");
        assert!(!app.active_right);
        // Glisser le séparateur (au milieu) jusqu'à x = 300 : le panneau gauche fait 30 %.
        let mv = |x: f32| egui::Event::PointerMoved(pos2(x, 350.0));
        let btn = |x: f32, pressed| egui::Event::PointerButton { pos: pos2(x, 350.0), button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(&mut app, vec![mv(500.0)]);
        frame(&mut app, vec![btn(500.0, true)]);
        for x in [450.0, 380.0, 300.0] {
            frame(&mut app, vec![mv(x)]);
        }
        frame(&mut app, vec![btn(300.0, false)]);
        assert!((app.cfg.split - 0.3).abs() < 0.01, "{}", app.cfg.split);
        assert_eq!(by_uid(&app, left), "gauche!");
        app.run(&ctx, Cmd::Split);
        frame(&mut app, vec![]);
        assert_eq!(app.other, None);
    }
}
