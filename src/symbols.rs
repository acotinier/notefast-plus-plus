//! Liste des fonctions : symboles (fonctions, types, classes, titres Markdown) trouvés par des
//! expressions régulières par famille de langages, comme la « Function List » de Notepad++.
// ponytail: regex ligne par ligne, pas d'analyse syntaxique ; une signature sur plusieurs lignes
// n'est vue que par sa première ligne.

use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq)]
pub struct Sym {
    pub line: usize,
    /// Position (octets) du nom dans la ligne.
    pub col: usize,
    pub name: String,
    pub kind: Kind,
    /// Indentation (ou niveau du titre) : sert à montrer l'imbrication.
    pub depth: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Function,
    Type,
    Module,
    Heading,
}

impl Kind {
    pub fn icon(self) -> &'static str {
        match self {
            Kind::Function => "ƒ",
            Kind::Type => "T",
            Kind::Module => "M",
            Kind::Heading => "#",
        }
    }
}

struct Rule {
    re: Regex,
    kind: Kind,
}

fn rule(re: &str, kind: Kind) -> Rule {
    Rule { re: Regex::new(re).unwrap(), kind }
}

/// Le groupe nommé `n` est le nom du symbole.
static RUST: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let vis = r"^\s*(?:pub(?:\([^)]*\))?\s+)?";
    vec![
        rule(&format!(r#"{vis}(?:(?:const|async|unsafe|extern\s+"[^"]*")\s+)*fn\s+(?P<n>\w+)"#), Kind::Function),
        rule(&format!(r"{vis}(?:struct|enum|union|trait|type)\s+(?P<n>\w+)"), Kind::Type),
        rule(r"^\s*(?:unsafe\s+)?impl(?:<[^>]*>)?\s+(?P<n>[^{]+?)\s*(?:where\b.*)?\{?\s*$", Kind::Type),
        rule(&format!(r"{vis}mod\s+(?P<n>\w+)"), Kind::Module),
        rule(r"^\s*macro_rules!\s*(?P<n>\w+)", Kind::Function),
    ]
});

static PYTHON: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    vec![rule(r"^\s*(?:async\s+)?def\s+(?P<n>\w+)", Kind::Function), rule(r"^\s*class\s+(?P<n>\w+)", Kind::Type)]
});

static JS: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let ex = r"^\s*(?:export\s+)?(?:default\s+)?";
    vec![
        rule(&format!(r"{ex}(?:async\s+)?function\s*\*?\s*(?P<n>\w+)"), Kind::Function),
        rule(&format!(r"{ex}(?:abstract\s+)?(?:class|interface|enum|type)\s+(?P<n>\w+)"), Kind::Type),
        rule(&format!(r"{ex}(?:const|let|var)\s+(?P<n>\w+)\s*(?::[^=]+)?=\s*(?:async\s*)?(?:function\b|\([^)]*\)\s*(?::[^=]+)?=>|\w+\s*=>)"), Kind::Function),
        // Méthode de classe : « nom(…) { » indenté, hors mots-clés.
        rule(r"^\s+(?:(?:public|private|protected|static|async|get|set|override|readonly)\s+)*(?P<n>[A-Za-z_$][\w$]*)\s*\([^)]*\)\s*(?::\s*[^{]+)?\{\s*$", Kind::Function),
    ]
});

static GO: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    vec![rule(r"^func\s+(?:\([^)]*\)\s*)?(?P<n>\w+)", Kind::Function), rule(r"^type\s+(?P<n>\w+)\s+(?:struct|interface)", Kind::Type)]
});

/// C, C++, C#, Java, PHP, Kotlin… : types, puis « type nom(…) » sans « ; » final.
static CLIKE: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    vec![
        rule(
            r"^\s*(?:(?:public|private|protected|internal|static|abstract|final|sealed|partial|export|data|open)\s+)*(?:class|struct|interface|enum|namespace|record|trait|object)\s+(?P<n>[\w:]+)",
            Kind::Type,
        ),
        rule(r"^\s*(?:(?:public|private|protected|static|final|abstract)\s+)*function\s+&?(?P<n>\w+)", Kind::Function),
        rule(r"^\s*fun\s+(?:<[^>]*>\s*)?(?:[\w.]+\.)?(?P<n>\w+)", Kind::Function),
        rule(r"^\s*(?:[\w:<>,\*&\[\]]+\s+)+[\*&]*(?P<n>[A-Za-z_~][\w:~]*)\s*\([^;]*$", Kind::Function),
    ]
});

static MARKDOWN: LazyLock<Vec<Rule>> = LazyLock::new(|| vec![rule(r"^(?P<h>#{1,6})\s+(?P<n>.+?)\s*#*\s*$", Kind::Heading)]);

/// Mots qui ressemblent à un appel de fonction dans les règles C-like.
const NOT_NAMES: &[&str] = &["if", "for", "while", "switch", "return", "else", "catch", "sizeof", "new", "delete", "do", "throw", "case", "using", "typedef", "elif", "with"];

fn rules_for(lang: &str) -> Option<&'static [Rule]> {
    let l = lang.to_lowercase();
    Some(match () {
        _ if l == "rust" => &RUST,
        _ if l.starts_with("python") || l == "cython" => &PYTHON,
        _ if l.contains("javascript") || l.contains("typescript") || l == "jsx" || l == "tsx" => &JS,
        _ if l == "go" => &GO,
        _ if l.starts_with("markdown") => &MARKDOWN,
        _ if ["c", "c++", "c#", "java", "php", "kotlin", "objective-c", "objective-c++", "scala", "swift", "dart", "groovy", "d"].contains(&l.as_str()) => &CLIKE,
        _ => return None,
    })
}

pub fn supported(lang: &str) -> bool {
    rules_for(lang).is_some()
}

pub fn extract(text: &str, lang: &str) -> Vec<Sym> {
    let Some(rules) = rules_for(lang) else { return vec![] };
    let mut out = vec![];
    let mut in_fence = false;
    for (line, l) in text.split('\n').enumerate() {
        if l.len() > 2000 {
            continue;
        }
        if lang.to_lowercase().starts_with("markdown") && l.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let t = l.trim_start();
        if t.starts_with("//") || t.starts_with('*') || t.starts_with("/*") || (t.starts_with('#') && !lang.to_lowercase().starts_with("markdown")) {
            continue;
        }
        for r in rules {
            let Some(c) = r.re.captures(l) else { continue };
            let m = c.name("n").unwrap();
            let name = m.as_str().trim();
            if name.is_empty() || NOT_NAMES.contains(&name) {
                continue;
            }
            let depth = match c.name("h") {
                Some(h) => h.as_str().len() - 1,
                None => l.len() - t.len(),
            };
            out.push(Sym { line, col: m.start(), name: name.to_string(), kind: r.kind, depth });
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str, lang: &str) -> Vec<(usize, String)> {
        extract(text, lang).into_iter().map(|s| (s.line, s.name)).collect()
    }

    #[test]
    fn rust() {
        let src = "pub struct A;\nimpl<T> Foo for Bar<T> {\n    pub(crate) async fn go(&self) {}\n    // fn commented()\n}\nmod m {\n    const fn k() {}\n}\nlet x = f(1);\n";
        assert_eq!(names(src, "Rust"), [(0, "A".into()), (1, "Foo for Bar<T>".into()), (2, "go".into()), (5, "m".into()), (6, "k".into())]);
        let s = &extract(src, "Rust")[2];
        assert_eq!((s.col, s.depth, s.kind), (24, 4, Kind::Function));
    }

    #[test]
    fn python_js_c_markdown() {
        assert_eq!(names("class A:\n    def f(self):\n        pass\nasync def g(): pass\n", "Python"), [(0, "A".into()), (1, "f".into()), (3, "g".into())]);
        let js = "export default async function main() {}\nconst add = (a, b) => a + b;\nclass C {\n  render() {\n    if (x) {\n  }\n}\n";
        assert_eq!(names(js, "JavaScript"), [(0, "main".into()), (1, "add".into()), (2, "C".into()), (3, "render".into())]);
        let c = "static int add(int a, int b)\n{\n    if (a) return foo(a);\n}\nint decl(int);\nnamespace ns {\nvoid Cls::run() {\n";
        assert_eq!(names(c, "C++"), [(0, "add".into()), (5, "ns".into()), (6, "Cls::run".into())]);
        let md = "# Title\ntext\n```\n# not a title\n```\n## Sub ##\n";
        let m = extract(md, "Markdown");
        assert_eq!(m.iter().map(|s| (s.line, s.name.as_str(), s.depth)).collect::<Vec<_>>(), [(0, "Title", 0), (5, "Sub", 1)]);
        assert!(extract("x", "Plain Text").is_empty());
    }
}
