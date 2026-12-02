//! Checklist ouverte dans un onglet : fichier, contenu, modifications, enregistrement.
//!
//! L'enregistrement est automatique (peu après la dernière modification). Si le fichier
//! a été modifié par un autre programme depuis sa lecture, il n'est jamais écrasé en
//! silence : `save` renvoie `SaveOutcome::Conflict` et l'interface demande quoi faire.

use crate::markdown;
use crate::model::Document;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Délai entre la dernière modification et l'enregistrement automatique (secondes).
pub const AUTOSAVE_DELAY: f64 = 1.0;

/// Taille maximale d'une checklist lue (garde-fou contre un mauvais fichier).
pub const MAX_BYTES: u64 = 8 * 1024 * 1024;

pub struct OpenDoc {
    pub path: PathBuf,
    pub doc: Document,
    /// Date de modification du fichier à la lecture (ou au dernier enregistrement).
    pub mtime: Option<SystemTime>,
    /// Instant (horloge de l'interface) de la dernière modification non enregistrée.
    pub dirty_since: Option<f64>,
}

#[derive(Debug, PartialEq)]
pub enum SaveOutcome {
    Saved,
    /// Le fichier a changé sur le disque depuis la lecture : rien n'a été écrit.
    Conflict,
    Failed(String),
}

/// Écrit un fichier dans un fichier voisin puis le remplace : jamais de fichier à moitié écrit.
pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp-rcl");
    std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path)).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Ajoute l'extension attendue si le nom choisi ne l'a pas (« Audit » → « Audit.md »).
/// Un point dans le nom (« Audit 2026.12 ») ne compte pas comme une extension.
pub fn with_extension(path: PathBuf, ext: &str) -> PathBuf {
    let has = path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext));
    if has {
        return path;
    }
    let mut s = path.into_os_string();
    s.push(format!(".{ext}"));
    PathBuf::from(s)
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl OpenDoc {
    pub fn open(path: &Path) -> Result<Self, String> {
        let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
        if meta.len() > MAX_BYTES {
            return Err(format!("> {} Mo", MAX_BYTES / 1024 / 1024));
        }
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        // UTF-8 attendu ; un caractère invalide est remplacé plutôt que de refuser le fichier.
        let text = String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).into_owned();
        Ok(Self { path: path.to_path_buf(), doc: markdown::parse(&text), mtime: meta.modified().ok(), dirty_since: None })
    }

    /// Nom affiché : titre de la checklist, sinon nom du fichier.
    pub fn name(&self) -> String {
        self.doc.title().map(str::to_string).unwrap_or_else(|| self.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty_since.is_some()
    }

    pub fn touch(&mut self, now: f64) {
        self.dirty_since = Some(now);
    }

    /// À enregistrer maintenant (modification plus ancienne que le délai).
    pub fn autosave_due(&self, now: f64) -> bool {
        self.dirty_since.is_some_and(|t| now - t >= AUTOSAVE_DELAY)
    }

    /// Enregistre ; `force` écrase même si le fichier a changé sur le disque.
    pub fn save(&mut self, force: bool) -> SaveOutcome {
        if !force && self.mtime.is_some() && modified(&self.path) != self.mtime {
            return SaveOutcome::Conflict;
        }
        match write_atomic(&self.path, &markdown::write(&self.doc)) {
            Ok(()) => {
                self.mtime = modified(&self.path);
                self.dirty_since = None;
                // Les lignes enregistrées deviennent la nouvelle référence.
                let text = markdown::write(&self.doc);
                self.doc = markdown::parse(&text);
                SaveOutcome::Saved
            }
            Err(e) => SaveOutcome::Failed(e.to_string()),
        }
    }

    /// Relit le fichier depuis le disque (modifications non enregistrées abandonnées).
    pub fn reload(&mut self) -> Result<(), String> {
        *self = Self::open(&self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rcl_doc_{}_{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("liste.md");
        std::fs::write(&p, text).unwrap();
        p
    }

    #[test]
    fn saves_and_detects_outside_changes() {
        let p = temp("conflict", "# T\n- [ ] a\n");
        let mut d = OpenDoc::open(&p).unwrap();
        let i = d.doc.item_indices().next().unwrap();
        d.doc.edit_item(i, |it| it.kind = it.kind.cycled());
        d.touch(0.0);
        assert!(d.autosave_due(2.0));
        assert_eq!(d.save(false), SaveOutcome::Saved);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "# T\n- [En cours] a\n");
        // Modifié par un autre programme : pas d'écrasement silencieux.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        std::fs::write(&p, "# T\n- [Validé] a\n").unwrap();
        d.doc.edit_item(i, |it| it.note = "x".into());
        assert_eq!(d.save(false), SaveOutcome::Conflict);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "# T\n- [Validé] a\n");
        assert_eq!(d.save(true), SaveOutcome::Saved);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn missing_extension_is_added() {
        assert_eq!(with_extension(PathBuf::from("a/Audit"), "md"), PathBuf::from("a/Audit.md"));
        assert_eq!(with_extension(PathBuf::from("a/Audit 2026.12"), "md"), PathBuf::from("a/Audit 2026.12.md"));
        assert_eq!(with_extension(PathBuf::from("a/Liste.MD"), "md"), PathBuf::from("a/Liste.MD"));
        assert_eq!(with_extension(PathBuf::from("r"), "html"), PathBuf::from("r.html"));
    }

    #[test]
    fn utf8_bom_is_ignored() {
        let p = temp("bom", "\u{feff}# Liste\n- [ ] a\n");
        assert_eq!(OpenDoc::open(&p).unwrap().name(), "Liste");
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }
}
