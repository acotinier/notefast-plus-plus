//! Opérations d'édition pures. Les sélections sont en indices de *caractères* (comme egui),
//! triées (début <= fin). Chaque op renvoie le nouveau texte et la nouvelle sélection.

use regex::{NoExpand, Regex};

pub type Sel = (usize, usize);

fn c2b(s: &str, c: usize) -> usize {
    s.char_indices().nth(c).map_or(s.len(), |(b, _)| b)
}
fn b2c(s: &str, b: usize) -> usize {
    s[..b].chars().count()
}

/// Plage d'octets [début, fin) des lignes entières couvertes par la sélection (sans le `\n` final).
fn line_span(s: &str, (a, b): Sel) -> (usize, usize) {
    let (a, mut b) = (c2b(s, a), c2b(s, b));
    // Sélection finissant au tout début d'une ligne : cette ligne n'est pas incluse.
    if b > a && s[..b].ends_with('\n') {
        b -= 1;
    }
    let ls = s[..a].rfind('\n').map_or(0, |i| i + 1);
    let le = s[b..].find('\n').map_or(s.len(), |i| b + i);
    (ls, le)
}

pub fn duplicate_lines(s: &str, sel: Sel) -> (String, Sel) {
    let (ls, le) = line_span(s, sel);
    let out = format!("{}\n{}", &s[..le], &s[ls..]);
    (out, sel)
}

pub fn delete_lines(s: &str, sel: Sel) -> (String, Sel) {
    let (ls, le) = line_span(s, sel);
    let (from, to) = if le < s.len() { (ls, le + 1) } else { (ls.saturating_sub(1), le) };
    let out = format!("{}{}", &s[..from], &s[to..]);
    let c = b2c(&out, from.min(out.len()));
    (out, (c, c))
}

pub fn move_lines(s: &str, sel: Sel, up: bool) -> (String, Sel) {
    let (ls, le) = line_span(s, sel);
    let block = &s[ls..le];
    if up {
        if ls == 0 {
            return (s.to_owned(), sel);
        }
        let pls = s[..ls - 1].rfind('\n').map_or(0, |i| i + 1);
        let prev = &s[pls..ls - 1];
        let out = format!("{}{}\n{}{}", &s[..pls], block, prev, &s[le..]);
        let d = prev.chars().count() + 1;
        (out, (sel.0 - d, sel.1 - d))
    } else {
        if le == s.len() {
            return (s.to_owned(), sel);
        }
        let nle = s[le + 1..].find('\n').map_or(s.len(), |i| le + 1 + i);
        let next = &s[le + 1..nle];
        let out = format!("{}{}\n{}{}", &s[..ls], next, block, &s[nle..]);
        let d = next.chars().count() + 1;
        (out, (sel.0 + d, sel.1 + d))
    }
}

/// Ctrl+Q : commente si au moins une ligne non vide ne l'est pas, sinon décommente.
pub fn toggle_comment(s: &str, sel: Sel, prefix: &str) -> (String, Sel) {
    let (ls, le) = line_span(s, sel);
    let lines: Vec<&str> = s[ls..le].split('\n').collect();
    let all = lines.iter().filter(|l| !l.trim().is_empty()).all(|l| l.trim_start().starts_with(prefix));
    let body: Vec<String> = lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                l.to_string()
            } else if all {
                let i = l.find(prefix).unwrap();
                let rest = &l[i + prefix.len()..];
                format!("{}{}", &l[..i], rest.strip_prefix(' ').unwrap_or(rest))
            } else {
                format!("{prefix} {l}")
            }
        })
        .collect();
    let body = body.join("\n");
    let out = format!("{}{}{}", &s[..ls], body, &s[le..]);
    let a = b2c(s, ls);
    (out, (a, a + body.chars().count()))
}

/// Tab / Shift+Tab sur une sélection : (dés)indente chaque ligne d'une tabulation (ou 4 espaces).
pub fn indent_lines(s: &str, sel: Sel, unindent: bool) -> (String, Sel) {
    let (ls, le) = line_span(s, sel);
    let body: Vec<String> = s[ls..le]
        .split('\n')
        .map(|l| {
            if unindent {
                let n = if l.starts_with('\t') { 1 } else { (l.len() - l.trim_start_matches(' ').len()).min(4) };
                l[n..].to_owned()
            } else if l.is_empty() {
                String::new()
            } else {
                format!("\t{l}")
            }
        })
        .collect();
    let body = body.join("\n");
    let a = b2c(s, ls);
    (format!("{}{}{}", &s[..ls], body, &s[le..]), (a, a + body.chars().count()))
}

pub fn map_selection(s: &str, (a, b): Sel, f: impl Fn(&str) -> String) -> (String, Sel) {
    let (ab, bb) = (c2b(s, a), c2b(s, b));
    let mid = f(&s[ab..bb]);
    let n = mid.chars().count();
    (format!("{}{}{}", &s[..ab], mid, &s[bb..]), (a, a + n))
}

pub fn trim_trailing(s: &str) -> String {
    s.split('\n').map(|l| l.trim_end_matches([' ', '\t'])).collect::<Vec<_>>().join("\n")
}

pub struct SearchOpts {
    pub case: bool,
    pub word: bool,
    pub regex: bool,
}

pub fn build_regex(pat: &str, o: &SearchOpts) -> Result<Regex, regex::Error> {
    let mut p = if o.regex { pat.to_owned() } else { regex::escape(pat) };
    if o.word {
        p = format!(r"\b(?:{p})\b");
    }
    if !o.case {
        p = format!("(?i){p}");
    }
    Regex::new(&p)
}

/// Prochaine occurrence après (ou avant) la sélection `(début, fin)` en octets, avec retour au début.
// ponytail: la recherche arrière reparcourt depuis le début du texte (O(n)) ; un regex inversé l'éviterait.
pub fn find(s: &str, re: &Regex, (from, to): (usize, usize), forward: bool) -> Option<(usize, usize)> {
    let mut matches = re.find_iter(s).filter(|m| !m.is_empty()).map(|m| (m.start(), m.end()));
    if forward {
        let mut at = to;
        while at <= s.len() {
            match re.find_at(s, at) {
                Some(m) if m.is_empty() => at = m.end() + s[m.end()..].chars().next().map_or(1, char::len_utf8),
                Some(m) => return Some((m.start(), m.end())),
                None => break,
            }
        }
        matches.next()
    } else {
        let mut last_before = None;
        let mut last = None;
        for m in matches {
            if m.0 < from {
                last_before = Some(m);
            }
            last = Some(m);
        }
        last_before.or(last)
    }
}

pub fn replace_all(s: &str, re: &Regex, rep: &str, regex_mode: bool) -> (String, usize) {
    let n = re.find_iter(s).count();
    let out = if regex_mode { re.replace_all(s, rep) } else { re.replace_all(s, NoExpand(rep)) };
    (out.into_owned(), n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_ops() {
        assert_eq!(duplicate_lines("a\nbc\nd", (3, 3)).0, "a\nbc\nbc\nd");
        assert_eq!(delete_lines("a\nbc\nd", (3, 3)), ("a\nd".into(), (2, 2)));
        assert_eq!(delete_lines("a\nbc", (3, 3)).0, "a");
        assert_eq!(move_lines("a\nbc\nd", (3, 3), true), ("bc\na\nd".into(), (1, 1)));
        assert_eq!(move_lines("a\nbc\nd", (3, 3), false), ("a\nd\nbc".into(), (5, 5)));
        assert_eq!(move_lines("é\nx", (0, 0), false), ("x\né".into(), (2, 2)));
        // Sélection jusqu'au début de la ligne suivante : 1 seule ligne déplacée.
        assert_eq!(move_lines("a\nb\nc", (0, 2), false).0, "b\na\nc");
    }

    #[test]
    fn indent() {
        let (t, sel) = indent_lines("a\n\n  b", (0, 6), false);
        assert_eq!((t.as_str(), sel), ("\ta\n\n\t  b", (0, 8)));
        assert_eq!(indent_lines(&t, sel, true).0, "a\n\n  b");
        assert_eq!(indent_lines("      x", (0, 0), true).0, "  x");
    }

    #[test]
    fn comment() {
        let (t, _) = toggle_comment("  x\n\ny", (0, 6), "//");
        assert_eq!(t, "//   x\n\n// y");
        assert_eq!(toggle_comment(&t, (0, 13), "//").0, "  x\n\ny");
    }

    #[test]
    fn misc() {
        assert_eq!(map_selection("aßc", (1, 2), str::to_uppercase), ("aSSc".into(), (1, 3)));
        assert_eq!(trim_trailing("a  \nb\t"), "a\nb");
    }

    #[test]
    fn search() {
        let o = SearchOpts { case: false, word: true, regex: false };
        let re = build_regex("a.b", &o).unwrap();
        assert_eq!(find("-a.b A.B a.bc", &re, (0, 0), true), Some((1, 4)));
        assert_eq!(find("-a.b A.B a.bc", &re, (1, 4), true), Some((5, 8)));
        assert_eq!(find("-a.b A.B a.bc", &re, (5, 8), true), Some((1, 4))); // retour au début
        assert_eq!(find("-a.b A.B a.bc", &re, (5, 8), false), Some((1, 4)));
        assert_eq!(replace_all("a.b A.B", &re, "$0", false), ("$0 $0".into(), 2));
        let re = build_regex(r"(\d+)", &SearchOpts { case: true, word: false, regex: true }).unwrap();
        assert_eq!(replace_all("a1 b22", &re, "<$1>", true), ("a<1> b<22>".into(), 2));
    }
}
