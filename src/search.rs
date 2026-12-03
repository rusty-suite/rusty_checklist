//! Recherche de checklists par mots, tolérante aux fautes de frappe.
//!
//! La recherche est découpée en mots ; **chaque mot** doit se retrouver dans la checklist
//! (son nom, son dossier ou son contenu). Un mot correspond s'il est identique, s'il commence
//! le mot trouvé (« audi » → « audit »), ou s'il en est proche : une faute pour un mot de 4 à
//! 6 lettres, deux à partir de 7 (lettre en trop, en moins, changée ou deux lettres inversées).
//! Majuscules et accents sont ignorés (« reseau » trouve « Réseau »).
//!
//! Fonctions pures, sans dépendance au serveur : utilisées par la page web et l'API du
//! programme client, et réutilisables pour une recherche locale.

/// Champs d'une checklist, du plus important au moins important (poids du score).
pub const WEIGHT_NAME: u32 = 3;
pub const WEIGHT_FOLDER: u32 = 2;
pub const WEIGHT_CONTENT: u32 = 1;

/// Taille maximale du contenu lu pour la recherche (une checklist est bien plus petite).
pub const MAX_CONTENT: usize = 256 * 1024;

/// Lettre sans accent, en minuscule (les lettres les plus courantes du français, de
/// l'allemand et de l'italien ; les autres restent telles quelles).
fn fold(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'ö' | 'õ' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        c => c,
    }
}

/// Mots d'un texte : minuscules, sans accents, séparés par tout ce qui n'est pas lettre ou
/// chiffre ; les mots d'une seule lettre sont ignorés.
pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            cur.push(fold(c));
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out.retain(|w| w.chars().count() > 1);
    out
}

/// Mots de la recherche, sans doublons, au plus 12 (une recherche, pas un texte).
pub fn query_words(query: &str) -> Vec<String> {
    let mut w = words(query);
    w.dedup();
    let mut seen = std::collections::HashSet::new();
    w.retain(|x| seen.insert(x.clone()));
    w.truncate(12);
    w
}

/// Fautes tolérées pour un mot de recherche de `len` lettres.
fn tolerance(len: usize) -> usize {
    match len {
        0..=3 => 0,
        4..=6 => 1,
        _ => 2,
    }
}

/// Distance entre deux mots (lettre ajoutée, retirée, changée, ou deux lettres voisines
/// inversées), en s'arrêtant dès qu'elle dépasse `max`.
fn distance(a: &[char], b: &[char], max: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    let (n, m) = (a.len(), b.len());
    let mut prev2 = vec![0usize; m + 1];
    let mut prev: Vec<usize> = (0..=m).collect();
    let mut cur = vec![0usize; m + 1];
    for i in 1..=n {
        cur[0] = i;
        let mut row_min = cur[0];
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(prev2[j - 2] + 1);
            }
            cur[j] = v;
            row_min = row_min.min(v);
        }
        if row_min > max {
            return None;
        }
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    (prev[m] <= max).then_some(prev[m])
}

/// Qualité de la correspondance d'un mot de recherche avec un mot du texte : 3 identique,
/// 2 début de mot, 1 proche (faute de frappe), `None` sinon.
pub fn match_word(q: &str, w: &str) -> Option<u32> {
    if q == w {
        return Some(3);
    }
    let (qc, wc): (Vec<char>, Vec<char>) = (q.chars().collect(), w.chars().collect());
    if qc.len() >= 2 && wc.len() > qc.len() && wc.starts_with(&qc) {
        return Some(2);
    }
    let tol = tolerance(qc.len());
    if tol == 0 {
        return None;
    }
    if distance(&qc, &wc, tol).is_some() {
        return Some(1);
    }
    // Début de mot tapé avec une faute (« reseu » → « réseaux »).
    if wc.len() > qc.len() && distance(&qc, &wc[..qc.len()], tol).is_some() {
        return Some(1);
    }
    None
}

/// Score d'une checklist : `fields` = (mots du champ, poids). `None` si un mot de la
/// recherche ne se retrouve nulle part. Chaque mot compte sa meilleure correspondance.
pub fn score(query: &[String], fields: &[(&[String], u32)]) -> Option<u32> {
    if query.is_empty() {
        return None;
    }
    let mut total = 0;
    for q in query {
        let best = fields.iter().filter_map(|(ws, weight)| ws.iter().filter_map(|w| match_word(q, w)).max().map(|m| m * weight)).max()?;
        total += best;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(q: &str, name: &str, folder: &str, content: &str) -> Option<u32> {
        let (n, f, c) = (words(name), words(folder), words(content));
        score(&query_words(q), &[(&n, WEIGHT_NAME), (&f, WEIGHT_FOLDER), (&c, WEIGHT_CONTENT)])
    }

    #[test]
    fn words_ignore_case_accents_and_markdown() {
        assert_eq!(words("# Contrôle Réseau\n- [ ] Pare-feu (OK) à 2x"), ["controle", "reseau", "pare", "feu", "ok", "2x"]);
        assert_eq!(query_words("audit Audit  serveur"), ["audit", "serveur"]);
    }

    #[test]
    fn typos_prefixes_and_every_word_must_match() {
        assert_eq!(match_word("audit", "audit"), Some(3));
        assert_eq!(match_word("aud", "audit"), Some(2));
        assert_eq!(match_word("adit", "audit"), Some(1), "lettre oubliée");
        assert_eq!(match_word("auidt", "audit"), Some(1), "lettres inversées");
        assert_eq!(match_word("sevreur", "serveur"), Some(1));
        assert_eq!(match_word("sxrvxyr", "serveur"), None, "trop de fautes");
        assert_eq!(match_word("reseu", "reseaux"), Some(1), "début tapé avec une faute");
        assert_eq!(match_word("sql", "sel"), None, "mots courts : pas de faute tolérée");
        // Plusieurs mots : tous doivent se retrouver, quel que soit le champ.
        assert!(s("audit reseau", "Audit", "Technique/Réseau", "").is_some());
        assert!(s("audit imprimante", "Audit", "Technique", "- [ ] Pare-feu").is_none());
        assert!(s("pare-feu", "Audit", "", "- [ ] Pare-feu actif").is_some());
        // Le nom compte plus que le contenu.
        assert!(s("visite", "Visite", "", "") > s("visite", "Audit", "", "Prévoir une visite"));
        assert!(s("", "x", "", "").is_none());
    }
}
