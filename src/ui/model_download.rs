//! Téléchargement du modèle local (section IA et fenêtre de l'assistant) : tâche de fond,
//! progression, annulation ; même logique aux deux endroits.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

enum Msg {
    Progress(u64, u64),
    Done(Result<(), String>),
}

/// Téléchargement en cours (ou terminé avec une erreur à montrer).
#[derive(Default)]
pub struct Download {
    rx: Option<Receiver<Msg>>,
    cancel: Arc<AtomicBool>,
    /// (fait, total) en octets.
    pub progress: Option<(u64, u64)>,
    pub error: Option<String>,
}

impl Download {
    pub fn running(&self) -> bool {
        self.rx.is_some()
    }

    /// Lance le téléchargement du modèle de rédaction (après l'accord de la personne).
    pub fn start(&mut self, ctx: &egui::Context, data_dir: &std::path::Path) {
        self.start_model(ctx, data_dir, &crate::llm_model::WRITER);
    }

    /// Lance le téléchargement de `model` (après l'accord de la personne).
    pub fn start_model(&mut self, ctx: &egui::Context, data_dir: &std::path::Path, model: &'static crate::llm_model::Model) {
        let (tx, rx) = channel();
        self.cancel = Arc::new(AtomicBool::new(false));
        self.error = None;
        self.progress = Some((0, model.total_size()));
        let (cancel, dir, ctx) = (self.cancel.clone(), data_dir.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let ptx = tx.clone();
            let pctx = ctx.clone();
            let r = crate::llm_model::download_model(model, &dir, &move |d, t| {
                let _ = ptx.send(Msg::Progress(d, t));
                pctx.request_repaint();
            }, &|| cancel.load(Ordering::Relaxed));
            let _ = tx.send(Msg::Done(r));
            ctx.request_repaint();
        });
        self.rx = Some(rx);
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Lit les messages de la tâche ; renvoie `true` quand le téléchargement vient de finir.
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        let mut finished = false;
        for m in rx.try_iter() {
            match m {
                Msg::Progress(d, t) => self.progress = Some((d, t)),
                // Annulation demandée : pas une erreur à montrer.
                Msg::Done(Err(e)) if e != "cancelled" => {
                    finished = true;
                    self.error = Some(e);
                }
                Msg::Done(_) => finished = true,
            }
        }
        if finished {
            self.rx = None;
            self.progress = None;
        }
        finished
    }

    /// Barre de progression et bouton Annuler (pendant le téléchargement).
    pub fn show(&self, ui: &mut egui::Ui, lang: &crate::lang::Lang) {
        if let Some((d, t)) = self.progress {
            ui.add(egui::ProgressBar::new(if t > 0 { d as f32 / t as f32 } else { 0.0 }).text(format!("{:.0} / {:.0} Mo", d as f64 / 1_048_576.0, t as f64 / 1_048_576.0)));
            if rusty_ui::button(ui, &lang.t("assistant.cancel"), rusty_ui::ButtonKind::Quiet).clicked() {
                self.cancel();
            }
        }
    }
}
