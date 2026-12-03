//! Édition du contenu d'une checklist : type et texte de chaque ligne, ajout, suppression,
//! déplacement. Indépendant de l'interface (testé ici).
//!
//! Chaque opération produit le texte Markdown de la ligne puis relit tout le document :
//! le sens d'une ligne dépend de son contexte (bloc de code, ancienne note « > »), et la
//! relecture garantit que ce qui est affiché est exactement ce qui sera écrit.

use crate::markdown::{self, NOPRINT};
use crate::model::{ChoiceStatus, Document, Item, ItemKind, LineKind, TaskStatus};

/// Type d'une ligne, tel que proposé dans l'éditeur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineType {
    Title,
    Section,
    Subsection,
    Task,
    Choice,
    Field,
    Text,
    Rule,
    Blank,
    /// Ligne gardée telle quelle (tableau, code) : modifiable en Markdown seulement.
    Raw,
}

impl LineType {
    /// Types proposés dans la liste de choix (`Raw` n'est jamais proposé : il se constate).
    pub const CHOICES: [LineType; 9] = [
        LineType::Title,
        LineType::Section,
        LineType::Subsection,
        LineType::Task,
        LineType::Choice,
        LineType::Field,
        LineType::Text,
        LineType::Rule,
        LineType::Blank,
    ];

    pub fn key(self) -> &'static str {
        match self {
            LineType::Title => "editor.type_title",
            LineType::Section => "editor.type_section",
            LineType::Subsection => "editor.type_subsection",
            LineType::Task => "editor.type_task",
            LineType::Choice => "editor.type_choice",
            LineType::Field => "editor.type_field",
            LineType::Text => "editor.type_text",
            LineType::Rule => "editor.type_rule",
            LineType::Blank => "editor.type_blank",
            LineType::Raw => "editor.type_raw",
        }
    }

    /// Le type a-t-il un texte à saisir ?
    pub fn has_text(self) -> bool {
        !matches!(self, LineType::Rule | LineType::Blank)
    }
}

/// Ce que l'éditeur montre d'une ligne.
#[derive(Clone, Debug, PartialEq)]
pub struct LineView {
    pub ty: LineType,
    pub text: String,
    pub noprint: bool,
}

/// Type, texte et marque « ne pas imprimer » d'une ligne.
pub fn view(doc: &Document, i: usize) -> Option<LineView> {
    let line = doc.lines.get(i)?;
    Some(match &line.kind {
        LineKind::Heading { level, text, noprint } => {
            let ty = match level {
                1 => LineType::Title,
                2 => LineType::Section,
                _ => LineType::Subsection,
            };
            LineView { ty, text: text.clone(), noprint: *noprint }
        }
        LineKind::Item(it) => {
            let ty = match it.kind {
                ItemKind::Task(_) => LineType::Task,
                ItemKind::Choice(_) => LineType::Choice,
                ItemKind::Field => LineType::Field,
            };
            LineView { ty, text: it.label.clone(), noprint: it.noprint }
        }
        LineKind::Rule => LineView { ty: LineType::Rule, text: String::new(), noprint: false },
        LineKind::Blank => LineView { ty: LineType::Blank, text: String::new(), noprint: false },
        LineKind::Text => {
            let (text, noprint) = strip_noprint(line.raw.trim());
            LineView { ty: LineType::Text, text: text.to_string(), noprint }
        }
        LineKind::TableRow | LineKind::Code => LineView { ty: LineType::Raw, text: line.raw.clone(), noprint: false },
    })
}

fn strip_noprint(text: &str) -> (&str, bool) {
    match text.strip_suffix(NOPRINT) {
        Some(rest) => (rest.trim_end(), true),
        None => (text, false),
    }
}

/// Un texte saisi sur une ligne ne doit pas changer la structure : pas de fin de ligne, et
/// pas d'accolades (elles délimitent la note d'une case).
fn clean_text(text: &str) -> String {
    text.replace(['\r', '\n'], " ").replace(['{', '}'], "").trim().to_string()
}

/// Texte Markdown d'une ligne. `old` (la ligne actuelle) garde l'indentation, l'état de la
/// case et la note quand le type reste compatible.
pub fn build(ty: LineType, text: &str, noprint: bool, old: Option<&LineKind>) -> String {
    if ty == LineType::Raw {
        return text.replace(['\r', '\n'], " ");
    }
    let text = clean_text(text);
    let old_item = match old {
        Some(LineKind::Item(it)) => Some(it),
        _ => None,
    };
    // Indentation d'une case existante gardée (sous-tâches) ; sinon puce simple.
    let bullet = old_item.filter(|it| it.prefix.trim_start().starts_with(['-', '*', '+'])).map(|it| it.prefix.clone()).unwrap_or_else(|| "- ".into());
    let note = old_item.map(|it| it.note.clone()).unwrap_or_default();
    let mark = |s: &mut String| {
        if noprint {
            s.push(' ');
            s.push_str(NOPRINT);
        }
    };
    match ty {
        LineType::Title | LineType::Section | LineType::Subsection => {
            let level = match ty {
                LineType::Title => 1,
                LineType::Section => 2,
                _ => 3,
            };
            let mut s = format!("{} {text}", "#".repeat(level));
            mark(&mut s);
            s
        }
        LineType::Task | LineType::Choice | LineType::Field => {
            let kind = match (ty, old_item.map(|it| it.kind)) {
                (LineType::Task, Some(k @ ItemKind::Task(_))) => k,
                (LineType::Task, _) => ItemKind::Task(TaskStatus::Todo),
                (LineType::Choice, Some(k @ ItemKind::Choice(_))) => k,
                (LineType::Choice, _) => ItemKind::Choice(ChoiceStatus::Todo),
                _ => ItemKind::Field,
            };
            // La note d'une case devient le contenu du champ, et inversement.
            markdown::item_line(&Item { prefix: bullet, kind, label: text, note, noprint })
        }
        LineType::Text => {
            let mut s = text;
            mark(&mut s);
            s
        }
        LineType::Rule => "---".into(),
        LineType::Blank | LineType::Raw => String::new(),
    }
}

/// Relit le document après une modification de ses lignes brutes.
fn rebuild(doc: &mut Document, raws: Vec<String>) {
    let mut text = raws.join(&doc.newline);
    if doc.trailing_newline {
        text.push_str(&doc.newline);
    }
    let newline = doc.newline.clone();
    *doc = markdown::parse(&text);
    // Un document vide relu n'a pas de fin de ligne à deviner : on garde celle d'origine.
    doc.newline = newline;
}

/// Lignes telles qu'elles seront écrites (modifications des cases comprises).
fn raws(doc: &Document) -> Vec<String> {
    doc.lines.iter().map(|l| match (&l.kind, l.changed) {
        (LineKind::Item(it), true) => markdown::item_line(it),
        _ => l.raw.clone(),
    }).collect()
}

/// Change le type, le texte ou la marque d'une ligne.
pub fn set(doc: &mut Document, i: usize, ty: LineType, text: &str, noprint: bool) {
    let Some(line) = doc.lines.get(i) else { return };
    let raw = build(ty, text, noprint, Some(&line.kind));
    let mut all = raws(doc);
    all[i] = raw;
    rebuild(doc, all);
}

/// Insère une ligne après `after` (`None` : au début) ; renvoie son index.
pub fn insert(doc: &mut Document, after: Option<usize>, ty: LineType, text: &str) -> usize {
    let at = after.map(|i| (i + 1).min(doc.lines.len())).unwrap_or(0);
    // Une nouvelle case reprend l'indentation de la case au-dessus.
    let above = after.and_then(|i| doc.lines.get(i)).map(|l| l.kind.clone());
    let template = match (&above, ty) {
        (Some(LineKind::Item(it)), LineType::Task | LineType::Choice | LineType::Field) => {
            Some(LineKind::Item(Item { prefix: it.prefix.clone(), kind: ItemKind::Field, label: String::new(), note: String::new(), noprint: false }))
        }
        _ => None,
    };
    let raw = build(ty, text, false, template.as_ref());
    let mut all = raws(doc);
    all.insert(at, raw);
    rebuild(doc, all);
    at
}

pub fn remove(doc: &mut Document, i: usize) {
    if i >= doc.lines.len() {
        return;
    }
    let mut all = raws(doc);
    all.remove(i);
    rebuild(doc, all);
}

/// Déplace une ligne d'un cran (`up` vers le haut) ; renvoie son nouvel index.
pub fn shift(doc: &mut Document, i: usize, up: bool) -> usize {
    let j = if up { i.checked_sub(1) } else { Some(i + 1) };
    let Some(j) = j.filter(|j| *j < doc.lines.len()) else { return i };
    let mut all = raws(doc);
    all.swap(i, j);
    rebuild(doc, all);
    j
}

/// Contenu d'une nouvelle checklist vierge.
pub fn blank(title: &str) -> String {
    let title = clean_text(title);
    format!("# {title}\n\n## Section\n\n- [ ] \n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> Document {
        markdown::parse(text)
    }

    #[test]
    fn view_reads_each_type() {
        let d = doc("# T\n## S\n- [Validé] fait {ok}\n- ( ) choix\n- Client {}\ntexte <!-- noprint -->\n---\n\n| a |\n");
        let tys: Vec<LineType> = (0..d.lines.len()).map(|i| view(&d, i).unwrap().ty).collect();
        assert_eq!(tys, vec![LineType::Title, LineType::Section, LineType::Task, LineType::Choice, LineType::Field, LineType::Text, LineType::Rule, LineType::Blank, LineType::Raw]);
        let t = view(&d, 5).unwrap();
        assert_eq!((t.text.as_str(), t.noprint), ("texte", true));
    }

    #[test]
    fn set_keeps_state_note_and_indent() {
        let mut d = doc("# T\n  - [Validé] fait {ok}\n");
        set(&mut d, 1, LineType::Task, "fait et vérifié", false);
        assert_eq!(markdown::write(&d), "# T\n  - [Validé] fait et vérifié {ok}\n");
        // Vers un choix : état remis à vide, note gardée.
        set(&mut d, 1, LineType::Choice, "choix", true);
        assert_eq!(markdown::write(&d), "# T\n  - ( ) choix {ok} <!-- noprint -->\n");
        set(&mut d, 0, LineType::Section, "Partie", false);
        assert_eq!(markdown::write(&d), "## Partie\n  - ( ) choix {ok} <!-- noprint -->\n");
    }

    #[test]
    fn typed_text_cannot_break_the_structure() {
        let mut d = doc("- [ ] a\n");
        set(&mut d, 0, LineType::Task, "x {note} \n- [ ] y", false);
        assert_eq!(d.lines.len(), 1);
        assert_eq!(markdown::write(&d), "- [ ] x note  - [ ] y\n");
    }

    #[test]
    fn insert_remove_shift() {
        let mut d = doc("# T\n  - [ ] a\n");
        let i = insert(&mut d, Some(1), LineType::Task, "b");
        assert_eq!(i, 2);
        assert_eq!(markdown::write(&d), "# T\n  - [ ] a\n  - [ ] b\n");
        assert_eq!(shift(&mut d, 2, true), 1);
        assert_eq!(markdown::write(&d), "# T\n  - [ ] b\n  - [ ] a\n");
        assert_eq!(shift(&mut d, 0, true), 0);
        remove(&mut d, 1);
        assert_eq!(markdown::write(&d), "# T\n  - [ ] a\n");
        insert(&mut d, None, LineType::Rule, "");
        assert_eq!(markdown::write(&d), "---\n# T\n  - [ ] a\n");
    }

    #[test]
    fn pending_box_changes_are_kept() {
        let mut d = doc("- [ ] a\n- [ ] b\n");
        d.edit_item(0, |it| it.kind = ItemKind::Task(TaskStatus::Done));
        set(&mut d, 1, LineType::Task, "b2", false);
        assert_eq!(markdown::write(&d), "- [Validé] a\n- [ ] b2\n");
    }

    #[test]
    fn blank_document_parses() {
        let d = doc(&blank("Visite {x}"));
        assert_eq!(d.title(), Some("Visite x"));
        assert_eq!(d.item_indices().count(), 1);
    }
}
