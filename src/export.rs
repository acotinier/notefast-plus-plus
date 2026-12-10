//! Document en HTML colorié, numéros de ligne compris : sert à l'export et à l'impression
//! (le navigateur imprime la page : aperçu, marges, imprimante PDF… sans code d'impression ici).

use syntect::easy::HighlightLines;
use syntect::highlighting::Theme;
use syntect::html::{IncludeBackground, styled_line_to_highlighted_html};
use syntect::parsing::SyntaxSet;

pub fn html(text: &str, title: &str, ss: &SyntaxSet, lang: &str, theme: &Theme, print: bool) -> String {
    let syntax = ss.find_syntax_by_name(lang).unwrap_or_else(|| ss.find_syntax_plain_text());
    let mut hl = HighlightLines::new(syntax, theme);
    let c = |c: Option<syntect::highlighting::Color>, d: &str| c.map_or(d.to_string(), |c| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b));
    let (bg, fg) = (c(theme.settings.background, "#ffffff"), c(theme.settings.foreground, "#000000"));
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let mut body = String::with_capacity(text.len() * 3);
    for line in text.split_inclusive('\n') {
        body += "<div class=l>";
        match hl.highlight_line(line, ss).ok().and_then(|r| styled_line_to_highlighted_html(&r, IncludeBackground::No).ok()) {
            // ponytail: ligne trop compliquée pour le coloriage : en clair plutôt que perdue.
            Some(h) => body += &h.replace('\n', ""),
            None => body += &esc(line.trim_end_matches('\n')),
        }
        // Pas de saut de ligne entre les blocs : dans <pre>, il ferait une ligne vide de plus.
        body += "</div>";
    }
    let script = if print { "<script>addEventListener('load', () => print())</script>" } else { "" };
    format!(
        r#"<!DOCTYPE html>
<html><head><meta charset="utf-8"><title>{title}</title>
<style>
body {{ margin: 0; background: {bg}; color: {fg}; }}
h1 {{ font: 600 13px system-ui, sans-serif; margin: 12px 16px; opacity: .7; }}
pre {{ font: 12px/1.45 Consolas, "Cascadia Mono", monospace; margin: 0 16px 16px; counter-reset: l; }}
.l {{ white-space: pre-wrap; word-break: break-all; padding-left: 5em; text-indent: -5em; min-height: 1.45em; }}
.l::before {{ counter-increment: l; content: counter(l); display: inline-block; width: 4em; margin-right: 1em; text-align: right; opacity: .45; text-indent: 0; user-select: none; }}
@media print {{ body {{ background: #fff; }} h1 {{ margin: 0 0 8px; }} pre {{ margin: 0; }} }}
</style>{script}</head>
<body><h1>{title}</h1><pre>{body}</pre></body></html>
"#,
        title = esc(title)
    )
}

/// Markdown rendu (titres, listes, tableaux, cases) sur une page claire. `base` : dossier
/// du fichier, pour les images aux chemins relatifs.
pub fn markdown(text: &str, title: &str, base: Option<&std::path::Path>, print: bool) -> String {
    use pulldown_cmark::{Options, Parser};
    let opts = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_FOOTNOTES;
    let mut body = String::with_capacity(text.len() * 2);
    pulldown_cmark::html::push_html(&mut body, Parser::new_ext(text, opts));
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let base = base.map_or(String::new(), |d| format!("<base href=\"file:///{}/\">", esc(&d.to_string_lossy().replace('\\', "/"))));
    let script = if print { "<script>addEventListener('load', () => print())</script>" } else { "" };
    format!(
        r#"<!DOCTYPE html>
<html><head><meta charset="utf-8"><title>{title}</title>{base}
<style>
body {{ font: 15px/1.6 "Segoe UI", system-ui, sans-serif; color: #1f2328; max-width: 46em; margin: 32px auto; padding: 0 24px; }}
h1, h2 {{ border-bottom: 1px solid #d8dee4; padding-bottom: .3em; }}
code {{ font: 13px Consolas, "Cascadia Mono", monospace; background: #f3f4f6; padding: .1em .3em; border-radius: 4px; }}
pre {{ background: #f6f8fa; padding: 12px 16px; border-radius: 6px; overflow-x: auto; }}
pre code {{ background: none; padding: 0; }}
table {{ border-collapse: collapse; }} th, td {{ border: 1px solid #d0d7de; padding: 4px 12px; }} th {{ background: #f6f8fa; }}
blockquote {{ margin: 0; padding: 0 1em; color: #59636e; border-left: 4px solid #d0d7de; }}
img {{ max-width: 100%; }} li:has(> input) {{ list-style: none; }} li > input {{ margin: 0 .4em 0 -1.4em; }}
@media print {{ body {{ margin: 0; max-width: none; }} }}
</style>{script}</head>
<body>{body}</body></html>
"#,
        title = esc(title)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_is_rendered() {
        let h = markdown("# Titre\n\n- [x] fait\n\n| a | b |\n|---|---|\n| 1 | 2 |\n", "n<1>.md", Some(std::path::Path::new("C:\\docs")), false);
        assert!(h.contains("<h1>Titre</h1>") && h.contains("<table>") && h.contains("checkbox") && h.contains("file:///C:/docs/"));
        assert!(h.contains("<title>n&lt;1&gt;.md</title>") && !h.contains("print()"));
    }

    #[test]
    fn colored_html_with_escaping() {
        let ss = two_face::syntax::extra_newlines();
        let themes = syntect::highlighting::ThemeSet::load_defaults();
        let h = html("fn main() {\n    let a = 1 < 2;\n}", "a<b>.rs", &ss, "Rust", &themes.themes["InspiredGitHub"], true);
        assert_eq!(h.matches("<div class=l>").count(), 3);
        assert!(h.contains("&lt;") && !h.contains("1 < 2") && h.contains("<title>a&lt;b&gt;.rs</title>"));
        assert!(h.contains("<span style=\"") && h.contains("print()"));
    }
}
