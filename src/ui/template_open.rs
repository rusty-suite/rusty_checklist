//! Fenêtre « Ouvrir un modèle » (charte 12, section 5) : ouvrir un modèle demande toujours
//! ce qu'on veut en faire. **Utiliser** (choisi par défaut) crée une copie, l'original ne
//! change pas ; **Éditer le modèle** modifie l'original, seulement avec le droit, et
//! jamais par défaut.
//!
//! Le nom de la copie est toujours proposé (modèle + date, libre : « (2) » si une liste de ce
//! nom existe ou est ouverte) et sélectionné : on peut utiliser plusieurs fois le même modèle,
//! une liste par client. Avec « Ne plus demander », seule la question du nom reste.

use crate::app::{App, TemplateSource};
use rusty_ui::icons::phosphor as ph;
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text};
use std::path::PathBuf;

pub struct TemplateOpen {
    pub source: TemplateSource,
    /// 0 : utiliser ; 1 : éditer.
    choice: usize,
    name: String,
    /// Dossier de la copie (modèle local) ; serveur : toujours « Mes listes ».
    dest: Option<PathBuf>,
    /// Pourquoi « Éditer » n'est pas possible.
    edit_refused: Option<String>,
    /// Seulement le nom de la copie (« Ne plus demander », bouton « Utiliser ce modèle »).
    name_only: bool,
    /// Première image : le nom reçoit le focus, entièrement sélectionné.
    focus: bool,
}

impl TemplateOpen {
    /// `name` : nom proposé pour la copie (voir `App::copy_name`).
    pub fn new(source: TemplateSource, name: String, edit_refused: Option<String>, dest: Option<PathBuf>, name_only: bool) -> Self {
        Self { source, choice: 0, name, dest, edit_refused, name_only, focus: true }
    }
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut t) = app.template_open.take() else { return };
    let lang = app.lang.clone();
    let mut open = true;
    let mut enter = false;
    let mut go = false;
    let mut cancel = false;
    // Pied de la fenêtre : valeurs de l'image en cours (le corps modifie la vignette et le nom).
    let (foot_choice, foot_ok) = (t.choice, t.choice == 1 || !t.name.trim().is_empty());
    let server = matches!(t.source, TemplateSource::Server { .. }) || (matches!(t.source, TemplateSource::Example(_)) && app.files.server && app.remote_ui.conn.is_some());
    ui_kit::dialog(
        ctx,
        "rcl_template_open",
        ph::CLIPBOARD_TEXT,
        &lang.t("tpl_open.title"),
        &mut open,
        |ui| {
            ui.set_width(520.0);
            if t.name_only {
                ui.add(egui::Label::new(Text::Body.rich(lang.t("tpl_open.name_question")).color(tk::TEXT_SECONDARY)).wrap());
            } else {
                ui.label(Text::Body.rich(lang.t("tpl_open.question")).color(tk::TEXT_SECONDARY));
                ui.add_space(tk::SPACE_2);
                let (use_l, edit_l, use_c, edit_c) = (lang.t("tpl_open.use"), lang.t("tpl_open.edit"), lang.t("tpl_open.use_help"), lang.t("tpl_open.edit_help"));
                let tiles = [ui_kit::Tile { icon: ph::COPY, label: &use_l, caption: Some(&use_c) }, ui_kit::Tile { icon: ph::PENCIL_SIMPLE, label: &edit_l, caption: Some(&edit_c) }];
                ui_kit::choice_tiles_with(ui, &mut t.choice, &tiles, &[None, t.edit_refused.as_deref()]);
            }
            ui.add_space(tk::SPACE_2);
            if t.choice == 0 {
                ui_kit::setting_row(ui, &lang.t("tpl_open.copy_name"), None, |ui| {
                    let out = egui::TextEdit::singleline(&mut t.name).desired_width(290.0).char_limit(120).show(ui);
                    if out.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !t.name.trim().is_empty() {
                        enter = true;
                    }
                    if t.focus {
                        t.focus = false;
                        let name = t.name.clone();
                        super::duplicate::focus_all(ui, out, &name);
                    }
                });
                ui_kit::row_separator(ui);
                let place = if server { lang.t("web.my_lists") } else { t.dest.as_ref().map(|d| d.display().to_string()).unwrap_or_default() };
                ui_kit::setting_row(ui, &lang.t("tpl_open.stored_in"), None, |ui| {
                    if !server && ui_kit::button(ui, &lang.t("tpl_open.change"), ButtonKind::Link).clicked() {
                        if let Some(d) = rfd::FileDialog::new().pick_folder() {
                            t.dest = Some(d);
                        }
                    }
                    // Chemin coupé (« … ») : la fenêtre garde sa largeur ; complet au survol.
                    let g = ui_kit::elided(ui, &place, Text::Mono.font(), 240.0);
                    let (r, resp) = ui.allocate_exact_size(g.size(), egui::Sense::hover());
                    ui.painter().galley_with_override_text_color(r.min, g, tk::ACCENT_TEAL_TEXT);
                    resp.on_hover_text(&place);
                });
            }
            ui.add_space(tk::SPACE_2);
            ui_kit::setting_row(ui, &lang.t("tpl_open.dont_ask"), Some(&lang.t("tpl_open.dont_ask_help")), |ui| {
                let mut on = app.settings.use_on_double_click;
                let label = lang.t(if on { "panel.yes" } else { "panel.no" });
                if ui_kit::slider2(ui, &mut on, &label).changed() {
                    app.settings.use_on_double_click = on;
                    app.save_settings();
                }
            });
        },
        |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (icon, label) = if foot_choice == 0 { (ph::COPY, "tpl_open.create_copy") } else { (ph::PENCIL_SIMPLE, "tpl_open.edit") };
                ui.add_enabled_ui(foot_ok, |ui| {
                    if ui_kit::button_icon(ui, icon, &lang.t(label), ButtonKind::Primary).clicked() {
                        go = true;
                    }
                });
                if ui_kit::button(ui, &lang.t("confirm.cancel"), ButtonKind::Secondary).clicked() {
                    cancel = true;
                }
            });
        },
    );
    // Entrée dans le champ du nom vaut le bouton principal.
    go |= enter;
    if cancel {
        return;
    }
    if go {
        if t.choice == 0 {
            app.use_template(ctx, t.source.clone(), t.name.trim().to_string(), t.dest.clone());
        } else {
            app.edit_template(ctx, t.source.clone());
        }
        return;
    }
    if open {
        app.template_open = Some(t);
    }
}
