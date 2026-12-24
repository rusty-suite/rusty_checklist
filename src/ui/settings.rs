//! Fenêtre des paramètres (rouage de l'en-tête) : réglages généraux et « À propos »
//! (avec la signature du programme et l'export du journal).

use crate::app::{App, AUTHORS, LICENSE, REPOSITORY};
use rusty_ui::ButtonKind;
use rusty_ui::{self as ui_kit, tokens as tk, Text};

pub fn show(app: &mut App, ctx: &egui::Context) {
    if !app.show_settings {
        return;
    }
    let title = app.lang.t("settings.title");
    let info = app.app_info();
    let mut open = true;
    let mut check_updates = app.settings.common.check_updates;
    let lang = app.lang.clone();
    let (checking, mut check_now) = (app.checking_update(), false);
    let signature = app.signature.clone();
    let (mut view, mut page) = (app.settings.view, app.settings.page);
    let mut export_log = false;
    let mut clear_images = false;
    let mut remove_model = false;
    let app_dir = app.work_dir.clone();
    let mut profile = app.settings.writing_profile.clone();
    ui_kit::dialog(
        ctx,
        "settings",
        ui_kit::icons::GEAR,
        &title,
        &mut open,
        |ui| {
            ui.spacing_mut().item_spacing.y = tk::SPACE_3;
            ui_kit::setting_row(ui, &lang.t("settings.check_updates"), Some(&lang.t("settings.check_updates_help")), |ui| {
                let text = lang.t(if check_updates { "settings.on" } else { "settings.off" });
                ui_kit::slider2(ui, &mut check_updates, &text);
            });
            // Vues papier : format, orientation, marges, aperçu d'impression.
            ui.label(Text::Overline.rich(lang.t("view.title")).color(tk::TEXT_SECONDARY));
            let views = crate::layout::ViewMode::ALL;
            let view_labels: Vec<String> = views.iter().map(|v| lang.t(v.key())).collect();
            let mut vi = views.iter().position(|v| *v == view).unwrap_or(0);
            ui_kit::setting_row(ui, &lang.t("view.mode"), None, |ui| {
                if ui_kit::select(ui, "set_view", &mut vi, &view_labels) {
                    view = views[vi];
                }
            });
            let papers = crate::layout::Paper::ALL;
            let paper_labels: Vec<String> = papers.iter().map(|p| p.label().to_string()).collect();
            let mut pi = papers.iter().position(|p| *p == page.paper).unwrap_or(0);
            ui_kit::setting_row(ui, &lang.t("view.paper"), None, |ui| {
                if ui_kit::select(ui, "set_paper", &mut pi, &paper_labels) {
                    page.paper = papers[pi];
                }
            });
            ui_kit::setting_row(ui, &lang.t("view.landscape"), None, |ui| {
                let text = lang.t(if page.landscape { "settings.on" } else { "settings.off" });
                ui_kit::slider2(ui, &mut page.landscape, &text);
            });
            ui_kit::setting_row(ui, &lang.t("view.margins"), None, |ui| {
                ui.add(egui::DragValue::new(&mut page.margin_mm).range(0.0..=60.0).speed(0.5).suffix(" mm"));
            });
            ui_kit::setting_row(ui, &lang.t("view.print_preview"), Some(&lang.t("view.print_preview_help")), |ui| {
                let text = lang.t(if page.print_preview { "settings.on" } else { "settings.off" });
                ui_kit::slider2(ui, &mut page.print_preview, &text);
            });
            ui_kit::setting_row(ui, &lang.t("view.hide_passwords"), Some(&lang.t("view.hide_passwords_help")), |ui| {
                let text = lang.t(if page.hide_passwords { "settings.on" } else { "settings.off" });
                ui_kit::slider2(ui, &mut page.hide_passwords, &text);
            });
            // Assistant : profil d'écriture (comment on veut ses listes).
            ui.label(Text::Overline.rich(lang.t("assistant.title")).color(tk::TEXT_SECONDARY));
            ui.label(Text::Caption.rich(lang.t("assistant.profile_help")).color(tk::TEXT_MUTED));
            ui.add(
                egui::TextEdit::multiline(&mut profile)
                    .hint_text(crate::assistant::profile_hint(&lang))
                    .desired_rows(5)
                    .desired_width(f32::INFINITY)
                    .char_limit(crate::assistant::PROFILE_MAX),
            );
            // Modèle local de l'assistant : place prise, suppression (re-téléchargeable).
            if crate::llm_model::installed(&app_dir) {
                ui_kit::setting_row(ui, &lang.t("assistant.model_installed"), Some(&lang.tf("assistant.model_size", &[("mb", &format!("{:.0}", crate::llm_model::total_size() as f64 / 1_048_576.0))])), |ui| {
                    if ui_kit::button(ui, &lang.t("assistant.model_remove"), ButtonKind::Secondary).clicked() {
                        remove_model = true;
                    }
                });
            }
            // Images : copies gardées des listes des serveurs (jamais celles de ce poste).
            ui_kit::setting_row(ui, &lang.t("images.cache"), Some(&lang.t("images.cache_help")), |ui| {
                if ui_kit::button(ui, &lang.t("images.cache_clear"), ui_kit::ButtonKind::Secondary).clicked() {
                    clear_images = true;
                }
            });
            ui.separator();
            ui.add_enabled_ui(!checking, |ui| {
                if ui_kit::button_icon(ui, ui_kit::icons::UPDATE, &lang.t("kit.update_check_now"), ui_kit::ButtonKind::Secondary).clicked() {
                    check_now = true;
                }
            });
            ui.separator();
            ui.label(Text::Heading.rich(lang.t("settings.about")).color(tk::TEXT_PRIMARY));
            ui.label(Text::BodyStrong.rich(&info.name).color(tk::TEXT_PRIMARY));
            ui.label(Text::Body.rich(&info.description).color(tk::TEXT_SECONDARY));
            egui::Grid::new("about_grid").num_columns(2).spacing([tk::SPACE_4, tk::SPACE_1]).show(ui, |ui| {
                for (k, v) in [("settings.version", info.version.as_str()), ("settings.license", LICENSE), ("settings.repository", REPOSITORY), ("settings.authors", AUTHORS)] {
                    ui.label(Text::Label.rich(lang.t(k)).color(tk::TEXT_SECONDARY));
                    ui.label(Text::Body.rich(v).color(tk::TEXT_PRIMARY));
                    ui.end_row();
                }
            });
            ui.add_space(tk::SPACE_2);
            if ui_kit::signature_section(ui, &|k| lang.t(k), &signature) {
                export_log = true;
            }
        },
        |_| {},
    );
    if profile != app.settings.writing_profile {
        app.settings.writing_profile = profile;
        app.save_settings();
    }
    if remove_model {
        let lang = app.lang.clone();
        match crate::llm_model::remove(&app.work_dir) {
            Ok(()) => {
                app.toasts.push(rusty_ui::Tone::Success, lang.t("assistant.model_removed"), String::new());
            }
            Err(e) => {
                app.toasts.push(rusty_ui::Tone::Error, lang.t("assistant.model_remove"), e.to_string());
            }
        }
    }
    if clear_images {
        let freed = crate::image_store::clear_cache(&app.work_dir);
        let lang = app.lang.clone();
        app.toasts.push(rusty_ui::Tone::Success, lang.t("images.cache_cleared"), lang.tf("images.cache_freed", &[("mb", &format!("{:.1}", freed as f64 / 1_048_576.0))]));
    }
    if check_updates != app.settings.common.check_updates {
        app.settings.common.check_updates = check_updates;
        app.save_settings();
    }
    if (view, page) != (app.settings.view, app.settings.page) {
        app.settings.view = view;
        app.settings.page = page;
        app.save_settings();
    }
    if check_now {
        app.start_update_check(true);
    }
    if export_log {
        app.export_log();
    }
    app.show_settings = open;
}
