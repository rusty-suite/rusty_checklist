//! Profils d'écriture de l'assistant : plusieurs par personne, chacun avec un **nom
//! unique** (comme un fichier) dans son emplacement :
//! - **ce poste** : un fichier `<nom>.md` dans le dossier de données (`profiles/`) ;
//! - **mon compte serveur** : rangé par le serveur dans l'espace du compte, privé (voir
//!   `checklist_core::connection` : `profiles`, `profile`, `save_profile`…).
//!
//! On peut renommer, dupliquer, supprimer, copier ou déplacer d'un emplacement à l'autre.

use std::path::{Path, PathBuf};

/// Emplacement d'un profil.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Place {
    Local,
    Server,
}

/// Désignation d'un profil (emplacement et nom), gardée dans les réglages (profil par défaut).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProfileRef {
    pub place: Place,
    pub name: String,
}

pub use crate::profile_names::{clean_name, unique_name};

/// Profils de ce poste.
pub struct LocalProfiles {
    dir: PathBuf,
}

impl LocalProfiles {
    pub fn new(data_dir: &Path) -> LocalProfiles {
        LocalProfiles { dir: data_dir.join("profiles") }
    }

    fn file(&self, name: &str) -> Option<PathBuf> {
        clean_name(name).filter(|n| n == name).map(|n| self.dir.join(format!("{n}.md")))
    }

    /// Noms, dans l'ordre alphabétique.
    pub fn names(&self) -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("md")))
            .filter_map(|e| e.path().file_stem().map(|s| s.to_string_lossy().to_string()))
            .collect();
        out.sort_by_key(|n| n.to_lowercase());
        out
    }

    pub fn read(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.file(name)?).ok()
    }

    /// Écrit (crée ou remplace) un profil.
    pub fn write(&self, name: &str, text: &str) -> Result<(), String> {
        let f = self.file(name).ok_or("name")?;
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        crate::document::write_atomic(&f, text).map_err(|e| e.to_string())
    }

    /// Renomme ; refusé si le nouveau nom est déjà pris (autre profil).
    pub fn rename(&self, name: &str, new: &str) -> Result<(), String> {
        let (from, to) = (self.file(name).ok_or("name")?, self.file(new).ok_or("name")?);
        if !name.eq_ignore_ascii_case(new) && self.names().iter().any(|n| n.eq_ignore_ascii_case(new)) {
            return Err("taken".into());
        }
        std::fs::rename(from, to).map_err(|e| e.to_string())
    }

    pub fn delete(&self, name: &str) -> Result<(), String> {
        std::fs::remove_file(self.file(name).ok_or("name")?).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_profiles_have_unique_safe_names() {
        let dir = std::env::temp_dir().join(format!("rcl_prof_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let p = LocalProfiles::new(&dir);
        p.write("Visite standard", "Phrases courtes.").unwrap();
        p.write("Audits", "Préférer @choice.").unwrap();
        assert_eq!(p.names(), vec!["Audits", "Visite standard"]);
        assert_eq!(p.read("Audits").as_deref(), Some("Préférer @choice."));
        assert_eq!(p.rename("Audits", "visite STANDARD"), Err("taken".into()), "nom déjà pris");
        p.rename("Audits", "Audits courts").unwrap();
        assert!(p.read("Audits").is_none() && p.read("Audits courts").is_some());
        assert!(p.write("../evasion", "x").is_err() && p.write("a:b", "x").is_err(), "noms dangereux refusés");
        p.delete("Audits courts").unwrap();
        assert_eq!(p.names(), vec!["Visite standard"]);
        assert_eq!(unique_name("Visite standard", &p.names()), "Visite standard (2)");
        assert_eq!(clean_name("  Mon profil.  ").as_deref(), Some("Mon profil"));
        assert_eq!(clean_name("con"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
