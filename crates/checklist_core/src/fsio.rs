//! Écriture sûre des fichiers (jamais à moitié écrits, verrous passagers réessayés) et
//! motifs d'échec montrés en clair. Commun au client et au serveur.

use std::path::{Path, PathBuf};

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
