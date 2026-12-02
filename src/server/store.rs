//! Listes du serveur : un dossier racine choisi dans le programme, ses sous-dossiers et ses
//! fichiers `.md`. Les chemins viennent du navigateur : ils sont **toujours** vérifiés
//! (segments sûrs, jamais `..`, jamais hors de la racine, liens symboliques non suivis).
//!
//! Les modifications d'une liste passent par un verrou par fichier et un numéro de version :
//! deux personnes qui modifient la même liste ne s'écrasent pas, et chaque modification est
//! annoncée aux autres pages ouvertes (voir `web`).

use crate::document;
use crate::markdown;
use crate::model::{Document, ItemKind};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// Segment de chemin sûr (nom de dossier ou de fichier).
pub fn safe_segment(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.chars().count() <= 120
        && !s.starts_with('.')
        && !s.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
}

/// Chemin relatif (`Clients/ACME/audit.md`) → segments vérifiés, ou `None`.
pub fn segments(rel: &str) -> Option<Vec<String>> {
    let parts: Vec<String> = rel.split('/').filter(|s| !s.is_empty()).map(str::to_string).collect();
    parts.iter().all(|p| safe_segment(p)).then_some(parts)
}

/// Une entrée de dossier.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    /// Chemin relatif à la racine.
    pub path: String,
    pub is_dir: bool,
    /// Pour une liste : (éléments traités, total, nombre de « Pas OK » ou « Annulé »).
    pub progress: Option<(usize, usize, usize)>,
    pub modified: Option<std::time::SystemTime>,
}

pub struct Store {
    root: PathBuf,
    /// Verrou par liste et version (incrémentée à chaque modification).
    versions: Mutex<HashMap<String, u64>>,
}

/// Résultat d'une modification.
#[derive(Debug, PartialEq)]
pub enum EditOutcome {
    /// Nouvelle version de la liste.
    Saved(u64),
    /// La ligne n'est pas une case ou un champ.
    NotAnItem,
    Failed(String),
}

impl Store {
    pub fn new(root: PathBuf) -> Self {
        Self { root, versions: Mutex::new(HashMap::new()) }
    }

    /// Racine du dossier (utilisée par les tests pour nettoyer).
    #[cfg(test)]
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    /// Chemin absolu d'un chemin relatif vérifié, sans sortir de la racine.
    pub fn resolve(&self, rel: &str) -> Option<PathBuf> {
        let parts = segments(rel)?;
        let mut p = self.root.clone();
        for part in &parts {
            p.push(part);
            // Lien symbolique refusé : il pourrait mener hors de la racine.
            if std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
                return None;
            }
        }
        Some(p)
    }

    /// Contenu d'un dossier : dossiers puis listes, par nom.
    pub fn list_dir(&self, rel: &str) -> Option<Vec<Entry>> {
        let dir = self.resolve(rel)?;
        let base = segments(rel)?.join("/");
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).ok()?.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(kind) = e.file_type() else { continue };
            if !safe_segment(&name) || kind.is_symlink() {
                continue;
            }
            let path = if base.is_empty() { name.clone() } else { format!("{base}/{name}") };
            let modified = e.metadata().and_then(|m| m.modified()).ok();
            if kind.is_dir() {
                out.push(Entry { name, path, is_dir: true, progress: None, modified });
            } else if name.to_ascii_lowercase().ends_with(".md") {
                let progress = std::fs::read_to_string(e.path()).ok().map(|t| progress_of(&markdown::parse(&t)));
                out.push(Entry { name, path, is_dir: false, progress, modified });
            }
        }
        out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        Some(out)
    }

    /// Toutes les listes (récursif), pour la vue résumé ; `allowed` filtre par droits.
    pub fn all_lists(&self, allowed: &dyn Fn(&str) -> bool) -> Vec<Entry> {
        let mut out = Vec::new();
        let mut stack = vec![(String::new(), 0usize)];
        while let Some((dir, depth)) = stack.pop() {
            for e in self.list_dir(&dir).unwrap_or_default() {
                if e.is_dir {
                    if depth < 32 {
                        stack.push((e.path.clone(), depth + 1));
                    }
                } else if allowed(&e.path) {
                    out.push(e);
                }
            }
        }
        out.sort_by(|a, b| a.path.to_lowercase().cmp(&b.path.to_lowercase()));
        out
    }

    /// Lit une liste et sa version.
    pub fn read(&self, rel: &str) -> Option<(Document, u64)> {
        if !rel.to_ascii_lowercase().ends_with(".md") {
            return None;
        }
        let text = std::fs::read_to_string(self.resolve(rel)?).ok()?;
        let version = self.versions.lock().ok()?.get(rel).copied().unwrap_or(0);
        Some((markdown::parse(&text), version))
    }

    /// Modifie une case ou un champ (état et/ou note), sous verrou ; écriture atomique.
    pub fn edit(&self, rel: &str, line: usize, kind: Option<ItemKind>, note: Option<String>) -> EditOutcome {
        let Some(path) = self.resolve(rel).filter(|_| rel.to_ascii_lowercase().ends_with(".md")) else { return EditOutcome::Failed("path".into()) };
        let Ok(mut versions) = self.versions.lock() else { return EditOutcome::Failed("lock".into()) };
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => return EditOutcome::Failed(e.to_string()),
        };
        let mut doc = markdown::parse(&text);
        let Some(item) = doc.item(line).cloned() else { return EditOutcome::NotAnItem };
        doc.edit_item(line, |it| {
            if let Some(k) = kind {
                // Le type de case ne change pas : seulement son état.
                if std::mem::discriminant(&k) == std::mem::discriminant(&item.kind) {
                    it.kind = k;
                }
            }
            if let Some(n) = note {
                it.note = n.chars().take(2000).collect();
            }
        });
        if let Err(e) = document::write_atomic(&path, &markdown::write(&doc)) {
            return EditOutcome::Failed(e.to_string());
        }
        let v = versions.entry(rel.to_string()).or_insert(0);
        *v += 1;
        EditOutcome::Saved(*v)
    }

    /// Crée un dossier dans `parent`.
    pub fn create_dir(&self, parent: &str, name: &str) -> Result<String, String> {
        if !safe_segment(name) {
            return Err("name".into());
        }
        let dir = self.resolve(parent).ok_or("path")?.join(name);
        std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
        Ok(join(parent, name))
    }

    /// Crée une liste (`content` : modèle ou liste vide) ; `.md` ajouté au besoin.
    pub fn create_list(&self, parent: &str, name: &str, content: &str) -> Result<String, String> {
        let name = if name.to_ascii_lowercase().ends_with(".md") { name.to_string() } else { format!("{name}.md") };
        if !safe_segment(&name) {
            return Err("name".into());
        }
        let path = self.resolve(parent).ok_or("path")?.join(&name);
        if path.exists() {
            return Err("exists".into());
        }
        document::write_atomic(&path, content).map_err(|e| e.to_string())?;
        Ok(join(parent, &name))
    }
}

fn join(parent: &str, name: &str) -> String {
    let p = segments(parent).unwrap_or_default().join("/");
    if p.is_empty() {
        name.to_string()
    } else {
        format!("{p}/{name}")
    }
}

/// (traités, total, « Pas OK » + « Annulé ») d'une liste.
pub fn progress_of(doc: &Document) -> (usize, usize, usize) {
    let (counts, _) = crate::stats::compute(doc);
    use crate::model::State;
    let done = counts.total - counts.get(State::Todo) - counts.get(State::Progress);
    (done, counts.total, counts.get(State::Nok) + counts.get(State::Cancel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ChoiceStatus, TaskStatus};

    fn store(name: &str) -> Store {
        let root = std::env::temp_dir().join(format!("rcl_store_{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Clients/ACME")).unwrap();
        std::fs::write(root.join("Clients/ACME/audit.md"), "# Audit\n- [ ] a\n- (OK) b\n- Client {}\n").unwrap();
        std::fs::write(root.join("notes.txt"), "pas une liste").unwrap();
        Store::new(root)
    }

    #[test]
    fn paths_cannot_leave_the_root() {
        let s = store("paths");
        assert!(s.resolve("Clients/ACME/audit.md").is_some());
        for bad in ["../x.md", "Clients/../../x", "C:/Windows", "a\\..\\b", ".cache", "Clients/\0x"] {
            assert!(s.resolve(bad).is_none(), "{bad:?}");
        }
        assert!(s.read("notes.txt").is_none(), "seulement les .md");
        let _ = std::fs::remove_dir_all(s.root());
    }

    #[test]
    fn lists_folders_and_progress() {
        let s = store("list");
        let root = s.list_dir("").unwrap();
        assert_eq!(root.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Clients"]);
        let lists = s.all_lists(&|_| true);
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].path, "Clients/ACME/audit.md");
        assert_eq!(lists[0].progress, Some((1, 3, 0)));
        assert!(s.all_lists(&|p| !p.starts_with("Clients")).is_empty());
        let _ = std::fs::remove_dir_all(s.root());
    }

    #[test]
    fn edits_are_saved_with_a_new_version() {
        let s = store("edit");
        let (doc, v0) = s.read("Clients/ACME/audit.md").unwrap();
        let task = doc.item_indices().next().unwrap();
        assert_eq!(s.edit("Clients/ACME/audit.md", task, Some(ItemKind::Task(TaskStatus::Done)), Some("vu".into())), EditOutcome::Saved(v0 + 1));
        // Un choix ne peut pas devenir une tâche (seulement changer d'état).
        assert_eq!(s.edit("Clients/ACME/audit.md", task, Some(ItemKind::Choice(ChoiceStatus::Ok)), None), EditOutcome::Saved(v0 + 2));
        let text = std::fs::read_to_string(s.root().join("Clients/ACME/audit.md")).unwrap();
        assert!(text.contains("- [Validé] a {vu}"), "{text}");
        assert_eq!(s.edit("Clients/ACME/audit.md", 0, None, Some("x".into())), EditOutcome::NotAnItem);
        let _ = std::fs::remove_dir_all(s.root());
    }

    #[test]
    fn creation_of_folders_and_lists() {
        let s = store("create");
        assert_eq!(s.create_dir("Clients", "Nouveau").unwrap(), "Clients/Nouveau");
        assert_eq!(s.create_list("Clients/Nouveau", "Visite", "# Visite\n").unwrap(), "Clients/Nouveau/Visite.md");
        assert_eq!(s.create_list("Clients/Nouveau", "Visite", "x"), Err("exists".into()));
        assert_eq!(s.create_dir("Clients", ".."), Err("name".into()));
        assert_eq!(s.create_dir("../..", "x"), Err("path".into()));
        let _ = std::fs::remove_dir_all(s.root());
    }
}
