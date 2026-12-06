//! Accueil (aucune checklist ouverte) et liste des checklists récentes.

use crate::app::App;
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text};

/// Aucune checklist ouverte : connecté à un serveur, ses dossiers pour choisir une liste ;
/// sinon zone de dépôt, bouton « Ouvrir », récents.
pub fn empty(app: &mut App, ui: &mut egui::Ui) {
    if app.remote_ui.conn.is_some() {
        server_home(app, ui);
        return;
    }
    let lang = app.lang.clone();
    ui.label(Text::Title.rich(lang.t("home.title")).color(tk::TEXT_PRIMARY));
    ui.label(Text::Body.rich(lang.t("home.intro")).color(tk::TEXT_SECONDARY));
    ui.add_space(tk::SPACE_4);
    match ui_kit::drop_zone(ui, 120.0) {
        ui_kit::DropResult::Dropped(files) => {
            for f in files {
                app.open(&f);
            }
        }
        ui_kit::DropResult::Browse => app.browse_open(),
        ui_kit::DropResult::None => {}
    }
    ui.add_space(tk::SPACE_3);
    ui.horizontal(|ui| {
        if ui_kit::button_icon(ui, ui_kit::icons::phosphor::PLUS, &lang.t("home.new_blank"), ButtonKind::Primary).clicked() {
            app.new_blank();
        }
        if ui_kit::button_icon(ui, ui_kit::icons::phosphor::CLIPBOARD_TEXT, &lang.t("home.from_template"), ButtonKind::Secondary).clicked() {
            app.section = crate::app::Section::Templates;
        }
    });
    if !app.settings.recent.is_empty() {
        ui.add_space(tk::SPACE_4);
        recent(app, ui);
    }
}

/// Accueil connecté : la navigation dans les dossiers du serveur passe en premier (c'est là
/// qu'on choisit la liste à ouvrir), la création vient ensuite sur une seule ligne.
fn server_home(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    let server = app.remote_ui.conn.as_ref().map(|c| crate::remote::host_key(&c.base)).unwrap_or_default();
    ui.label(Text::Title.rich(lang.t("home.title")).color(tk::TEXT_PRIMARY));
    ui.label(Text::Body.rich(lang.tf("home.server_intro", &[("server", &server)])).color(tk::TEXT_SECONDARY));
    ui.add_space(tk::SPACE_3);
    ui.horizontal_wrapped(|ui| {
        if ui_kit::button_icon(ui, ui_kit::icons::phosphor::PLUS, &lang.t("home.new_blank"), ButtonKind::Primary).clicked() {
            app.new_blank();
        }
        if ui_kit::button_icon(ui, ui_kit::icons::phosphor::CLIPBOARD_TEXT, &lang.t("home.from_template"), ButtonKind::Secondary).clicked() {
            app.section = crate::app::Section::Templates;
        }
        if ui_kit::button_icon(ui, ui_kit::icons::phosphor::CLOUD, &lang.t("home.server_page"), ButtonKind::Quiet).clicked() {
            app.section = crate::app::Section::Remote;
        }
    });
    ui.add_space(tk::SPACE_3);
    if let Some(e) = app.remote_ui.error.clone() {
        ui_kit::banner(ui, ui_kit::Tone::Error, &e, None);
    }
    ui.label(Text::Overline.rich(lang.t("home.server_folders")).color(tk::TEXT_SECONDARY));
    crate::ui::remote::keep_fresh(app, ui);
    crate::ui::remote::folder_browser(app, ui);
    let ctx = ui.ctx().clone();
    crate::ui::remote::entry_dialog(app, &ctx);
}

/// Checklists récentes : une rangée par fichier. Un clic sur le nom (ou le dossier) ouvre
/// la checklist ; un fichier absent est grisé, × le retire de la liste.
pub fn recent(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    ui.label(Text::Overline.rich(lang.t("home.recent")).color(tk::TEXT_SECONDARY));
    if app.settings.recent.is_empty() {
        ui_kit::banner(ui, ui_kit::Tone::Info, &lang.t("home.no_recent"), None);
        return;
    }
    // Fichiers supprimés ou déplacés : retirés de la liste (ils ne s'ouvriraient plus).
    let before = app.settings.recent.len();
    app.settings.recent.retain(|p| p.is_file());
    if app.settings.recent.len() != before {
        app.save_settings();
    }
    if app.settings.recent.is_empty() {
        ui_kit::banner(ui, ui_kit::Tone::Info, &lang.t("home.no_recent"), None);
        return;
    }
    let (mut open, mut forget) = (None, None);
    for (i, path) in app.settings.recent.iter().enumerate() {
        let exists = path.is_file();
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let dir = path.parent().map(|d| d.display().to_string()).unwrap_or_default();
        egui::Frame::new()
            .fill(tk::BG_PANEL)
            .stroke(egui::Stroke::new(1.0, tk::BORDER))
            .corner_radius(ui_kit::theme::radius(tk::RADIUS_LG))
            .inner_margin(ui_kit::theme::margin_xy(tk::SPACE_3, tk::SPACE_2))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                // Boutons placés d'abord (à droite), puis le nom et le dossier dans la place
                // restante (coupés au besoin) : jamais l'un sur l'autre, quelle que soit la langue.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui_kit::icon_button(ui, ui_kit::icons::CLOSE, &lang.t("home.forget")).clicked() {
                        forget = Some(i);
                    }
                    if exists && ui_kit::button(ui, &lang.t("home.open"), ButtonKind::Secondary).clicked() {
                        open = Some(path.clone());
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let icon_color = if exists { tk::ACCENT_RUST } else { tk::TEXT_MUTED };
                        ui.label(ui_kit::icons::rich(ui_kit::icons::phosphor::LIST_CHECKS, 22.0).color(icon_color));
                        let r = ui
                            .vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let color = if exists { tk::TEXT_PRIMARY } else { tk::TEXT_MUTED };
                                let a = ui.add(egui::Label::new(Text::BodyStrong.rich(&name).color(color)).truncate().sense(egui::Sense::click()));
                                let meta = if exists { dir.clone() } else { format!("{} · {dir}", lang.t("home.missing")) };
                                let b = ui.add(egui::Label::new(Text::MonoSmall.rich(meta).color(tk::ACCENT_TEAL_TEXT)).truncate().sense(egui::Sense::click()));
                                a.union(b)
                            })
                            .inner;
                        if exists {
                            let r = r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(path.display().to_string());
                            if r.clicked() {
                                open = Some(path.clone());
                            }
                        }
                    });
                });
            });
        ui.add_space(tk::SPACE_1);
    }
    if let Some(p) = open {
        app.open(&p);
    }
    if let Some(i) = forget {
        app.settings.recent.remove(i);
        app.save_settings();
    }
}
