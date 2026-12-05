//! Lecture et écriture du format Markdown des checklists (compatible avec `checklist.html`).
//!
//! | Écrit dans le fichier | Sens |
//! |---|---|
//! | `- [ ] texte {note}` | tâche vide, avec une note |
//! | `[En cours]` `[Validé]` `[Annulé]` | états d'une tâche (lus aussi : `[x]` `[~]` `[-]` `[Fait]` `[Vide]`) |
//! | `- ( ) texte {note}` | choix vide ; `(OK)` `(Pas OK)` (lu aussi : `(KO)`, `(Oui)`, `(Non)`, `(x)`…) |
//! | `- Client {texte}` ou `### Client {texte}` | zone de texte seule |
//! | `  > Note : …` sous une tâche | ancienne forme de note, reprise puis réécrite en `{ }` |
//! | `<!-- noprint -->` en fin de ligne | ligne (ou section d'un titre) non imprimée |
//!
//! Les blocs de code ``` et le code en ligne `…` ne sont jamais interprétés.

use crate::model::{ChoiceStatus, Document, Item, ItemKind, Line, LineKind, TaskStatus};

pub const NOPRINT: &str = "<!-- noprint -->";

/// Marqueurs écrits (format de `checklist.html`).
pub fn task_mark(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::Todo => " ",
        TaskStatus::Progress => "En cours",
        TaskStatus::Done => "Validé",
        TaskStatus::Cancel => "Annulé",
    }
}

pub fn choice_mark(s: ChoiceStatus) -> &'static str {
    match s {
        ChoiceStatus::Todo => " ",
        ChoiceStatus::Ok => "OK",
        ChoiceStatus::Nok => "Pas OK",
    }
}

/// Minuscules sans accents ni espaces superflus (comparaison des marqueurs).
fn norm(s: &str) -> String {
    let folded: String = s
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'à' | 'â' => 'a',
            'î' | 'ï' => 'i',
            'ô' => 'o',
            'û' | 'ù' => 'u',
            other => other,
        })
        .collect();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_task(inner: &str) -> Option<TaskStatus> {
    match norm(inner).as_str() {
        "" | "vide" => Some(TaskStatus::Todo),
        "x" | "fait" | "valide" => Some(TaskStatus::Done),
        "~" | "en cours" => Some(TaskStatus::Progress),
        "-" | "annule" => Some(TaskStatus::Cancel),
        _ => None,
    }
}

/// Choix : vide, OK ou Pas OK. Lu aussi en oui / non (et leurs équivalents dans les langues
/// de la suite) : une liste écrite à la main avec « (Oui) » reste une case cochable au lieu
/// de devenir du texte. Écrit toujours `( )`, `(OK)`, `(Pas OK)`.
fn parse_choice(inner: &str) -> Option<ChoiceStatus> {
    match norm(inner).as_str() {
        "" | "vide" => Some(ChoiceStatus::Todo),
        "ok" | "x" | "oui" | "yes" | "ja" | "si" | "sì" | "o" | "y" => Some(ChoiceStatus::Ok),
        "pas ok" | "ko" | "non" | "no" | "nein" | "n" | "nok" | "not ok" | "nicht ok" => Some(ChoiceStatus::Nok),
        _ => None,
    }
}

/// Puce de liste en début de ligne : (préfixe avec la puce et l'espace, reste).
fn split_bullet(line: &str) -> Option<(&str, &str)> {
    let indent = line.len() - line.trim_start().len();
    let rest = &line[indent..];
    let mut chars = rest.chars();
    match chars.next() {
        Some('-' | '*') if chars.next() == Some(' ') => {
            let after = rest[1..].trim_start();
            let prefix_len = line.len() - after.len();
            Some((&line[..prefix_len], after))
        }
        _ => None,
    }
}

/// Note `{…}` en fin de ligne : (texte avant, note).
fn split_note(text: &str) -> Option<(&str, &str)> {
    let t = text.trim_end();
    if !t.ends_with('}') {
        return None;
    }
    let open = t.find('{')?;
    Some((t[..open].trim_end(), &t[open + 1..t.len() - 1]))
}

/// Case en tête du texte d'une puce : `[…]` (pas un lien `[x](…)`) ou `(…)`.
fn leading_box(after: &str) -> Option<(ItemKind, &str)> {
    let (open, close) = match after.chars().next()? {
        '[' => ('[', ']'),
        '(' => ('(', ')'),
        _ => return None,
    };
    let end = after.find(close)?;
    let inner = &after[1..end];
    let rest = &after[end + 1..];
    if rest.starts_with('(') || !(rest.is_empty() || rest.starts_with(' ')) {
        return None;
    }
    let kind = if open == '[' { ItemKind::Task(parse_task(inner)?) } else { ItemKind::Choice(parse_choice(inner)?) };
    Some((kind, rest.trim_start()))
}

/// Lit une checklist.
pub fn parse(source: &str) -> Document {
    let newline = if source.contains("\r\n") { "\r\n" } else { "\n" }.to_string();
    let trailing_newline = source.ends_with('\n');
    let mut lines: Vec<Line> = Vec::new();
    let mut in_code = false;
    // Index de la dernière tâche (pour les anciennes notes « > » placées dessous).
    let mut owner: Option<usize> = None;
    let body = source.strip_suffix('\n').unwrap_or(source);
    for raw in body.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code = !in_code;
            lines.push(Line { raw: raw.to_string(), kind: LineKind::Code, changed: false });
            owner = None;
            continue;
        }
        if in_code {
            lines.push(Line { raw: raw.to_string(), kind: LineKind::Code, changed: false });
            continue;
        }
        // Ancienne note : « > Note : … » indenté sous une tâche.
        if let (Some(i), true) = (owner, raw.starts_with(char::is_whitespace) && trimmed.starts_with('>')) {
            let text = trimmed[1..].trim();
            let text = text.strip_prefix("Note :").or_else(|| text.strip_prefix("Note:")).unwrap_or(text).trim();
            if let LineKind::Item(it) = &mut lines[i].kind {
                it.note = if it.note.is_empty() { text.to_string() } else { format!("{} / {text}", it.note) };
                lines[i].changed = true;
            }
            continue;
        }
        let kind = line_kind(raw);
        owner = matches!(kind, LineKind::Item(Item { kind: ItemKind::Task(_) | ItemKind::Choice(_), .. })).then_some(lines.len());
        lines.push(Line { raw: raw.to_string(), kind, changed: false });
    }
    Document { lines, newline, trailing_newline }
}

/// Sens d'une ligne seule, hors bloc de code (la marque `noprint` finale est lue ici).
pub fn line_kind(raw: &str) -> LineKind {
    let (content, noprint) = match raw.trim_end().strip_suffix(NOPRINT) {
        Some(c) => (c.trim_end(), true),
        None => (raw, false),
    };
    classify(content, noprint)
}

fn classify(content: &str, noprint: bool) -> LineKind {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return LineKind::Blank;
    }
    if trimmed == "---" || trimmed == "***" {
        return LineKind::Rule;
    }
    if trimmed.starts_with('|') {
        return LineKind::TableRow;
    }
    // Titre, éventuellement champ (« ### Client {} »).
    let hashes = trimmed.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
        let text = trimmed[hashes..].trim();
        if let Some((label, note)) = split_note(text) {
            let prefix = &content[..content.len() - content.trim_start().len() + hashes + 1];
            return LineKind::Item(Item { prefix: prefix.to_string(), kind: ItemKind::Field, label: label.to_string(), note: note.trim().to_string(), noprint });
        }
        return LineKind::Heading { level: hashes as u8, text: text.to_string(), noprint };
    }
    if let Some((prefix, after)) = split_bullet(content) {
        if let Some((kind, rest)) = leading_box(after) {
            let (label, note) = split_note(rest).unwrap_or((rest, ""));
            return LineKind::Item(Item { prefix: prefix.to_string(), kind, label: label.trim().to_string(), note: note.trim().to_string(), noprint });
        }
        if let Some((label, note)) = split_note(after) {
            return LineKind::Item(Item { prefix: prefix.to_string(), kind: ItemKind::Field, label: label.to_string(), note: note.trim().to_string(), noprint });
        }
    }
    LineKind::Text
}

/// Une note ne peut pas contenir de fin de ligne ni d'accolade fermante (elle
/// terminerait la ligne ou la note) : remplacées à l'écriture.
pub fn clean_note(note: &str) -> String {
    note.replace("\r\n", " / ").replace(['\n', '\r'], " / ").replace('}', ")").trim().to_string()
}

/// Ligne régénérée pour une case ou un champ.
pub fn item_line(it: &Item) -> String {
    let mut s = it.prefix.clone();
    match it.kind {
        ItemKind::Task(st) => s.push_str(&format!("[{}] ", task_mark(st))),
        ItemKind::Choice(st) => s.push_str(&format!("({}) ", choice_mark(st))),
        ItemKind::Field => {}
    }
    s.push_str(&it.label);
    let note = clean_note(&it.note);
    if matches!(it.kind, ItemKind::Field) || !note.is_empty() {
        s.push_str(&format!(" {{{note}}}"));
    }
    if it.noprint {
        s.push(' ');
        s.push_str(NOPRINT);
    }
    s
}

/// Écrit la checklist : lignes inchangées à l'identique, cases et champs modifiés régénérés.
pub fn write(doc: &Document) -> String {
    let mut out = doc.lines.iter().map(|l| match (&l.kind, l.changed) {
        (LineKind::Item(it), true) => item_line(it),
        _ => l.raw.clone(),
    }).collect::<Vec<_>>().join(&doc.newline);
    if doc.trailing_newline {
        out.push_str(&doc.newline);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Titre\n\n## Section\n\n- [ ] Tâche simple\n- [Validé] Faite {RAS}\n  - [x] Ancienne forme\n- ( ) Choix\n- (Pas OK) Refusé {trop cher}\n- Client {}\n### Date {12.11.2026}\n- [lien](https://exemple.ch) pas une case\n| a | b |\n```\n- [ ] dans le code\n```\n- [ ] Masquée <!-- noprint -->\n";

    #[test]
    fn unchanged_file_is_written_identically() {
        assert_eq!(write(&parse(SAMPLE)), SAMPLE);
        let crlf = SAMPLE.replace('\n', "\r\n");
        assert_eq!(write(&parse(&crlf)), crlf);
        assert_eq!(write(&parse("sans fin")), "sans fin");
    }

    #[test]
    fn reads_every_kind_of_line() {
        let d = parse(SAMPLE);
        let items: Vec<&Item> = d.item_indices().map(|i| d.item(i).unwrap()).collect();
        assert_eq!(items.len(), 8);
        assert_eq!(items[0].kind, ItemKind::Task(TaskStatus::Todo));
        assert_eq!((items[1].kind, items[1].note.as_str()), (ItemKind::Task(TaskStatus::Done), "RAS"));
        assert_eq!(items[2].kind, ItemKind::Task(TaskStatus::Done));
        assert_eq!(items[3].kind, ItemKind::Choice(ChoiceStatus::Todo));
        // Choix écrits en oui / non : toujours des cases.
        let yn = parse("- (Oui) a
- (non) b
- (x) c
- (Nein) d
- (Yes) e
");
        let kinds: Vec<_> = yn.item_indices().filter_map(|i| yn.item(i).map(|it| it.kind)).collect();
        assert_eq!(kinds, vec![ItemKind::Choice(ChoiceStatus::Ok), ItemKind::Choice(ChoiceStatus::Nok), ItemKind::Choice(ChoiceStatus::Ok), ItemKind::Choice(ChoiceStatus::Nok), ItemKind::Choice(ChoiceStatus::Ok)]);
        assert_eq!((items[4].kind, items[4].note.as_str()), (ItemKind::Choice(ChoiceStatus::Nok), "trop cher"));
        assert_eq!((items[5].kind, items[5].label.as_str()), (ItemKind::Field, "Client"));
        assert_eq!((items[6].kind, items[6].note.as_str()), (ItemKind::Field, "12.11.2026"));
        assert!(items[7].noprint);
        assert_eq!(d.title(), Some("Titre"));
        // Le lien et la case dans le code ne sont pas des cases.
        assert!(d.lines.iter().any(|l| l.raw.contains("[lien]") && l.kind == LineKind::Text));
        assert!(d.lines.iter().any(|l| l.raw.contains("dans le code") && l.kind == LineKind::Code));
    }

    #[test]
    fn edited_lines_use_the_standard_marks() {
        let mut d = parse(SAMPLE);
        let first = d.item_indices().next().unwrap();
        d.edit_item(first, |it| {
            it.kind = it.kind.cycled();
            it.note = "à voir\navec } accolade".into();
        });
        let out = write(&d);
        assert!(out.contains("- [En cours] Tâche simple {à voir / avec ) accolade}\n"));
        // Le reste du fichier ne bouge pas.
        assert!(out.contains("  - [x] Ancienne forme\n"));
        assert_eq!(parse(&out).item(first).unwrap().kind, ItemKind::Task(TaskStatus::Progress));
    }

    #[test]
    fn old_notes_below_a_task_are_merged() {
        let d = parse("- [ ] Test\n  > Note : première\n  > seconde\n- [ ] Autre\n");
        assert_eq!(d.lines.len(), 2);
        assert_eq!(d.item(0).unwrap().note, "première / seconde");
        assert_eq!(write(&d), "- [ ] Test {première / seconde}\n- [ ] Autre\n");
    }

    /// Vraie checklist (chemin dans RCL_SAMPLE) : relue puis réécrite à l'identique.
    #[test]
    fn real_checklist_round_trip() {
        let Ok(path) = std::env::var("RCL_SAMPLE") else { return };
        let text = std::fs::read_to_string(path).unwrap();
        let d = parse(&text);
        assert_eq!(write(&d), text);
        assert!(d.item_indices().count() > 0);
        eprintln!("{} cases ou champs", d.item_indices().count());
    }

    #[test]
    fn reset_clears_boxes_and_notes_but_keeps_fields() {
        let mut d = parse(SAMPLE);
        d.reset();
        let out = write(&d);
        assert!(out.contains("- [ ] Faite\n") && out.contains("- ( ) Refusé\n"));
        assert!(out.contains("### Date {12.11.2026}"));
    }
}
