//! Réserve des images affichées sur les feuilles : lecture en tâche de fond (jamais dans
//! la boucle de l'interface), miniature pour l'écran, octets d'origine gardés pour le PDF.
//!
//! Une image est désignée par son chemin dans la liste (`.images/….jpg`) et résolue par
//! rapport au dossier de la checklist affichée (`set_base`). Les images d'une liste d'un
//! serveur sont gardées en cache dans le dossier de données (`clear_cache` le vide).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Plus grand côté d'une miniature d'écran (pixels) : assez pour l'agrandissement.
const THUMB_MAX: u32 = 1024;

/// Où en est une image.
pub enum Look {
    Ready(egui::TextureHandle, egui::Vec2),
    Loading,
    Missing,
}

enum State {
    Loading,
    Decoded(egui::ColorImage),
    Ready(egui::TextureHandle, egui::Vec2),
    Missing,
}

#[derive(Default)]
struct Store {
    entries: HashMap<PathBuf, State>,
    /// Octets d'origine (PDF : l'image n'est pas réduite à la taille d'écran).
    bytes: HashMap<PathBuf, Arc<Vec<u8>>>,
}

fn store() -> &'static Mutex<Store> {
    static S: OnceLock<Mutex<Store>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Store::default()))
}

/// Dossier de la checklist affichée (`None` : liste d'un serveur pas encore prise en charge).
pub fn set_base(ctx: &egui::Context, dir: Option<PathBuf>) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("rcl_image_base"), dir));
}

/// Dossier de la checklist affichée (où ajouter des images), `None` pour une liste d'un serveur.
pub fn current_base(ctx: &egui::Context) -> Option<PathBuf> {
    base(ctx)
}

fn base(ctx: &egui::Context) -> Option<PathBuf> {
    ctx.data(|d| d.get_temp::<Option<PathBuf>>(egui::Id::new("rcl_image_base"))).flatten()
}

/// Chemin du fichier d'une image (seulement le dossier `.images` de la liste : jamais un
/// chemin choisi par le contenu du fichier, ni `..`, ni une adresse).
pub fn resolve(dir: &Path, src: &str) -> Option<PathBuf> {
    crate::images::stored_name(src).map(|name| dir.join(crate::images::DIR).join(name))
}

/// Texture d'une image pour l'écran (lancée en tâche de fond au premier appel).
pub fn look(ctx: &egui::Context, src: &str) -> Look {
    let Some(path) = base(ctx).and_then(|d| resolve(&d, src)) else { return Look::Missing };
    let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
    match s.entries.remove(&path) {
        None => {
            s.entries.insert(path.clone(), State::Loading);
            drop(s);
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let decoded = load(&path);
                let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
                match decoded {
                    Some((img, raw)) => {
                        s.bytes.insert(path.clone(), Arc::new(raw));
                        s.entries.insert(path, State::Decoded(img));
                    }
                    None => {
                        s.entries.insert(path, State::Missing);
                    }
                }
                ctx.request_repaint();
            });
            Look::Loading
        }
        Some(State::Decoded(img)) => {
            let size = egui::vec2(img.size[0] as f32, img.size[1] as f32);
            let tex = ctx.load_texture(path.to_string_lossy(), img, egui::TextureOptions::LINEAR);
            s.entries.insert(path, State::Ready(tex.clone(), size));
            Look::Ready(tex, size)
        }
        Some(State::Ready(tex, size)) => {
            s.entries.insert(path, State::Ready(tex.clone(), size));
            Look::Ready(tex, size)
        }
        Some(State::Loading) => {
            s.entries.insert(path, State::Loading);
            Look::Loading
        }
        Some(State::Missing) => {
            s.entries.insert(path, State::Missing);
            Look::Missing
        }
    }
}

/// Octets d'origine d'une image (PDF), lus maintenant si besoin.
pub fn bytes(dir: &Path, src: &str) -> Option<Arc<Vec<u8>>> {
    let path = resolve(dir, src)?;
    if let Some(b) = store().lock().unwrap_or_else(|e| e.into_inner()).bytes.get(&path) {
        return Some(b.clone());
    }
    let raw = read(&path)?;
    let b = Arc::new(raw);
    store().lock().unwrap_or_else(|e| e.into_inner()).bytes.insert(path, b.clone());
    Some(b)
}

/// Dossier du cache des images téléchargées d'un serveur (dossier de données du programme).
pub fn cache_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("images")
}

/// « Vider le cache des images » : images gardées en mémoire et copies téléchargées des
/// serveurs supprimées ; renvoie la place libérée (octets). Les images des listes de ce
/// poste (dossier `.images`) ne sont jamais touchées.
pub fn clear_cache(data_dir: &Path) -> u64 {
    {
        let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
        s.entries.clear();
        s.bytes.clear();
    }
    let dir = cache_dir(data_dir);
    let freed = std::fs::read_dir(&dir).map(|it| it.flatten().filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum()).unwrap_or(0);
    let _ = std::fs::remove_dir_all(&dir);
    freed
}

fn read(path: &Path) -> Option<Vec<u8>> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() as usize > crate::images::MAX_BYTES {
        return None;
    }
    let raw = std::fs::read(path).ok()?;
    crate::images::Format::sniff(&raw)?;
    Some(raw)
}

fn load(path: &Path) -> Option<(egui::ColorImage, Vec<u8>)> {
    let raw = read(path)?;
    let img = image::load_from_memory(&raw).ok()?.thumbnail(THUMB_MAX, THUMB_MAX).to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some((egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), raw))
}

/// Ajoute des fichiers image au dossier `.images` de la liste (`dir`) ; renvoie les
/// chemins à écrire dans la liste, ou l'erreur du premier fichier refusé.
pub fn import(dir: &Path, files: &[PathBuf]) -> Result<Vec<crate::images::ImageRef>, String> {
    let target = dir.join(crate::images::DIR);
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for f in files {
        let raw = std::fs::read(f).map_err(|e| format!("{} : {e}", f.display()))?;
        if raw.len() > crate::images::MAX_BYTES {
            return Err(format!("{} : plus de {} Mo", f.display(), crate::images::MAX_BYTES / (1024 * 1024)));
        }
        let fmt = crate::images::Format::sniff(&raw).ok_or_else(|| format!("{} : format non pris en charge (PNG, JPEG, GIF, WebP)", f.display()))?;
        let name = crate::images::file_name(&raw, fmt);
        let dest = target.join(&name);
        if !dest.exists() {
            // Écrit à côté puis renommé : jamais de fichier à moitié écrit.
            let tmp = target.join(format!(".{name}.tmp"));
            std::fs::write(&tmp, &raw).and_then(|_| std::fs::rename(&tmp, &dest)).map_err(|e| e.to_string())?;
        }
        let alt = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        out.push(crate::images::ImageRef { alt, src: crate::images::src_of(&name) });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_keeps_one_file_per_content_and_refuses_other_formats() {
        let dir = std::env::temp_dir().join(format!("rcl_img_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("Tableau.png");
        let mut buf = Vec::new();
        image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 30, 30, 255])).write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png).unwrap();
        std::fs::write(&png, &buf).unwrap();
        let copy = dir.join("copie.png");
        std::fs::write(&copy, &buf).unwrap();
        let refs = import(&dir, &[png.clone(), copy]).unwrap();
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].src, refs[1].src, "même contenu : un seul fichier");
        assert_eq!(refs[0].alt, "Tableau");
        assert_eq!(std::fs::read_dir(dir.join(crate::images::DIR)).unwrap().count(), 1);
        assert!(bytes(&dir, &refs[0].src).is_some());
        let svg = dir.join("x.svg");
        std::fs::write(&svg, "<svg/>").unwrap();
        assert!(import(&dir, &[svg]).is_err());
        assert!(resolve(&dir, "../secret.png").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
