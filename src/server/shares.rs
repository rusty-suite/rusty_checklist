//! Listes partagées : un fichier du dossier partagé est un **modèle** par défaut (l'utiliser
//! en fait une copie personnelle) ou une **liste partagée** (remplie par tous ceux qui ont le
//! droit « Collaborer », en direct).
//!
//! La marque est gardée dans les données du serveur (`<données>/server/shared.toml`), hors
//! des dossiers partagés : personne ne peut la changer en déposant un fichier.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shares {
    /// Chemins (dans l'arborescence du serveur) des listes partagées.
    #[serde(default)]
    shared: BTreeSet<String>,
}

impl Shares {
    pub fn load(data_dir: &Path) -> Self {
        std::fs::read_to_string(Self::file(data_dir)).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        let path = Self::file(data_dir);
        std::fs::create_dir_all(path.parent().unwrap_or(data_dir)).map_err(|e| e.to_string())?;
        let text = toml::to_string(self).map_err(|e| e.to_string())?;
        crate::document::write_atomic(&path, &text).map_err(|e| e.to_string())
    }

    fn file(data_dir: &Path) -> PathBuf {
        data_dir.join("server").join("shared.toml")
    }

    pub fn is_shared(&self, path: &str) -> bool {
        self.shared.contains(path)
    }

    pub fn set(&mut self, path: &str, shared: bool) {
        if shared {
            self.shared.insert(path.to_string());
        } else {
            self.shared.remove(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_are_saved_and_read() {
        let dir = std::env::temp_dir().join(format!("rcl_shares_{}", std::process::id()));
        let mut s = Shares::default();
        s.set("Clients/audit.md", true);
        s.set("x.md", true);
        s.set("x.md", false);
        s.save(&dir).unwrap();
        let back = Shares::load(&dir);
        assert!(back.is_shared("Clients/audit.md") && !back.is_shared("x.md"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
