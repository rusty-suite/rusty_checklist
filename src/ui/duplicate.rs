//! Fenêtre « Dupliquer la liste » : une nouvelle liste à partir d'une liste existante (onglet
//! ouvert, liste locale ou liste du serveur), pour travailler sur la même liste pour un autre
//! client ou une autre chose. Le nom proposé (« Nom (copie) ») est sélectionné pour être
//! changé tout de suite ; les réponses sont remises à vide sauf demande contraire.
//!
//! La création elle-même est dans `App::duplicate` (propriétaire des onglets).

use crate::app::App;
use crate::explorer::{Entry, Target};
use rusty_ui::icons::phosphor as ph;
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text};
use std::path::PathBuf;

/// Liste à copier.
#[derive(Clone, Debug, PartialEq)]
pub enum DupSource {
    /// Onglet ouvert (son contenu actuel, modifications non enregistrées comprises).
    Tab(u64),
    /// Fichier local (clic droit dans Fichiers).
    Local(PathBuf),
    /// Liste du serveur (clic droit dans Fichiers) : la copie va dans « Mes listes ».
    Remote(String),
}

pub struct Duplicate {
    pub source: DupSource,
    name: String,
    keep: crate::editor::Keep,
    /// Où la copie sera rangée (affiché).
    place: String,
    /// Première image : le nom reçoit le focus, entièrement sélectionné.
    focus: bool,
}

/// « Dupliquer… » sur l'onglet `i`.
pub fn start_tab(app: &mut App, i: usize) {
    let Some(d) = app.docs.get(i) else { return };
    let (source, base) = (DupSource::Tab(d.id), d.name());
    let place = if d.remote.is_some() || d.draft { None } else { d.path.parent().map(PathBuf::from) };
    open(app, source, &base, place);
}

/// « Copier… » sur une liste de l'explorateur (pas un dossier ni un exemple).
pub fn start_entry(app: &mut App, e: &Entry) {
    let source = match &e.target {
        Target::LocalFile(p) => DupSource::Local(p.clone()),
        Target::Remote(r) if !r.is_dir => DupSource::Remote(r.path.clone()),
        _ => return,
    };
    let place = match &e.target {
        Target::LocalFile(p) => p.parent().map(PathBuf::from),
        _ => None,
    };
    open(app, source, &e.name, place);
}

/// Les entrées de l'explorateur qu'on peut copier.
pub fn can_copy(e: &Entry) -> bool {
    matches!(&e.target, Target::LocalFile(_)) || matches!(&e.target, Target::Remote(r) if !r.is_dir)
}

fn open(app: &mut App, source: DupSource, base: &str, dir: Option<PathBuf>) {
    let proposed = app.lang.tf("dup.copy_name", &[("name", base)]);
    let name = app.free_name(&proposed, dir.as_deref());
    let place = match (&source, &dir) {
        (_, Some(d)) => d.display().to_string(),
        // Brouillon : la copie est un brouillon aussi (« Enregistrer » choisira où la ranger).
        (DupSource::Tab(id), None) if app.docs.iter().any(|d| d.id == *id && d.draft) => app.lang.t("dup.drafts"),
        _ => app.lang.t("web.my_lists"),
    };
    app.duplicate = Some(Duplicate { source, name, keep: crate::editor::Keep::default(), place, focus: true });
}

/// Donne le focus à un champ d'une ligne et sélectionne tout son texte (nom proposé prêt à
/// être remplacé par la frappe).
pub fn focus_all(ui: &egui::Ui, out: egui::text_edit::TextEditOutput, text: &str) {
    use egui::text::{CCursor, CCursorRange};
    out.response.request_focus();
    let mut state = out.state;
    state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()))));
    state.store(ui.ctx(), out.response.id);
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut t) = app.duplicate.take() else { return };
    let lang = app.lang.clone();
    let mut open = true;
    let mut enter = false;
    let (mut go, mut cancel) = (false, false);
    let ok = !t.name.trim().is_empty();
    ui_kit::dialog(
        ctx,
        "rcl_duplicate",
        ph::COPY,
        &lang.t("dup.title"),
        &mut open,
        |ui| {
            ui.set_width(480.0);
            ui.add(egui::Label::new(Text::Body.rich(lang.t("dup.text")).color(tk::TEXT_SECONDARY)).wrap());
            ui.add_space(tk::SPACE_2);
            ui_kit::setting_row(ui, &lang.t("dup.name"), None, |ui| {
                let out = egui::TextEdit::singleline(&mut t.name).desired_width(260.0).char_limit(120).show(ui);
                if out.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !t.name.trim().is_empty() {
                    enter = true;
                }
                if t.focus {
                    t.focus = false;
                    let name = t.name.clone();
                    focus_all(ui, out, &name);
                }
            });
            ui_kit::row_separator(ui);
            // Deux réglages séparés : on peut garder les cases cochées sans les commentaires.
            ui_kit::setting_row(ui, &lang.t("dup.keep_answers"), Some(&lang.t("dup.keep_answers_help")), |ui| {
                let label = lang.t(if t.keep.answers { "panel.yes" } else { "panel.no" });
                ui_kit::slider2(ui, &mut t.keep.answers, &label);
            });
            ui_kit::row_separator(ui);
            ui_kit::setting_row(ui, &lang.t("dup.keep_comments"), Some(&lang.t("dup.keep_comments_help")), |ui| {
                let label = lang.t(if t.keep.comments { "panel.yes" } else { "panel.no" });
                ui_kit::slider2(ui, &mut t.keep.comments, &label);
            });
            ui_kit::row_separator(ui);
            ui_kit::setting_row(ui, &lang.t("tpl_open.stored_in"), None, |ui| {
                let g = ui_kit::elided(ui, &t.place, Text::Mono.font(), 240.0);
                let (r, resp) = ui.allocate_exact_size(g.size(), egui::Sense::hover());
                ui.painter().galley_with_override_text_color(r.min, g, tk::ACCENT_TEAL_TEXT);
                resp.on_hover_text(&t.place);
            });
        },
        |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(ok, |ui| {
                    if ui_kit::button_icon(ui, ph::COPY, &lang.t("dup.create"), ButtonKind::Primary).clicked() {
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
        let ctx = ctx.clone();
        app.duplicate(&ctx, t.source.clone(), t.name.trim().to_string(), t.keep);
        return;
    }
    if open {
        app.duplicate = Some(t);
    }
}
