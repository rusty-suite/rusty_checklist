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

/// Pourquoi un enregistrement a échoué (montré en clair à l'utilisateur).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveFailure {
    /// Fichier ouvert et verrouillé par un autre programme (synchronisation OneDrive,
    /// antivirus, éditeur…), même après plusieurs essais.
    Locked,
    /// Écriture refusée : fichier en lecture seule ou dossier sans droit d'écriture.
    Denied,
    /// La liste n'existe plus (supprimée ou déplacée).
    Missing,
    /// Disque plein.
    Full,
    Other,
}

impl SaveFailure {
    pub fn of(e: &std::io::Error) -> Self {
        // Windows : 32 = fichier utilisé par un autre processus, 33 = partie verrouillée
        // (sous Linux, ces numéros veulent dire autre chose).
        if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) {
            return SaveFailure::Locked;
        }
        match e.kind() {
            std::io::ErrorKind::NotFound => SaveFailure::Missing,
            std::io::ErrorKind::PermissionDenied => SaveFailure::Denied,
            std::io::ErrorKind::StorageFull => SaveFailure::Full,
            _ => SaveFailure::Other,
        }
    }

    /// Clé courte envoyée à la page web (texte traduit côté page).
    pub fn key(self) -> &'static str {
        match self {
            SaveFailure::Locked => "locked",
            SaveFailure::Denied => "denied",
            SaveFailure::Missing => "missing",
            SaveFailure::Full => "full",
            SaveFailure::Other => "error",
        }
    }
}

/// Essais d'écriture : un fichier peut être verrouillé un instant (synchronisation,
/// antivirus) ; on réessaie avant d'abandonner.
const WRITE_ATTEMPTS: u32 = 5;

/// Écrit un fichier dans un fichier voisin puis le remplace : jamais de fichier à moitié écrit.
/// Un verrou passager (refus d'accès, fichier utilisé) est réessayé plusieurs fois.
pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp-rcl");
    let mut attempt = 0;
    loop {
        let result = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path));
        match result {
            Ok(()) => return Ok(()),
            Err(e) => {
                attempt += 1;
                let passing = matches!(SaveFailure::of(&e), SaveFailure::Locked | SaveFailure::Denied);
                if !passing || attempt >= WRITE_ATTEMPTS {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
                std::thread::sleep(std::time::Duration::from_millis(60 * u64::from(attempt)));
            }
        }
    }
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
        Ok(Self { path: path.to_path_buf(), doc: markdown::parse(&text), mtime: meta.modified().ok(), dirty_since: None, id: next_id(), remote: None })
    }

    /// Liste d'un serveur, lue depuis `data`.
    pub fn remote(link: crate::remote::RemoteLink, label: &str) -> Self {
        let doc = link.synced.clone();
        Self { path: PathBuf::from(label), doc, mtime: None, dirty_since: None, id: next_id(), remote: Some(link) }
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
                self.doc = markdown::parse(&text);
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
        *self = Self::open(&self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
