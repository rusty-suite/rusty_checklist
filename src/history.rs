//! Annuler / rétablir d'un document : instantanés du texte Markdown (le format est la seule
//! vérité du document, voir `markdown::write`). Les frappes rapprochées forment une seule
//! étape, comme dans un traitement de texte.

/// Durée sous laquelle deux modifications forment une seule étape (secondes).
const MERGE_SECS: f64 = 0.8;
/// Étapes gardées.
const MAX_STEPS: usize = 200;

#[derive(Default)]
pub struct History {
    undo: Vec<String>,
    redo: Vec<String>,
    /// Dernier texte observé, et instant de la dernière étape enregistrée.
    last: Option<String>,
    last_step: f64,
}

impl History {
    /// Observe le texte actuel (une fois par image pour le document affiché) : s'il a changé,
    /// l'ancien texte devient une étape d'annulation.
    pub fn observe(&mut self, text: &str, now: f64) {
        match &self.last {
            None => self.last = Some(text.to_string()),
            Some(last) if last == text => {}
            Some(last) => {
                if now - self.last_step > MERGE_SECS || self.undo.is_empty() {
                    self.undo.push(last.clone());
                    if self.undo.len() > MAX_STEPS {
                        self.undo.remove(0);
                    }
                }
                self.last_step = now;
                self.redo.clear();
                self.last = Some(text.to_string());
            }
        }
    }

    /// La prochaine modification observée sera une étape à part, même juste après une autre
    /// (remplacement complet du texte, par exemple par l'assistant).
    pub fn checkpoint(&mut self) {
        self.last_step = f64::NEG_INFINITY;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Texte à remettre pour annuler (le texte actuel passe dans « rétablir »).
    pub fn undo(&mut self) -> Option<String> {
        let prev = self.undo.pop()?;
        if let Some(cur) = self.last.replace(prev.clone()) {
            self.redo.push(cur);
        }
        self.last_step = f64::NEG_INFINITY;
        Some(prev)
    }

    pub fn redo(&mut self) -> Option<String> {
        let next = self.redo.pop()?;
        if let Some(cur) = self.last.replace(next.clone()) {
            self.undo.push(cur);
        }
        self.last_step = f64::NEG_INFINITY;
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_and_merged_typing() {
        let mut h = History::default();
        h.observe("a", 0.0);
        assert!(!h.can_undo());
        h.observe("ab", 1.0);
        h.observe("abc", 1.2); // même étape (frappe rapprochée)
        h.observe("abcd", 3.0);
        assert_eq!(h.undo().as_deref(), Some("abc"));
        assert_eq!(h.undo().as_deref(), Some("a"));
        assert!(!h.can_undo());
        assert_eq!(h.redo().as_deref(), Some("abc"));
        // Une nouvelle modification efface « rétablir ».
        h.observe("x", 10.0);
        assert!(!h.can_redo());
        assert_eq!(h.undo().as_deref(), Some("abc"));
    }

    #[test]
    fn checkpoint_keeps_a_replacement_as_its_own_step() {
        let mut h = History::default();
        h.observe("a", 0.0);
        h.observe("ab", 1.0);
        h.checkpoint();
        h.observe("liste réécrite", 1.1); // juste après une frappe, mais étape à part
        assert_eq!(h.undo().as_deref(), Some("ab"));
        assert_eq!(h.undo().as_deref(), Some("a"));
    }
}
