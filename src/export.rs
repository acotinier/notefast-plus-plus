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

#[cfg(test)]
mod tests {
    use super::*;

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
