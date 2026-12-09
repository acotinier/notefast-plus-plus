//! Recherche dans les fichiers : parcours du dossier, puis recherche sur tous les cœurs, en
//! arrière-plan. Les résultats arrivent fichier par fichier ; l'interface ne bloque jamais.

use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};

/// Une ligne trouvée : `start..end` = première occurrence (octets dans `text`).
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

pub enum Msg {
    File(PathBuf, Vec<Hit>),
    /// `truncated` : arrêt après `MAX_HITS` lignes (recherche trop large, ex. « e »).
    Done { files: usize, truncated: bool },
}

/// Dossiers de dépendances ou de build : énormes et rarement ce qu'on cherche.
const SKIP_DIRS: &[&str] = &[".git", ".hg", ".svn", "target", "node_modules", ".idea", ".vs", "__pycache__"];
const MAX_FILE: u64 = 64 << 20;
const MAX_LINE: usize = 400;
const MAX_HITS_PER_FILE: usize = 10_000;
const MAX_HITS: usize = 100_000;

/// `*` et `?`, sans tenir compte de la casse.
pub fn glob_match(pat: &str, name: &str) -> bool {
    fn rec(p: &[char], n: &[char]) -> bool {
        match p.split_first() {
            None => n.is_empty(),
            Some(('*', rest)) => (0..=n.len()).any(|i| rec(rest, &n[i..])),
            Some((c, rest)) => n.split_first().is_some_and(|(d, nr)| (*c == '?' || c == d) && rec(rest, nr)),
        }
    }
    let p: Vec<char> = pat.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    rec(&p, &n)
}

/// Filtres séparés par des espaces, `;` ou `,` (ex. « *.rs *.toml »). Vide = tous les fichiers.
pub fn wanted(filters: &str, name: &str) -> bool {
    let mut pats = filters.split([' ', ';', ',']).filter(|s| !s.is_empty()).peekable();
    pats.peek().is_none() || pats.any(|p| glob_match(p, name))
}

/// Lignes contenant au moins une occurrence (une entrée par ligne, comme Notepad++).
pub fn hits_in(text: &str, re: &Regex) -> Vec<Hit> {
    let mut out: Vec<Hit> = vec![];
    let (mut line, mut pos) = (0, 0);
    for m in re.find_iter(text) {
        line += text.as_bytes()[pos..m.start()].iter().filter(|&&b| b == b'\n').count();
        pos = m.start();
        if out.last().is_some_and(|h| h.line == line) {
            continue;
        }
        let ls = text[..m.start()].rfind('\n').map_or(0, |i| i + 1);
        let le = text[m.start()..].find('\n').map_or(text.len(), |i| m.start() + i);
        let mut cut = (le - ls).min(MAX_LINE);
        while !text.is_char_boundary(ls + cut) {
            cut -= 1;
        }
        let text = &text[ls..ls + cut];
        out.push(Hit { line, start: (m.start() - ls).min(cut), end: (m.end() - ls).min(cut), text: text.to_owned() });
        if out.len() >= MAX_HITS_PER_FILE {
            break;
        }
    }
    out
}

fn walk(dir: &Path, filters: &str, cancel: &AtomicBool, out: &mut Vec<PathBuf>) {
    let mut stack = vec![dir.to_owned()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            match e.file_type() {
                Ok(t) if t.is_dir() => {
                    if !SKIP_DIRS.contains(&name.as_str()) {
                        stack.push(e.path());
                    }
                }
                Ok(t) if t.is_file() && wanted(filters, &name) => out.push(e.path()),
                _ => {}
            }
        }
    }
    out.sort();
}

/// Texte d'un fichier, ou None s'il est binaire (octet nul au début) ou trop gros.
fn read_text(p: &Path) -> Option<String> {
    if std::fs::metadata(p).ok()?.len() > MAX_FILE {
        return None;
    }
    let bytes = std::fs::read(p).ok()?;
    let utf16 = bytes.starts_with(b"\xFF\xFE") || bytes.starts_with(b"\xFE\xFF");
    if !utf16 && bytes[..bytes.len().min(8000)].contains(&0) {
        return None;
    }
    Some(crate::doc::normalize_eol(crate::doc::decode(bytes).0))
}

/// Lance la recherche. `wake` est appelé à chaque résultat (pour redessiner l'interface).
pub fn start(dir: PathBuf, filters: String, re: Regex, cancel: Arc<AtomicBool>, wake: impl Fn() + Send + Sync + 'static) -> mpsc::Receiver<Msg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut files = vec![];
        walk(&dir, &filters, &cancel, &mut files);
        let next = AtomicUsize::new(0);
        let total = AtomicUsize::new(0);
        let truncated = AtomicBool::new(false);
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    let tx = tx.clone();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= files.len() || cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        let Some(text) = read_text(&files[i]) else { continue };
                        let hits = hits_in(&text, &re);
                        if !hits.is_empty() {
                            if total.fetch_add(hits.len(), Ordering::Relaxed) + hits.len() > MAX_HITS {
                                truncated.store(true, Ordering::Relaxed);
                                cancel.store(true, Ordering::Relaxed);
                            }
                            let _ = tx.send(Msg::File(files[i].clone(), hits));
                            wake();
                        }
                    }
                });
            }
        });
        let _ = tx.send(Msg::Done { files: files.len(), truncated: truncated.into_inner() });
        wake();
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob_match("*.rs", "main.RS"));
        assert!(glob_match("a?c*", "abcdef"));
        assert!(!glob_match("*.rs", "main.rsx"));
        assert!(wanted("", "x"));
        assert!(wanted("*.toml; *.rs", "lib.rs"));
        assert!(!wanted("*.toml *.md", "lib.rs"));
    }

    #[test]
    fn hits_one_per_line() {
        let re = Regex::new("ab").unwrap();
        let h = hits_in("xx\nab ab\n\nzzab", &re);
        assert_eq!(h, vec![
            Hit { line: 1, start: 0, end: 2, text: "ab ab".into() },
            Hit { line: 3, start: 2, end: 4, text: "zzab".into() },
        ]);
        let long = format!("{}é ab", "é".repeat(300));
        let h = hits_in(&long, &re);
        assert_eq!((h[0].start, h[0].end), (h[0].text.len(), h[0].text.len())); // occurrence au-delà de la coupe
    }

    #[test]
    fn searches_a_folder() {
        let dir = std::env::temp_dir().join(format!("notefast_grep_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::write(dir.join("a.rs"), "fn needle() {}\r\nother\r\nneedle again").unwrap();
        std::fs::write(dir.join("sub/b.txt"), "no\nneedle").unwrap();
        std::fs::write(dir.join("target/c.rs"), "needle").unwrap(); // ignoré
        std::fs::write(dir.join("bin.dat"), b"needle\0\0").unwrap(); // binaire
        let rx = start(dir.clone(), String::new(), Regex::new("needle").unwrap(), Default::default(), || {});
        let mut got = vec![];
        let files = loop {
            match rx.recv().unwrap() {
                Msg::File(p, h) => got.push((p.file_name().unwrap().to_string_lossy().into_owned(), h.iter().map(|h| h.line).collect::<Vec<_>>())),
                Msg::Done { files, .. } => break files,
            }
        };
        got.sort();
        assert_eq!(got, vec![("a.rs".into(), vec![0, 2]), ("b.txt".into(), vec![1])]);
        assert_eq!(files, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod perf {
    #[test]
    #[ignore]
    fn grep_big_tree() {
        let dir = std::path::PathBuf::from(std::env::var("GREP_DIR").unwrap());
        let t = std::time::Instant::now();
        let rx = super::start(dir, String::new(), regex::Regex::new("fn new").unwrap(), Default::default(), || {});
        let (mut lines, mut files) = (0, 0);
        loop {
            match rx.recv().unwrap() {
                super::Msg::File(_, h) => { files += 1; lines += h.len(); }
                super::Msg::Done { files: n, .. } => { println!("{n} fichiers parcourus, {lines} lignes dans {files} fichiers, {:?}", t.elapsed()); break; }
            }
        }
    }
}
