//! Noms des profils d'écriture de l'assistant : mêmes règles dans le programme et sur le
//! serveur (un nom unique par emplacement, valable aussi comme nom de fichier).

/// Longueur maximale d'un nom de profil.
pub const NAME_MAX: usize = 60;

/// Nom de profil valable (aussi comme nom de fichier sous Windows) : `None` si vide ou
/// fait seulement de caractères interdits.
pub fn clean_name(name: &str) -> Option<String> {
    let n: String = name.trim().chars().filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !c.is_control()).take(NAME_MAX).collect();
    let n = n.trim().trim_end_matches('.').trim().to_string();
    let reserved = ["con", "prn", "aux", "nul"].contains(&n.to_ascii_lowercase().as_str()) || (n.len() == 4 && ["com", "lpt"].iter().any(|p| n.to_ascii_lowercase().starts_with(p)));
    (!n.is_empty() && !n.starts_with('.') && !reserved).then_some(n)
}

/// Nom libre : `base`, sinon `base (2)`, `base (3)`… (comparaison sans tenir compte de la casse).
pub fn unique_name(base: &str, taken: &[String]) -> String {
    let free = |n: &str| !taken.iter().any(|t| t.eq_ignore_ascii_case(n));
    if free(base) {
        return base.to_string();
    }
    (2..).map(|i| format!("{base} ({i})")).find(|n| free(n)).unwrap_or_else(|| base.to_string())
}
