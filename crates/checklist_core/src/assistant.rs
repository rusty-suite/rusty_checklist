//! Assistant de création : un petit modèle de langage LOCAL rédige une checklist (ou une
//! partie) à partir d'une demande en langage courant. Rien ne part sur Internet.
//!
//! Ce module prépare la demande et vérifie la réponse ; le moteur est dans `llm` :
//! - **consignes** (`prompt`) : le format des checklists (résumé fidèle de
//!   `docs/ELEMENTS.md`, à tenir à jour avec lui), le **profil d'écriture** de la personne
//!   (comment elle veut ses listes, réglage modifiable), la liste ouverte si on y ajoute ;
//! - **vérification** (`check`) : la réponse est relue par le lecteur de checklists ; blocs
//!   de code et texte autour retirés, états remis « à faire » (une liste neuve n'est jamais
//!   déjà remplie), refus si elle ne contient aucune case ni aucun champ. Pour une
//!   modification, les cases et champs inchangés gardent leur état et leur valeur.
//!
//! Conversation : la personne affine sa demande en plusieurs messages ; les demandes
//! précédentes sont rappelées au modèle, et la liste donnée est toujours la dernière version
//! (la liste ouverte, ou la proposition en attente que l'on affine). Le modèle réécrit la
//! liste entière : c'est la forme la plus sûre pour un petit modèle, et la différence est
//! calculée ensuite (`line_diff`) pour être montrée avant tout accord.

use crate::model::{ChoiceStatus, ItemKind, LineKind, TaskStatus};

/// Résumé du format donné au modèle (court : le modèle est petit et lit tout sur le CPU).
/// RÈGLE : à mettre à jour avec `docs/ELEMENTS.md` quand un élément est ajouté.
pub const FORMAT_BRIEF: &str = "\
Format Rusty Checklist (Markdown). Chaque ligne ci-dessous donne le sens, puis la syntaxe :
Titre de la liste → # Titre
Section → ## Section
Sous-section → ### Sous-section
Tâche à cocher → - [ ] Texte
Vérification oui/non (OK / Pas OK) → - ( ) Texte
Champ texte à remplir → - Libellé {}
Champ date → - Libellé {} <!-- date -->
Mot de passe généré → - Libellé {} <!-- password -->
Images à joindre par la personne qui remplit → - Libellé {} <!-- images -->
Note courte en fin de tâche → - [ ] Texte {note}
Sous-tâche → deux espaces avant le tiret, sous la tâche.
Visible à l'écran mais pas imprimé → <!-- noprint --> en fin de ligne (sur un titre : toute la section).
Paragraphe → une ligne de texte ordinaire. Séparateur → ---
Écris seulement la syntaxe dans la réponse, jamais le sens. N'utilise aucune autre syntaxe.";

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
    /// La liste ouverte modifiée (ajouts, retraits, reformulations) : réécrite entière.
    Edit,
}

/// Messages (système, utilisateur) pour le modèle. `earlier` : demandes précédentes de la
/// conversation (les plus anciennes d'abord), rappelées pour le contexte.
pub fn prompt(task: Task, request: &str, profile: &str, current: Option<&str>, earlier: &[String]) -> (String, String) {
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
    let mut user = String::new();
    let earlier: Vec<&String> = earlier.iter().rev().take(EARLIER_MAX).collect::<Vec<_>>().into_iter().rev().collect();
    if !earlier.is_empty() {
        user.push_str("Demandes précédentes (déjà prises en compte) :\n");
        for e in earlier {
            user.push_str("- ");
            user.push_str(&e.trim().chars().take(300).collect::<String>());
            user.push('\n');
        }
        user.push('\n');
    }
    match (task, current) {
        (Task::Edit, Some(doc)) => user.push_str(&format!(
            "Liste actuelle :\n{}\n\nRéécris la liste ENTIÈRE avec cette modification : {}\nGarde mot pour mot tout ce qui n'est pas concerné.\nRéponse :",
            doc.chars().take(CURRENT_MAX).collect::<String>().trim_end(),
            request.trim()
        )),
        _ => user.push_str(&format!("Demande : {}\nRéponse :", request.trim())),
    }
    (system, user)
}

/// Longueur de réponse permise (jetons) : une liste neuve tient en 900 ; une liste réécrite
/// peut être plus longue que l'actuelle (≈ 3 caractères par jeton, plus une marge).
pub fn max_tokens(task: Task, current: Option<&str>) -> usize {
    match (task, current) {
        (Task::Edit, Some(doc)) => (doc.chars().take(CURRENT_MAX).count() / 3 + 400).clamp(900, 3000),
        _ => 900,
    }
}

/// Demandes précédentes rappelées au modèle (les dernières).
const EARLIER_MAX: usize = 6;

/// Longueur maximale du profil d'écriture (caractères).
pub const PROFILE_MAX: usize = 2000;
/// Part de la liste ouverte donnée au modèle (son contexte est limité).
const CURRENT_MAX: usize = 6000;

/// Réponse du modèle vérifiée : Markdown propre à insérer, ou la raison du refus.
pub fn check(answer: &str) -> Result<String, &'static str> {
    check_against(answer, None)
}

/// Comme `check`, pour une modification de `current` : les cases et champs que le modèle a
/// gardés (même libellé, même sorte) reprennent leur état et leur valeur de la liste
/// actuelle ; seuls les nouveaux sont « à faire » et vides.
pub fn check_edit(answer: &str, current: &str) -> Result<String, &'static str> {
    check_against(answer, Some(&crate::markdown::parse(current)))
}

/// Clé de rapprochement d'une case entre deux versions : sorte et libellé.
fn item_key(it: &crate::model::Item) -> (std::mem::Discriminant<ItemKind>, String) {
    (std::mem::discriminant(&it.kind), it.label.trim().to_lowercase())
}

fn check_against(answer: &str, current: Option<&crate::model::Document>) -> Result<String, &'static str> {
    let known: std::collections::HashMap<_, _> = current
        .map(|doc| {
            doc.lines
                .iter()
                .filter_map(|l| match &l.kind {
                    LineKind::Item(it) => Some((item_key(it), (it.kind, it.note.clone()))),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    // Le modèle entoure parfois sa réponse d'un bloc ``` ou d'une phrase : on garde les
    // lignes du format seulement.
    let text: String = answer
        .lines()
        .filter(|l| !l.trim_start().starts_with("```"))
        .map(strip_after_marker)
        .skip_while(|l| !is_format_line(l))
        .collect::<Vec<_>>()
        .join("\n");
    let mut doc = crate::markdown::parse(text.trim_end());
    let mut items = 0;
    for i in doc.item_indices().collect::<Vec<_>>() {
        items += 1;
        // Liste neuve : rien n'est déjà fait ni répondu, aucune valeur inventée.
        doc.edit_item(i, |it| {
            if let Some((kind, note)) = known.get(&item_key(it)) {
                it.kind = *kind;
                it.note = note.clone();
                return;
            }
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

/// Le modèle recopie parfois une explication après le réglage d'un champ
/// (`- Photos {} <!-- images --> : photos à joindre`) : ce texte est retiré, sinon la ligne
/// ne serait plus reconnue comme champ.
fn strip_after_marker(l: &str) -> &str {
    let t = l.trim_start();
    match l.rfind("-->") {
        Some(end) if t.starts_with("- ") && !l[end + 3..].trim().is_empty() => l[..end + 3].trim_end(),
        _ => l,
    }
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
        // Modification : ce qui était fait ou rempli le reste, le nouveau est à faire.
        let current = "# V\n- [x] Couper le courant\n- Client {Dupont}\n";
        let out = check_edit("# V\n- [x] Couper le courant\n- [x] Fermer l'eau\n- Client {Martin}\n", current).unwrap();
        assert!(out.contains("- [Validé] Couper le courant") && out.contains("- [ ] Fermer l'eau") && out.contains("- Client {Dupont}"), "{out}");
        let out = check("# A\n- Photos {} <!-- images --> : à joindre\n- Fin {} <!-- date --> : la date").unwrap();
        assert!(out.contains("- Photos {} <!-- images -->\n") && out.contains("- Fin {} <!-- date -->"), "explication retirée : {out}");
        assert_eq!(check("# Titre seul\n"), Err("empty"));
    }

    #[test]
    fn prompt_carries_format_profile_and_current_list() {
        let (sys, user) = prompt(Task::Edit, "ajouter une section sécurité", "Phrases courtes, verbes à l'infinitif. Préférer @choice.", Some("# Visite\n- [ ] Accueil\n"), &["une visite de chantier".into()]);
        assert!(sys.contains("@choice = - ( ) text"), "légende des variables du profil");
        assert!(sys.contains("<!-- images -->") && sys.contains("- ( )"), "format complet");
        assert!(sys.contains("Phrases courtes"), "profil transmis");
        assert!(user.contains("# Visite") && user.contains("section sécurité") && user.contains("ENTIÈRE"));
        assert!(user.starts_with("Demandes précédentes") && user.contains("- une visite de chantier"), "conversation rappelée");
        assert!(max_tokens(Task::Edit, Some(&"x".repeat(9000))) > max_tokens(Task::NewList, None));
        let (sys2, user2) = prompt(Task::NewList, "visite", "", None, &[]);
        assert!(!sys2.contains("Préférences"));
        assert!(user2.starts_with("Demande : visite"));
        let long = "x".repeat(PROFILE_MAX * 2);
        assert!(prompt(Task::NewList, "a", &long, None, &[]).0.len() < sys.len() + PROFILE_MAX + 100, "profil borné");
    }

    /// Essai réel : télécharge le modèle (1,1 Go, hachages vérifiés) puis rédige une liste.
    /// `cargo test --release -- --ignored real_model` ; dossier : `RC_MODEL_DATA` (sinon ./target).
    #[test]
    #[ignore]
    fn real_model_writes_a_valid_list() {
        let data = std::env::var("RC_MODEL_DATA").map(std::path::PathBuf::from).unwrap_or_else(|_| "target".into());
        if !crate::llm_model::installed(&data) {
            crate::llm_model::download(&data, &|_, _| {}, &|| false).expect("téléchargement");
        }
        // Moteur réel du programme (llama.cpp ; candle si `RC_NO_VULKAN=1`), réglage
        // « Calcul de l'IA » lu dans `RC_COMPUTE` (auto, cpu, gpu).
        let compute = match std::env::var("RC_COMPUTE").as_deref() {
            Ok("cpu") => crate::engine::Compute::Cpu,
            Ok("gpu") => crate::engine::Compute::Gpu,
            _ => crate::engine::Compute::Auto,
        };
        let mut llm = crate::engine::load(&crate::llm_model::dir(&data), compute).expect("chargement");
        eprintln!("--- moteur : {:?}", llm.place());
        let (system, user) = prompt(Task::NewList, "Checklist de départ en vacances : maison, voiture, bagages", "Phrases courtes. Un @field.date en haut.", None, &[]);
        let start = std::time::Instant::now();
        let answer = llm.generate(&system, &user, max_tokens(Task::NewList, None), &mut |_| true).expect("génération");
        eprintln!("--- {:?} ---\n{answer}", start.elapsed());
        let list = check(&answer).expect("liste valable");
        eprintln!("--- après contrôle ---\n{list}");
        assert!(list.lines().any(|l| l.starts_with("- ")), "{list}");
        // Modification de la liste obtenue : réécrite entière, la différence est petite.
        let (system, user) = prompt(Task::Edit, "Ajoute une section Animaux avec deux tâches", "", Some(&list), &["Checklist de départ en vacances".into()]);
        let start = std::time::Instant::now();
        let answer = llm.generate(&system, &user, max_tokens(Task::Edit, Some(&list)), &mut |_| true).expect("génération");
        let edited = check_edit(&answer, &list).expect("liste modifiée valable");
        eprintln!("--- modification {:?} ---\n{edited}", start.elapsed());
        let (added, _) = crate::line_diff::counts(&crate::line_diff::diff(&list, &edited));
        assert!(added > 0, "{edited}");
    }
}
