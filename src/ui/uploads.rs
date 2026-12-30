//! Envoi des images jointes en tâche de fond : l'interface ne se fige jamais, même pour de
//! grandes photos ou un réseau lent.
//!
//! - Liste d'un serveur : envoi par morceaux, repris après une coupure
//!   (`Connection::upload_image_resumable`) ; liste de ce poste : copie à côté du fichier.
//! - Progression visible et bouton « Annuler » (l'envoi en cours est effacé sur le serveur).
//! - Un fichier introuvable au moment de son tour (déplacé, supprimé) est signalé et sauté :
//!   les autres continuent.
//! - Les images envoyées sont écrites dans la liste à la fin de chaque envoi (champ « images
//!   à joindre », ou nouvelle ligne d'images), par `App::poll_uploads`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};

/// Où écrire les images une fois envoyées.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// Valeur du champ « images à joindre » de la ligne `line`.
    Field { line: usize },
    /// Nouvelle ligne d'images après la ligne `after` (fin de la liste si `None`).
    Line { after: Option<usize> },
}

/// Où en est un envoi (lu par l'interface).
#[derive(Clone, Debug, Default)]
pub struct Progress {
    /// Fichier en cours (nom), rang et nombre de fichiers.
    pub file: String,
    pub index: usize,
    pub count: usize,
    /// Octets du fichier en cours : (envoyés, total).
    pub bytes: (u64, u64),
}

/// Fin d'un envoi : images rangées et erreurs (une par fichier refusé ou introuvable).
pub struct Finished {
    pub doc: u64,
    pub target: Target,
    pub refs: Vec<crate::images::ImageRef>,
    pub errors: Vec<String>,
    pub cancelled: bool,
}

/// Un envoi en cours.
pub struct Upload {
    pub doc: u64,
    pub target: Target,
    pub progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
    rx: Receiver<Finished>,
}

impl Upload {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Lance l'envoi de `files` pour la liste `doc` (origine `base`), dans sa propre tâche.
pub fn start(ctx: &egui::Context, doc: u64, target: Target, base: crate::image_store::Base, files: Vec<PathBuf>) -> Upload {
    let progress = Arc::new(Mutex::new(Progress { count: files.len(), ..Default::default() }));
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = channel();
    let (p, c, ctx) = (progress.clone(), cancel.clone(), ctx.clone());
    std::thread::spawn(move || {
        let mut refs = Vec::new();
        let mut errors = Vec::new();
        for (index, f) in files.iter().enumerate() {
            if c.load(Ordering::Relaxed) {
                break;
            }
            if let Ok(mut g) = p.lock() {
                g.file = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                g.index = index;
                g.bytes = (0, std::fs::metadata(f).map(|m| m.len()).unwrap_or(0));
            }
            let pc = p.clone();
            let rctx = ctx.clone();
            let on_progress = move |done: u64, total: u64| {
                if let Ok(mut g) = pc.lock() {
                    g.bytes = (done, total);
                }
                rctx.request_repaint();
            };
            let cc = c.clone();
            match crate::image_store::import_one(&base, f, &on_progress, &move || cc.load(Ordering::Relaxed)) {
                Ok(r) if !refs.iter().any(|x: &crate::images::ImageRef| x.src == r.src) => refs.push(r),
                Ok(_) => {}
                Err(e) if e == "cancelled" => break,
                Err(e) => errors.push(e),
            }
        }
        let cancelled = c.load(Ordering::Relaxed);
        let _ = tx.send(Finished { doc, target, refs, errors, cancelled });
        ctx.request_repaint();
    });
    Upload { doc, target, progress, cancel, rx }
}

/// Envois terminés (retirés de la liste des envois en cours).
pub fn finished(list: &mut Vec<Upload>) -> Vec<Finished> {
    let mut out = Vec::new();
    list.retain(|u| match u.rx.try_recv() {
        Ok(f) => {
            out.push(f);
            false
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => true,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
    });
    out
}

// ─── Demandes des vues (données temporaires : les vues n'ont pas le programme) ─────────

/// Une vue demande l'envoi de `files` (après le choix dans l'explorateur).
pub fn request(ctx: &egui::Context, target: Target, files: Vec<PathBuf>) {
    ctx.data_mut(|d| {
        let mut list: Vec<(Target, Vec<PathBuf>)> = d.get_temp(egui::Id::new("rcl_upload_requests")).unwrap_or_default();
        list.push((target, files));
        d.insert_temp(egui::Id::new("rcl_upload_requests"), list);
    });
}

pub fn take_requests(ctx: &egui::Context) -> Vec<(Target, Vec<PathBuf>)> {
    ctx.data_mut(|d| d.remove_temp(egui::Id::new("rcl_upload_requests"))).unwrap_or_default()
}

/// État des envois de la liste affichée, donné aux vues à chaque image : (cible,
/// progression) ; et demande d'annulation d'une vue.
pub fn set_shown(ctx: &egui::Context, shown: Vec<(Target, Progress)>) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("rcl_upload_shown"), shown));
}

pub fn shown(ctx: &egui::Context) -> Vec<(Target, Progress)> {
    ctx.data(|d| d.get_temp(egui::Id::new("rcl_upload_shown"))).unwrap_or_default()
}

pub fn ask_cancel(ctx: &egui::Context, target: Target) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("rcl_upload_cancel"), Some(target)));
}

pub fn take_cancel(ctx: &egui::Context) -> Option<Target> {
    ctx.data_mut(|d| d.remove_temp::<Option<Target>>(egui::Id::new("rcl_upload_cancel"))).flatten()
}

/// Barre de progression d'un envoi et bouton « Annuler » (vues et zone d'état).
pub fn progress_ui(ui: &mut egui::Ui, lang: &crate::lang::Lang, target: Target, p: &Progress) -> bool {
    let (done, total) = p.bytes;
    let frac = if total > 0 { done as f32 / total as f32 } else { 0.0 };
    let text = lang.tf(
        "images.uploading",
        &[("i", &(p.index + 1).to_string()), ("n", &p.count.to_string()), ("file", &p.file), ("pct", &format!("{:.0}", frac * 100.0))],
    );
    let mut cancel = false;
    ui.horizontal(|ui| {
        ui.add(egui::ProgressBar::new(frac).text(text).desired_width((ui.available_width() - 90.0).max(120.0)));
        if rusty_ui::button(ui, &lang.t("assistant.cancel"), rusty_ui::ButtonKind::Quiet).clicked() {
            cancel = true;
        }
    });
    if cancel {
        ask_cancel(ui.ctx(), target);
    }
    cancel
}
