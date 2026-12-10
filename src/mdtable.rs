//! Tableaux Markdown alignés : `| a | bb |` devient des colonnes de même largeur, la ligne
//! `|---|` garde ses alignements (`:--`, `--:`, `:-:`).

pub fn is_row(line: &str) -> bool {
    line.trim_start().starts_with('|')
}

/// Cellules d'une ligne, sans les barres du bord ; `\|` reste dans la cellule.
pub fn cells(line: &str) -> Vec<String> {
    let s = line.trim();
    let s = s.strip_prefix('|').unwrap_or(s);
    let s = if s.ends_with('|') && !s.ends_with("\\|") { &s[..s.len() - 1] } else { s };
    let (mut out, mut cur, mut esc) = (vec![], String::new(), false);
    for c in s.chars() {
        if c == '|' && !esc {
            out.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
        esc = c == '\\' && !esc;
    }
    out.push(cur.trim().to_string());
    out
}

fn is_sep(c: &[String]) -> bool {
    c.iter().all(|s| {
        let t = s.trim_start_matches(':').trim_end_matches(':');
        !t.is_empty() && t.chars().all(|c| c == '-')
    })
}

fn width(s: &str) -> usize {
    crate::editor::dwidth(s.chars())
}

/// Lignes alignées, et largeur de chaque colonne.
pub fn align(lines: &[String]) -> (Vec<String>, Vec<usize>) {
    let rows: Vec<Vec<String>> = lines.iter().map(|l| cells(l)).collect();
    let n = rows.iter().map(Vec::len).max().unwrap_or(1);
    let mut w = vec![3; n];
    for r in rows.iter().filter(|r| !is_sep(r)) {
        for (i, c) in r.iter().enumerate() {
            w[i] = w[i].max(width(c));
        }
    }
    let out = rows
        .iter()
        .map(|r| {
            let sep = is_sep(r);
            let cols = (0..n).map(|i| {
                let c = r.get(i).map_or("", String::as_str);
                if sep {
                    let c = if c.is_empty() { "-" } else { c };
                    let (l, rt) = (c.starts_with(':'), c.ends_with(':') && c.len() > 1);
                    format!("{}{}{}", if l { ":" } else { "" }, "-".repeat(w[i] - l as usize - rt as usize), if rt { ":" } else { "" })
                } else {
                    format!("{c}{}", " ".repeat(w[i] - width(c)))
                }
            });
            format!("| {} |", cols.collect::<Vec<_>>().join(" | "))
        })
        .collect();
    (out, w)
}

/// Ligne de séparation : on ne s'y arrête pas avec Tab.
pub fn is_sep_line(line: &str) -> bool {
    is_sep(&cells(line))
}

/// Colonne (en caractères) où commence la cellule `c` d'une ligne alignée.
pub fn cell_start(w: &[usize], c: usize) -> usize {
    2 + w[..c].iter().map(|x| x + 3).sum::<usize>()
}

/// Cellule où se trouve la colonne `col` (barres non échappées avant elle).
pub fn cell_at(line: &str, col: usize) -> usize {
    let (mut n, mut esc) = (0usize, false);
    for c in line.chars().take(col) {
        if c == '|' && !esc {
            n += 1;
        }
        esc = c == '\\' && !esc;
    }
    n.saturating_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligns_and_keeps_alignment_marks() {
        let l: Vec<String> = ["|Nom|Qté|", "|:-|-:|", "| pommes | 12 |", "|a\\|b|"].iter().map(|s| s.to_string()).collect();
        let (out, w) = align(&l);
        assert_eq!(out, ["| Nom    | Qté |", "| :----- | --: |", "| pommes | 12  |", "| a\\|b   |     |"]);
        assert_eq!(w, [6, 3]);
        assert_eq!(cell_start(&w, 1), 11);
        assert_eq!(cell_at(&out[2], 12), 1);
        assert_eq!(cell_at(&out[2], 3), 0);
        assert!(is_sep_line(&out[1]) && !is_sep_line(&out[0]));
    }
}
