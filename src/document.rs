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
    /// Fichier (liste locale) ; pour une liste d'un serveur, une étiquette `serveur/nom`.
    pub path: PathBuf,
    pub doc: Document,
    /// Date de modification du fichier à la lecture (ou au dernier enregistrement).
    pub mtime: Option<SystemTime>,
    /// Instant (horloge de l'interface) de la dernière modification non enregistrée.
    pub dirty_since: Option<f64>,
    /// Identifiant de l'onglet (stable quand les onglets se déplacent).
    pub id: u64,
    /// Liste ouverte depuis un serveur : jamais écrite sur le disque, ses modifications
    /// partent au serveur sous forme d'instructions (voir `remote`).
    pub remote: Option<crate::remote::RemoteLink>,
    /// Brouillon interne (connecté à un serveur) : « Enregistrer » l'envoie au serveur au lieu
    /// de l'écrire sur le disque (voir `ui::save`).
    pub draft: bool,
    /// Annuler / rétablir.
    pub history: crate::history::History,
    /// Ligne choisie (anneau teal sur la page, panneau de droite).
    pub selected: Option<usize>,
    /// État de la vue de cet onglet quand il n'est pas affiché (mode, zoom, recherche) :
    /// chaque onglet garde le sien (voir `App::switch_to`).
    pub view: Option<crate::app::TabView>,
}

/// Prochain identifiant d'onglet.
pub fn next_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug, PartialEq)]
pub enum SaveOutcome {
    Saved,
    /// Le fichier a changé sur le disque depuis la lecture : rien n'a été écrit.
    Conflict,
    Failed(String),
}

// Écriture sûre et motifs d'échec : dans la bibliothèque commune.
pub use checklist_core::fsio::{with_extension, write_atomic};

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
        Ok(Self::new(path.to_path_buf(), markdown::parse(&text), meta.modified().ok(), None))
    }

    /// Liste d'un serveur, lue depuis `data`.
    pub fn remote(link: crate::remote::RemoteLink, label: &str) -> Self {
        let doc = link.synced.clone();
        Self::new(PathBuf::from(label), doc, None, Some(link))
    }

    fn new(path: PathBuf, doc: crate::model::Document, mtime: Option<SystemTime>, remote: Option<crate::remote::RemoteLink>) -> Self {
        Self { path, doc, mtime, dirty_since: None, id: next_id(), remote, draft: false, history: Default::default(), selected: None, view: None }
    }

    /// Nature du document ouvert (badge de la barre d'outils, icône de l'onglet).
    pub fn nature(&self) -> crate::nature::Nature {
        use crate::nature::Nature;
        match &self.remote {
            Some(r) if r.is_template => Nature::Template,
            Some(r) if r.mine => Nature::Mine,
            Some(_) => Nature::Shared,
            None if self.draft => Nature::Draft,
            None => Nature::of_local(&self.doc),
        }
    }

    /// Note l'état actuel pour annuler / rétablir (appelé à chaque image pour l'onglet affiché).
    pub fn observe(&mut self, now: f64) {
        let text = markdown::write(&self.doc);
        self.history.observe(&text, now);
    }

    /// Annule (`redo` faux) ou rétablit la dernière modification.
    pub fn step_history(&mut self, redo: bool, now: f64) -> bool {
        let text = if redo { self.history.redo() } else { self.history.undo() };
        let Some(text) = text else { return false };
        let newline = self.doc.newline.clone();
        self.doc = markdown::parse(&text);
        self.doc.newline = newline;
        self.touch(now);
        true
    }

    /// Nom affiché : liste d'un serveur, son nom (celui de la checklist de travail, distinct
    /// du modèle) ; sinon titre de la checklist, sinon nom du fichier.
    pub fn name(&self) -> String {
        if let Some(r) = self.remote.as_ref().filter(|r| !r.name.is_empty()) {
            return r.name.clone();
        }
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
                let newline = self.doc.newline.clone();
                self.doc = markdown::parse(&text);
                self.doc.newline = newline;
                SaveOutcome::Saved
            }
            Err(e) => SaveOutcome::Failed(e.to_string()),
        }
    }

    /// Relit le fichier depuis le disque (modifications non enregistrées abandonnées).
    pub fn reload(&mut self) -> Result<(), String> {
        if self.remote.is_some() {
            // Liste d'un serveur : relue par l'actualisation, jamais depuis le disque.
            return Ok(());
        }
        let fresh = Self::open(&self.path)?;
        // Même onglet (identifiant, brouillon) : seul le contenu est relu.
        self.doc = fresh.doc;
        self.mtime = fresh.mtime;
        self.dirty_since = None;
        self.selected = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use checklist_core::fsio::SaveFailure;

    #[test]
    fn failures_are_named() {
        use std::io::{Error, ErrorKind};
        assert_eq!(SaveFailure::of(&Error::from_raw_os_error(32)) == SaveFailure::Locked, cfg!(windows));
        assert_eq!(SaveFailure::of(&Error::from(ErrorKind::NotFound)), SaveFailure::Missing);
        assert_eq!(SaveFailure::of(&Error::from(ErrorKind::PermissionDenied)), SaveFailure::Denied);
        assert_eq!(SaveFailure::of(&Error::other("x")), SaveFailure::Other);
    }

    /// Fichier verrouillé un instant (comme par une synchronisation) : l'écriture attend et
    /// réussit au lieu d'échouer tout de suite.
    #[cfg(windows)]
    #[test]
    fn a_briefly_locked_file_is_written_after_retrying() {
        use std::os::windows::fs::OpenOptionsExt;
        let path = temp("verrou", "# Avant\n");
        // Ouvert sans partage : remplacer le fichier est refusé tant qu'il reste ouvert.
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            drop(lock);
        });
        write_atomic(&path, "# Après\n").unwrap();
        release.join().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# Après\n");
    }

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
