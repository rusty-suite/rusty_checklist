//! Assistant de création : un petit modèle de langage LOCAL rédige une checklist (ou une
//! partie) à partir d'une demande en langage courant. Rien ne part sur Internet.
//!
//! Ce module prépare la demande et vérifie la réponse ; le moteur est dans `llm` :
//! - **consignes** (`prompt`) : le format des checklists (résumé fidèle de
//!   `docs/ELEMENTS.md`, à tenir à jour avec lui), le **profil d'écriture** de la personne
//!   (comment elle veut ses listes, réglage modifiable), la liste ouverte si on y ajoute ;
//! - **vérification** (`check`) : la réponse est relue par le lecteur de checklists ; blocs
//!   de code et texte autour retirés, états remis « à faire » (une liste neuve n'est jamais
//!   déjà remplie), refus si elle ne contient aucune case ni aucun champ.

use crate::model::{ChoiceStatus, ItemKind, LineKind, TaskStatus};

/// Résumé du format donné au modèle (court : le modèle est petit et lit tout sur le CPU).
/// RÈGLE : à mettre à jour avec `docs/ELEMENTS.md` quand un élément est ajouté.
pub const FORMAT_BRIEF: &str = "\
Format Rusty Checklist (Markdown) :
# Titre de la liste
## Section
### Sous-section
- [ ] Tâche à faire
- ( ) Vérification oui/non (OK / Pas OK)
- Libellé {} : champ à remplir (texte)
- Date {} <!-- date --> : champ date
- Mot de passe {} <!-- password --> : mot de passe généré
- Photos {} <!-- images --> : images à joindre par la personne qui remplit
- [ ] Tâche {note} : note courte en fin de ligne
Indenter de deux espaces sous une tâche pour une sous-tâche.
<!-- noprint --> en fin de ligne : visible à l'écran, pas imprimé (sur un titre : toute la section).
Paragraphe : une ligne de texte ordinaire. Séparateur : ---
N'utilise aucune autre syntaxe.";

/// Exemple court montré au modèle (forme attendue de la réponse).
const EXAMPLE: &str = "\
Demande : contrôle d'un extincteur
Réponse :
# Contrôle d'un extincteur
- Lieu {}
- Date du contrôle {} <!-- date -->
## Vérifications
- ( ) Plomb et goupille intacts
- ( ) Manomètre dans la zone verte
- ( ) Étiquette de révision à jour
## Actions
- [ ] Nettoyer l'appareil
- [ ] Signaler tout défaut {}
- Photo de l'appareil {} <!-- images -->";

/// Ce que l'on demande.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    /// Une checklist complète, nouvelle.
    NewList,
    /// Des lignes à ajouter à la liste ouverte (section, cases).
    Extend,
}

/// Messages (système, utilisateur) pour le modèle.
pub fn prompt(task: Task, request: &str, profile: &str, current: Option<&str>) -> (String, String) {
    let mut system = String::from(
        "Tu rédiges des checklists claires et concrètes au format ci-dessous. Réponds UNIQUEMENT par le Markdown de la checklist, sans explication ni bloc de code. Écris dans la langue de la demande.\n\n",
    );
    system.push_str(FORMAT_BRIEF);
    system.push_str("\n\n");
    system.push_str(EXAMPLE);
    let profile = profile.trim();
    if !profile.is_empty() {
        system.push_str("\n\nPréférences de la personne (à respecter) :\n");
        system.push_str(&profile.chars().take(PROFILE_MAX).collect::<String>());
        // Variables de balises du profil (`@choice`…) : leur syntaxe, pour que le modèle sache
        // de quoi la personne parle.
        let legend = crate::tag_vars::legend(profile);
        if !legend.is_empty() {
            system.push_str("\nOù :\n");
            system.push_str(&legend);
        }
    }
    let user = match (task, current) {
        (Task::Extend, Some(doc)) => format!(
            "Liste actuelle :\n{}\n\nÉcris seulement les lignes à AJOUTER (pas la liste entière) pour : {}",
            doc.chars().take(CURRENT_MAX).collect::<String>(),
            request.trim()
        ),
        _ => format!("Demande : {}\nRéponse :", request.trim()),
    };
    (system, user)
}

/// Longueur maximale du profil d'écriture (caractères).
pub const PROFILE_MAX: usize = 2000;
/// Part de la liste ouverte donnée au modèle (son contexte est limité).
const CURRENT_MAX: usize = 6000;

/// Réponse du modèle vérifiée : Markdown propre à insérer, ou la raison du refus.
pub fn check(answer: &str) -> Result<String, &'static str> {
    // Le modèle entoure parfois sa réponse d'un bloc ``` ou d'une phrase : on garde les
    // lignes du format seulement.
    let text: String = answer
        .lines()
        .filter(|l| !l.trim_start().starts_with("```"))
        .skip_while(|l| !is_format_line(l))
        .collect::<Vec<_>>()
        .join("\n");
    let mut doc = crate::markdown::parse(text.trim_end());
    let mut items = 0;
    for i in doc.item_indices().collect::<Vec<_>>() {
        items += 1;
        // Liste neuve : rien n'est déjà fait ni répondu, aucune valeur inventée.
        doc.edit_item(i, |it| {
            it.kind = match it.kind {
                ItemKind::Task(_) => ItemKind::Task(TaskStatus::Todo),
                ItemKind::Choice(_) => ItemKind::Choice(ChoiceStatus::Todo),
                k => k,
            };
            if it.kind == ItemKind::Field {
                it.note.clear();
            }
        });
    }
    if items == 0 {
        return Err("empty");
    }
    // Lignes de texte en trop à la fin (commentaire du modèle) : retirées.
    while doc.lines.last().is_some_and(|l| matches!(l.kind, LineKind::Text | LineKind::Blank)) {
        doc.lines.pop();
    }
    doc.trailing_newline = true;
    Ok(crate::markdown::write(&doc))
}

/// Ligne qui appartient au format (titre, puce, séparateur, commentaire de réglage).
fn is_format_line(l: &str) -> bool {
    let t = l.trim_start();
    t.starts_with('#') || t.starts_with("- ") || t.starts_with("* ") || t == "---" || t.starts_with("<!--")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answer_is_cleaned_reset_and_refused_when_empty() {
        let answer = "Voici la checklist :\n```markdown\n# Visite\n- [Validé] Couper le courant\n- (OK) Extincteur présent\n- Client {Dupont}\n- Date {} <!-- date -->\n```\nBonne visite !";
        let out = check(answer).unwrap();
        assert!(out.starts_with("# Visite\n"), "{out}");
        assert!(out.contains("- [ ] Couper le courant") && out.contains("- ( ) Extincteur présent"), "états remis à faire : {out}");
        assert!(out.contains("- Client {}"), "valeur inventée retirée : {out}");
        assert!(out.contains("<!-- date -->"));
        assert!(!out.contains("Bonne visite") && !out.contains("```"), "texte autour retiré : {out}");
        assert_eq!(check("Je ne sais pas."), Err("empty"));
        assert_eq!(check("# Titre seul\n"), Err("empty"));
    }

    #[test]
    fn prompt_carries_format_profile_and_current_list() {
        let (sys, user) = prompt(Task::Extend, "ajouter une section sécurité", "Phrases courtes, verbes à l'infinitif. Préférer @choice.", Some("# Visite\n- [ ] Accueil\n"));
        assert!(sys.contains("@choice = - ( ) text"), "légende des variables du profil");
        assert!(sys.contains("<!-- images -->") && sys.contains("- ( )"), "format complet");
        assert!(sys.contains("Phrases courtes"), "profil transmis");
        assert!(user.contains("# Visite") && user.contains("section sécurité") && user.contains("AJOUTER"));
        let (sys2, user2) = prompt(Task::NewList, "visite", "", None);
        assert!(!sys2.contains("Préférences"));
        assert!(user2.starts_with("Demande : visite"));
        let long = "x".repeat(PROFILE_MAX * 2);
        assert!(prompt(Task::NewList, "a", &long, None).0.len() < sys.len() + PROFILE_MAX + 100, "profil borné");
    }
}
