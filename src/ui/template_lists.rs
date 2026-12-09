//! Listes d'un modèle du serveur et listes terminées.
//!
//! - Clic droit sur un modèle : « Mes listes de ce modèle… » : mes listes **en cours** créées
//!   depuis lui (une par client…), les plus récentes d'abord ; un clic ouvre la liste. Les
//!   listes terminées n'y sont pas (elles restent dans « Mes listes », à part).
//! - Clic droit sur une de mes listes : « Marquer comme terminée » / « Rouvrir ».
//!
//! Serveur 0.12 ou plus récent (plus ancien : liste vide, refus expliqué par le message).

use crate::app::App;
use crate::protocol::RemoteEntry;
use crate::remote::RemoteError;
use rusty_ui::icons::phosphor as ph;
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text, Tone};
use std::sync::mpsc::{channel, Receiver};

/// Fenêtre « Mes listes de ce modèle ».
pub struct TemplateLists {
    template: String,
    name: String,
    lists: Option<Result<Vec<RemoteEntry>, RemoteError>>,
    rx: Option<Receiver<Result<Vec<RemoteEntry>, RemoteError>>>,
}

/// État de ce module dans l'application.
#[derive(Default)]
pub struct State {
    pub window: Option<TemplateLists>,
    /// « Terminée » envoyée au serveur : (chemin, terminée, résultat).
    finish_rx: Option<Receiver<(bool, Result<(), RemoteError>)>>,
}

/// Ouvre la fenêtre des listes du modèle `e` (lecture en arrière-plan).
pub fn open(app: &mut App, e: &RemoteEntry) {
    let Some(conn) = app.remote_ui.conn.clone() else { return };
    let (tx, rx) = channel();
    let (path, ctx) = (e.path.clone(), app.ctx.clone());
    std::thread::spawn(move || {
        let _ = tx.send(conn.lists_of(&path));
        ctx.request_repaint();
    });
    app.template_lists.window = Some(TemplateLists { template: e.path.clone(), name: e.name.clone(), lists: None, rx: Some(rx) });
}

/// Marque ma liste `path` terminée (ou la rouvre).
pub fn set_finished(app: &mut App, path: &str, finished: bool) {
    let Some(conn) = app.remote_ui.conn.clone() else { return };
    let (tx, rx) = channel();
    let (path, ctx) = (path.to_string(), app.ctx.clone());
    std::thread::spawn(move || {
        let _ = tx.send((finished, conn.set_finished(&path, finished)));
        ctx.request_repaint();
    });
    app.template_lists.finish_rx = Some(rx);
}

/// Fenêtre et résultats (à chaque image).
pub fn show(app: &mut App, ctx: &egui::Context) {
    let lang = app.lang.clone();
    if let Some((finished, r)) = app.template_lists.finish_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
        app.template_lists.finish_rx = None;
        match r {
            Ok(()) => {
                app.toasts.push(Tone::Success, lang.t(if finished { "lists.finished_done" } else { "lists.reopened" }), String::new());
                // « Mes listes » et le dossier affiché relus tout de suite.
                app.remote_ui.reload(ctx);
            }
            Err(e) => {
                app.toasts.push(Tone::Error, lang.t("lists.failed"), crate::ui::remote::error_text(&lang, &e));
            }
        }
    }
    let Some(w) = app.template_lists.window.as_mut() else { return };
    if let Some(r) = w.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
        w.lists = Some(r);
        w.rx = None;
    }
    let mut open = true;
    let mut chosen: Option<String> = None;
    let mut new_list = false;
    let title = lang.tf("lists.title", &[("name", &w.name)]);
    let lists = w.lists.as_ref();
    ui_kit::dialog(
        ctx,
        "rcl_template_lists",
        ph::LIST_CHECKS,
        &title,
        &mut open,
        |ui| {
            ui.set_width(480.0);
            match lists {
                None => {
                    ui.spinner();
                }
                Some(Err(e)) => ui_kit::banner(ui, Tone::Error, &lang.t("lists.failed"), Some(&crate::ui::remote::error_text(&lang, e))),
                Some(Ok(v)) if v.is_empty() => {
                    ui.label(Text::Body.rich(lang.t("lists.none")).color(tk::TEXT_SECONDARY));
                }
                Some(Ok(v)) => {
                    ui.label(Text::Caption.rich(lang.t("lists.help")).color(tk::TEXT_MUTED));
                    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        for e in v {
                            ui_kit::row_separator(ui);
                            ui.horizontal(|ui| {
                                let (done, total) = e.progress.map(|(d, t, _)| (d, t)).unwrap_or((0, 0));
                                if ui.add(egui::Button::new(Text::BodyStrong.rich(&e.name).color(tk::TEXT_PRIMARY)).frame(false)).on_hover_text(lang.t("lists.open")).clicked() {
                                    chosen = Some(e.path.clone());
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(Text::Mono.rich(crate::explorer::date_label(e.modified)).color(tk::TEXT_MUTED));
                                    ui.label(Text::Caption.rich(format!("{done}/{total}")).color(tk::TEXT_SECONDARY));
                                });
                            });
                        }
                    });
                }
            }
        },
        |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui_kit::button_icon(ui, ph::PLUS, &lang.t("lists.new"), ButtonKind::Primary).clicked() {
                    new_list = true;
                }
            });
        },
    );
    let template = app.template_lists.window.as_ref().map(|w| (w.template.clone(), w.name.clone()));
    if let Some(path) = chosen {
        app.template_lists.window = None;
        app.remote_ui.open(ctx, path);
        return;
    }
    if new_list {
        app.template_lists.window = None;
        if let Some((path, name)) = template {
            // Même fenêtre que l'ouverture d'un modèle : nom proposé, nouvelle liste.
            app.ask_server_template(&path, &name);
        }
        return;
    }
    if !open {
        app.template_lists.window = None;
    }
}
