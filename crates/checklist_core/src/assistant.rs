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
    /// Orthographe, grammaire et ponctuation de la liste ouverte corrigées, rien d'autre
    /// (bouton « Corriger l'orthographe »).
    Spelling,
}

impl Task {
    /// La tâche réécrit la liste ouverte (et a besoin d'elle).
    pub fn rewrites(self) -> bool {
        matches!(self, Task::Edit | Task::Spelling)
    }
}

/// Demande faite au modèle pour « Corriger l'orthographe ».
const SPELLING_REQUEST: &str = "corrige seulement l'orthographe, la grammaire et la ponctuation de tous les textes (titre, sections, tâches, notes, valeurs des champs). Garde TOUTES les lignes, dans le même ordre, y compris les champs « Libellé {valeur} » avec leur valeur. Garde la langue de la liste. Ne change rien d'autre : ni les cases, ni les marques, ni le sens.";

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
        (Task::Spelling, Some(doc)) => user.push_str(&format!(
            "Liste actuelle :\n{}\n\nRéécris la liste ENTIÈRE : {SPELLING_REQUEST}\nRéponse :",
            doc.chars().take(CURRENT_MAX).collect::<String>().trim_end(),
        )),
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
        (Task::Edit | Task::Spelling, Some(doc)) => (doc.chars().take(CURRENT_MAX).count() / 3 + 400).clamp(900, 3000),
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

/// Vérifie la réponse selon la tâche (`base` : liste donnée au modèle, pour une réécriture).
pub fn check_for(task: Task, answer: &str, base: Option<&str>) -> Result<String, &'static str> {
    match (task, base) {
        (Task::Spelling, Some(b)) => check_spelling(answer, b),
        (Task::Edit, Some(b)) => check_edit(answer, b),
        _ => check(answer),
    }
}

/// Comme `check`, pour une correction d'orthographe de `current` : les cases sont reprises
/// **par position** (le libellé corrigé ne ressemble plus tout à fait à l'ancien) ; état des
/// cases gardé, textes et valeurs corrigés. Si le modèle a changé la structure (nombre ou
/// sorte des cases), on se rabat sur le rapprochement par libellé (`check_edit`).
pub fn check_spelling(answer: &str, current: &str) -> Result<String, &'static str> {
    let before = crate::markdown::parse(current);
    // Réponse nettoyée sans remise à zéro : les valeurs corrigées par le modèle sont voulues.
    let mut doc = crate::markdown::parse(&format_text(answer));
    if doc.item_indices().next().is_none() {
        return Err("empty");
    }
    while doc.lines.last().is_some_and(|l| matches!(l.kind, LineKind::Text | LineKind::Blank)) {
        doc.lines.pop();
    }
    let old: Vec<crate::model::Item> = before.item_indices().filter_map(|i| before.item(i).cloned()).collect();
    let mut used = vec![false; old.len()];
    for i in doc.item_indices().collect::<Vec<_>>() {
        let Some(new) = doc.item(i).cloned() else { continue };
        // Case d'avant la plus ressemblante (même sorte, libellé proche malgré les fautes
        // corrigées ; lignes ajoutées ou oubliées par le modèle sans conséquence).
        let best = old
            .iter()
            .enumerate()
            .filter(|(k, o)| !used[*k] && std::mem::discriminant(&o.kind) == std::mem::discriminant(&new.kind))
            .map(|(k, o)| (k, similarity(&o.label, &new.label)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match best {
            Some((k, score)) if score >= 0.5 => {
                used[k] = true;
                let o = &old[k];
                doc.edit_item(i, |it| {
                    // État gardé ; la note ou la valeur corrigée reste celle du modèle, sauf
                    // s'il l'a vidée (on ne perd jamais une valeur saisie).
                    it.kind = o.kind;
                    if it.note.trim().is_empty() {
                        it.note = o.note.clone();
                    }
                });
            }
            // Ligne nouvelle (le modèle n'aurait pas dû en ajouter) : à faire, vide.
            _ => doc.edit_item(i, |it| {
                it.kind = match it.kind {
                    ItemKind::Task(_) => ItemKind::Task(TaskStatus::Todo),
                    ItemKind::Choice(_) => ItemKind::Choice(ChoiceStatus::Todo),
                    k => k,
                };
            }),
        }
    }
    doc.trailing_newline = true;
    Ok(crate::markdown::write(&doc))
}

/// Ressemblance de deux libellés (1 : identiques), sans tenir compte de la casse :
/// 1 − distance d'édition / longueur du plus long.
fn similarity(a: &str, b: &str) -> f32 {
    let a: Vec<char> = a.trim().to_lowercase().chars().collect();
    let b: Vec<char> = b.trim().to_lowercase().chars().collect();
    let longest = a.len().max(b.len());
    if longest == 0 {
        return 1.0;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + usize::from(ca != cb)).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    1.0 - prev[b.len()] as f32 / longest as f32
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
    let mut doc = crate::markdown::parse(&format_text(answer));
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

/// Texte de la réponse réduit aux lignes du format : le modèle entoure parfois sa réponse
/// d'un bloc ``` ou d'une phrase.
fn format_text(answer: &str) -> String {
    answer
        .lines()
        .filter(|l| !l.trim_start().starts_with("```"))
        .map(strip_after_marker)
        .skip_while(|l| !is_format_line(l))
        .collect::<Vec<_>>()
        .join("\n")
        .trim_end()
        .to_string()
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
        // Orthographe : cases reprises par position (libellés corrigés), valeurs corrigées.
        let current_sp = "# Visit\n- [x] Coupper le courrant\n- Client {Dupond}\n";
        let out = check_spelling("# Visite\n- [ ] Couper le courant\n- Client {Dupont}\n", current_sp).unwrap();
        assert!(out.contains("- [Validé] Couper le courant") && out.contains("- Client {Dupont}") && out.starts_with("# Visite"), "{out}");
        // Ligne oubliée par le modèle : les autres gardent leur état (ressemblance des libellés).
        let short = check_spelling("# Visite\n- [ ] Couper le courant\n", current_sp).unwrap();
        assert!(short.contains("- [Validé] Couper le courant"), "{short}");
        assert!(check_spelling("# V\n- [ ] autre chose\n", current_sp).unwrap().contains("- [ ] autre chose"), "ligne sans rapport : à faire");
        assert!(similarity("Coupper le courrant", "Couper le courant") > 0.8 && similarity("abc", "xyz") < 0.5);
        let (_, user) = prompt(Task::Spelling, "", "", Some("# Visit\n"), &[]);
        assert!(user.contains("orthographe") && user.contains("# Visit"));
        assert!(Task::Spelling.rewrites() && !Task::NewList.rewrites());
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

    /// Essai réel de « Corriger l'orthographe » (`RC_MODEL_DATA`, modèle déjà installé).
    #[test]
    #[ignore]
    fn real_model_corrects_spelling_and_keeps_states() {
        let data = std::path::PathBuf::from(std::env::var("RC_MODEL_DATA").expect("RC_MODEL_DATA"));
        let mut llm = crate::engine::load(&crate::llm_model::dir(&data), crate::engine::Compute::Auto).expect("chargement");
        let list = "# Visitte du locale électrique\n- [x] Coupper le courrant générale\n- ( ) Extincteure présant\n- Technicien {Jean Dupond}\n";
        let (system, user) = prompt(Task::Spelling, "", "", Some(list), &[]);
        let start = std::time::Instant::now();
        let answer = llm.generate(&system, &user, max_tokens(Task::Spelling, Some(list)), &mut |_| true).expect("génération");
        let fixed = check_spelling(&answer, list).expect("liste valable");
        eprintln!("--- {:?} ---\n{fixed}", start.elapsed());
        assert!(fixed.contains("[Validé]"), "case cochée gardée : {fixed}");
        assert!(fixed.contains("Couper le courant"), "orthographe corrigée : {fixed}");
    }
}
