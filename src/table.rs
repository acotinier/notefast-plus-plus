//! Vue tableau des CSV/TSV : découpage en cellules (guillemets, séparateur dans un champ, retours
//! à la ligne dans un champ, `""`), en gardant la position de chaque cellule dans le texte pour
//! pouvoir la modifier sur place.

/// Une cellule : son texte (sans guillemets) et sa zone `a..b` dans le document, en caractères.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub a: usize,
    pub b: usize,
    pub text: String,
}

/// Séparateur : tabulation pour .tsv, sinon le plus fréquent de `,` `;` tab sur la 1re ligne
/// (les exports Excel en français utilisent `;`).
pub fn detect(first_line: &str, ext: &str) -> char {
    if ext.eq_ignore_ascii_case("tsv") || ext.eq_ignore_ascii_case("tab") {
        return '\t';
    }
    let mut quoted = false;
    let mut n = [0usize; 3];
    for c in first_line.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => n[0] += 1,
            ';' if !quoted => n[1] += 1,
            '\t' if !quoted => n[2] += 1,
            _ => {}
        }
    }
    let best = (0..3).max_by_key(|&i| (n[i], std::cmp::Reverse(i))).unwrap();
    [',', ';', '\t'][best]
}

pub fn parse(text: &str, sep: char) -> Vec<Vec<Cell>> {
    let mut rows = vec![];
    let mut row = vec![];
    let mut chars = text.chars().peekable();
    let mut i = 0; // position du prochain caractère
    loop {
        let a = i;
        let mut s = String::new();
        let mut quoted = false;
        // Champ entre guillemets : jusqu'au guillemet fermant ("" = guillemet littéral).
        if chars.peek() == Some(&'"') {
            quoted = true;
            chars.next();
            i += 1;
            while let Some(c) = chars.next() {
                i += 1;
                if c == '"' {
                    if chars.peek() == Some(&'"') {
                        chars.next();
                        i += 1;
                        s.push('"');
                    } else {
                        break;
                    }
                } else {
                    s.push(c);
                }
            }
        }
        // Reste du champ, jusqu'au séparateur ou à la fin de ligne.
        let (mut end, mut cr) = (None, false);
        while let Some(&c) = chars.peek() {
            if c == sep || c == '\n' {
                end = Some(c);
                break;
            }
            chars.next();
            i += 1;
            // Le \r d'une fin de ligne Windows ne fait pas partie de la cellule.
            cr = c == '\r' && chars.peek() == Some(&'\n');
            if !cr && !quoted {
                s.push(c);
            }
        }
        let b = if cr { i - 1 } else { i };
        row.push(Cell { a, b, text: s });
        match end {
            Some('\n') | None => {
                chars.next();
                i += 1;
                let blank = row.len() == 1 && row[0].text.is_empty() && !quoted;
                if !blank {
                    rows.push(std::mem::take(&mut row));
                }
                row.clear();
                if end.is_none() || chars.peek().is_none() {
                    break;
                }
            }
            _ => {
                chars.next();
                i += 1;
            }
        }
    }
    rows
}

/// Texte d'une cellule à écrire dans le fichier : entre guillemets s'il le faut.
pub fn quote(s: &str, sep: char) -> String {
    if s.contains(sep) || s.contains('"') || s.contains('\n') || s.starts_with(' ') || s.ends_with(' ') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Tri d'une colonne : nombres comparés comme nombres (virgule décimale acceptée), sinon texte
/// sans tenir compte de la casse.
pub fn cmp(x: &str, y: &str) -> std::cmp::Ordering {
    let num = |s: &str| s.trim().replace(',', ".").parse::<f64>().ok();
    match (num(x), num(y)) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        _ => x.to_lowercase().cmp(&y.to_lowercase()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(rows: &[Vec<Cell>]) -> Vec<Vec<&str>> {
        rows.iter().map(|r| r.iter().map(|c| c.text.as_str()).collect()).collect()
    }

    #[test]
    fn separators() {
        assert_eq!(detect("a,b,c", "csv"), ',');
        assert_eq!(detect("nom;prix;\"a,b\"", "csv"), ';');
        assert_eq!(detect("a\tb", "txt"), '\t');
        assert_eq!(detect("a,b", "tsv"), '\t');
        assert_eq!(detect("seul", "csv"), ',');
    }

    #[test]
    fn quoted_fields_and_positions() {
        let t = "nom,note\n\"Dupont, Jean\",\"il a dit \"\"oui\"\"\"\n\"deux\nlignes\",3\n";
        let rows = parse(t, ',');
        assert_eq!(texts(&rows), [vec!["nom", "note"], vec!["Dupont, Jean", "il a dit \"oui\""], vec!["deux\nlignes", "3"]]);
        // La zone d'une cellule couvre ses guillemets : la remplacer ne casse pas la ligne.
        let chars: Vec<char> = t.chars().collect();
        let c = &rows[1][0];
        assert_eq!(chars[c.a..c.b].iter().collect::<String>(), "\"Dupont, Jean\"");
        let c = &rows[2][1];
        assert_eq!(chars[c.a..c.b].iter().collect::<String>(), "3");
    }

    #[test]
    fn windows_line_ends_empty_cells_and_no_final_newline() {
        let t = "a;b\r\n1;\r\n;2";
        let rows = parse(t, ';');
        assert_eq!(texts(&rows), [vec!["a", "b"], vec!["1", ""], vec!["", "2"]]);
        let chars: Vec<char> = t.chars().collect();
        let c = &rows[0][1];
        assert_eq!(chars[c.a..c.b].iter().collect::<String>(), "b", "le \\r reste hors de la cellule");
        assert!(parse("", ',').is_empty());
    }

    #[test]
    fn quoting_and_sorting() {
        assert_eq!(quote("simple", ','), "simple");
        assert_eq!(quote("a,b", ','), "\"a,b\"");
        assert_eq!(quote("a,b", ';'), "a,b");
        assert_eq!(quote("dit \"oui\"", ';'), "\"dit \"\"oui\"\"\"");
        let mut v = vec!["10", "9", "2,5", "b", "A"];
        v.sort_by(|x, y| cmp(x, y));
        assert_eq!(v, ["2,5", "9", "10", "A", "b"]);
    }
}
