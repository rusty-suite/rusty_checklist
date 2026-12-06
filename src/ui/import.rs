//! Assistant « Importer » (charte 12, section 5), en trois étapes :
//!
//! 1. **Fichiers** : sélecteur du système (`.md`, plusieurs à la fois) — le plus naturel pour
//!    aller chercher des fichiers sur son poste ;
//! 2. **Destination** : dossier du serveur où les ranger (mini-explorateur, dossiers où l'on
//!    peut créer) ; un avertissement signale tout de suite un nom déjà présent ;
//! 3. **Vérifier** : pour chaque nom en double, renommer ou ignorer, puis importer.
//!
//! Les fichiers importés deviennent des modèles du dossier (règle du serveur). Sans serveur,
//! « Importer » devient « Ouvrir… » (voir la barre d'outils).

use super::mini_explorer::MiniExplorer;
use crate::app::App;
use rusty_ui::icons::phosphor as ph;
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text, Tone};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

/// Taille maximale d'un fichier importé (comme l'import web).
const IMPORT_MAX: usize = 200_000;

pub struct ImportWizard {
    step: usize,
    files: Vec<PathBuf>,
    explorer: MiniExplorer,
    /// Pour chaque fichier en double : 0 renommer, 1 ignorer.
    choices: Vec<usize>,
    task: Option<Receiver<(usize, usize)>>,
}

/// Ouvre l'assistant : choix des fichiers par le sélecteur du système.
pub fn start(app: &mut App, ctx: &egui::Context) {
    let Some(conn) = app.remote_ui.conn.clone() else {
        app.browse_open();
        return;
    };
    let Some(files) = rfd::FileDialog::new().add_filter(app.lang.t("open.filter"), &["md", "markdown"]).pick_files() else { return };
    let files: Vec<PathBuf> = files.into_iter().filter(|f| crate::explorer::is_markdown(f)).collect();
    if files.is_empty() {
        return;
    }
    let mut explorer = MiniExplorer::new(ctx, Some(conn.clone()), true, crate::ui::save::default_dir(app));
    // Destination proposée : le dossier affiché dans Fichiers, sinon « Mes listes ».
    if let crate::explorer::ServerPlace::Folder(p) = &app.files.server_place {
        explorer.navigate(ctx, conn, p.clone());
    }
    let n = files.len();
    app.import = Some(ImportWizard { step: 1, files, explorer, choices: vec![0; n], task: None });
}

/// Nom d'import d'un fichier (sans extension).
fn stem(p: &std::path::Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

/// Noms déjà présents dans le dossier choisi.
fn taken(w: &ImportWizard) -> Vec<String> {
    w.explorer.browse.entries.iter().filter(|e| !e.is_dir).map(|e| e.name.to_lowercase()).collect()
}

/// Nom libre : « nom (2) », « nom (3) »…
fn free_name(name: &str, taken: &[String]) -> String {
    let mut n = 2;
    let mut candidate = name.to_string();
    while taken.contains(&candidate.to_lowercase()) {
        candidate = format!("{name} ({n})");
        n += 1;
    }
    candidate
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let lang = app.lang.clone();
    let conn = app.remote_ui.conn.clone();
    let Some(w) = app.import.as_mut() else { return };
    if conn.is_none() {
        app.import = None;
        return;
    }
    // Fin de l'import.
    if let Some((sent, refused)) = w.task.as_ref().and_then(|rx| rx.try_recv().ok()) {
        app.import = None;
        let mut text = lang.t("web.import_done").replace("{n}", &sent.to_string());
        if refused > 0 {
            text = format!("{text} {}", lang.t("web.import_failed").replace("{n}", &refused.to_string()));
        }
        app.toasts.push(if refused == 0 { Tone::Success } else { Tone::Warning }, lang.t("remote.uploaded"), text);
        app.remote_ui.reload(ctx);
        return;
    }
    let taken = taken(w);
    let dups: Vec<usize> = (0..w.files.len()).filter(|&i| taken.contains(&stem(&w.files[i]).to_lowercase())).collect();
    let mut open = true;
    let (mut next, mut back, mut change) = (false, false, false);
    // Pied de la fenêtre : valeurs connues avant le corps (qui modifie l'explorateur et les choix).
    let foot_folder = w.explorer.folder_name(&lang);
    let foot_busy = w.task.is_some() || w.explorer.busy();
    let foot_ok = w.explorer.can_create() && !foot_busy;
    let foot_step = w.step;
    let foot_count = (0..w.files.len()).filter(|i| !dups.contains(i) || w.choices[*i] == 0).count();
    let steps = [lang.t("import.step_files"), lang.t("import.step_dest"), lang.t("import.step_check")];
    ui_kit::dialog(
        ctx,
        "rcl_import",
        ph::DOWNLOAD_SIMPLE,
        &lang.t("import.title"),
        &mut open,
        |ui| {
            ui.set_width(660.0);
            let refs: Vec<&str> = steps.iter().map(String::as_str).collect();
            ui_kit::steps_indicator(ui, &refs, w.step);
            ui.add_space(tk::SPACE_3);
            // Fichiers choisis, en puces.
            ui.horizontal_wrapped(|ui| {
                for f in &w.files {
                    egui::Frame::new().fill(tk::BG_RAISED).corner_radius(ui_kit::theme::radius(tk::RADIUS_SM)).inner_margin(ui_kit::theme::margin_xy(tk::SPACE_2, 2.0)).show(ui, |ui| {
                        ui.label(Text::MonoSmall.rich(f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).color(tk::TEXT_PRIMARY));
                    });
                }
                if ui_kit::button(ui, &lang.t("tpl_open.change"), ButtonKind::Link).clicked() {
                    change = true;
                }
            });
            ui.add_space(tk::SPACE_2);
            if w.step == 1 {
                w.explorer.show(ui, conn.clone(), &lang, false, 200.0);
                if !dups.is_empty() {
                    ui_kit::banner(ui, Tone::Warning, &lang.tf("import.duplicates", &[("n", &dups.len().to_string())]), Some(&lang.t("import.duplicates_help")));
                }
            } else {
                // Vérifier : nom final de chaque fichier ; renommer ou ignorer les doublons.
                egui::Grid::new("rcl_import_check").num_columns(3).spacing([tk::SPACE_4, tk::SPACE_2]).show(ui, |ui| {
                    let labels = vec![lang.t("import.rename"), lang.t("import.skip")];
                    for (i, f) in w.files.iter().enumerate() {
                        let name = stem(f);
                        ui.label(Text::Mono.rich(f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).color(tk::TEXT_PRIMARY));
                        if dups.contains(&i) {
                            ui_kit::select(ui, ("rcl_import_choice", i), &mut w.choices[i], &labels);
                            let target = if w.choices[i] == 0 { free_name(&name, &taken) } else { lang.t("import.skipped") };
                            ui.label(Text::Caption.rich(target).color(tk::TEXT_SECONDARY));
                        } else {
                            ui.label(Text::Caption.rich(lang.t("import.new")).color(tk::SUCCESS));
                            ui.label(Text::Caption.rich(name).color(tk::TEXT_SECONDARY));
                        }
                        ui.end_row();
                    }
                });
            }
        },
        |ui| {
            ui.label(Text::Caption.rich(lang.tf("import.footer", &[("folder", &foot_folder)])).color(tk::TEXT_SECONDARY));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(foot_ok, |ui| {
                    let label = if foot_step == 1 { lang.t("import.next") } else { lang.tf("import.go", &[("n", &foot_count.to_string())]) };
                    let icon = if foot_step == 1 { ph::CARET_RIGHT } else { ph::DOWNLOAD_SIMPLE };
                    if ui_kit::button_icon(ui, icon, &label, ButtonKind::Primary).clicked() {
                        next = true;
                    }
                });
                if foot_step == 2 && ui_kit::button_icon(ui, ph::CARET_LEFT, &lang.t("import.back"), ButtonKind::Secondary).clicked() {
                    back = true;
                }
                if foot_busy {
                    ui.spinner();
                }
            });
        },
    );
    if !open {
        app.import = None;
        return;
    }
    if change {
        start(app, ctx);
        return;
    }
    let Some(w) = app.import.as_mut() else { return };
    if back {
        w.step = 1;
    }
    if next {
        if w.step == 1 {
            w.step = 2;
        } else if let Some(conn) = conn {
            // Import en arrière-plan, fichier par fichier : (envoyés, refusés).
            let parent = w.explorer.browse.path.clone();
            let mut used = taken.clone();
            let mut jobs = Vec::new();
            for (i, f) in w.files.iter().enumerate() {
                let name = stem(f);
                let name = if dups.contains(&i) {
                    if w.choices[i] == 1 {
                        continue;
                    }
                    free_name(&name, &used)
                } else {
                    name
                };
                used.push(name.to_lowercase());
                jobs.push((f.clone(), name));
            }
            let (tx, rx) = channel();
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                let (mut sent, mut refused) = (0, 0);
                for (f, name) in jobs {
                    let ok = std::fs::read_to_string(&f).ok().filter(|t| !t.trim().is_empty() && t.len() <= IMPORT_MAX).is_some_and(|text| conn.import(&parent, &name, &text).is_ok());
                    if ok {
                        sent += 1;
                    } else {
                        refused += 1;
                    }
                }
                let _ = tx.send((sent, refused));
                ctx2.request_repaint();
            });
            w.task = Some(rx);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn free_names_skip_taken_ones() {
        let taken = vec!["audit".to_string(), "audit (2)".to_string()];
        assert_eq!(super::free_name("Audit", &taken), "Audit (3)");
        assert_eq!(super::free_name("Neuf", &taken), "Neuf");
    }
}
