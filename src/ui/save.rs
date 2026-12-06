//! Fenêtre « Enregistrer » (charte 12, section 5) : premier enregistrement d'une nouvelle
//! liste, ou envoi d'un fichier local au serveur.
//!
//! Source **Serveur** par défaut quand un serveur est connecté, sinon **Local** (bloqué).
//! On choisit un dossier dans le mini-explorateur, un nom, et la fenêtre dit sous quelle
//! nature la liste sera rangée (modèle dans l'arborescence partagée, liste personnelle dans
//! « Mes listes »). Le client n'écrit jamais dans les fichiers du serveur : tout passe par
//! son API (`create_list`), qui vérifie les droits.

use super::mini_explorer::MiniExplorer;
use crate::app::App;
use crate::nature::Nature;
use crate::protocol::ListData;
use crate::remote::RemoteError;
use rusty_ui::icons::phosphor as ph;
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text, Tone};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

/// Ce qu'on enregistre.
#[derive(Clone, Debug, PartialEq)]
pub enum Subject {
    /// Onglet ouvert (identifiant).
    Doc(u64),
    /// Fichier local envoyé au serveur (« Envoyer au serveur… »).
    File(PathBuf),
}

pub struct SaveDialog {
    subject: Subject,
    explorer: MiniExplorer,
    name: String,
    error: Option<String>,
    task: Option<Receiver<Result<ListData, RemoteError>>>,
}

#[derive(Default)]
pub struct Save {
    pub dialog: Option<SaveDialog>,
}

/// Dossier local proposé : le dernier utilisé, sinon « Documents », sinon le dossier personnel.
pub fn default_dir(app: &App) -> PathBuf {
    app.settings
        .last_local_dir
        .clone()
        .filter(|d| d.is_dir())
        .or_else(|| crate::explorer::quick_dirs().into_iter().find(|(k, _)| *k == "files.documents").map(|(_, p)| p))
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_default()
}

/// Ouvre la fenêtre pour l'onglet `i`.
pub fn start_doc(app: &mut App, ctx: &egui::Context, i: usize) {
    let Some(d) = app.docs.get(i) else { return };
    let (id, name) = (d.id, d.name());
    let explorer = MiniExplorer::new(ctx, app.remote_ui.conn.clone(), app.remote_ui.conn.is_some(), default_dir(app));
    app.save.dialog = Some(SaveDialog { subject: Subject::Doc(id), explorer, name, error: None, task: None });
}

/// Ouvre la fenêtre pour envoyer un fichier local au serveur.
pub fn start_file(app: &mut App, ctx: &egui::Context, path: PathBuf) {
    if app.remote_ui.conn.is_none() {
        return;
    }
    let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let explorer = MiniExplorer::new(ctx, app.remote_ui.conn.clone(), true, default_dir(app));
    app.save.dialog = Some(SaveDialog { subject: Subject::File(path), explorer, name, error: None, task: None });
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let lang = app.lang.clone();
    poll(app, ctx);
    let conn = app.remote_ui.conn.clone();
    let Some(dlg) = app.save.dialog.as_mut() else { return };
    let to_server = dlg.explorer.server;
    let can_switch = matches!(dlg.subject, Subject::Doc(_));
    let busy = dlg.task.is_some() || dlg.explorer.busy();
    let nature = if to_server && !dlg.explorer.in_my_space() { Nature::Template } else if to_server { Nature::Mine } else { Nature::of_local(&doc_of(&app.docs, &dlg.subject)) };
    let mut open = true;
    let mut save = false;
    let mut save_enter = false;
    let mut cancel = false;
    // Pied de la fenêtre : valeurs connues avant le corps (qui modifie l'explorateur et le nom).
    let can_create = dlg.explorer.can_create();
    let folder = dlg.explorer.folder_name(&lang);
    let name_ok = !dlg.name.trim().is_empty();
    let title = lang.t(if to_server { "save.title_server" } else { "save.title" });
    ui_kit::dialog(
        ctx,
        "rcl_save",
        ph::FLOPPY_DISK,
        &title,
        &mut open,
        |ui| {
            ui.set_width(660.0);
            dlg.explorer.show(ui, conn.clone(), &lang, can_switch, 236.0);
            ui.add_space(tk::SPACE_2);
            ui_kit::setting_row(ui, &lang.t("save.name"), None, |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut dlg.name).desired_width(360.0).char_limit(120));
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    save_enter = true;
                }
            });
            ui_kit::row_separator(ui);
            ui_kit::setting_row(ui, &lang.t("save.saved_as"), Some(&lang.t("save.saved_as_help")), |ui| {
                if let Some((key, kind)) = nature.badge() {
                    ui_kit::badge(ui, &lang.t(key), kind);
                }
            });
            if to_server && !dlg.explorer.can_create() && !busy {
                ui_kit::banner(ui, Tone::Info, &lang.t("save_server.no_right"), None);
            }
            if let Some(e) = dlg.error.clone().or_else(|| dlg.explorer.error.clone()) {
                ui_kit::banner(ui, Tone::Error, &e, None);
            }
        },
        |ui| {
            let right = if can_create { lang.t("files.right_create") } else { lang.t("save.right_none") };
            ui.label(Text::Caption.rich(lang.tf("save.right", &[("folder", &folder), ("right", &right)])).color(tk::TEXT_SECONDARY));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ok = can_create && !busy && name_ok;
                ui.add_enabled_ui(ok, |ui| {
                    let icon = if to_server { ph::CLOUD_ARROW_UP } else { ph::FLOPPY_DISK };
                    if ui_kit::button_icon(ui, icon, &lang.t("save.here"), ButtonKind::Primary).clicked() {
                        save = true;
                    }
                });
                if ui_kit::button(ui, &lang.t("confirm.cancel"), ButtonKind::Secondary).clicked() {
                    cancel = true;
                }
                if busy {
                    ui.spinner();
                }
            });
        },
    );
    if !open || cancel {
        app.save.dialog = None;
        return;
    }
    if save || save_enter {
        submit(app, ctx);
    }
}

/// Document de l'élément enregistré (pour sa nature locale).
fn doc_of(docs: &[crate::document::OpenDoc], s: &Subject) -> crate::model::Document {
    match s {
        Subject::Doc(id) => docs.iter().find(|d| d.id == *id).map(|d| d.doc.clone()).unwrap_or_default(),
        Subject::File(p) => std::fs::read(p).map(|b| crate::markdown::parse(&String::from_utf8_lossy(&b))).unwrap_or_default(),
    }
}

/// Enregistre ici : sur le disque (local) ou par l'API du serveur.
fn submit(app: &mut App, ctx: &egui::Context) {
    let lang = app.lang.clone();
    let Some(dlg) = app.save.dialog.as_mut() else { return };
    let name = dlg.name.trim().to_string();
    if name.is_empty() || !dlg.explorer.can_create() {
        return;
    }
    let text = match &dlg.subject {
        Subject::Doc(id) => app.docs.iter().find(|d| d.id == *id).map(|d| crate::markdown::write(&d.doc)),
        Subject::File(p) => std::fs::read(p).ok().map(|b| String::from_utf8_lossy(&b).into_owned()),
    };
    let Some(text) = text else { return };
    if dlg.explorer.server {
        let Some(conn) = app.remote_ui.conn.clone() else { return };
        let parent = dlg.explorer.browse.path.clone();
        let (tx, rx) = channel();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(conn.create_list(&parent, &name, &text).and_then(|path| conn.list(&path)));
            ctx2.request_repaint();
        });
        dlg.task = Some(rx);
        dlg.error = None;
        return;
    }
    // Local : jamais d'écrasement d'un fichier existant.
    let dir = dlg.explorer.local().to_path_buf();
    let dest = dir.join(crate::explorer::safe_file_name(&name));
    if dest.exists() {
        dlg.error = Some(lang.tf("save.exists", &[("file", &dest.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())]));
        return;
    }
    if let Err(e) = crate::document::write_atomic(&dest, &text) {
        dlg.error = Some(e.to_string());
        return;
    }
    let subject = dlg.subject.clone();
    app.save.dialog = None;
    app.settings.last_local_dir = Some(dir);
    if let Subject::Doc(id) = subject {
        if let Some(k) = app.docs.iter().position(|d| d.id == id) {
            let old = app.docs[k].path.clone();
            let was_draft = app.docs[k].draft;
            // L'onglet suit le nouveau fichier ; le brouillon interne est effacé.
            if let Ok(fresh) = crate::document::OpenDoc::open(&dest) {
                let d = &mut app.docs[k];
                d.path = dest.clone();
                d.mtime = fresh.mtime;
                d.draft = false;
                d.dirty_since = None;
            }
            if was_draft {
                let _ = std::fs::remove_file(old);
            }
        }
    }
    app.remember(&dest);
    app.files.refresh_local();
    app.toasts.push(Tone::Success, lang.t("save.saved"), dest.display().to_string());
}

fn poll(app: &mut App, ctx: &egui::Context) {
    let lang = app.lang.clone();
    let Some(dlg) = app.save.dialog.as_mut() else { return };
    let Some(r) = dlg.task.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
    dlg.task = None;
    match r {
        Ok(data) => {
            let subject = dlg.subject.clone();
            app.save.dialog = None;
            if let Subject::Doc(id) = subject {
                // Brouillon remplacé par la liste du serveur (le fichier interne est effacé).
                if let Some(k) = app.docs.iter().position(|d| d.id == id) {
                    let d = app.docs.remove(k);
                    if d.draft {
                        let _ = std::fs::remove_file(&d.path);
                    }
                    app.active = app.active.min(app.docs.len().saturating_sub(1));
                }
            }
            if let Some(conn) = app.remote_ui.conn.clone() {
                app.open_remote(conn, &data);
            }
            app.remote_ui.reload(ctx);
            app.toasts.push(Tone::Success, lang.t("save_server.saved"), data.name.clone());
        }
        Err(e) => {
            dlg.error = Some(match e {
                RemoteError::Forbidden => lang.t("save_server.refused"),
                other => crate::ui::remote::error_text(&lang, &other),
            });
        }
    }
}
