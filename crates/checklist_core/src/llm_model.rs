//! Fichiers du modèle de langage local de l'assistant (Qwen2.5 1,5B Instruct, licence
//! Apache 2.0) : jamais livrés avec le programme ni téléchargés sans accord ; la personne
//! choisit de les télécharger une fois (≈ 1,1 Go), dans le dossier de données.
//!
//! Chaque fichier est vérifié pendant le téléchargement (empreinte attendue figée ici) : un
//! fichier abîmé ou remplacé en route n'est jamais utilisé. Écrit dans `.part`, renommé
//! seulement une fois vérifié.

use sha1::Digest as _;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Contrôle d'intégrité d'un fichier.
#[derive(Clone, Copy, Debug)]
pub enum Check {
    /// SHA-256 du contenu (fichiers LFS de Hugging Face).
    Sha256(&'static str),
    /// Empreinte Git du fichier (SHA-1 de « blob <taille>\0<contenu> »), celle du dépôt.
    GitBlob(&'static str),
}

/// Un fichier du modèle.
#[derive(Clone, Copy, Debug)]
pub struct File {
    pub name: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub check: Check,
}

/// Dossier du modèle (dans le dossier de données du programme).
pub const DIR: &str = "qwen2.5-1.5b-instruct-q4km";

/// Fichiers à télécharger.
pub const FILES: [File; 2] = [
    File {
        name: "model.gguf",
        url: "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/qwen2.5-1.5b-instruct-q4_k_m.gguf",
        size: 1_117_320_736,
        check: Check::Sha256("6a1a2eb6d15622bf3c96857206351ba97e1af16c30d7a74ee38970e434e9407e"),
    },
    File {
        name: "tokenizer.json",
        url: "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct/resolve/main/tokenizer.json",
        size: 7_031_645,
        check: Check::GitBlob("443909a61d429dff23010e5bddd28ff530edda00"),
    },
];

pub fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join("models").join(DIR)
}

/// Taille totale à télécharger (octets).
pub fn total_size() -> u64 {
    FILES.iter().map(|f| f.size).sum()
}

/// Modèle présent (fichiers à la bonne taille ; leur empreinte a été vérifiée au téléchargement).
pub fn installed(data_dir: &Path) -> bool {
    FILES.iter().all(|f| std::fs::metadata(dir(data_dir).join(f.name)).is_ok_and(|m| m.len() == f.size))
}

/// Calcule l'empreinte au fil de l'écriture.
enum Hasher {
    Sha256(sha2::Sha256),
    GitBlob(sha1::Sha1),
}

impl Hasher {
    fn of(check: Check, size: u64) -> Hasher {
        match check {
            Check::Sha256(_) => Hasher::Sha256(sha2::Sha256::new()),
            Check::GitBlob(_) => {
                let mut h = sha1::Sha1::new();
                h.update(format!("blob {size}\0").as_bytes());
                Hasher::GitBlob(h)
            }
        }
    }

    fn update(&mut self, data: &[u8]) {
        match self {
            Hasher::Sha256(h) => h.update(data),
            Hasher::GitBlob(h) => h.update(data),
        }
    }

    fn matches(self, check: Check) -> bool {
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        match (self, check) {
            (Hasher::Sha256(h), Check::Sha256(want)) => hex(&h.finalize()) == want,
            (Hasher::GitBlob(h), Check::GitBlob(want)) => hex(&h.finalize()) == want,
            _ => false,
        }
    }
}

/// Télécharge les fichiers manquants. `progress(fait, total)` est appelé au fil de l'eau ;
/// `cancel()` vrai arrête proprement (fichier `.part` supprimé).
pub fn download(data_dir: &Path, progress: &dyn Fn(u64, u64), cancel: &dyn Fn() -> bool) -> Result<(), String> {
    let target = dir(data_dir);
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let total = total_size();
    let mut done = 0u64;
    for f in FILES {
        let dest = target.join(f.name);
        if std::fs::metadata(&dest).is_ok_and(|m| m.len() == f.size) {
            done += f.size;
            progress(done, total);
            continue;
        }
        let part = target.join(format!("{}.part", f.name));
        let res = ureq::get(f.url).call().map_err(|e| format!("{} : {e}", f.name))?;
        let mut reader = res.into_reader().take(f.size + 1);
        let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        let mut hasher = Hasher::of(f.check, f.size);
        let mut buf = vec![0u8; 1 << 20];
        let mut got = 0u64;
        loop {
            if cancel() {
                drop(out);
                let _ = std::fs::remove_file(&part);
                return Err("cancelled".into());
            }
            let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            hasher.update(&buf[..n]);
            got += n as u64;
            progress(done + got, total);
        }
        out.flush().map_err(|e| e.to_string())?;
        drop(out);
        if got != f.size || !hasher.matches(f.check) {
            let _ = std::fs::remove_file(&part);
            return Err(format!("{} : fichier différent de celui attendu (vérification refusée)", f.name));
        }
        std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
        done += f.size;
    }
    Ok(())
}

/// Supprime le modèle (réglages : libérer la place).
pub fn remove(data_dir: &Path) -> std::io::Result<()> {
    let d = dir(data_dir);
    if d.exists() {
        std::fs::remove_dir_all(d)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_blob_and_sha256_checks_match_known_values() {
        // « hello\n » : empreinte Git connue (git hash-object) et SHA-256.
        let data = b"hello\n";
        let mut g = Hasher::of(Check::GitBlob(""), data.len() as u64);
        g.update(data);
        assert!(g.matches(Check::GitBlob("ce013625030ba8dba906f756967f9e9ca394464a")));
        let mut s = Hasher::of(Check::Sha256(""), 0);
        s.update(data);
        assert!(s.matches(Check::Sha256("5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03")));
        let mut bad = Hasher::of(Check::Sha256(""), 0);
        bad.update(b"autre");
        assert!(!bad.matches(Check::Sha256("5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03")));
        assert!(!installed(&std::env::temp_dir().join("rcl_pas_de_modele")));
        assert_eq!(total_size(), 1_117_320_736 + 7_031_645);
    }
}
