//! Édition du contenu d'une checklist : type et texte de chaque ligne, ajout, suppression,
//! déplacement. Indépendant de l'interface (testé ici).
//!
//! Chaque opération produit le texte Markdown de la ligne puis relit tout le document :
//! le sens d'une ligne dépend de son contexte (bloc de code, ancienne note « > »), et la
//! relecture garantit que ce qui est affiché est exactement ce qui sera écrit.

use crate::markdown::{self, NOPRINT};
use crate::model::{ChoiceStatus, Document, FieldInput, Item, ItemKind, LineKind, TaskStatus};

/// Type d'une ligne, tel que proposé dans l'éditeur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineType {
    Title,
    Section,
    Subsection,
    Task,
    Choice,
    Field,
    /// Champ date (calendrier) et champ mot de passe (généré, verrouillable).
    Date,
    Password,
    /// Champ « images à joindre » (rempli par la personne qui remplit la liste).
    Images,
    Text,
    Rule,
    Blank,
    /// Ligne gardée telle quelle (tableau, code) : modifiable en Markdown seulement.
    Raw,
}

impl LineType {
    /// Types proposés dans la liste de choix (`Raw` n'est jamais proposé : il se constate).
    pub const CHOICES: [LineType; 12] = [
        LineType::Title,
        LineType::Section,
        LineType::Subsection,
        LineType::Task,
        LineType::Choice,
        LineType::Field,
        LineType::Date,
        LineType::Password,
        LineType::Images,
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
            LineType::Date => "editor.type_date",
            LineType::Password => "editor.type_password",
            LineType::Images => "editor.type_images",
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

    /// Un des types de champ (texte, date, mot de passe) : pas de case, une valeur.
    pub fn is_field(self) -> bool {
        matches!(self, LineType::Field | LineType::Date | LineType::Password | LineType::Images)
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
                ItemKind::Field => match it.input {
                    FieldInput::Text => LineType::Field,
                    FieldInput::Date => LineType::Date,
                    FieldInput::Password { .. } => LineType::Password,
                    FieldInput::Images { .. } => LineType::Images,
                },
            };
            LineView { ty, text: it.label.clone(), noprint: it.noprint }
        }
        LineKind::Rule => LineView { ty: LineType::Rule, text: String::new(), noprint: false },
        LineKind::Blank => LineView { ty: LineType::Blank, text: String::new(), noprint: false },
        LineKind::Text => {
            let (text, noprint) = strip_noprint(line.raw.trim());
            LineView { ty: LineType::Text, text: text.to_string(), noprint }
        }
        LineKind::TableRow | LineKind::Code | LineKind::Images { .. } => LineView { ty: LineType::Raw, text: line.raw.clone(), noprint: false },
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
        LineType::Task | LineType::Choice | LineType::Field | LineType::Date | LineType::Password | LineType::Images => {
            // Un mot de passe garde son verrou quand seul son libellé change.
            let input = match (ty, old_item.map(|it| it.input)) {
                (LineType::Date, _) => FieldInput::Date,
                (LineType::Password, Some(p @ FieldInput::Password { .. })) => p,
                (LineType::Password, _) => FieldInput::password(),
                (LineType::Images, Some(i @ FieldInput::Images { .. })) => i,
                (LineType::Images, _) => FieldInput::Images { icons: false, describe: false },
                _ => FieldInput::Text,
            };
            let kind = match (ty, old_item.map(|it| it.kind)) {
                (LineType::Task, Some(k @ ItemKind::Task(_))) => k,
                (LineType::Task, _) => ItemKind::Task(TaskStatus::Todo),
                (LineType::Choice, Some(k @ ItemKind::Choice(_))) => k,
                (LineType::Choice, _) => ItemKind::Choice(ChoiceStatus::Todo),
                _ => ItemKind::Field,
            };
            // La note d'une case devient le contenu du champ, et inversement.
            // La marque d'avancement (`count` / `nocount`) choisie reste.
            markdown::item_line(&Item { prefix: bullet, kind, label: text, note, noprint, input, count: old_item.and_then(|it| it.count) })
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
        (Some(LineKind::Item(it)), t) if t.is_field() || matches!(t, LineType::Task | LineType::Choice) => {
            Some(LineKind::Item(Item { prefix: it.prefix.clone(), kind: ItemKind::Field, label: String::new(), note: String::new(), noprint: false, input: FieldInput::Text, count: None }))
        }
        _ => None,
    };
    let raw = build(ty, text, false, template.as_ref());
    let mut all = raws(doc);
    all.insert(at, raw);
    rebuild(doc, all);
    at
}

/// Insère une ligne brute déjà écrite (images…) après `after` ; renvoie son index.
pub fn insert_raw(doc: &mut Document, after: Option<usize>, raw: &str) -> usize {
    let at = after.map(|i| (i + 1).min(doc.lines.len())).unwrap_or(0);
    let mut all = raws(doc);
    all.insert(at, raw.to_string());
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

/// Déplace la ligne `from` juste avant la ligne `before` (`before` = nombre de lignes : à la
/// fin) ; renvoie son nouvel index. Glisser une ligne à la poignée sur la feuille.
pub fn move_to(doc: &mut Document, from: usize, before: usize) -> usize {
    let n = doc.lines.len();
    if from >= n || before > n || before == from || before == from + 1 {
        return from;
    }
    let mut all = raws(doc);
    let line = all.remove(from);
    let at = if before > from { before - 1 } else { before };
    all.insert(at, line);
    rebuild(doc, all);
    at
}

/// Déplace une section entière (son titre et ses lignes jusqu'au titre suivant de même
/// niveau ou plus haut) avant la ligne `before` ; renvoie le nouvel index de son titre.
pub fn move_section(doc: &mut Document, start: usize, before: usize) -> usize {
    let end = section_end(doc, start);
    if before >= start && before <= end {
        return start;
    }
    let mut all = raws(doc);
    let block: Vec<String> = all.drain(start..end).collect();
    let at = if before > start { before - (end - start) } else { before };
    for (k, l) in block.into_iter().enumerate() {
        all.insert(at + k, l);
    }
    rebuild(doc, all);
    at
}

/// Fin (exclue) de la section qui commence à la ligne `start`.
pub fn section_end(doc: &Document, start: usize) -> usize {
    let level = match doc.lines.get(start).map(|l| &l.kind) {
        Some(LineKind::Heading { level, .. }) => *level,
        _ => return (start + 1).min(doc.lines.len()),
    };
    doc.lines.iter().enumerate().skip(start + 1).find(|(_, l)| matches!(l.kind, LineKind::Heading { level: lv, .. } if lv <= level)).map(|(i, _)| i).unwrap_or(doc.lines.len())
}

/// Duplique une ligne (la copie arrive dessous) ; renvoie l'index de la copie.
pub fn duplicate(doc: &mut Document, i: usize) -> usize {
    if i >= doc.lines.len() {
        return i;
    }
    let mut all = raws(doc);
    let copy = all[i].clone();
    all.insert(i + 1, copy);
    rebuild(doc, all);
    i + 1
}

/// Une entrée du plan d'un document.
#[derive(Clone, Debug, PartialEq)]
pub struct OutlineItem {
    /// Ligne du titre (0 pour l'en-tête).
    pub line: usize,
    /// Titre de la section ; vide pour l'en-tête (les lignes avant la première section).
    pub title: String,
    /// Cases (tâches et choix) : traitées, en cours, refusées, total.
    pub done: usize,
    pub progress: usize,
    pub refused: usize,
    pub total: usize,
    /// Champs à remplir et nombre de lignes de la section.
    pub fields: usize,
    pub lines: usize,
}

/// Plan : l'en-tête (s'il contient des cases ou des champs), puis une entrée par titre de
/// niveau 2 ou plus, avec ses compteurs.
pub fn outline(doc: &Document) -> Vec<OutlineItem> {
    use crate::model::State;
    let mut out = vec![OutlineItem { line: 0, title: String::new(), done: 0, progress: 0, refused: 0, total: 0, fields: 0, lines: 0 }];
    for (i, l) in doc.lines.iter().enumerate() {
        match &l.kind {
            LineKind::Heading { level, text, .. } if *level >= 2 => {
                out.push(OutlineItem { line: i, title: text.clone(), done: 0, progress: 0, refused: 0, total: 0, fields: 0, lines: 0 });
            }
            LineKind::Heading { .. } | LineKind::Blank => {}
            LineKind::Item(it) => {
                let cur = out.last_mut().unwrap();
                cur.lines += 1;
                if it.kind == ItemKind::Field {
                    cur.fields += 1;
                    continue;
                }
                // Hors avancement (choix sans `<!-- count -->`, `<!-- nocount -->`).
                if !it.counts() {
                    continue;
                }
                cur.total += 1;
                match it.kind.state(&it.note) {
                    State::Todo => {}
                    State::Progress => cur.progress += 1,
                    State::Cancel | State::Nok => cur.refused += 1,
                    State::Done | State::Ok => cur.done += 1,
                }
            }
            _ => out.last_mut().unwrap().lines += 1,
        }
    }
    // En-tête sans case ni champ (seulement le titre) : pas d'entrée.
    if out[0].total == 0 && out[0].fields == 0 {
        out.remove(0);
    }
    out
}

/// Donne `name` comme titre (premier titre de niveau 1, ajouté en tête s'il manque) : une
/// copie d'un modèle ou d'une liste porte ainsi son propre nom dans l'onglet, pas celui de
/// l'original (deux copies du même modèle ouvertes côte à côte restent reconnaissables).
pub fn set_title(doc: &mut Document, name: &str) {
    let name = clean_text(name);
    if name.is_empty() {
        return;
    }
    let first = doc.lines.iter().position(|l| matches!(l.kind, LineKind::Heading { level: 1, .. }));
    match first {
        Some(i) => {
            let noprint = view(doc, i).is_some_and(|v| v.noprint);
            set(doc, i, LineType::Title, &name, noprint);
        }
        None => {
            let at = insert(doc, None, LineType::Title, &name);
            // Ligne vide entre le titre et le contenu, comme une liste vierge.
            if doc.lines.len() > at + 1 {
                insert(doc, Some(at), LineType::Blank, "");
            }
        }
    }
}

/// Active ou retire le réglage « ne pas couper les sections entre les pages » : la ligne
/// `<!-- keep-sections -->` en tête du fichier.
pub fn set_keep_sections(doc: &mut Document, on: bool) {
    if doc.keeps_sections() == on {
        return;
    }
    let mut all = raws(doc);
    if on {
        all.insert(0, markdown::KEEP_SECTIONS.to_string());
    } else {
        // Seulement dans l'en-tête (lignes vides ou commentaires du début).
        let head = doc.lines.iter().take_while(|l| matches!(l.kind, LineKind::Blank) || markdown::is_comment_line(&l.raw)).count();
        let mut i = 0;
        all.retain(|r| {
            let keep = i >= head || r.trim() != markdown::KEEP_SECTIONS;
            i += 1;
            keep
        });
    }
    rebuild(doc, all);
}

/// Ce qu'une copie de liste garde (« Dupliquer », « Copier »).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keep {
    /// État des cases (tâches et choix).
    pub answers: bool,
    /// Commentaires : notes des cases et valeurs des champs (un mot de passe verrouillé
    /// est toujours gardé : il est fait pour être conservé).
    pub comments: bool,
}

/// Texte d'une copie de modèle : cases et notes à vide, champs gardés (valeurs prévues par
/// le modèle), titre = `name` (voir `Document::reset`).
pub fn copy_of_template(text: &str, name: &str) -> String {
    let mut doc = markdown::parse(text);
    doc.reset();
    set_title(&mut doc, name);
    markdown::write(&doc)
}

/// Texte d'une copie de liste : titre = `name`, réponses et commentaires gardés ou remis à
/// vide selon `keep`.
pub fn copy_of(text: &str, name: &str, keep: Keep) -> String {
    let mut doc = markdown::parse(text);
    for i in doc.item_indices().collect::<Vec<_>>() {
        doc.edit_item(i, |it| {
            if !keep.answers {
                match &mut it.kind {
                    ItemKind::Task(s) => *s = TaskStatus::Todo,
                    ItemKind::Choice(s) => *s = ChoiceStatus::Todo,
                    ItemKind::Field => {}
                }
            }
            if !keep.comments && !matches!(it.input, FieldInput::Password { locked: true, .. }) {
                it.note.clear();
            }
        });
    }
    set_title(&mut doc, name);
    markdown::write(&doc)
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
    fn set_title_renames_or_adds_the_title() {
        let mut d = doc("# Audit\n\n## S\n- [x] a\n");
        set_title(&mut d, "Audit – Client A");
        assert_eq!(d.title(), Some("Audit – Client A"));
        assert_eq!(markdown::write(&d), "# Audit – Client A\n\n## S\n- [x] a\n");
        let mut d = doc("## S\n- [ ] a\n");
        set_title(&mut d, "Nouvelle");
        assert_eq!(markdown::write(&d), "# Nouvelle\n\n## S\n- [ ] a\n");
        // Nom vide : rien ne change.
        let mut d = doc("# T\n");
        set_title(&mut d, "  ");
        assert_eq!(d.title(), Some("T"));
    }

    #[test]
    fn keep_sections_tag_is_added_and_removed_at_the_top() {
        let mut d = doc("# T
## S
- [ ] a
");
        assert!(!d.keeps_sections());
        set_keep_sections(&mut d, true);
        assert!(d.keeps_sections());
        assert_eq!(markdown::write(&d), "<!-- keep-sections -->
# T
## S
- [ ] a
");
        assert_eq!(d.title(), Some("T"));
        set_keep_sections(&mut d, false);
        assert_eq!(markdown::write(&d), "# T
## S
- [ ] a
");
        // Plus bas dans le fichier, la balise ne compte pas (pas « au début »).
        assert!(!doc("# T
<!-- keep-sections -->
").keeps_sections());
    }

    #[test]
    fn copy_of_keeps_answers_and_comments_separately() {
        let text = "# Audit\n- [x] a {vu}\n- Client {Dupont}\n- Wi-Fi {Ab3#} <!-- password locked -->\n";
        let fresh = copy_of(text, "Audit – B", Keep::default());
        assert!(fresh.starts_with("# Audit – B\n"), "{fresh}");
        assert!(fresh.contains("- [ ] a\n") && fresh.contains("- Client {}") && fresh.contains("{Ab3#}"), "{fresh}");
        let answers = copy_of(text, "B", Keep { answers: true, comments: false });
        assert!(answers.contains("- [Validé] a\n") && answers.contains("- Client {}"), "{answers}");
        let comments = copy_of(text, "B", Keep { answers: false, comments: true });
        assert!(comments.contains("- [ ] a {vu}") && comments.contains("- Client {Dupont}"), "{comments}");
        // Copie de modèle : champs gardés (valeurs prévues par le modèle).
        let tpl = copy_of_template(text, "B");
        assert!(tpl.contains("- [ ] a\n") && tpl.contains("- Client {Dupont}"), "{tpl}");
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
    fn move_duplicate_and_sections() {
        let mut d = doc("# T
## A
- [ ] a1
- [ ] a2
## B
- [ ] b1
");
        assert_eq!(move_to(&mut d, 3, 2), 2);
        assert_eq!(markdown::write(&d), "# T
## A
- [ ] a2
- [ ] a1
## B
- [ ] b1
");
        assert_eq!(move_to(&mut d, 2, 6), 5);
        assert_eq!(markdown::write(&d), "# T
## A
- [ ] a1
## B
- [ ] b1
- [ ] a2
");
        assert_eq!(duplicate(&mut d, 2), 3);
        assert_eq!(section_end(&d, 1), 4);
        // Section B (titre et lignes) avant la section A.
        assert_eq!(move_section(&mut d, 4, 1), 1);
        assert_eq!(markdown::write(&d), "# T
## B
- [ ] b1
- [ ] a2
## A
- [ ] a1
- [ ] a1
");
    }

    #[test]
    fn outline_counts_each_section() {
        let d = doc("# T
- Date {}
## A
- [Validé] x
- [En cours] y
- (Pas OK) z
## Remarques
- Note {}
");
        let o = outline(&d);
        assert_eq!(o.len(), 3);
        assert_eq!((o[0].title.as_str(), o[0].fields), ("", 1));
        // Le choix « (Pas OK) z » ne compte pas dans l'avancement (pas de `<!-- count -->`).
        assert_eq!((o[1].done, o[1].progress, o[1].refused, o[1].total), (1, 1, 0, 2));
        assert_eq!((o[2].title.as_str(), o[2].fields, o[2].total), ("Remarques", 1, 0));
    }

    #[test]
    fn blank_document_parses() {
        let d = doc(&blank("Visite {x}"));
        assert_eq!(d.title(), Some("Visite x"));
        assert_eq!(d.item_indices().count(), 1);
    }
}
