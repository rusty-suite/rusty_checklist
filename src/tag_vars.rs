//! Variables de balises : un nom court par sorte d'élément d'une checklist (`@task`,
//! `@field.date`…), pour écrire un profil d'écriture précis (« préférer @choice à @task »).
//! Autocomplétion après `@` et description au survol dans l'éditeur de profils.
//!
//! RÈGLE : même liste que `docs/ELEMENTS.md` ; tout nouvel élément y reçoit sa variable,
//! avec sa description (`tags.<clé>`) dans les 7 langues.

/// Une variable de balise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TagVar {
    /// Nom écrit dans un profil (`@task`).
    pub name: &'static str,
    /// Syntaxe dans le fichier.
    pub syntax: &'static str,
    /// Clé de langue de la description (`tags.<key>`).
    pub key: &'static str,
}

pub const VARS: [TagVar; 17] = [
    TagVar { name: "@title", syntax: "# Title", key: "title" },
    TagVar { name: "@section", syntax: "## Section", key: "section" },
    TagVar { name: "@subsection", syntax: "### Sub-section", key: "subsection" },
    TagVar { name: "@task", syntax: "- [ ] text", key: "task" },
    TagVar { name: "@choice", syntax: "- ( ) text", key: "choice" },
    TagVar { name: "@field", syntax: "- Label {}", key: "field" },
    TagVar { name: "@field.date", syntax: "- Label {} <!-- date -->", key: "field_date" },
    TagVar { name: "@field.password", syntax: "- Label {} <!-- password -->", key: "field_password" },
    TagVar { name: "@field.images", syntax: "- Label {} <!-- images -->", key: "field_images" },
    TagVar { name: "@note", syntax: "{note}", key: "note" },
    TagVar { name: "@image", syntax: "![caption](.images/…)", key: "image" },
    TagVar { name: "@text", syntax: "plain line", key: "text" },
    TagVar { name: "@rule", syntax: "---", key: "rule" },
    TagVar { name: "@noprint", syntax: "<!-- noprint -->", key: "noprint" },
    TagVar { name: "@count", syntax: "<!-- count -->", key: "count" },
    TagVar { name: "@nocount", syntax: "<!-- nocount -->", key: "nocount" },
    TagVar { name: "@keep_sections", syntax: "<!-- keep-sections -->", key: "keep_sections" },
];

/// Caractère d'un nom de variable (après `@`).
pub fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '.'
}

/// Variable de ce nom (`@task`), si elle existe.
pub fn find(name: &str) -> Option<&'static TagVar> {
    VARS.iter().find(|v| v.name.eq_ignore_ascii_case(name))
}

/// Variables qui commencent par `prefix` (`@fi` → les champs), dans l'ordre de la liste.
pub fn completions(prefix: &str) -> Vec<&'static TagVar> {
    let p = prefix.to_ascii_lowercase();
    VARS.iter().filter(|v| v.name.starts_with(&p)).collect()
}

/// Mot `@…` qui contient la position `at` (octets) de `text` : (début, fin).
pub fn word_at(text: &str, at: usize) -> Option<(usize, usize)> {
    let at = at.min(text.len());
    let start = text[..at].rfind(|c: char| !is_name_char(c) && c != '@').map(|i| i + 1).unwrap_or(0);
    let rest = &text[start..];
    if !rest.starts_with('@') {
        return None;
    }
    let mut len = 1 + rest[1..].find(|c: char| !is_name_char(c)).unwrap_or(rest.len() - 1);
    // Point final d'une phrase (« … un @field.images. ») : pas dans le nom.
    while len > 1 && rest[..len].ends_with('.') {
        len -= 1;
    }
    Some((start, start + len))
}

/// Variables écrites dans un texte (pour la légende donnée au modèle, et le surlignage).
pub fn used(text: &str) -> Vec<&'static TagVar> {
    let mut out: Vec<&'static TagVar> = Vec::new();
    let mut i = 0;
    while let Some(off) = text[i..].find('@') {
        let start = i + off;
        if let Some((s, e)) = word_at(text, start + 1) {
            if let Some(v) = find(&text[s..e]) {
                if !out.contains(&v) {
                    out.push(v);
                }
            }
            i = e.max(start + 1);
        } else {
            i = start + 1;
        }
    }
    out
}

/// Légende des variables d'un profil, donnée au modèle avec le profil.
pub fn legend(text: &str) -> String {
    used(text).iter().map(|v| format!("{} = {}", v.name, v.syntax)).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_word_and_legend() {
        assert_eq!(completions("@fi").len(), 4);
        assert_eq!(completions("@field.d")[0].name, "@field.date");
        let t = "Préférer @choice à @task, avec un @field.images.";
        let p = t.find("@task").unwrap();
        assert_eq!(word_at(t, p + 3).map(|(s, e)| &t[s..e]), Some("@task"));
        assert_eq!(word_at(t, 2), None);
        let names: Vec<_> = used(t).iter().map(|v| v.name).collect();
        assert_eq!(names, vec!["@choice", "@task", "@field.images"]);
        assert!(legend(t).contains("@task = - [ ] text"));
        assert!(find("@inconnu").is_none());
        // Chaque variable a un nom unique et correct.
        for (i, v) in VARS.iter().enumerate() {
            assert!(v.name.starts_with('@') && v.name[1..].chars().all(is_name_char), "{}", v.name);
            assert!(VARS[i + 1..].iter().all(|w| w.name != v.name));
        }
    }
}
