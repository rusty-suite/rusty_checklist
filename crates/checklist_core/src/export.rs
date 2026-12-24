//! Exports d'une checklist. Chaque format est une fonction pure `Document → contenu`,
//! pour en ajouter facilement (PDF, DOCX, CSV… : voir le cahier des charges, § 7).
//!
//! Le rapport ne contient que les lignes imprimables : sans `<!-- noprint -->` (sur un
//! titre, toute sa section est retirée) et, comme dans `checklist.html`, sans les choix
//! restés vides.

use crate::markdown;
use crate::model::{ChoiceStatus, Document, ItemKind, LineKind, State};

/// Formats d'export disponibles (extension, clé de texte du nom).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Markdown,
    Html,
    /// PDF identique à la vue « Pages » (voir `pdf`) ; construit par `App::export`, qui
    /// dispose des polices de l'interface.
    Pdf,
}

impl Format {
    pub const ALL: [Format; 3] = [Format::Pdf, Format::Html, Format::Markdown];

    pub fn extension(self) -> &'static str {
        match self {
            Format::Markdown => "md",
            Format::Html => "html",
            Format::Pdf => "pdf",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Format::Markdown => "export.markdown",
            Format::Html => "export.html",
            Format::Pdf => "export.pdf",
        }
    }
}

/// Libellés traduits utilisés dans les exports (aucun texte en dur dans ce module).
pub struct Labels<'a> {
    pub state: &'a dyn Fn(State) -> String,
    pub generated: String,
}

pub fn render(doc: &Document, format: Format, labels: &Labels) -> String {
    match format {
        Format::Markdown => markdown::write(doc),
        Format::Html | Format::Pdf => html(doc, labels),
    }
}

/// Lignes du rapport : index des lignes à garder.
pub fn printable(doc: &Document) -> Vec<usize> {
    printable_lines(doc, false)
}

/// Lignes imprimées ; `keep_unanswered` : garder aussi les choix pas encore répondus
/// (aperçu d'impression en mode Remplir : on doit encore pouvoir les remplir).
pub fn printable_lines(doc: &Document, keep_unanswered: bool) -> Vec<usize> {
    let mut keep = Vec::new();
    // Niveau du titre retiré en cours : ses sous-titres et lignes sont retirés aussi.
    let mut hidden_level: Option<u8> = None;
    for (i, line) in doc.lines.iter().enumerate() {
        if let LineKind::Heading { level, noprint, .. } = &line.kind {
            if hidden_level.is_some_and(|h| *level <= h) {
                hidden_level = None;
            }
            if hidden_level.is_none() && *noprint {
                hidden_level = Some(*level);
            }
        }
        if hidden_level.is_some() {
            continue;
        }
        let drop = match &line.kind {
            LineKind::Item(it) => it.noprint || (!keep_unanswered && it.kind == ItemKind::Choice(ChoiceStatus::Todo)),
            LineKind::Images { noprint, .. } => *noprint,
            // Paragraphe marqué : la marque est gardée dans le texte brut (pas de champ à part).
            LineKind::Text => crate::markdown::strip_marks(&line.raw).1.noprint,
            _ => false,
        };
        if !drop {
            keep.push(i);
        }
    }
    keep
}

/// Échappe un texte pour HTML : aucune balise venant du fichier n'est interprétée.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn color(s: State) -> &'static str {
    match s {
        State::Todo => "#9aa3b0",
        State::Progress => "#e08a00",
        State::Done | State::Ok => "#1f9d55",
        State::Cancel | State::Nok => "#d0383b",
    }
}

/// Rapport HTML autonome (une page, styles en ligne, aucun script).
fn html(doc: &Document, labels: &Labels) -> String {
    let title = escape(doc.title().unwrap_or("Checklist"));
    let mut body = String::new();
    let mut in_list = false;
    for i in printable(doc) {
        let line = &doc.lines[i];
        let is_item = matches!(line.kind, LineKind::Item(_));
        if in_list && !is_item {
            body.push_str("</ul>\n");
            in_list = false;
        }
        match &line.kind {
            LineKind::Heading { level, text, .. } => body.push_str(&format!("<h{level}>{}</h{level}>\n", escape(text))),
            LineKind::Item(it) => {
                if !in_list {
                    body.push_str("<ul>\n");
                    in_list = true;
                }
                let state = it.kind.state(&it.note);
                let note = if it.note.is_empty() { String::new() } else { format!(" <em>{}</em>", escape(&it.note)) };
                match it.kind {
                    ItemKind::Field => body.push_str(&format!("<li><strong>{}</strong> : {}</li>\n", escape(&it.label), escape(&it.note))),
                    _ => body.push_str(&format!(
                        "<li><span class=\"tag\" style=\"color:{c};border-color:{c}\">{s}</span> {l}{note}</li>\n",
                        c = color(state),
                        s = escape(&(labels.state)(state)),
                        l = escape(&it.label),
                    )),
                }
            }
            LineKind::Text => body.push_str(&format!("<p>{}</p>\n", escape(line.raw.trim()))),
            LineKind::Rule => body.push_str("<hr>\n"),
            // Le rapport est une page autonome sans accès aux fichiers (CSP « default-src
            // 'none' ») : les images y figurent par leur légende.
            LineKind::Images { images, .. } => {
                for im in images {
                    let alt = if im.alt.trim().is_empty() { "—" } else { im.alt.trim() };
                    body.push_str(&format!("<p><em>[{}]</em></p>\n", escape(alt)));
                }
            }
            LineKind::TableRow | LineKind::Code => body.push_str(&format!("<pre>{}</pre>\n", escape(&line.raw))),
            LineKind::Blank => {}
        }
    }
    if in_list {
        body.push_str("</ul>\n");
    }
    format!(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n\
         <title>{title}</title>\n<style>body{{font:15px/1.5 system-ui,sans-serif;max-width:900px;margin:24px auto;padding:0 16px;color:#1d2330}}\
         ul{{list-style:none;padding-left:0}}li{{padding:3px 0}}.tag{{display:inline-block;min-width:70px;font-size:12px;border:1px solid;border-radius:8px;padding:0 6px;margin-right:6px;text-align:center}}\
         em{{color:#6b7280}}pre{{margin:0;font-size:13px}}footer{{margin-top:24px;font-size:12px;color:#6b7280}}</style></head>\n\
         <body>\n{body}<footer>{}</footer>\n</body></html>\n",
        escape(&labels.generated)
    )
}

#[cfg(test)]
mod tests {

    #[test]
    fn unanswered_choices_stay_while_filling_but_not_in_print() {
        let d = crate::markdown::parse("# T
- ( ) Choix {commentaire}
- (OK) Fait
- [ ] Cachee <!-- noprint -->
");
        assert_eq!(printable(&d), vec![0, 2]);
        assert_eq!(printable_lines(&d, true), vec![0, 1, 2]);
    }

    use super::*;
    use crate::markdown::parse;

    fn labels() -> Labels<'static> {
        Labels { state: &|s| format!("{s:?}"), generated: "test".into() }
    }

    #[test]
    fn report_skips_noprint_sections_and_empty_choices() {
        let d = parse("# T\n## A\n- [ ] a\n- ( ) vide\n- (OK) oui\n## Cachée <!-- noprint -->\n- [ ] x\n### Sous\n- [ ] y\n## B\n- [Validé] b\n");
        let lines: Vec<String> = printable(&d).iter().map(|i| d.lines[*i].raw.clone()).collect();
        assert!(lines.iter().any(|l| l.contains("oui")));
        assert!(!lines.iter().any(|l| l.contains("vide") || l.contains("- [ ] x") || l.contains("- [ ] y")));
        assert!(lines.iter().any(|l| l.contains("[Validé] b")));
    }

    #[test]
    fn html_escapes_everything_from_the_file() {
        let d = parse("# <script>alert(1)</script>\n- [ ] <img src=x onerror=alert(1)> {\"><b>}\n");
        let out = render(&d, Format::Html, &labels());
        assert!(!out.contains("<script>") && !out.contains("<img") && !out.contains("<b>"));
        assert!(out.contains("&lt;script&gt;") && out.contains("Content-Security-Policy"));
    }
}
