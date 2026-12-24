//! Coloration du texte Markdown d'une checklist (mode « Texte ») : découpe chaque ligne en
//! morceaux typés. Les couleurs sont choisies par l'interface ; ce module ne connaît que
//! les rôles, et il lit les lignes avec les mêmes règles que le format (`markdown`).

use crate::markdown::{line_kind, strip_marks};
use crate::model::{ItemKind, LineKind, State};
use std::ops::Range;

/// Rôle d'un morceau de texte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Texte ordinaire.
    Plain,
    /// Marque de titre `#` et texte du titre.
    HeadingMark,
    Heading,
    /// Indentation et puce `- `.
    Bullet,
    /// Case `[ ]` / `( )`, avec l'état qu'elle porte.
    Box(State),
    /// Libellé d'une case ou d'un champ.
    Label,
    /// Note ou contenu d'un champ `{…}`.
    Note,
    /// `<!-- noprint -->`.
    NoPrint,
    /// Bloc de code et ses clôtures.
    Code,
    /// Ligne de tableau.
    Table,
    /// Séparateur `---`.
    Rule,
}

/// Morceaux typés de tout le texte (positions en octets, dans l'ordre, sans trou).
pub fn spans(text: &str) -> Vec<(Range<usize>, Role)> {
    let mut out = Vec::new();
    let mut in_code = false;
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let fence = body.trim_start().starts_with("```") || body.trim_start().starts_with("~~~");
        if fence || in_code {
            if fence {
                in_code = !in_code;
            }
            push(&mut out, start..start + body.len(), Role::Code);
        } else {
            line_spans(body, start, &mut out);
        }
        // Fin de ligne : texte ordinaire (garde les morceaux contigus).
        push(&mut out, start + body.len()..start + line.len(), Role::Plain);
        start += line.len();
    }
    out
}

fn push(out: &mut Vec<(Range<usize>, Role)>, r: Range<usize>, role: Role) {
    if r.is_empty() {
        return;
    }
    // Deux morceaux voisins du même rôle n'en font qu'un.
    if let Some((last, last_role)) = out.last_mut() {
        if *last_role == role && last.end == r.start {
            last.end = r.end;
            return;
        }
    }
    out.push((r, role));
}

/// Morceaux d'une ligne hors bloc de code ; `at` : position de la ligne dans le texte.
fn line_spans(raw: &str, at: usize, out: &mut Vec<(Range<usize>, Role)>) {
    let end = at + raw.len();
    // Marque « ne pas imprimer » en fin de ligne.
    let trimmed_end = raw.trim_end();
    // Marques de fin de ligne (ne pas imprimer, type de champ, avancement) : même rôle, discret.
    let (body_len, _) = strip_marks(raw);
    // Les espaces avant la première marque restent du texte ordinaire.
    let noprint = (body_len < trimmed_end.len()).then(|| {
        let first = trimmed_end[body_len..].find('<').map_or(body_len, |i| body_len + i);
        at + first..at + trimmed_end.len()
    });
    let body = &raw[..body_len];
    // Ancienne note « > … » sous une tâche.
    if raw.starts_with(char::is_whitespace) && raw.trim_start().starts_with('>') {
        push(out, at..end, Role::Note);
        return;
    }
    match line_kind(raw) {
        LineKind::Heading { .. } => {
            let hashes = body.len() - body.trim_start().len() + body.trim_start().chars().take_while(|c| *c == '#').count();
            push(out, at..at + hashes, Role::HeadingMark);
            push(out, at + hashes..at + body_len, Role::Heading);
        }
        LineKind::Item(it) => {
            let mut pos = it.prefix.len().min(body_len);
            let heading_field = it.prefix.trim_start().starts_with('#');
            push(out, at..at + pos, if heading_field { Role::HeadingMark } else { Role::Bullet });
            if !matches!(it.kind, ItemKind::Field) {
                let close = if matches!(it.kind, ItemKind::Task(_)) { ']' } else { ')' };
                if let Some(c) = body[pos..].find(close) {
                    push(out, at + pos..at + pos + c + 1, Role::Box(it.kind.state("")));
                    pos += c + 1;
                }
            }
            // Note : de la première accolade jusqu'à la fin (même règle que le format).
            let note_at = body.trim_end().ends_with('}').then(|| body[pos..].find('{').map(|n| pos + n)).flatten();
            match note_at {
                Some(n) => {
                    push(out, at + pos..at + n, Role::Label);
                    push(out, at + n..at + body_len, Role::Note);
                }
                None => push(out, at + pos..at + body_len, Role::Label),
            }
        }
        LineKind::TableRow => push(out, at..at + body_len, Role::Table),
        LineKind::Rule => push(out, at..at + body_len, Role::Rule),
        LineKind::Code => push(out, at..at + body_len, Role::Code),
        LineKind::Images { .. } => push(out, at..at + body_len, Role::Note),
        LineKind::Blank | LineKind::Text => push(out, at..at + body_len, Role::Plain),
    }
    if let Some(r) = noprint {
        // Espace entre le texte et la marque : texte ordinaire.
        push(out, at + body_len..r.start, Role::Plain);
        push(out, r.clone(), Role::NoPrint);
        push(out, r.end..end, Role::Plain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roles(text: &str) -> Vec<(&str, Role)> {
        spans(text).into_iter().map(|(r, role)| (&text[r], role)).collect()
    }

    #[test]
    fn spans_cover_the_whole_text() {
        let text = "# Titre\r\n- [Validé] fait {ok} <!-- noprint -->\n```\n- [ ] code\n```\n| a |\n---\nlibre é\n";
        let s = spans(text);
        assert_eq!(s.first().unwrap().0.start, 0);
        assert_eq!(s.last().unwrap().0.end, text.len());
        assert!(s.windows(2).all(|w| w[0].0.end == w[1].0.start));
    }

    #[test]
    fn item_parts_are_typed() {
        assert_eq!(
            roles("  - [En cours] Vérifier {RAS} <!-- noprint -->"),
            vec![("  - ", Role::Bullet), ("[En cours]", Role::Box(State::Progress)), (" Vérifier ", Role::Label), ("{RAS}", Role::Note), (" ", Role::Plain), ("<!-- noprint -->", Role::NoPrint)]
        );
        assert_eq!(roles("- (Pas OK) x"), vec![("- ", Role::Bullet), ("(Pas OK)", Role::Box(State::Nok)), (" x", Role::Label)]);
        assert_eq!(roles("### Client {ACME}"), vec![("### ", Role::HeadingMark), ("Client ", Role::Label), ("{ACME}", Role::Note)]);
    }

    #[test]
    fn headings_code_and_others() {
        assert_eq!(roles("## Section\n"), vec![("##", Role::HeadingMark), (" Section", Role::Heading), ("\n", Role::Plain)]);
        let r = roles("```\n- [ ] pas une case\n```");
        assert!(r.iter().all(|(t, role)| *role == Role::Code || *t == "\n"), "{r:?}");
        assert_eq!(roles("| a | b |"), vec![("| a | b |", Role::Table)]);
        assert_eq!(roles("---"), vec![("---", Role::Rule)]);
        assert_eq!(roles("- [lien](x) texte"), vec![("- [lien](x) texte", Role::Plain)]);
    }
}
