//! Vérification orthographique par le correcteur de Windows (ISpellChecker) : les dictionnaires
//! installés avec Windows, rien à embarquer. Les objets COM restent sur le fil de l'interface.

use windows::Win32::Globalization::{ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::core::{HSTRING, PWSTR};

pub struct Speller {
    checker: ISpellChecker,
}

impl Speller {
    /// `lang` : étiquette BCP 47 (« fr-FR », « en-US »). None si Windows n'a pas ce dictionnaire.
    pub fn new(lang: &str) -> Option<Self> {
        unsafe {
            // Déjà fait par la fenêtre (glisser-déposer) ; nécessaire dans les tests.
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let f: ISpellCheckerFactory = CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let tag = HSTRING::from(lang);
            if !f.IsSupported(&tag).ok()?.as_bool() {
                return None;
            }
            Some(Self { checker: f.CreateSpellChecker(&tag).ok()? })
        }
    }

    /// Mots mal orthographiés de `text` : plages en caractères (pas en octets).
    pub fn errors(&self, text: &str) -> Vec<(usize, usize)> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        // Indices UTF-16 -> indices de caractère.
        let mut char_at = Vec::with_capacity(wide.len() + 1);
        for (i, c) in text.chars().enumerate() {
            char_at.extend(std::iter::repeat_n(i, c.len_utf16()));
        }
        char_at.push(text.chars().count());
        let mut out = vec![];
        unsafe {
            let Ok(errs) = self.checker.Check(&HSTRING::from_wide(&wide)) else { return out };
            loop {
                let mut e = None;
                if errs.Next(&mut e).is_err() {
                    break;
                }
                let Some(e) = e else { break };
                let (Ok(s), Ok(l)) = (e.StartIndex(), e.Length()) else { continue };
                let (s, l) = (s as usize, l as usize);
                if s + l <= wide.len() {
                    out.push((char_at[s], char_at[s + l]));
                }
            }
        }
        out
    }

    pub fn suggest(&self, word: &str) -> Vec<String> {
        let mut out = vec![];
        unsafe {
            let Ok(list) = self.checker.Suggest(&HSTRING::from(word)) else { return out };
            while out.len() < 8 {
                let mut s = [PWSTR::null()];
                if list.Next(&mut s, None).is_err() || s[0].is_null() {
                    break;
                }
                out.extend(s[0].to_string().ok());
                CoTaskMemFree(Some(s[0].0 as *const _));
            }
        }
        out
    }

    /// Ajoute le mot au dictionnaire personnel de Windows.
    pub fn add(&self, word: &str) {
        unsafe {
            let _ = self.checker.Add(&HSTRING::from(word));
        }
    }
}

/// Dans du code, un « mot » souligné qui est en fait un identifiant, un chemin, une adresse… :
/// `token` est le morceau sans espace qui le contient.
pub fn looks_like_code(token: &str) -> bool {
    // Un point au début (« .svn ») est du code ; à la fin, c'est la phrase.
    let t = token.trim_start_matches(|c: char| "(\"'«".contains(c)).trim_end_matches(|c: char| ",.;:!?)\"'»".contains(c));
    let camel = t.chars().zip(t.chars().skip(1)).any(|(a, b)| a.is_lowercase() && b.is_uppercase());
    let caps = t.chars().filter(|c| c.is_alphabetic()).count() > 1 && !t.chars().any(char::is_lowercase);
    camel || caps || t.contains(|c: char| c.is_ascii_digit() || "_/\\.:@#$%{}<>=()[]&|*+~^`".contains(c))
}

/// Langages où l'on vérifie tout le texte (pas le code).
pub fn is_prose(lang: &str) -> bool {
    let l = lang.to_lowercase();
    l == "plain text" || l.starts_with("markdown") || l.contains("restructuredtext") || l.contains("latex") || l == "tex" || l.contains("git commit") || l == "asciidoc"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_spell_checker() {
        // Le dictionnaire anglais est présent sur tout Windows 10/11.
        let s = Speller::new("en-US").expect("dictionnaire en-US");
        assert_eq!(s.errors("This is a sentnce with érrorz."), [(10, 17), (23, 29)]);
        assert!(s.suggest("sentnce").iter().any(|w| w == "sentence"));
        assert!(Speller::new("xx-XX").is_none());
    }

    #[test]
    fn code_tokens_are_skipped() {
        for t in ["camelCase", "snake_case", "src/tree.rs", "HTTP", "x2", "https://a.b", "{name}:", ".svn"] {
            assert!(looks_like_code(t), "{t}");
        }
        for t in ["sentnce", "Bonjour,", "(word)", "l'arbre"] {
            assert!(!looks_like_code(t), "{t}");
        }
    }
}
