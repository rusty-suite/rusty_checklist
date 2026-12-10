//! Compteurs d'une checklist : par état, et par section (titre de niveau 2 ou plus).

use crate::model::{Document, LineKind, State};
use std::collections::HashMap;

/// Compteurs d'un ensemble de cases.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Counts {
    pub by_state: HashMap<State, usize>,
    pub total: usize,
}

impl Counts {
    pub fn add(&mut self, s: State) {
        *self.by_state.entry(s).or_default() += 1;
        self.total += 1;
    }

    pub fn get(&self, s: State) -> usize {
        self.by_state.get(&s).copied().unwrap_or(0)
    }

    /// Cases traitées (tout sauf « vide » et « en cours »), de 0 à 1.
    pub fn progress(&self) -> f32 {
        if self.total == 0 {
            return 0.0;
        }
        let pending = self.get(State::Todo) + self.get(State::Progress);
        (self.total - pending) as f32 / self.total as f32
    }
}

/// Une section : son titre, l'index de sa ligne de titre, ses compteurs.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: String,
    pub line: usize,
    pub counts: Counts,
}

/// Compteurs **de l'avancement** de toute la checklist et de chaque section qui contient des
/// cases comptées (voir `Item::counts` : les choix `( )` n'y sont pas, sauf `<!-- count -->`).
pub fn compute(doc: &Document) -> (Counts, Vec<Section>) {
    let mut all = Counts::default();
    let mut sections: Vec<Section> = Vec::new();
    for (i, line) in doc.lines.iter().enumerate() {
        match &line.kind {
            LineKind::Heading { level, text, .. } if *level >= 2 => {
                sections.push(Section { title: text.clone(), line: i, counts: Counts::default() });
            }
            LineKind::Item(it) if it.counts() => {
                let s = it.kind.state(&it.note);
                all.add(s);
                if let Some(sec) = sections.last_mut() {
                    sec.counts.add(s);
                }
            }
            _ => {}
        }
    }
    sections.retain(|s| s.counts.total > 0);
    (all, sections)
}

/// Nombre de lignes par état, **toutes** les cases comprises (comptées ou non) : filtres.
pub fn by_state(doc: &Document) -> Counts {
    let mut all = Counts::default();
    for it in doc.lines.iter().filter_map(|l| match &l.kind {
        LineKind::Item(it) => Some(it),
        _ => None,
    }) {
        all.add(it.kind.state(&it.note));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::parse;

    #[test]
    fn counts_by_state_and_section() {
        let d = parse("# T\n## A\n- [ ] a\n- [Validé] b\n## B\n- (OK) c <!-- count -->\n- (Pas OK) d <!-- count -->\n- [En cours] e\n## Vide\ntexte\n");
        let (all, sections) = compute(&d);
        assert_eq!(all.total, 5);
        assert_eq!((all.get(State::Todo), all.get(State::Done), all.get(State::Ok), all.get(State::Nok), all.get(State::Progress)), (1, 1, 1, 1, 1));
        assert!((all.progress() - 0.6).abs() < 1e-6);
        assert_eq!(sections.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["A", "B"]);
        assert_eq!(sections[1].counts.total, 3);
    }
}

#[cfg(test)]
mod count_tests {
    use super::*;
    use crate::markdown::{parse, write};

    /// Les choix `( )` ne comptent pas dans l'avancement, sauf `<!-- count -->` ;
    /// `<!-- nocount -->` retire une tâche. Les filtres voient toutes les cases.
    #[test]
    fn choices_are_not_counted_unless_marked() {
        let src = "# T\n## S\n- [Validé] fait\n- [ ] à faire\n- ( ) question\n- (OK) comptée <!-- count -->\n- [ ] facultative <!-- nocount -->\n";
        let d = parse(src);
        let (all, sections) = compute(&d);
        assert_eq!((all.total, all.get(State::Done), all.get(State::Ok)), (3, 1, 1));
        assert_eq!(sections[0].counts.total, 3);
        assert_eq!(by_state(&d).total, 5);
        // Les marques restent dans le fichier, même quand la case change.
        assert_eq!(write(&d), src);
        let mut d = d;
        let line = d.lines.iter().position(|l| l.raw.contains("comptée")).unwrap();
        d.edit_item(line, |it| it.kind = crate::model::ItemKind::Choice(crate::model::ChoiceStatus::Nok));
        assert!(write(&d).contains("- (Pas OK) comptée <!-- count -->\n"));
    }
}
