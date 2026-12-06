//! « Enregistrer sur le serveur » : connecté à un serveur, une checklist s'enregistre
//! uniquement sur lui, jamais sur le disque (demande du 2026-12-05). Pas d'explorateur de
//! fichiers du système : un explorateur intégré montre « Mes listes » (son espace) et les
//! dossiers du serveur où le compte a un droit (accès direct) ; « Enregistrer ici » n'est
//! possible que là où il peut créer. Pour garder une copie sur son poste : « Exporter ».
//!
//! Une nouvelle checklist se compose d'abord dans un brouillon interne au programme
//! (`<données>/drafts`), puis part au serveur ; le brouillon est alors effacé et la liste
//! s'ouvre depuis le serveur.

use crate::app::App;
use crate::protocol::{Browse, ListData};
use crate::remote::{Connection, RemoteError};
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text, Tone};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

enum Step {
    Browsed(Result<Browse, RemoteError>),
    Created(Result<ListData, RemoteError>),
}

/// Fenêtre ouverte : onglet du brouillon, dossier affiché, nom saisi.
pub struct Pending {
    doc_id: u64,
    browse: Browse,
    name: String,
}

#[derive(Default)]
pub struct ServerSave {
    pending: Option<Pending>,
    task: Option<Receiver<Step>>,
    error: Option<String>,
    /// Nom du dossier à créer dans le dossier affiché.
    new_dir: String,
}

impl ServerSave {
    fn busy(&self) -> bool {
        self.task.is_some()
    }

    fn run(&mut self, ctx: &egui::Context, f: impl FnOnce() -> Step + Send + 'static) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
        self.task = Some(rx);
        self.error = None;
    }

    fn navigate(&mut self, ctx: &egui::Context, conn: Arc<Connection>, path: String) {
        self.run(ctx, move || Step::Browsed(conn.browse(&path)));
    }
}

/// Ouvre la fenêtre pour l'onglet `i` (brouillon), dans « Mes listes ».
pub fn start(app: &mut App, ctx: &egui::Context, i: usize) {
    let (Some(conn), Some(doc)) = (app.remote_ui.conn.clone(), app.docs.get(i)) else { return };
    let name = doc.name();
    app.server_save = ServerSave { pending: Some(Pending { doc_id: doc.id, browse: Browse { path: "~".into(), can_create: true, ..Default::default() }, name }), ..Default::default() };
    app.server_save.navigate(ctx, conn, "~".into());
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let lang = app.lang.clone();
    // Réponses des appels.
    if let Some(step) = app.server_save.task.as_ref().and_then(|rx| rx.try_recv().ok()) {
        app.server_save.task = None;
        match step {
            Step::Browsed(Ok(b)) => {
                if let Some(p) = app.server_save.pending.as_mut() {
                    p.browse = b;
                }
            }
            Step::Created(Ok(data)) => {
                let doc_id = app.server_save.pending.take().map(|p| p.doc_id);
                if let (Some(id), Some(conn)) = (doc_id, app.remote_ui.conn.clone()) {
                    // Brouillon remplacé par la liste du serveur (le fichier interne est effacé).
                    if let Some(k) = app.docs.iter().position(|d| d.id == id) {
                        let draft = app.docs.remove(k);
                        let _ = std::fs::remove_file(&draft.path);
                        app.active = app.active.min(app.docs.len().saturating_sub(1));
                    }
                    app.open_remote(conn, &data);
                    app.remote_ui.reload(ctx);
                    app.toasts.push(Tone::Success, lang.t("save_server.saved"), data.name.clone());
                }
            }
            Step::Browsed(Err(e)) | Step::Created(Err(e)) => {
                app.server_save.error = Some(match e {
                    RemoteError::Forbidden => lang.t("save_server.refused"),
                    other => crate::ui::remote::error_text(&lang, &other),
                });
            }
        }
    }
    let Some(conn) = app.remote_ui.conn.clone() else {
        app.server_save.pending = None;
        return;
    };
    let Some(p) = app.server_save.pending.as_ref() else { return };
    let (browse, busy, error) = (p.browse.clone(), app.server_save.busy(), app.server_save.error.clone());
    let mut name = p.name.clone();
    // Nom de l'image précédente : le bouton du bas ne peut pas lire le champ en cours d'édition.
    let has_name = !p.name.trim().is_empty();
    let (mut go, mut save, mut open) = (None::<String>, false, true);
    let mut new_dir = app.server_save.new_dir.clone();
    let mut make_dir = false;
    let title = lang.t("save_server.title");
    ui_kit::dialog(
        ctx,
        "server_save",
        ui_kit::icons::phosphor::CLOUD_ARROW_UP,
        &title,
        &mut open,
        |ui| {
            ui.label(Text::Caption.rich(lang.t("save_server.help")).color(tk::TEXT_SECONDARY));
            ui.add_space(tk::SPACE_2);
            // Emplacements : son espace, puis les dossiers du serveur (accès direct).
            ui.horizontal_wrapped(|ui| {
                let mine = browse.path.starts_with('~');
                if ui.selectable_label(mine, lang.t("web.my_lists")).clicked() {
                    go = Some("~".into());
                }
                ui.label("·");
                if ui.selectable_label(!mine && browse.path.is_empty(), lang.t("web.folders")).clicked() {
                    go = Some(String::new());
                }
                // Fil d'Ariane du dossier (sans les parents du premier niveau du compte).
                if !mine {
                    let hidden = browse.base.split('/').filter(|s| !s.is_empty()).count().saturating_sub(1);
                    let mut acc = String::new();
                    for (i, seg) in browse.path.split('/').filter(|s| !s.is_empty()).enumerate() {
                        acc = if acc.is_empty() { seg.to_string() } else { format!("{acc}/{seg}") };
                        if i < hidden {
                            continue;
                        }
                        ui.label("/");
                        if ui.link(seg).clicked() {
                            go = Some(acc.clone());
                        }
                    }
                }
            });
            ui_kit::row_separator(ui);
            egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
                let dirs: Vec<_> = browse.entries.iter().filter(|e| e.is_dir).collect();
                if dirs.is_empty() {
                    ui.label(Text::Caption.rich(lang.t("save_server.no_folder")).color(tk::TEXT_MUTED));
                }
                for e in dirs {
                    let label = format!("{}  {}", ui_kit::icons::phosphor::FOLDER, e.name);
                    if ui.add(egui::Button::new(label).frame(false)).clicked() {
                        go = Some(e.path.clone());
                    }
                }
            });
            // Nouveau dossier, là où l'on peut créer (même droit que la page web).
            if browse.can_create {
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut new_dir).desired_width(200.0).char_limit(120).hint_text(lang.t("save_server.folder_name")));
                    let ok = !new_dir.trim().is_empty() && !busy;
                    if ui_kit::button_icon(ui, ui_kit::icons::phosphor::FOLDER_PLUS, &lang.t("save_server.new_folder"), ButtonKind::Secondary).clicked() && ok {
                        make_dir = true;
                    }
                });
            }
            ui_kit::row_separator(ui);
            ui_kit::setting_row(ui, &lang.t("save_server.name"), None, |ui| {
                ui.add(egui::TextEdit::singleline(&mut name).desired_width(240.0).char_limit(120));
            });
            if !browse.can_create {
                ui_kit::banner(ui, Tone::Info, &lang.t("save_server.no_right"), None);
            }
            if let Some(e) = &error {
                ui_kit::banner(ui, Tone::Error, e, None);
            }
        },
        |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(browse.can_create && !busy && has_name, |ui| {
                    if ui_kit::button_icon(ui, ui_kit::icons::phosphor::CLOUD_ARROW_UP, &lang.t("save_server.here"), ButtonKind::Primary).clicked() {
                        save = true;
                    }
                });
                if busy {
                    ui.spinner();
                }
            });
        },
    );
    if let Some(p) = app.server_save.pending.as_mut() {
        p.name = name.clone();
    }
    app.server_save.new_dir = new_dir.clone();
    // Dossier créé puis ouvert : on y enregistre directement.
    if make_dir {
        let (c, parent, dir) = (conn.clone(), browse.path.clone(), new_dir.trim().to_string());
        app.server_save.new_dir.clear();
        app.server_save.run(ctx, move || Step::Browsed(c.create_folder(&parent, &dir).and_then(|path| c.browse(&path))));
        return;
    }
    if !open {
        app.server_save.pending = None;
        return;
    }
    if let Some(path) = go.filter(|_| !busy) {
        app.server_save.navigate(ctx, conn.clone(), path);
    }
    if save {
        let Some(id) = app.server_save.pending.as_ref().map(|p| p.doc_id) else { return };
        let Some(doc) = app.docs.iter().find(|d| d.id == id) else { return };
        let text = crate::markdown::write(&doc.doc);
        let parent = browse.path.clone();
        let name = name.trim().to_string();
        app.server_save.run(ctx, move || Step::Created(conn.create_list(&parent, &name, &text).and_then(|path| conn.list(&path))));
    }
}
