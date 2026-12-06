//! Page « Modèles » : une carte par modèle d'exemple, dans la langue de l'interface
//! (repli sur l'anglais), avec le nombre d'éléments et les langues disponibles. « Créer une
//! checklist » copie le modèle sous le nom choisi par l'utilisateur, puis l'ouvre.

use crate::app::App;
use crate::templates;
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    let mine = templates::lang_code(&lang.stem);
    ui.label(Text::Title.rich(lang.t("templates.title")).color(tk::TEXT_PRIMARY));
    ui.label(Text::Body.rich(lang.t("templates.intro")).color(tk::TEXT_SECONDARY));
    ui.add_space(tk::SPACE_3);
    // Langue des modèles : celle de l'interface, ou toutes (une carte par langue).
    let labels = [lang.t("templates.lang_mine"), lang.t("templates.lang_all")];
    let tiles = [
        ui_kit::Tile { icon: ui_kit::icons::GLOBE, label: &labels[0], caption: Some(&mine) },
        ui_kit::Tile { icon: ui_kit::icons::phosphor::TRANSLATE, label: &labels[1], caption: None },
    ];
    let mut mode = usize::from(app.templates_all_languages);
    if ui_kit::choice_tiles(ui, &mut mode, &tiles) {
        app.templates_all_languages = mode == 1;
    }
    ui.add_space(tk::SPACE_3);

    let mut create: Option<(String, String)> = None;
    for t in app.templates.clone() {
        let langs: Vec<String> = if app.templates_all_languages { t.languages.clone() } else { vec![t.best_language(&mine)] };
        for l in langs {
            let items = templates::content(&app.work_dir, &t.id, &l).map(|c| crate::markdown::parse(&c).item_indices().count()).unwrap_or(0);
            ui_kit::card(ui, |ui| {
                // Bouton placé d'abord (à droite), puis le titre et la description dans la place
                // restante, à la ligne au besoin : rien ne passe sous le bouton.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui_kit::button_icon(ui, ui_kit::icons::phosphor::PLUS, &lang.t("templates.use"), ButtonKind::Primary).clicked() {
                        create = Some((t.id.clone(), l.clone()));
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(ui_kit::icons::rich(ui_kit::icons::phosphor::CLIPBOARD_TEXT, 28.0).color(tk::ACCENT_RUST));
                        ui.add_space(tk::SPACE_2);
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(Text::BodyStrong.rich(t.title_in(&l)).color(tk::TEXT_PRIMARY)).wrap());
                            ui.add(egui::Label::new(Text::Caption.rich(t.description_in(&l)).color(tk::TEXT_SECONDARY)).wrap());
                            let meta = lang.tf("templates.meta", &[("count", &items.to_string()), ("lang", &l.to_uppercase())]);
                            ui.label(Text::Caption.rich(meta).color(tk::TEXT_MUTED));
                        });
                    });
                });
            });
            ui.add_space(tk::SPACE_2);
        }
    }
    if app.templates.is_empty() {
        ui_kit::banner(ui, ui_kit::Tone::Info, &lang.t("templates.none"), None);
    }
    if let Some((id, l)) = create {
        app.create_from_template(&id, &l);
    }
}
