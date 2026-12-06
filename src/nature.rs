//! Nature d'une checklist (charte 12, badges) : modèle, copie personnelle, partagée,
//! brouillon, fichier local sans case, dossier. Une seule source pour l'icône, la couleur,
//! le badge et le texte, utilisée par l'explorateur, les onglets et la barre d'outils.

use crate::model::{Document, LineKind};
use rusty_ui::icons::phosphor as ph;
use rusty_ui::{tokens as tk, BadgeKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nature {
    Folder,
    /// Original dont on fait des copies.
    Template,
    /// Copie personnelle en cours de remplissage.
    Mine,
    /// Liste remplie à plusieurs, en direct.
    Shared,
    /// Pas encore enregistrée à sa place définitive.
    Draft,
    /// Fichier Markdown sans case à cocher.
    Markdown,
}

impl Nature {
    /// Icône de tête (tableau, onglets).
    pub fn icon(self) -> &'static str {
        match self {
            Nature::Folder => ph::FOLDER,
            Nature::Template => ph::CLIPBOARD_TEXT,
            Nature::Mine | Nature::Draft => ph::LIST_CHECKS,
            Nature::Shared => ph::USERS,
            Nature::Markdown => ph::FILE_TEXT,
        }
    }

    pub fn color(self) -> egui::Color32 {
        match self {
            Nature::Folder | Nature::Mine => tk::ACCENT_RUST,
            Nature::Template => tk::ACCENT_TEAL,
            Nature::Shared => tk::SUCCESS,
            Nature::Draft => tk::WARNING,
            Nature::Markdown => tk::TEXT_SECONDARY,
        }
    }

    /// Badge (texte traduit par la clé, teinte) ; un dossier n'a pas de badge.
    pub fn badge(self) -> Option<(&'static str, BadgeKind)> {
        Some(match self {
            Nature::Folder => return None,
            Nature::Template => ("nature.template", BadgeKind::Info),
            Nature::Mine => ("nature.mine", BadgeKind::Accent),
            Nature::Shared => ("nature.shared", BadgeKind::Success),
            Nature::Draft => ("nature.draft", BadgeKind::Warning),
            Nature::Markdown => ("nature.markdown", BadgeKind::Neutral),
        })
    }

    /// Nature d'un fichier local, d'après son contenu (un fichier local ne garde pas d'autre
    /// information) : sans case, du Markdown ; toutes les cases vierges et sans note, un
    /// modèle ; sinon une copie en cours.
    pub fn of_local(doc: &Document) -> Nature {
        let mut items = 0;
        let mut touched = false;
        for l in &doc.lines {
            if let LineKind::Item(it) = &l.kind {
                if it.kind == crate::model::ItemKind::Field {
                    continue;
                }
                items += 1;
                if it.kind.state(&it.note) != crate::model::State::Todo || !it.note.is_empty() {
                    touched = true;
                }
            }
        }
        match (items, touched) {
            (0, _) => Nature::Markdown,
            (_, false) => Nature::Template,
            _ => Nature::Mine,
        }
    }

    /// Nature d'un élément du serveur (`state` du protocole : `start`, `progress`, `shared`).
    pub fn of_remote(e: &crate::protocol::RemoteEntry) -> Nature {
        if e.is_dir {
            return Nature::Folder;
        }
        match e.state.as_str() {
            "shared" => Nature::Shared,
            "progress" => Nature::Mine,
            _ if e.shared => Nature::Shared,
            _ if e.mine => Nature::Mine,
            _ => Nature::Template,
        }
    }

    /// Ouvrir propose « Utiliser / Éditer » seulement pour un modèle.
    pub fn is_template(self) -> bool {
        self == Nature::Template
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_nature_follows_the_content() {
        let p = crate::markdown::parse;
        assert_eq!(Nature::of_local(&p("# Notes\ntexte\n")), Nature::Markdown);
        assert_eq!(Nature::of_local(&p("# T\n- [ ] a\n- ( ) b\n- Client {}\n")), Nature::Template);
        assert_eq!(Nature::of_local(&p("# T\n- [Validé] a\n- [ ] b\n")), Nature::Mine);
        assert_eq!(Nature::of_local(&p("# T\n- [ ] a {remarque}\n")), Nature::Mine);
    }

    #[test]
    fn every_nature_but_folder_has_a_badge() {
        for n in [Nature::Template, Nature::Mine, Nature::Shared, Nature::Draft, Nature::Markdown] {
            assert!(n.badge().is_some());
        }
        assert!(Nature::Folder.badge().is_none());
    }
}
