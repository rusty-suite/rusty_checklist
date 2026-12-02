//! Accueil (aucune checklist ouverte) et liste des checklists récentes.

use crate::app::App;
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text};

/// Aucune checklist ouverte : zone de dépôt, bouton « Ouvrir », récents.
pub fn empty(app: &mut App, ui: &mut egui::Ui) {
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
    if ui_kit::button_icon(ui, ui_kit::icons::phosphor::CLIPBOARD_TEXT, &lang.t("home.from_template"), ButtonKind::Secondary).clicked() {
        app.section = crate::app::Section::Templates;
    }
    if !app.settings.recent.is_empty() {
        ui.add_space(tk::SPACE_4);
        recent(app, ui);
    }
}

/// Checklists récentes : une carte par fichier (absent : grisé, retiré au clic).
pub fn recent(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    ui.label(Text::Overline.rich(lang.t("home.recent")).color(tk::TEXT_SECONDARY));
    if app.settings.recent.is_empty() {
        ui_kit::banner(ui, ui_kit::Tone::Info, &lang.t("home.no_recent"), None);
        return;
    }
    let (mut open, mut forget) = (None, None);
    for (i, path) in app.settings.recent.iter().enumerate() {
        let exists = path.is_file();
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let dir = path.parent().map(|d| d.display().to_string()).unwrap_or_default();
        let meta = if exists { lang.t("home.markdown") } else { lang.t("home.missing") };
        if ui_kit::file_card(ui, &name, &meta, &dir, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if exists && ui_kit::button(ui, &lang.t("home.open"), ButtonKind::Secondary).clicked() {
                    open = Some(path.clone());
                }
            });
        }) {
            forget = Some(i);
        }
        ui.add_space(tk::SPACE_2);
    }
    if let Some(p) = open {
        app.open(&p);
    }
    if let Some(i) = forget {
        app.settings.recent.remove(i);
        app.save_settings();
    }
}
