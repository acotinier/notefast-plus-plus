//! Calculs dans le texte : `12*3 + 4/2` évalué par F9, et somme des nombres sélectionnés
//! (affichée dans la barre d'état, comme dans un tableur).

/// Valeur d'une expression : + - * / ^ ( ), `20%` (= 0,2), × ÷, virgule ou point décimal.
pub fn eval(s: &str) -> Option<f64> {
    let s = s.trim().trim_end_matches('=').trim();
    let mut p = Parser { c: s.chars().filter(|c| !c.is_whitespace() && *c != '\u{a0}' && *c != '\u{202f}').collect(), i: 0 };
    let v = p.expr()?;
    (p.i == p.c.len() && v.is_finite()).then_some(v)
}

struct Parser {
    c: Vec<char>,
    i: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.c.get(self.i).copied()
    }

    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        while let Some(op @ ('+' | '-')) = self.peek() {
            self.i += 1;
            let r = self.term()?;
            v = if op == '+' { v + r } else { v - r };
        }
        Some(v)
    }

    fn term(&mut self) -> Option<f64> {
        let mut v = self.unary()?;
        while let Some(op @ ('*' | '/' | '×' | '÷')) = self.peek() {
            self.i += 1;
            let r = self.unary()?;
            v = if matches!(op, '*' | '×') { v * r } else { v / r };
        }
        Some(v)
    }

    fn power(&mut self) -> Option<f64> {
        let b = self.percent()?;
        if self.peek() == Some('^') {
            self.i += 1;
            return Some(b.powf(self.unary()?));
        }
        Some(b)
    }

    fn unary(&mut self) -> Option<f64> {
        match self.peek()? {
            '-' => {
                self.i += 1;
                Some(-self.unary()?)
            }
            '+' => {
                self.i += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn percent(&mut self) -> Option<f64> {
        let mut v = self.primary()?;
        while self.peek() == Some('%') {
            self.i += 1;
            v /= 100.0;
        }
        Some(v)
    }

    fn primary(&mut self) -> Option<f64> {
        if self.peek()? == '(' {
            self.i += 1;
            let v = self.expr()?;
            (self.peek() == Some(')')).then(|| self.i += 1)?;
            return Some(v);
        }
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.' || c == ',') {
            self.i += 1;
        }
        number(&self.c[start..self.i].iter().collect::<String>())
    }
}

/// « 2,5 » ou « 2.5 » ; un seul séparateur décimal.
fn number(s: &str) -> Option<f64> {
    if s.is_empty() || s.matches([',', '.']).count() > 1 {
        return None;
    }
    s.replace(',', ".").parse().ok()
}

/// Le calcul à la fin d'une ligne : « Total : 12*3 » → « 12*3 ».
pub fn tail_expr(line: &str) -> &str {
    let keep = |c: char| c.is_ascii_digit() || " .,+-*/()%^×÷\u{a0}\u{202f}".contains(c);
    let t = line.trim_end().trim_end_matches('=').trim_end();
    let start = t.char_indices().rev().take_while(|&(_, c)| keep(c)).last().map_or(t.len(), |(i, _)| i);
    t[start..].trim()
}

/// Résultat lisible : entier sans décimales, sinon au plus 10 décimales utiles ; virgule si
/// le calcul en utilisait une.
pub fn format(v: f64, comma: bool) -> String {
    let mut s = if v.fract() == 0.0 && v.abs() < 1e15 { format!("{v:.0}") } else { format!("{v:.10}").trim_end_matches('0').trim_end_matches('.').to_string() };
    if s == "-0" {
        s = "0".into();
    }
    if comma { s.replace('.', ",") } else { s }
}

/// Les nombres d'une sélection, si elle ne contient que des nombres (au moins deux) : une colonne
/// de montants, des valeurs séparées par des espaces ou des points-virgules. Symboles € $ % tolérés.
pub fn numbers(s: &str) -> Option<Vec<f64>> {
    let v: Option<Vec<f64>> = s
        .split(|c: char| c.is_whitespace() || c == ';' || c == '|')
        .map(|t| t.trim_matches(['€', '$', '£', '%']))
        .filter(|t| !t.is_empty())
        .map(|t| {
            let (neg, t) = t.strip_prefix('-').map_or((false, t), |r| (true, r));
            number(t).map(|n| if neg { -n } else { n })
        })
        .collect();
    v.filter(|v| v.len() >= 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressions() {
        assert_eq!(eval("12*3 + 4/2"), Some(38.0));
        assert_eq!(eval("(1+2)*3"), Some(9.0));
        assert_eq!(eval("2^3^2"), Some(512.0));
        assert_eq!(eval("-2^2"), Some(-4.0));
        assert_eq!(eval("2,5 × 4 ="), Some(10.0));
        assert_eq!(eval("200 * 15%"), Some(30.0));
        assert_eq!(eval("1 000 + 1"), Some(1001.0), "espaces de milliers ignorés");
        assert_eq!(eval("1/0"), None);
        assert_eq!(eval("2 +"), None);
        assert_eq!(eval("abc"), None);
        assert_eq!(eval("1.2.3"), None);
    }

    #[test]
    fn line_tail_and_format() {
        assert_eq!(tail_expr("Total : 12*3 ="), "12*3");
        assert_eq!(tail_expr("prix 2,5*4"), "2,5*4");
        assert_eq!(format(36.0, false), "36");
        assert_eq!(format(0.1 + 0.2, false), "0.3");
        assert_eq!(format(2.5, true), "2,5");
        assert_eq!(format(1.0 / 3.0, false), "0.3333333333");
    }

    #[test]
    fn selected_numbers() {
        assert_eq!(numbers("12\n30,5\n-2.5"), Some(vec![12.0, 30.5, -2.5]));
        assert_eq!(numbers("10 € ; 20 €"), Some(vec![10.0, 20.0]));
        assert_eq!(numbers("42"), None, "un seul nombre : rien à additionner");
        assert_eq!(numbers("12 pommes"), None);
        assert_eq!(numbers("2026-12-10 3"), None);
    }
}
