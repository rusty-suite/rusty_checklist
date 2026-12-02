//! Modèles d'exemple : checklists prêtes à copier, dans plusieurs langues.
//!
//! Source : le dossier `templates/` du dépôt (`index.toml` et `templates/<langue>/<id>.md`).
//! - Une copie est **intégrée au programme** : les modèles sont disponibles hors ligne.
//! - Quand l'ordinateur est en ligne, l'index et les fichiers sont **relus depuis le dépôt**
//!   (`refresh_remote`) et gardés dans `<données>/templates/` : de nouveaux modèles ou
//!   langues arrivent sans nouvelle version du programme.
//! - Tout ce qui est téléchargé est vérifié avant d'être gardé : identifiants et codes de
//!   langue limités à des caractères sûrs (aucun chemin), tailles bornées, Markdown lisible.
//!
//! La langue proposée est celle de l'interface (`lang_code`), avec repli sur l'anglais.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Adresse des modèles dans le dépôt.
const REMOTE_BASE: &str = "https://raw.githubusercontent.com/rusty-suite/rusty_checklist/main/templates";
/// Taille maximale de l'index et d'un modèle téléchargés.
const MAX_INDEX_BYTES: u64 = 64 * 1024;
const MAX_TEMPLATE_BYTES: u64 = 256 * 1024;

/// Copie intégrée : index puis (langue, identifiant, contenu).
const EMBEDDED_INDEX: &str = include_str!("../templates/index.toml");
const EMBEDDED: &[(&str, &str, &str)] = &[
    ("fr", "poste-de-travail", include_str!("../templates/fr/poste-de-travail.md")),
    ("en", "poste-de-travail", include_str!("../templates/en/poste-de-travail.md")),
    ("de", "poste-de-travail", include_str!("../templates/de/poste-de-travail.md")),
    ("it", "poste-de-travail", include_str!("../templates/it/poste-de-travail.md")),
    ("fr", "audit-securite", include_str!("../templates/fr/audit-securite.md")),
    ("en", "audit-securite", include_str!("../templates/en/audit-securite.md")),
    ("de", "audit-securite", include_str!("../templates/de/audit-securite.md")),
    ("it", "audit-securite", include_str!("../templates/it/audit-securite.md")),
    ("fr", "depart-collaborateur", include_str!("../templates/fr/depart-collaborateur.md")),
    ("en", "depart-collaborateur", include_str!("../templates/en/depart-collaborateur.md")),
    ("de", "depart-collaborateur", include_str!("../templates/de/depart-collaborateur.md")),
    ("it", "depart-collaborateur", include_str!("../templates/it/depart-collaborateur.md")),
];

/// Un modèle de l'index.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Template {
    pub id: String,
    /// Titre et description par code de langue (`fr`, `en`…).
    pub title: BTreeMap<String, String>,
    #[serde(default)]
    pub description: BTreeMap<String, String>,
    /// Langues dans lesquelles le modèle existe.
    pub languages: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
struct Index {
    #[serde(default)]
    template: Vec<Template>,
}

/// Code de langue d'un modèle pour une langue de l'interface : `CH_fr` → `fr`, `EN_en` → `en`.
pub fn lang_code(stem: &str) -> String {
    stem.split('_').nth(1).unwrap_or("en").chars().take(2).collect::<String>().to_lowercase()
}

/// Identifiant sûr (sert de nom de fichier) : minuscules, chiffres, tirets.
fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Code de langue sûr : `fr`, `de`, `pt-br`…
fn safe_lang(l: &str) -> bool {
    let mut parts = l.split('-');
    let main_ok = parts.next().is_some_and(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_lowercase()));
    main_ok && parts.all(|p| (2..=3).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric())) && l.len() <= 8
}

/// Lit et vérifie un index ; les entrées non conformes sont écartées.
fn parse_index(text: &str) -> Vec<Template> {
    let index: Index = toml::from_str(text).unwrap_or_default();
    index
        .template
        .into_iter()
        .filter(|t| safe_id(&t.id) && !t.languages.is_empty() && t.languages.iter().all(|l| safe_lang(l)))
        .collect()
}

impl Template {
    /// Texte dans la langue voulue, sinon en anglais, sinon le premier disponible.
    fn pick<'a>(map: &'a BTreeMap<String, String>, lang: &str) -> &'a str {
        map.get(lang).or_else(|| map.get("en")).or_else(|| map.values().next()).map(String::as_str).unwrap_or("")
    }

    pub fn title_in(&self, lang: &str) -> &str {
        Self::pick(&self.title, lang)
    }

    pub fn description_in(&self, lang: &str) -> &str {
        Self::pick(&self.description, lang)
    }

    /// Langue du fichier à copier : celle demandée si elle existe, sinon l'anglais, sinon la première.
    pub fn best_language(&self, lang: &str) -> String {
        [lang, "en"].iter().find(|l| self.languages.iter().any(|x| x == *l)).map(|l| l.to_string()).unwrap_or_else(|| self.languages[0].clone())
    }
}

fn cache_dir(work_dir: &Path) -> PathBuf {
    work_dir.join("templates")
}

/// Modèles disponibles : copie téléchargée si elle est valide, sinon copie intégrée.
pub fn load(work_dir: &Path) -> Vec<Template> {
    let cached = std::fs::read_to_string(cache_dir(work_dir).join("index.toml")).map(|t| parse_index(&t)).unwrap_or_default();
    if cached.is_empty() {
        parse_index(EMBEDDED_INDEX)
    } else {
        cached
    }
}

/// Contenu Markdown d'un modèle dans une langue (copie téléchargée, sinon intégrée).
pub fn content(work_dir: &Path, id: &str, lang: &str) -> Option<String> {
    if !safe_id(id) || !safe_lang(lang) {
        return None;
    }
    std::fs::read_to_string(cache_dir(work_dir).join(lang).join(format!("{id}.md")))
        .ok()
        .or_else(|| EMBEDDED.iter().find(|(l, i, _)| *l == lang && *i == id).map(|(_, _, c)| c.to_string()))
}

/// Télécharge un texte (taille bornée).
fn fetch(url: &str, user_agent: &str, max: u64) -> Result<String, String> {
    use std::io::Read;
    let resp = ureq::get(url).set("User-Agent", user_agent).timeout(std::time::Duration::from_secs(10)).call().map_err(|e| e.to_string())?;
    let mut text = String::new();
    resp.into_reader().take(max + 1).read_to_string(&mut text).map_err(|e| e.to_string())?;
    if text.len() as u64 > max {
        return Err(format!("{url} : > {max} octets"));
    }
    Ok(text)
}

/// Relit les modèles depuis le dépôt et les garde localement. Renvoie le nombre de fichiers.
/// En cas d'échec, la copie précédente (ou intégrée) reste utilisée.
pub fn refresh_remote(work_dir: &Path, user_agent: &str) -> Result<usize, String> {
    let index_text = fetch(&format!("{REMOTE_BASE}/index.toml"), user_agent, MAX_INDEX_BYTES)?;
    let templates = parse_index(&index_text);
    if templates.is_empty() {
        return Err("index vide ou invalide".into());
    }
    let dir = cache_dir(work_dir);
    let mut count = 0;
    for t in &templates {
        for lang in &t.languages {
            let text = fetch(&format!("{REMOTE_BASE}/{lang}/{}.md", t.id), user_agent, MAX_TEMPLATE_BYTES)?;
            // Un modèle doit contenir au moins une case ou un champ.
            if crate::markdown::parse(&text).item_indices().next().is_none() {
                return Err(format!("{lang}/{} : aucun élément", t.id));
            }
            std::fs::create_dir_all(dir.join(lang)).map_err(|e| e.to_string())?;
            crate::document::write_atomic(&dir.join(lang).join(format!("{}.md", t.id)), &text).map_err(|e| e.to_string())?;
            count += 1;
        }
    }
    // L'index en dernier : jamais un index qui annonce des fichiers absents.
    crate::document::write_atomic(&dir.join("index.toml"), &index_text).map_err(|e| e.to_string())?;
    Ok(count)
}

/// Nom de fichier proposé pour une nouvelle checklist : titre et date, caractères sûrs.
pub fn suggested_file_name(title: &str) -> String {
    let clean: String = title.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { ' ' }).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{} {}.md", clean, chrono::Local::now().format("%Y-%m-%d"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_templates_are_complete_and_valid() {
        let list = parse_index(EMBEDDED_INDEX);
        assert_eq!(list.len(), 3);
        for t in &list {
            for lang in &t.languages {
                let text = EMBEDDED.iter().find(|(l, i, _)| l == lang && *i == t.id).map(|(_, _, c)| *c).unwrap_or_else(|| panic!("{lang}/{} absent", t.id));
                let doc = crate::markdown::parse(text);
                assert!(doc.item_indices().count() >= 5, "{lang}/{}", t.id);
                assert_eq!(doc.title(), Some(t.title_in(lang)), "{lang}/{} : titre", t.id);
                // Modèle vierge : aucune case cochée.
                assert!(doc.item_indices().all(|i| doc.item(i).unwrap().kind.state("") == crate::model::State::Todo));
            }
        }
    }

    #[test]
    fn language_of_the_interface_is_proposed_with_english_fallback() {
        assert_eq!(lang_code("CH_fr"), "fr");
        assert_eq!(lang_code("EN_en"), "en");
        assert_eq!(lang_code("DE_de"), "de");
        let t = &parse_index(EMBEDDED_INDEX)[0];
        assert_eq!(t.best_language("it"), "it");
        assert_eq!(t.best_language("es"), "en");
        assert_eq!(t.title_in("es"), t.title_in("en"));
    }

    #[test]
    fn unsafe_entries_are_rejected() {
        let text = r#"
[[template]]
id = "../../evil"
title = { en = "x" }
languages = ["en"]

[[template]]
id = "ok"
title = { en = "x" }
languages = ["en", "../fr"]

[[template]]
id = "good-one"
title = { en = "Good" }
languages = ["en", "pt-br"]
"#;
        let list = parse_index(text);
        assert_eq!(list.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["good-one"]);
        assert!(content(Path::new("."), "../x", "en").is_none());
        assert!(content(Path::new("."), "poste-de-travail", "..").is_none());
    }

    #[test]
    fn suggested_name_is_a_safe_file_name() {
        let name = suggested_file_name("Audit : sécurité / réseau?");
        assert!(name.starts_with("Audit sécurité réseau ") && name.ends_with(".md"));
        assert!(!name.contains(['/', '\\', ':', '?']));
    }
}
