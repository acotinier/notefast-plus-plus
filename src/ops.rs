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

pub fn title_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for c in s.chars() {
        if c.is_alphanumeric() {
            if start { out.extend(c.to_uppercase()) } else { out.extend(c.to_lowercase()) }
            start = false;
        } else {
            out.push(c);
            start = c != '\'';
        }
    }
    out
}

pub fn invert_case(s: &str) -> String {
    s.chars().flat_map(|c| -> Box<dyn Iterator<Item = char>> {
        if c.is_uppercase() { Box::new(c.to_lowercase()) } else { Box::new(c.to_uppercase()) }
    }).collect()
}

/// Opérations « blocs de lignes » (menu Édition > Lignes). Entrée et sortie : les lignes
/// sélectionnées, sans le `\n` final.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LineOp {
    SortAsc,
    SortDesc,
    SortNoCase,
    SortNatural,
    Unique,
    RemoveEmpty,
    Reverse,
    Join,
    TabsToSpaces,
    SpacesToTabs,
    TrimBoth,
}

impl LineOp {
    pub const ALL: [LineOp; 11] = [
        Self::SortAsc, Self::SortDesc, Self::SortNoCase, Self::SortNatural, Self::Unique, Self::RemoveEmpty,
        Self::Reverse, Self::Join, Self::TabsToSpaces, Self::SpacesToTabs, Self::TrimBoth,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::SortAsc => "Trier les lignes (A → Z)",
            Self::SortDesc => "Trier les lignes (Z → A)",
            Self::SortNoCase => "Trier les lignes (sans tenir compte de la casse)",
            Self::SortNatural => "Trier les lignes (ordre naturel : 2 avant 10)",
            Self::Unique => "Supprimer les lignes en double",
            Self::RemoveEmpty => "Supprimer les lignes vides",
            Self::Reverse => "Inverser l'ordre des lignes",
            Self::Join => "Joindre les lignes",
            Self::TabsToSpaces => "Tabulations → espaces",
            Self::SpacesToTabs => "Espaces de début → tabulations",
            Self::TrimBoth => "Supprimer les espaces de début et de fin",
        }
    }

    pub fn apply(self, s: &str) -> String {
        let mut lines: Vec<&str> = s.split('\n').collect();
        match self {
            Self::SortAsc => lines.sort_unstable(),
            Self::SortDesc => lines.sort_unstable_by(|a, b| b.cmp(a)),
            Self::SortNoCase => lines.sort_by_cached_key(|l| l.to_lowercase()),
            Self::SortNatural => lines.sort_by(|a, b| natural_cmp(a, b)),
            Self::Unique => {
                let mut seen = std::collections::HashSet::new();
                lines.retain(|l| seen.insert(*l));
            }
            Self::RemoveEmpty => lines.retain(|l| !l.trim().is_empty()),
            Self::Reverse => lines.reverse(),
            Self::Join => return lines.iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" "),
            Self::TabsToSpaces => return lines.iter().map(|l| expand_tabs(l)).collect::<Vec<_>>().join("\n"),
            Self::SpacesToTabs => {
                return lines
                    .iter()
                    .map(|l| {
                        let lead = l.len() - l.trim_start_matches([' ', '\t']).len();
                        let w = crate::editor::dwidth(l[..lead].chars());
                        format!("{}{}{}", "\t".repeat(w / crate::editor::TAB), " ".repeat(w % crate::editor::TAB), &l[lead..])
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
            }
            Self::TrimBoth => return lines.iter().map(|l| l.trim()).collect::<Vec<_>>().join("\n"),
        }
        lines.join("\n")
    }
}

fn expand_tabs(l: &str) -> String {
    let mut out = String::with_capacity(l.len());
    let mut col = 0;
    for c in l.chars() {
        if c == '\t' {
            let n = crate::editor::TAB - col % crate::editor::TAB;
            out.extend(std::iter::repeat_n(' ', n));
            col += n;
        } else {
            out.push(c);
            col += 1;
        }
    }
    out
}

/// Comparaison « naturelle » : les nombres sont comparés par valeur (file2 < file10).
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut x, mut y) = (a.as_bytes(), b.as_bytes());
    loop {
        match (x.first(), y.first()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let nx = x.iter().take_while(|c| c.is_ascii_digit()).count();
                let ny = y.iter().take_while(|c| c.is_ascii_digit()).count();
                let (dx, dy) = (&x[..nx], &y[..ny]);
                let tx = dx.iter().position(|&c| c != b'0').map_or(&dx[nx..], |i| &dx[i..]);
                let ty = dy.iter().position(|&c| c != b'0').map_or(&dy[ny..], |i| &dy[i..]);
                let o = tx.len().cmp(&ty.len()).then(tx.cmp(ty));
                if o != Ordering::Equal {
                    return o;
                }
                (x, y) = (&x[nx..], &y[ny..]);
            }
            (Some(c), Some(d)) => {
                let o = c.to_ascii_lowercase().cmp(&d.to_ascii_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                (x, y) = (&x[1..], &y[1..]);
            }
        }
    }
}

/// Correspondance floue (palette de commandes) : les caractères de `q` dans l'ordre.
/// Score plus élevé pour les débuts de mot et les suites contiguës ; None si absent.
pub fn fuzzy(q: &str, text: &str) -> Option<i32> {
    let mut score = 0;
    let mut prev_match = false;
    let mut prev: Option<char> = None;
    let mut qi = q.chars().flat_map(char::to_lowercase).filter(|c| !c.is_whitespace()).peekable();
    for c in text.chars() {
        let Some(&want) = qi.peek() else { break };
        let lc = c.to_lowercase().next().unwrap_or(c);
        if lc == want {
            qi.next();
            let word_start = prev.is_none_or(|p| !p.is_alphanumeric()) || (p_is_lower(prev) && c.is_uppercase());
            score += 1 + if prev_match { 5 } else { 0 } + if word_start { 8 } else { 0 };
            prev_match = true;
        } else {
            prev_match = false;
        }
        prev = Some(c);
    }
    if qi.peek().is_some() { None } else { Some(score * 100 - text.chars().count() as i32) }
}

fn p_is_lower(p: Option<char>) -> bool {
    p.is_some_and(char::is_lowercase)
}

/// Différences ligne à ligne : les blocs qui diffèrent, en numéros de ligne (ancien, nouveau).
/// Un côté vide est un ajout ou une suppression pure.
pub fn line_diff(old: &str, new: &str) -> Vec<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.split('\n').collect(), new.split('\n').collect());
    // Au-delà d'une seconde, `similar` donne un résultat approché plutôt que de bloquer.
    let d = similar::TextDiff::configure().timeout(std::time::Duration::from_secs(1)).diff_slices(&a, &b);
    d.ops().iter().filter(|op| op.tag() != similar::DiffTag::Equal).map(|op| (op.old_range(), op.new_range())).collect()
}

/// Ligne de l'autre côté qui correspond à la ligne `l` (côté ancien si `old`), d'après les
/// blocs de `line_diff`.
pub fn map_line(hunks: &[(std::ops::Range<usize>, std::ops::Range<usize>)], l: usize, old: bool) -> usize {
    let mut shift = 0isize;
    for (a, b) in hunks {
        let (mine, theirs) = if old { (a, b) } else { (b, a) };
        if mine.start > l {
            break;
        }
        if l < mine.end {
            return theirs.start + (l - mine.start).min(theirs.len().saturating_sub(1));
        }
        shift = theirs.end as isize - mine.end as isize;
    }
    (l as isize + shift).max(0) as usize
}

/// Complétion de mots : les mots du texte qui commencent par `prefix` (casse exacte d'abord,
/// puis sans tenir compte de la casse), sans doublon ni le préfixe lui-même, triés.
pub fn completions(text: &str, prefix: &str) -> Vec<String> {
    let low = prefix.to_lowercase();
    let mut exact = std::collections::BTreeSet::new();
    let mut other = std::collections::BTreeSet::new();
    for w in text.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
        if w.len() <= prefix.len() || w.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            continue;
        }
        if w.starts_with(prefix) {
            exact.insert(w);
        } else if w.to_lowercase().starts_with(&low) {
            other.insert(w);
        }
    }
    exact.into_iter().chain(other).take(200).map(String::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cases() {
        assert_eq!(title_case("hello WORLD l'été"), "Hello World L'été");
        assert_eq!(invert_case("aB é"), "Ab É");
    }

    #[test]
    fn block_line_ops() {
        assert_eq!(LineOp::SortAsc.apply("b\na\nC"), "C\na\nb");
        assert_eq!(LineOp::SortNoCase.apply("b\na\nC"), "a\nb\nC");
        assert_eq!(LineOp::SortNatural.apply("f10\nf2\nF1"), "F1\nf2\nf10");
        assert_eq!(LineOp::Unique.apply("a\nb\na\n\n"), "a\nb\n");
        assert_eq!(LineOp::RemoveEmpty.apply("a\n  \nb"), "a\nb");
        assert_eq!(LineOp::Join.apply(" a \n\n b"), "a b");
        assert_eq!(LineOp::TabsToSpaces.apply("\tx\ty"), "    x   y");
        assert_eq!(LineOp::SpacesToTabs.apply("      x"), "\t  x");
        assert_eq!(LineOp::Reverse.apply("1\n2\n3"), "3\n2\n1");
    }

    #[test]
    fn fuzzy_ranks() {
        assert!(fuzzy("xyz", "Trier les lignes").is_none());
        let a = fuzzy("dup", "Dupliquer la ligne").unwrap();
        let b = fuzzy("dup", "Supprimer les lignes en double").unwrap_or(i32::MIN);
        assert!(a > b);
        assert!(fuzzy("th dra", "Thème : Dracula").is_some());
    }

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

    #[test]
    fn word_completions() {
        let text = "let foobar = foo_baz(Foobar, food); foo fo 1foo";
        assert_eq!(completions(text, "foo"), ["foo_baz", "foobar", "food", "Foobar"]);
        assert!(completions(text, "zzz").is_empty());
    }

    #[test]
    fn line_diffs() {
        let d = line_diff("a\nb\nc\nd", "a\nB\nc\nd\ne");
        assert_eq!(d, [(1..2, 1..2), (4..4, 4..5)]);
        assert!(line_diff("x\ny", "x\ny").is_empty());
    }

    #[test]
    fn mapped_lines() {
        let h = line_diff("a\nb\nc\nd", "x\ny\na\nb\nd");
        assert_eq!((map_line(&h, 1, true), map_line(&h, 3, true), map_line(&h, 4, false)), (3, 4, 3));
        assert_eq!(map_line(&h, 0, false), 0);
    }
}

/// Édition en colonne : `n` nombres à partir de `start`, de `step` en `step`, tous de la même
/// largeur (zéros ou espaces devant), pour qu'une colonne reste alignée.
pub fn column_numbers(n: usize, start: i64, step: i64, zeros: bool) -> Vec<String> {
    let v: Vec<i64> = (0..n as i64).map(|i| start + i * step).collect();
    let w = v.iter().map(|x| x.to_string().len()).max().unwrap_or(0);
    v.iter().map(|x| if zeros { format!("{x:0w$}") } else { format!("{x:w$}") }).collect()
}

#[test]
fn column_numbers_are_aligned() {
    assert_eq!(column_numbers(3, 9, 1, true), ["09", "10", "11"]);
    assert_eq!(column_numbers(3, 1, 5, false), [" 1", " 6", "11"]);
    assert_eq!(column_numbers(2, 2, -3, false), [" 2", "-1"]);
}

/// Outils de texte (menu Édition > Convertir), appliqués à la sélection ou à tout le document.
/// None : l'entrée n'est pas valide (Base64, URL ou JSON mal formé).
pub mod convert {
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn base64_encode(s: &str) -> Option<String> {
        let mut out = String::new();
        for c in s.as_bytes().chunks(3) {
            let n = c.iter().enumerate().fold(0u32, |n, (i, &b)| n | (b as u32) << (16 - 8 * i));
            for i in 0..4 {
                out.push(if i <= c.len() { B64[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
            }
        }
        Some(out)
    }

    /// Accepte aussi l'alphabet des URL (-_), les blancs et l'absence de `=`.
    pub fn base64_decode(s: &str) -> Option<String> {
        let (mut bytes, mut n, mut bits) = (vec![], 0u32, 0);
        for c in s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
            let v = match c {
                b'-' => 62,
                b'_' => 63,
                _ => B64.iter().position(|&x| x == c)? as u32,
            };
            n = n << 6 | v;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                bytes.push((n >> bits) as u8);
            }
        }
        String::from_utf8(bytes).ok()
    }

    pub fn url_encode(s: &str) -> Option<String> {
        Some(s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect())
    }

    pub fn url_decode(s: &str) -> Option<String> {
        let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
        while i < b.len() {
            match b[i] {
                b'%' => {
                    out.push(u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()?);
                    i += 3;
                }
                b'+' => (out.push(b' '), i += 1).1,
                c => (out.push(c), i += 1).1,
            }
        }
        String::from_utf8(out).ok()
    }

    /// Remet en forme un JSON valide sans changer l'ordre des clés ni les nombres (on ne repasse
    /// pas par serde_json, qui trierait les clés). `indent` vide = minifié.
    fn json(s: &str, indent: &str) -> Option<String> {
        serde_json::from_str::<serde::de::IgnoredAny>(s).ok()?;
        let (mut out, mut depth, mut in_str, mut esc) = (String::new(), 0usize, false, false);
        let nl = |out: &mut String, d: usize| {
            if !indent.is_empty() {
                out.push('\n');
                out.push_str(&indent.repeat(d));
            }
        };
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            if in_str {
                out.push(c);
                (esc, in_str) = (!esc && c == '\\', esc || c != '"');
                continue;
            }
            match c {
                '"' => (out.push(c), in_str = true).1,
                '{' | '[' => {
                    out.push(c);
                    // Objet ou tableau vide : reste sur une ligne.
                    while chars.peek().is_some_and(|c| c.is_whitespace()) {
                        chars.next();
                    }
                    if chars.peek().is_some_and(|&n| n == '}' || n == ']') {
                        out.push(chars.next().unwrap());
                    } else {
                        depth += 1;
                        nl(&mut out, depth);
                    }
                }
                '}' | ']' => {
                    depth -= 1;
                    nl(&mut out, depth);
                    out.push(c);
                }
                ',' => {
                    out.push(c);
                    nl(&mut out, depth);
                }
                ':' => out.push_str(if indent.is_empty() { ":" } else { ": " }),
                c if c.is_whitespace() => {}
                c => out.push(c),
            }
        }
        Some(out)
    }

    pub fn json_pretty(s: &str) -> Option<String> {
        json(s, "    ")
    }

    pub fn json_minify(s: &str) -> Option<String> {
        json(s, "")
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn round_trips() {
            for s in ["", "a", "ab", "abc", "Hé, ça va ? ✓"] {
                assert_eq!(base64_decode(&base64_encode(s).unwrap()).as_deref(), Some(s));
                assert_eq!(url_decode(&url_encode(s).unwrap()).as_deref(), Some(s));
            }
            assert_eq!(base64_encode("Man").as_deref(), Some("TWFu"));
            assert_eq!(base64_encode("Ma").as_deref(), Some("TWE="));
            assert_eq!(base64_decode("TWE").as_deref(), Some("Ma"));
            assert_eq!(base64_decode("@@"), None);
            assert_eq!(url_encode("a b/é").as_deref(), Some("a%20b%2F%C3%A9"));
            assert_eq!(url_decode("a+b%2").as_deref(), None);
        }

        #[test]
        fn json_keeps_key_order_and_strings() {
            let src = r#"{"z":1,"a":[1, 2,{}],"s":"x, {y}: \"q\"","e":[]}"#;
            let pretty = json_pretty(src).unwrap();
            assert_eq!(pretty, "{\n    \"z\": 1,\n    \"a\": [\n        1,\n        2,\n        {}\n    ],\n    \"s\": \"x, {y}: \\\"q\\\"\",\n    \"e\": []\n}");
            assert_eq!(json_minify(&pretty).unwrap(), r#"{"z":1,"a":[1,2,{}],"s":"x, {y}: \"q\"","e":[]}"#);
            assert_eq!(json_pretty("{oops}"), None);
        }
    }
}
