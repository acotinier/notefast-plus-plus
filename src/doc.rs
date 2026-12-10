//! Chargement / enregistrement : détection d'encodage et de fins de ligne.
//! Le buffer en mémoire est toujours en `\n` ; l'EOL et l'encodage d'origine sont réappliqués à l'écriture.

use encoding_rs::WINDOWS_1252;
use crate::buffer::{Buffer, Sel};
use crate::editor::View;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Encoding {
    #[default]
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

#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Eol {
    #[default]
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

/// Décode un fichier. Le cas courant (UTF-8 sans BOM) ne recopie pas les octets.
pub fn decode(bytes: Vec<u8>) -> (String, Encoding) {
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
    match String::from_utf8(bytes) {
        Ok(s) => (s, Encoding::Utf8),
        // Pas de l'UTF-8 valide : on suppose ANSI (Windows-1252), comme Notepad++.
        Err(e) => (WINDOWS_1252.decode_without_bom_handling(e.as_bytes()).0.into_owned(), Encoding::Ansi),
    }
}

/// Erreur si un caractère n'existe pas en ANSI (on refuse plutôt que de corrompre le fichier).
#[cfg(test)]
pub fn encode(text: &str, enc: Encoding) -> Result<Vec<u8>, String> {
    let mut out = bom(enc).to_vec();
    encode_into(text, enc, &mut out)?;
    Ok(out)
}

fn bom(enc: Encoding) -> &'static [u8] {
    match enc {
        Encoding::Utf8Bom => b"\xEF\xBB\xBF",
        Encoding::Utf16Le => b"\xFF\xFE",
        Encoding::Utf16Be => b"\xFE\xFF",
        Encoding::Utf8 | Encoding::Ansi => b"",
    }
}

/// Ajoute `text` encodé (sans BOM) à `out`.
fn encode_into(text: &str, enc: Encoding, out: &mut Vec<u8>) -> Result<(), String> {
    match enc {
        Encoding::Utf8 | Encoding::Utf8Bom => out.extend_from_slice(text.as_bytes()),
        Encoding::Utf16Le => out.extend(text.encode_utf16().flat_map(u16::to_le_bytes)),
        Encoding::Utf16Be => out.extend(text.encode_utf16().flat_map(u16::to_be_bytes)),
        Encoding::Ansi => {
            let (bytes, _, had_errors) = WINDOWS_1252.encode(text);
            if had_errors {
                return Err("Le texte contient des caractères impossibles à écrire en ANSI. Convertissez en UTF-8 (menu Encodage).".into());
            }
            out.extend_from_slice(&bytes);
        }
    }
    Ok(())
}

/// Encode la rope morceau par morceau : une seule copie du texte en mémoire, au lieu de trois
/// (texte complet, puis fins de ligne, puis encodage). Tout est encodé avant d'ouvrir le fichier :
/// une erreur (caractère non ANSI) ne laisse jamais un fichier à moitié écrit.
pub fn encode_rope(rope: &ropey::Rope, eol: Eol, enc: Encoding) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(rope.len_bytes() + rope.len_lines() + 4);
    out.extend_from_slice(bom(enc));
    for chunk in rope.chunks() {
        if eol == Eol::Lf {
            encode_into(chunk, enc, &mut out)?;
        } else {
            encode_into(&chunk.replace('\n', eol.as_str()), enc, &mut out)?;
        }
    }
    Ok(out)
}

pub fn mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

pub fn detect_eol(text: &str) -> Eol {
    match text.find(['\r', '\n']) {
        Some(i) if text[i..].starts_with("\r\n") => Eol::Crlf,
        Some(i) if text[i..].starts_with('\r') => Eol::Cr,
        Some(_) => Eol::Lf,
        None => Eol::Crlf,
    }
}

/// Fins de ligne CRLF et CR -> `\n`. Sans `\r` (cas Unix), le texte est rendu tel quel, sans copie.
pub fn normalize_eol(text: String) -> String {
    if !text.contains('\r') {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\r' {
            out.push('\n');
            if it.peek() == Some(&'\n') {
                it.next();
            }
        } else {
            out.push(c);
        }
    }
    out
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
    /// Date de modification du fichier au dernier chargement/enregistrement (détection des
    /// modifications faites par un autre programme).
    pub mtime: Option<SystemTime>,
    search: Option<(u64, Arc<String>)>,
    /// Fichier chiffré : son mot de passe, pour l'enregistrer chiffré (jamais écrit en clair).
    pub password: Option<String>,
}

impl Document {
    fn with(uid: u64, untitled: usize, text: &str) -> Self {
        let buf = Buffer::new(text);
        let view = View::new(&buf);
        Self { uid, path: None, untitled, buf, view, encoding: Encoding::Utf8, eol: Eol::Crlf, lang: "Plain Text".into(), mtime: None, search: None, password: None }
    }

    pub fn new(uid: u64, untitled: usize) -> Self {
        Self::with(uid, untitled, "")
    }

    /// Un fichier chiffré demande `password` ; mauvais mot de passe : erreur `InvalidData`.
    fn read(path: &Path, password: Option<&str>) -> std::io::Result<(String, Encoding, Eol)> {
        let mut bytes = std::fs::read(path)?;
        if crate::crypt::is_encrypted(&bytes) {
            let pw = password.ok_or_else(|| std::io::Error::new(std::io::ErrorKind::PermissionDenied, "mot de passe requis"))?;
            bytes = crate::crypt::decrypt(&bytes, pw).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "mot de passe incorrect"))?;
        }
        let (raw, encoding) = decode(bytes);
        let eol = detect_eol(&raw);
        Ok((normalize_eol(raw), encoding, eol))
    }

    pub fn load(uid: u64, path: &Path) -> std::io::Result<Self> {
        Self::load_with(uid, path, None)
    }

    pub fn load_with(uid: u64, path: &Path, password: Option<&str>) -> std::io::Result<Self> {
        let (text, encoding, eol) = Self::read(path, password)?;
        let mut d = Self::with(uid, 0, &text);
        d.path = Some(path.to_owned());
        d.encoding = encoding;
        d.eol = eol;
        d.mtime = mtime(path);
        d.password = password.filter(|_| crate::crypt::is_encrypted_file(path)).map(String::from);
        Ok(d)
    }

    /// Document non enregistré restauré depuis sa copie de secours (UTF-8, fins de ligne `\n`).
    pub fn restore(uid: u64, untitled: usize, path: Option<PathBuf>, backup: &Path, encoding: Encoding, eol: Eol) -> std::io::Result<Self> {
        let text = String::from_utf8_lossy(&std::fs::read(backup)?).into_owned();
        let mut d = Self::with(uid, untitled, &text);
        d.mtime = path.as_deref().and_then(mtime);
        d.path = path;
        d.encoding = encoding;
        d.eol = eol;
        d.buf.mark_dirty();
        Ok(d)
    }

    /// Recharge depuis le disque en gardant curseur et défilement ; annulable (Ctrl+Z).
    pub fn reload(&mut self) -> std::io::Result<()> {
        let path = self.path.clone().ok_or_else(|| std::io::Error::other("document sans fichier"))?;
        let (text, encoding, eol) = Self::read(&path, self.password.as_deref())?;
        let n = text.chars().count();
        // Curseur en fin de fichier : on le garde en fin (suivi d'un journal qui grossit, comme `tail -f`).
        let at_end = self.buf.sel.is_empty() && self.buf.sel.head == self.buf.len() && self.buf.len() > 0;
        let sel = if at_end { Sel::caret(n) } else { Sel { anchor: self.buf.sel.anchor.min(n), head: self.buf.sel.head.min(n) } };
        self.view.scroll_to_caret |= at_end;
        self.buf.set_text(&text, sel);
        self.buf.mark_saved();
        self.encoding = encoding;
        self.eol = eol;
        self.mtime = mtime(&path);
        Ok(())
    }

    /// Le fichier a été modifié (ou supprimé) par un autre programme depuis le dernier chargement.
    pub fn changed_on_disk(&self) -> bool {
        self.path.as_deref().is_some_and(|p| self.mtime.is_some() && mtime(p) != self.mtime)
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
        let mut bytes = encode_rope(&self.buf.rope, self.eol, self.encoding)?;
        if let Some(pw) = &self.password {
            bytes = crate::crypt::encrypt(&bytes, pw);
        }
        std::fs::write(path, bytes).map_err(|e| e.to_string())?;
        self.mtime = mtime(path);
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
        let (s, enc) = decode(bytes.to_vec());
        assert_eq!((s.as_str(), enc), ("café €", Encoding::Ansi));
        assert_eq!(encode(&s, enc).unwrap(), bytes);
        assert!(encode("日本", Encoding::Ansi).is_err());
    }

    #[test]
    fn utf_boms_roundtrip() {
        for enc in Encoding::ALL {
            if enc == Encoding::Ansi { continue; }
            let b = encode("héllo ✓", enc).unwrap();
            assert_eq!(decode(b), ("héllo ✓".to_string(), enc));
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
        assert!(!d.dirty() && !d.changed_on_disk());
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&p, b"caf\xE9\r\nx\r\n\xE9\r\nplus\r\n").unwrap(); // un autre programme ajoute une ligne
        assert!(d.changed_on_disk());
        d.reload().unwrap();
        assert_eq!(d.buf.text(), "café\nx\né\nplus\n");
        assert!(!d.dirty() && !d.changed_on_disk());
        d.buf.undo(); // le rechargement s'annule
        assert_eq!(d.buf.text(), "café\nx\né\n");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn eol() {
        assert_eq!(detect_eol("a\r\nb"), Eol::Crlf);
        assert_eq!(detect_eol("a\nb"), Eol::Lf);
        assert_eq!(detect_eol("a\rb"), Eol::Cr);
        assert_eq!(normalize_eol("a\r\nb\rc\n\r".into()), "a\nb\nc\n\n");
        assert_eq!(normalize_eol("x\u{2028}y\x0C".into()), "x\u{2028}y\x0C");
        let r = ropey::Rope::from_str("a\nb");
        assert_eq!(encode_rope(&r, Eol::Crlf, Encoding::Utf16Le).unwrap(), b"\xFF\xFEa\0\r\0\n\0b\0");
    }
}
