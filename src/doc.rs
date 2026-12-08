//! Chargement / enregistrement : détection d'encodage et de fins de ligne.
//! Le buffer en mémoire est toujours en `\n` ; l'EOL et l'encodage d'origine sont réappliqués à l'écriture.

use encoding_rs::WINDOWS_1252;
use crate::buffer::Buffer;
use crate::editor::View;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Ansi,
}

impl Encoding {
    pub const ALL: [Encoding; 5] = [Self::Utf8, Self::Utf8Bom, Self::Utf16Le, Self::Utf16Be, Self::Ansi];
    pub fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8-BOM",
            Self::Utf16Le => "UTF-16 LE BOM",
            Self::Utf16Be => "UTF-16 BE BOM",
            Self::Ansi => "ANSI",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Eol {
    Crlf,
    Lf,
    Cr,
}

impl Eol {
    pub const ALL: [Eol; 3] = [Self::Crlf, Self::Lf, Self::Cr];
    pub fn name(self) -> &'static str {
        match self {
            Self::Crlf => "Windows (CR LF)",
            Self::Lf => "Unix (LF)",
            Self::Cr => "Macintosh (CR)",
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Self::Crlf => "\r\n",
            Self::Lf => "\n",
            Self::Cr => "\r",
        }
    }
}

pub fn decode(bytes: &[u8]) -> (String, Encoding) {
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return (String::from_utf8_lossy(rest).into_owned(), Encoding::Utf8Bom);
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        let u: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return (String::from_utf16_lossy(&u), Encoding::Utf16Le);
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        let u: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return (String::from_utf16_lossy(&u), Encoding::Utf16Be);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => (s.to_owned(), Encoding::Utf8),
        // Pas de l'UTF-8 valide : on suppose ANSI (Windows-1252), comme Notepad++.
        Err(_) => (WINDOWS_1252.decode_without_bom_handling(bytes).0.into_owned(), Encoding::Ansi),
    }
}

/// Erreur si un caractère n'existe pas en ANSI (on refuse plutôt que de corrompre le fichier).
pub fn encode(text: &str, enc: Encoding) -> Result<Vec<u8>, String> {
    Ok(match enc {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => [b"\xEF\xBB\xBF".as_slice(), text.as_bytes()].concat(),
        Encoding::Utf16Le => [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect(),
        Encoding::Utf16Be => [0xFE, 0xFF].into_iter().chain(text.encode_utf16().flat_map(u16::to_be_bytes)).collect(),
        Encoding::Ansi => {
            let (bytes, _, had_errors) = WINDOWS_1252.encode(text);
            if had_errors {
                return Err("Le texte contient des caractères impossibles à écrire en ANSI. Convertissez en UTF-8 (menu Encodage).".into());
            }
            bytes.into_owned()
        }
    })
}

pub fn detect_eol(text: &str) -> Eol {
    match text.find(['\r', '\n']) {
        Some(i) if text[i..].starts_with("\r\n") => Eol::Crlf,
        Some(i) if text[i..].starts_with('\r') => Eol::Cr,
        Some(_) => Eol::Lf,
        None => Eol::Crlf,
    }
}

pub fn normalize_eol(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

pub fn apply_eol(text: &str, eol: Eol) -> String {
    if eol == Eol::Lf { text.to_owned() } else { text.replace('\n', eol.as_str()) }
}

pub struct Document {
    pub uid: u64,
    pub path: Option<PathBuf>,
    pub untitled: usize,
    pub buf: Buffer,
    pub view: View,
    pub encoding: Encoding,
    pub eol: Eol,
    pub lang: String,
    search: Option<(u64, Arc<String>)>,
}

impl Document {
    fn with(uid: u64, untitled: usize, text: &str) -> Self {
        let buf = Buffer::new(text);
        let view = View::new(&buf);
        Self { uid, path: None, untitled, buf, view, encoding: Encoding::Utf8, eol: Eol::Crlf, lang: "Plain Text".into(), search: None }
    }

    pub fn new(uid: u64, untitled: usize) -> Self {
        Self::with(uid, untitled, "")
    }

    pub fn load(uid: u64, path: &Path) -> std::io::Result<Self> {
        let bytes = std::fs::read(path)?;
        let (raw, encoding) = decode(&bytes);
        drop(bytes);
        let eol = detect_eol(&raw);
        let mut d = Self::with(uid, 0, &normalize_eol(&raw));
        d.path = Some(path.to_owned());
        d.encoding = encoding;
        d.eol = eol;
        Ok(d)
    }

    pub fn dirty(&self) -> bool {
        self.buf.dirty()
    }

    /// Texte complet pour la recherche, recalculé seulement si le document a changé.
    pub fn search_text(&mut self) -> Arc<String> {
        match &self.search {
            Some((v, s)) if *v == self.buf.version => s.clone(),
            _ => {
                let s = Arc::new(self.buf.text());
                self.search = Some((self.buf.version, s.clone()));
                s
            }
        }
    }

    pub fn save_to(&mut self, path: &Path) -> Result<(), String> {
        let bytes = encode(&apply_eol(&self.buf.text(), self.eol), self.encoding)?;
        std::fs::write(path, bytes).map_err(|e| e.to_string())?;
        self.path = Some(path.to_owned());
        self.buf.mark_saved();
        Ok(())
    }

    pub fn title(&self) -> String {
        match &self.path {
            Some(p) => p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned()),
            None => format!("new {}", self.untitled),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_roundtrip() {
        let bytes = b"caf\xE9 \x80"; // "café €" en Windows-1252
        let (s, enc) = decode(bytes);
        assert_eq!((s.as_str(), enc), ("café €", Encoding::Ansi));
        assert_eq!(encode(&s, enc).unwrap(), bytes);
        assert!(encode("日本", Encoding::Ansi).is_err());
    }

    #[test]
    fn utf_boms_roundtrip() {
        for enc in Encoding::ALL {
            if enc == Encoding::Ansi { continue; }
            let b = encode("héllo ✓", enc).unwrap();
            assert_eq!(decode(&b), ("héllo ✓".to_string(), enc));
        }
    }

    #[test]
    fn load_edit_save_keeps_format() {
        let p = std::env::temp_dir().join("notefast_roundtrip.txt");
        std::fs::write(&p, b"caf\xE9\r\nx\r\n").unwrap();
        let mut d = Document::load(1, &p).unwrap();
        assert_eq!((d.buf.text().as_str(), d.encoding, d.eol), ("café\nx\n", Encoding::Ansi, Eol::Crlf));
        d.buf.sel = crate::buffer::Sel::caret(d.buf.len());
        d.buf.insert("é\n");
        assert!(d.dirty());
        d.save_to(&p).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"caf\xE9\r\nx\r\n\xE9\r\n");
        assert!(!d.dirty());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn eol() {
        assert_eq!(detect_eol("a\r\nb"), Eol::Crlf);
        assert_eq!(detect_eol("a\nb"), Eol::Lf);
        assert_eq!(detect_eol("a\rb"), Eol::Cr);
        assert_eq!(normalize_eol("a\r\nb\rc\n"), "a\nb\nc\n");
        assert_eq!(apply_eol("a\nb", Eol::Crlf), "a\r\nb");
    }
}
