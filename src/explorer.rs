//! Modèle de l'explorateur de la section « Fichiers » (sans interface, testé ici) : les
//! emplacements, les éléments affichés (dossier, checklist locale, élément du serveur,
//! modèle d'exemple), leur résumé (nature, progression) et le tri.
//!
//! Le même écran sert la source locale et la source serveur : les deux sont ramenées ici à
//! des [`Entry`], que l'interface (`ui::files`) affiche sans savoir d'où elles viennent.

use crate::nature::Nature;
use crate::protocol::RemoteEntry;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Emplacement sur le serveur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerPlace {
    /// Espace personnel (`~`).
    Mine,
    Recent,
    /// Partagées avec moi et par moi.
    Shared,
    /// Modèles d'exemple du programme.
    Examples,
    /// Dossier de l'arborescence partagée (chemin d'adresse, vide : racine).
    Folder(String),
}

/// Emplacement sur ce poste.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalPlace {
    Recent,
    Examples,
    Dir(PathBuf),
}

/// Ce que désigne un élément.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    LocalFile(PathBuf),
    LocalDir(PathBuf),
    Remote(RemoteEntry),
    /// Modèle d'exemple (identifiant).
    Example(String),
}

/// Un élément du tableau.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    /// Seconde ligne (nom du fichier local, précision du serveur).
    pub sub: Option<String>,
    pub nature: Nature,
    pub target: Target,
    /// Cases traitées et total (copie en cours) ; pour un modèle, `items` seulement.
    pub progress: Option<(usize, usize)>,
    pub items: Option<usize>,
    /// Date de modification (secondes depuis 1970).
    pub modified: Option<u64>,
}

impl Entry {
    /// Clé stable (sélection).
    pub fn key(&self) -> String {
        match &self.target {
            Target::LocalFile(p) | Target::LocalDir(p) => format!("l:{}", p.display()),
            Target::Remote(e) => format!("r:{}", e.path),
            Target::Example(id) => format!("x:{id}"),
        }
    }

    pub fn is_dir(&self) -> bool {
        matches!(self.target, Target::LocalDir(_)) || matches!(&self.target, Target::Remote(e) if e.is_dir)
    }
}

/// Résumé d'une checklist (lu une fois par version du fichier).
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub title: Option<String>,
    pub nature: Nature,
    /// Cases traitées, total des cases, champs.
    pub done: usize,
    pub total: usize,
}

pub fn summarize(text: &str) -> Summary {
    let doc = crate::markdown::parse(text);
    let (counts, _) = crate::stats::compute(&doc);
    let pending = counts.get(crate::model::State::Todo) + counts.get(crate::model::State::Progress);
    Summary { title: doc.title().map(str::to_string), nature: Nature::of_local(&doc), done: counts.total - pending, total: counts.total }
}

/// Résumés des fichiers locaux, relus seulement quand leur date change.
#[derive(Default)]
pub struct LocalCache {
    by_path: HashMap<PathBuf, (Option<SystemTime>, Summary)>,
}

impl LocalCache {
    pub fn summary(&mut self, path: &Path) -> Option<Summary> {
        let meta = std::fs::metadata(path).ok()?;
        let mtime = meta.modified().ok();
        if let Some((t, s)) = self.by_path.get(path) {
            if *t == mtime {
                return Some(s.clone());
            }
        }
        // Garde-fou : un fichier énorme n'est pas résumé (il s'ouvre quand même).
        if meta.len() > crate::document::MAX_BYTES {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        let s = summarize(&String::from_utf8_lossy(&bytes));
        self.by_path.insert(path.to_path_buf(), (mtime, s.clone()));
        Some(s)
    }
}

fn secs(t: Option<SystemTime>) -> Option<u64> {
    t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs())
}

/// Fichier Markdown (ou texte) qu'on peut ouvrir comme checklist.
pub fn is_markdown(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["md", "markdown"].contains(&e.to_ascii_lowercase().as_str()))
}

/// Élément pour un fichier local.
pub fn local_file(path: &Path, cache: &mut LocalCache) -> Entry {
    let s = cache.summary(path);
    let file = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let nature = s.as_ref().map_or(Nature::Markdown, |s| s.nature);
    let name = s.as_ref().and_then(|s| s.title.clone()).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| file.clone());
    let (progress, items) = match (&s, nature) {
        (Some(s), Nature::Mine) => (Some((s.done, s.total)), Some(s.total)),
        (Some(s), _) => (None, Some(s.total)),
        _ => (None, None),
    };
    let modified = secs(std::fs::metadata(path).and_then(|m| m.modified()).ok());
    Entry { name, sub: Some(file), nature, target: Target::LocalFile(path.to_path_buf()), progress, items, modified }
}

/// Contenu d'un dossier local : sous-dossiers (sans les dossiers cachés), puis les fichiers
/// Markdown. Les autres fichiers ne sont pas montrés.
pub fn local_dir(dir: &Path, cache: &mut LocalCache) -> std::io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir)?.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            let modified = secs(e.metadata().and_then(|m| m.modified()).ok());
            out.push(Entry { name, sub: None, nature: Nature::Folder, target: Target::LocalDir(path), progress: None, items: None, modified });
        } else if is_markdown(&path) {
            out.push(local_file(&path, cache));
        }
    }
    Ok(out)
}

/// Sous-dossiers d'un dossier local (arbre des favoris).
pub fn local_subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !e.file_name().to_string_lossy().starts_with('.')).map(|e| e.path()).collect())
        .unwrap_or_default();
    v.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    v
}

/// Élément pour une entrée du serveur.
pub fn remote(e: &RemoteEntry) -> Entry {
    let nature = Nature::of_remote(e);
    let (progress, items) = match (e.progress, nature) {
        (Some((done, total, _)), Nature::Mine | Nature::Shared) => (Some((done, total)), Some(total)),
        (Some((_, total, _)), _) => (None, Some(total)),
        _ => (None, None),
    };
    let sub = (!e.sub.is_empty()).then(|| e.sub.clone());
    Entry { name: e.name.clone(), sub, nature, target: Target::Remote(e.clone()), progress, items, modified: e.modified }
}

/// Ordre du tableau.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Name,
    Nature,
    Modified,
}

impl Sort {
    pub const ALL: [Sort; 3] = [Sort::Name, Sort::Nature, Sort::Modified];

    pub fn key(self) -> &'static str {
        match self {
            Sort::Name => "files.sort_name",
            Sort::Nature => "files.sort_nature",
            Sort::Modified => "files.sort_modified",
        }
    }
}

/// Garde les éléments qui contiennent tous les mots de `query` (nom ou seconde ligne).
pub fn filter(mut v: Vec<Entry>, query: &str) -> Vec<Entry> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if !words.is_empty() {
        v.retain(|e| {
            let hay = format!("{} {}", e.name, e.sub.as_deref().unwrap_or("")).to_lowercase();
            words.iter().all(|w| hay.contains(w))
        });
    }
    v
}

/// Filtre par les mots de `query`, puis trie (dossiers toujours en tête).
pub fn arrange(v: Vec<Entry>, sort: Sort, query: &str) -> Vec<Entry> {
    let mut v = filter(v, query);
    let rank = |n: Nature| match n {
        Nature::Folder => 0,
        Nature::Template => 1,
        Nature::Mine => 2,
        Nature::Shared => 3,
        Nature::Draft => 4,
        Nature::Markdown => 5,
    };
    v.sort_by(|a, b| {
        let dirs = b.is_dir().cmp(&a.is_dir());
        let by = match sort {
            Sort::Name => std::cmp::Ordering::Equal,
            Sort::Nature => rank(a.nature).cmp(&rank(b.nature)),
            Sort::Modified => b.modified.cmp(&a.modified),
        };
        dirs.then(by).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    v
}

/// Date courte « jj.mm.aa » (heure locale).
pub fn date_label(secs: Option<u64>) -> String {
    use chrono::TimeZone;
    secs.and_then(|s| chrono::Local.timestamp_opt(s as i64, 0).single()).map(|d| d.format("%d.%m.%y").to_string()).unwrap_or_default()
}

/// Dossiers « Bureau » et « Documents » de l'utilisateur, s'ils existent.
pub fn quick_dirs() -> Vec<(&'static str, PathBuf)> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let Some(home) = home else { return Vec::new() };
    [("files.desktop", "Desktop"), ("files.documents", "Documents")].into_iter().map(|(k, d)| (k, home.join(d))).filter(|(_, p)| p.is_dir()).collect()
}

/// Nom de fichier sûr pour un nom saisi : lettres, chiffres, espaces et tirets (les autres
/// caractères, dont les séparateurs de chemin, deviennent des espaces), extension `.md`.
pub fn safe_file_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { ' ' }).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{}.md", if clean.is_empty() { "checklist".to_string() } else { clean })
}

/// Nom de fichier libre dans `dir` pour `name` : « name.md », sinon « name (2).md »…
pub fn free_path(dir: &Path, name: &str) -> PathBuf {
    let base = safe_file_name(name);
    let stem = base.trim_end_matches(".md").to_string();
    let mut p = dir.join(&base);
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem} ({n}).md"));
        n += 1;
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, nature: Nature, modified: u64) -> Entry {
        let target = if nature == Nature::Folder { Target::LocalDir(PathBuf::from(name)) } else { Target::LocalFile(PathBuf::from(name)) };
        Entry { name: name.into(), sub: None, nature, target, progress: None, items: None, modified: Some(modified) }
    }

    #[test]
    fn folders_first_then_sorted_and_filtered() {
        let v = vec![entry("b", Nature::Mine, 3), entry("Z", Nature::Folder, 1), entry("a", Nature::Template, 2)];
        let names = |v: &[Entry]| v.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&arrange(v.clone(), Sort::Name, "")), ["Z", "a", "b"]);
        assert_eq!(names(&arrange(v.clone(), Sort::Modified, "")), ["Z", "b", "a"]);
        assert_eq!(names(&arrange(v.clone(), Sort::Nature, "")), ["Z", "a", "b"]);
        assert_eq!(names(&arrange(v, Sort::Name, "B")), ["b"]);
    }

    #[test]
    fn local_folder_lists_markdown_and_summaries() {
        let dir = std::env::temp_dir().join(format!("rcl_explorer_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sous")).unwrap();
        std::fs::write(dir.join("modele.md"), "# Audit\n- [ ] a\n- [ ] b\n").unwrap();
        std::fs::write(dir.join("copie.md"), "# Audit 2\n- [Validé] a\n- [ ] b\n").unwrap();
        std::fs::write(dir.join("image.png"), "x").unwrap();
        let mut cache = LocalCache::default();
        let v = arrange(local_dir(&dir, &mut cache).unwrap(), Sort::Name, "");
        type Row = (String, Nature, Option<(usize, usize)>);
        let got: Vec<Row> = v.iter().map(|e| (e.name.clone(), e.nature, e.progress)).collect();
        assert_eq!(got, vec![("sous".into(), Nature::Folder, None), ("Audit".into(), Nature::Template, None), ("Audit 2".into(), Nature::Mine, Some((1, 2)))]);
        assert_eq!(free_path(&dir, "modele"), dir.join("modele (2).md"));
        assert_eq!(safe_file_name("../Audit: été"), "Audit été.md");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remote_entries_take_their_nature() {
        let mut e = RemoteEntry { path: "a.md".into(), name: "A".into(), state: "start".into(), progress: Some((0, 4, 0)), ..Default::default() };
        assert_eq!((remote(&e).nature, remote(&e).items), (Nature::Template, Some(4)));
        e.state = "progress".into();
        e.progress = Some((2, 4, 0));
        assert_eq!((remote(&e).nature, remote(&e).progress), (Nature::Mine, Some((2, 4))));
    }
}
