//! Mots de passe générés pour les champs « Mot de passe », selon les réglages du champ
//! (`model::PwGen`, réglés avec le rouage en mode Éditer) :
//!
//! - **mots** (par défaut) : mots inventés prononçables (syllabes consonne + voyelle), un
//!   chiffre collé à la fin de chaque mot, séparés par « - » : `tavimo4-rebuko7` ; options :
//!   nombre de mots, séparateur, majuscule initiale, symbole final ;
//! - **caractères** : `Kp7#mWq2!xRt9Hz4` ; options : longueur, chiffres, symboles, majuscules.
//!
//! Aléatoire du système d'exploitation (`getrandom`), tirage uniforme (rejet des valeurs qui
//! biaiseraient). Caractères ambigus à la lecture retirés (`0 O o 1 l I |`) ; symboles choisis
//! pour passer dans les formulaires (ni espace, ni guillemet, ni accolade qui fermerait la
//! valeur dans le fichier). Mots inventés plutôt qu'un dictionnaire : aucune liste à
//! télécharger, même solidité dans toutes les langues.

use crate::model::{PwGen, PwKind};

const LOWER: &str = "abcdefghijkmnpqrstuvwxyz";
const UPPER: &str = "ABCDEFGHJKLMNPQRSTUVWXYZ";
const DIGITS: &str = "23456789";
const SYMBOLS: &str = "!#$%&*+-=?@_";
/// Syllabes : consonne + voyelle (17 × 5 = 85), 3 par mot (≈ 19 bits par mot).
const CONSONANTS: &str = "bcdfghjkmnprstvwz";
const VOWELS: &str = "aeiou";
const SYLLABLES_PER_WORD: usize = 3;

/// Nouveau mot de passe selon `gen` ; `None` si l'aléatoire du système n'est pas
/// disponible (jamais de repli sur un aléatoire faible).
pub fn generate_with(gen: PwGen) -> Option<String> {
    match gen.kind {
        PwKind::Words => words(gen),
        PwKind::Chars => chars(gen),
    }
}

fn words(gen: PwGen) -> Option<String> {
    let cons: Vec<char> = CONSONANTS.chars().collect();
    let vows: Vec<char> = VOWELS.chars().collect();
    let syms: Vec<char> = SYMBOLS.chars().collect();
    let mut out = Vec::new();
    for _ in 0..gen.count.max(1) {
        let mut w = String::new();
        for _ in 0..SYLLABLES_PER_WORD {
            w.push(cons[uniform(cons.len())?]);
            w.push(vows[uniform(vows.len())?]);
        }
        if gen.upper {
            let mut c = w.chars();
            w = c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default();
        }
        // Chiffre sans 0 ni 1 (confondus avec « o » et « l » à la lecture).
        if gen.digits {
            let d: Vec<char> = DIGITS.chars().collect();
            w.push(d[uniform(d.len())?]);
        }
        if gen.symbols {
            w.push(syms[uniform(syms.len())?]);
        }
        out.push(w);
    }
    let sep = if gen.sep == '\0' { String::new() } else { gen.sep.to_string() };
    Some(out.join(&sep))
}

fn chars(gen: PwGen) -> Option<String> {
    let mut classes = vec![LOWER];
    if gen.upper {
        classes.push(UPPER);
    }
    if gen.digits {
        classes.push(DIGITS);
    }
    if gen.symbols {
        classes.push(SYMBOLS);
    }
    let all: Vec<char> = classes.concat().chars().collect();
    let len = (gen.count as usize).max(8);
    loop {
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            out.push(all[uniform(all.len())?]);
        }
        // Chaque famille demandée présente ; sinon nouveau tirage (rare dès 12 caractères).
        if classes.iter().all(|c| out.iter().any(|ch| c.contains(*ch))) {
            return Some(out.into_iter().collect());
        }
    }
}

/// Solidité approximative en bits (affichée sous les réglages).
pub fn strength_bits(gen: PwGen) -> u32 {
    let lg = |n: usize| (n as f64).log2();
    let bits = match gen.kind {
        PwKind::Words => {
            let per = SYLLABLES_PER_WORD as f64 * lg(CONSONANTS.len() * VOWELS.len())
                + if gen.digits { lg(DIGITS.len()) } else { 0.0 }
                + if gen.symbols { lg(SYMBOLS.len()) } else { 0.0 };
            per * gen.count.max(1) as f64
        }
        PwKind::Chars => {
            let mut n = LOWER.len();
            if gen.upper {
                n += UPPER.len();
            }
            if gen.digits {
                n += DIGITS.len();
            }
            if gen.symbols {
                n += SYMBOLS.len();
            }
            lg(n) * gen.count as f64
        }
    };
    bits.floor() as u32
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
    fn default_is_two_words_with_a_digit_separated_by_a_dash() {
        for _ in 0..100 {
            let p = generate_with(PwGen::default()).unwrap();
            let parts: Vec<&str> = p.split('-').collect();
            assert_eq!(parts.len(), 2, "{p}");
            for w in parts {
                assert_eq!(w.len(), 7, "{p}");
                assert!(w[..6].chars().all(|c| c.is_ascii_lowercase()) && w.chars().last().unwrap().is_ascii_digit(), "{p}");
            }
        }
        assert!(strength_bits(PwGen::default()) >= 44);
    }

    #[test]
    fn options_change_the_shape() {
        let g = PwGen { kind: PwKind::Words, count: 3, sep: ' ', digits: false, symbols: true, upper: true };
        let p = generate_with(g).unwrap();
        let parts: Vec<&str> = p.split(' ').collect();
        assert_eq!(parts.len(), 3, "{p}");
        assert!(parts.iter().all(|w| w.chars().next().unwrap().is_ascii_uppercase() && SYMBOLS.contains(w.chars().last().unwrap())), "{p}");
        let none = PwGen { sep: '\0', ..PwGen::default() };
        assert!(!generate_with(none).unwrap().contains(['-', ' ']));
        let c = PwGen { kind: PwKind::Chars, count: 20, sep: '\0', digits: true, symbols: false, upper: false };
        let p = generate_with(c).unwrap();
        assert_eq!(p.len(), 20);
        assert!(p.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit()) && p.chars().any(|ch| ch.is_ascii_digit()), "{p}");
    }

    #[test]
    fn character_passwords_are_strong_and_safe_for_the_file() {
        let all = PwGen::of_kind(PwKind::Chars);
        for _ in 0..200 {
            let p = generate_with(all).unwrap();
            assert_eq!(p.chars().count(), 16);
            assert!(p.chars().any(|c| c.is_ascii_lowercase()) && p.chars().any(|c| c.is_ascii_uppercase()));
            assert!(p.chars().any(|c| c.is_ascii_digit()) && p.chars().any(|c| SYMBOLS.contains(c)));
            assert!(!p.contains(['{', '}', ' ', '0', 'O', 'l', '1', 'I']), "{p}");
        }
        assert_ne!(generate_with(all), generate_with(all));
        assert_eq!(generate_with(PwGen { count: 3, ..all }).unwrap().len(), 8);
        assert_eq!(masked(""), "");
    }
}
