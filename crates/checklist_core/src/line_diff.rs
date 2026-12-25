//! Différences ligne à ligne entre deux textes : ce que l'assistant propose de changer dans
//! une liste, montré avant tout accord (lignes gardées, ajoutées, retirées), dans le
//! programme comme sur la page web.
//!
//! Plus longue sous-suite commune (LCS) sur les lignes, après avoir mis de côté le début et la
//! fin identiques (le cas courant : quelques lignes changées au milieu). Au-delà d'une taille
//! raisonnable, le milieu est montré comme « tout retiré puis tout ajouté » plutôt que de
//! calculer longtemps.

use serde::Serialize;

/// Une ligne de la différence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "op", content = "text", rename_all = "lowercase")]
pub enum Change<'a> {
    Same(&'a str),
    Added(&'a str),
    Removed(&'a str),
}

/// Taille maximale du tableau LCS (lignes de `a` × lignes de `b`, après mise de côté).
const MAX_CELLS: usize = 4_000_000;

/// Différence de `before` vers `after`, dans l'ordre des lignes.
pub fn diff<'a>(before: &'a str, after: &'a str) -> Vec<Change<'a>> {
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..].iter().rev().zip(b[prefix..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (am, bm) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let mut out: Vec<Change> = a[..prefix].iter().map(|l| Change::Same(l)).collect();
    if am.len().saturating_mul(bm.len()) > MAX_CELLS {
        out.extend(am.iter().map(|l| Change::Removed(l)));
        out.extend(bm.iter().map(|l| Change::Added(l)));
    } else {
        out.extend(lcs(am, bm));
    }
    out.extend(a[a.len() - suffix..].iter().map(|l| Change::Same(l)));
    out
}

/// Nombre de lignes ajoutées et retirées.
pub fn counts(changes: &[Change]) -> (usize, usize) {
    changes.iter().fold((0, 0), |(add, rem), c| match c {
        Change::Added(_) => (add + 1, rem),
        Change::Removed(_) => (add, rem + 1),
        Change::Same(_) => (add, rem),
    })
}

fn lcs<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<Change<'a>> {
    let (n, m) = (a.len(), b.len());
    // len[i][j] : longueur de la LCS de a[i..] et b[j..].
    let mut len = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            len[at(i, j)] = if a[i] == b[j] { len[at(i + 1, j + 1)] + 1 } else { len[at(i + 1, j)].max(len[at(i, j + 1)]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::with_capacity(n + m));
    while i < n && j < m {
        if a[i] == b[j] {
            out.push(Change::Same(a[i]));
            i += 1;
            j += 1;
        } else if len[at(i + 1, j)] >= len[at(i, j + 1)] {
            out.push(Change::Removed(a[i]));
            i += 1;
        } else {
            out.push(Change::Added(b[j]));
            j += 1;
        }
    }
    out.extend(a[i..].iter().map(|l| Change::Removed(l)));
    out.extend(b[j..].iter().map(|l| Change::Added(l)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_in_the_middle_are_found() {
        let before = "# A\n- [ ] un\n- [ ] deux\n- [ ] trois\n";
        let after = "# A\n- [ ] un\n- [ ] deux bis\n- [ ] trois\n- [ ] quatre\n";
        let d = diff(before, after);
        assert_eq!(
            d,
            vec![
                Change::Same("# A"),
                Change::Same("- [ ] un"),
                Change::Removed("- [ ] deux"),
                Change::Added("- [ ] deux bis"),
                Change::Same("- [ ] trois"),
                Change::Added("- [ ] quatre"),
            ]
        );
        assert_eq!(counts(&d), (2, 1));
        assert!(diff("x\ny", "x\ny").iter().all(|c| matches!(c, Change::Same(_))));
        assert_eq!(diff("", "a"), vec![Change::Added("a")]);
    }
}
