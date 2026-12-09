//! Mots de passe générés pour les champs « Mot de passe » : aléatoire du système
//! d'exploitation (`getrandom`), tirage uniforme (rejet des valeurs qui biaiseraient), au
//! moins une minuscule, une majuscule, un chiffre et un symbole.
//!
//! Caractères ambigus à la lecture ou à la dictée retirés (`0 O o 1 l I |`), symboles
//! choisis pour passer dans les formulaires et les claviers courants (pas d'espace, pas de
//! guillemets ni d'accolades, qui fermeraient la valeur dans le fichier).

/// Longueur proposée par défaut.
pub const DEFAULT_LEN: usize = 16;

const LOWER: &str = "abcdefghijkmnpqrstuvwxyz";
const UPPER: &str = "ABCDEFGHJKLMNPQRSTUVWXYZ";
const DIGITS: &str = "23456789";
const SYMBOLS: &str = "!#$%&*+-=?@_";

/// Nouveau mot de passe de `len` caractères (au moins 8) ; `None` si l'aléatoire du
/// système n'est pas disponible (jamais de repli sur un aléatoire faible).
pub fn generate(len: usize) -> Option<String> {
    let len = len.max(8);
    let classes = [LOWER, UPPER, DIGITS, SYMBOLS];
    let all: Vec<char> = classes.concat().chars().collect();
    loop {
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            out.push(all[uniform(all.len())?]);
        }
        // Chaque famille présente ; sinon nouveau tirage (rare dès 12 caractères).
        if classes.iter().all(|c| out.iter().any(|ch| c.contains(*ch))) {
            return Some(out.into_iter().collect());
        }
    }
}

/// Entier uniforme dans `0..n` (n ≤ 256) : octet aléatoire, rejeté s'il tombe dans la
/// dernière tranche incomplète.
fn uniform(n: usize) -> Option<usize> {
    debug_assert!(n > 0 && n <= 256);
    let limit = 256 - 256 % n;
    loop {
        let mut b = [0u8; 1];
        getrandom::getrandom(&mut b).ok()?;
        if (b[0] as usize) < limit {
            return Some(b[0] as usize % n);
        }
    }
}

/// Affichage masqué d'une valeur (longueur bornée : ne renseigne pas sur la longueur réelle).
pub fn masked(value: &str) -> String {
    if value.is_empty() {
        String::new()
    } else {
        "•".repeat(10)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_passwords_are_strong_and_safe_for_the_file() {
        for _ in 0..200 {
            let p = generate(DEFAULT_LEN).unwrap();
            assert_eq!(p.chars().count(), DEFAULT_LEN);
            assert!(p.chars().any(|c| c.is_ascii_lowercase()) && p.chars().any(|c| c.is_ascii_uppercase()));
            assert!(p.chars().any(|c| c.is_ascii_digit()) && p.chars().any(|c| SYMBOLS.contains(c)));
            assert!(!p.contains(['{', '}', ' ', '0', 'O', 'l', '1', 'I']), "{p}");
        }
        assert_ne!(generate(16), generate(16));
        assert_eq!(generate(3).unwrap().len(), 8);
        assert_eq!(masked(""), "");
    }
}
