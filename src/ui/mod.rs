//! Écrans de Rusty Checklist et éléments partagés (barre d'outils, questions, case d'état,
//! texte Markdown en ligne).

pub mod admin;
pub mod ai;
pub mod model_download;
pub mod image_describe;
pub mod uploads;
pub mod assistant;
pub mod bell;
pub mod checklist;
pub mod duplicate;
pub mod field_input;
pub mod files;
pub mod import;
pub mod mini_explorer;
pub mod page;
pub mod panels;
pub mod remote;
pub mod save;
pub mod screen;
pub mod servers;
pub mod settings;
pub mod print_dialog;
pub mod template_lists;
pub mod template_open;
pub mod text_editor;

use crate::app::{App, Confirm, Section};
use crate::export::Format;
use crate::model::State;
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToolbarAction {
    None,
    Open,
    Import,
    NewList,
    Save,
    Export(Format),
    /// Modèle vide : la liste enregistrée comme modèle, données effacées.
    ExportTemplate,
    Print,
    Close,
    NewWindow,
}

/// Boutons de la barre d'outils (ordre de droite à gauche, mise en page du kit) :
/// - Fichiers : Importer (Ouvrir… sans serveur), Nouvelle liste (action orange) ;
/// - Checklist : Enregistrer (orange s'il y a des modifications), Exporter ▾, Imprimer,
///   Nouvelle fenêtre, puis Fermer.
pub fn toolbar(app: &mut App, ui: &mut egui::Ui) -> ToolbarAction {
    use ui_kit::icons::phosphor as ph;
    let mut a = ToolbarAction::None;
    let l = &app.lang.clone();
    // « Nouvelle fenêtre » puis, à sa gauche, le voyant de connexion (profil au survol).
    let new_window_and_status = |app: &mut App, ui: &mut egui::Ui, a: &mut ToolbarAction| {
        if ui_kit::shortcut_hint(ui_kit::icon_button(ui, ph::APP_WINDOW, &l.t("toolbar.new_window")), crate::keys::NEW_WINDOW).clicked() {
            *a = ToolbarAction::NewWindow;
        }
        servers::indicator(app, ui);
    };
    match app.section {
        Section::Files => {
            new_window_and_status(app, ui, &mut a);
            ui.separator();
            if ui_kit::shortcut_hint(ui_kit::button_icon(ui, ph::PLUS, &l.t("files.new_list"), ButtonKind::Primary), crate::keys::NEW_LIST).clicked() {
                a = ToolbarAction::NewList;
            }
            // Sans serveur, importer n'a pas de sens : on ouvre simplement un fichier local.
            if app.remote_ui.conn.is_some() {
                if ui_kit::shortcut_hint(ui_kit::button_icon(ui, ph::DOWNLOAD_SIMPLE, &l.t("files.import"), ButtonKind::Secondary), crate::keys::IMPORT).clicked() {
                    a = ToolbarAction::Import;
                }
            } else if ui_kit::shortcut_hint(ui_kit::button_icon(ui, ph::FOLDER_OPEN, &l.t("files.open"), ButtonKind::Secondary), crate::keys::OPEN).clicked() {
                a = ToolbarAction::Open;
            }
        }
        Section::Checklist if app.current().is_some() => {
            if ui_kit::shortcut_hint(ui_kit::icon_button(ui, ui_kit::icons::CLOSE, &l.t("toolbar.close")), crate::keys::CLOSE).clicked() {
                a = ToolbarAction::Close;
            }
            ui.separator();
            new_window_and_status(app, ui, &mut a);
            if ui_kit::shortcut_hint(ui_kit::icon_button(ui, ph::PRINTER, &l.t("toolbar.print")), crate::keys::PRINT).clicked() {
                a = ToolbarAction::Print;
            }
            // Un seul « Exporter ▾ » : menu des formats.
            let export = ui_kit::shortcut_hint(ui_kit::button_menu(ui, ph::EXPORT, &l.t("toolbar.export_menu"), ButtonKind::Secondary), crate::keys::EXPORT);
            let menu = ui.make_persistent_id("rcl_export_menu");
            if export.clicked() {
                ui.memory_mut(|m| m.toggle_popup(menu));
            }
            egui::popup::popup_below_widget(ui, menu, &export, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                ui.set_min_width(180.0);
                for f in Format::ALL {
                    if ui.button(l.t(f.key())).clicked() {
                        a = ToolbarAction::Export(f);
                    }
                }
                ui.separator();
                if ui.button(l.t("export.template")).on_hover_text(l.t("export.template_help")).clicked() {
                    a = ToolbarAction::ExportTemplate;
                }
            });
            let d = app.current();
            let dirty = d.is_some_and(|d| d.is_dirty() || d.draft);
            let kind = if dirty { ButtonKind::Primary } else { ButtonKind::Secondary };
            if ui_kit::shortcut_hint(ui_kit::button_icon(ui, ph::FLOPPY_DISK, &l.t("toolbar.save"), kind), crate::keys::SAVE).clicked() {
                a = ToolbarAction::Save;
            }
        }
        // Dernier onglet fermé : « Fermer » reste à sa place, grisé, pour que rien ne glisse
        // sous la souris (un second clic ne doit jamais tomber sur autre chose).
        Section::Checklist => {
            ui.add_enabled_ui(false, |ui| ui_kit::icon_button(ui, ui_kit::icons::CLOSE, &l.t("toolbar.close")));
            ui.separator();
            new_window_and_status(app, ui, &mut a);
        }
        _ => new_window_and_status(app, ui, &mut a),
    }
    a
}

pub fn run_toolbar(app: &mut App, ctx: &egui::Context, a: ToolbarAction) {
    match a {
        ToolbarAction::None => {}
        ToolbarAction::Open => app.browse_open(),
        ToolbarAction::Import => import::start(app, ctx),
        ToolbarAction::NewList => app.new_blank(),
        ToolbarAction::Save => app.user_save(ctx, app.active),
        ToolbarAction::Export(f) => app.export(ctx, f),
        ToolbarAction::ExportTemplate => app.export_template(),
        ToolbarAction::Print => app.print(ctx),
        ToolbarAction::Close => app.close(app.active),
        ToolbarAction::NewWindow => app.new_window(None),
    }
}

/// Questions : fichier modifié ailleurs (relire / écraser), tout remettre à vide.
pub fn confirm(app: &mut App, ctx: &egui::Context) {
    let Some(c) = app.confirm.clone() else { return };
    let lang = app.lang.clone();
    let mut open = true;
    let mut choice: Option<u8> = None;
    let (title, text, primary, secondary) = match &c {
        Confirm::Conflict(_) => ("confirm.conflict_title", "confirm.conflict_text", "confirm.overwrite", Some("confirm.reload")),
        Confirm::Reset(_) => ("confirm.reset_title", "confirm.reset_text", "confirm.reset", None),
        Confirm::LeaveStructure(_) => ("confirm.structure_title", "confirm.structure_text", "confirm.structure_save", Some("confirm.structure_discard")),
    };
    ui_kit::dialog(
        ctx,
        "confirm",
        ui_kit::icons::phosphor::WARNING,
        &lang.t(title),
        &mut open,
        |ui| {
            ui.label(Text::Body.rich(lang.t(text)).color(tk::TEXT_SECONDARY));
        },
        |ui| {
            // Enregistrer n'efface rien : bouton principal ; écraser ou remettre à vide : destructif.
            let kind = if matches!(c, Confirm::LeaveStructure(_)) { ButtonKind::Primary } else { ButtonKind::Destructive };
            if ui_kit::button(ui, &lang.t(primary), kind).clicked() {
                choice = Some(0);
            }
            if let Some(s) = secondary {
                if ui_kit::button(ui, &lang.t(s), ButtonKind::Secondary).clicked() {
                    choice = Some(1);
                }
            }
            if ui_kit::button(ui, &lang.t("confirm.cancel"), ButtonKind::Quiet).clicked() {
                choice = Some(2);
            }
        },
    );
    if !open {
        choice = Some(2);
    }
    let Some(choice) = choice else { return };
    app.confirm = None;
    match (c, choice) {
        (Confirm::Conflict(i), 0) => app.save(i, true),
        (Confirm::Conflict(i), 1) => app.reload(i),
        // Annuler un conflit : la modification reste en attente, sans nouvel essai immédiat.
        (Confirm::Conflict(i), _) => {
            if let Some(d) = app.docs.get_mut(i) {
                d.dirty_since = Some(f64::MAX / 2.0);
            }
        }
        (Confirm::LeaveStructure(i), 0) => app.leave_structure(i, true),
        (Confirm::LeaveStructure(i), 1) => app.leave_structure(i, false),
        (Confirm::Reset(i), 0) => {
            let now = ctx.input(|inp| inp.time);
            if let Some(d) = app.docs.get_mut(i) {
                d.doc.reset();
                d.touch(now);
            }
        }
        _ => {}
    }
}

/// Couleur d'un état (tokens de la charte).
pub fn state_color(s: State) -> egui::Color32 {
    match s {
        State::Todo => tk::STATUS_IDLE,
        State::Progress => tk::WARNING,
        State::Done | State::Ok => tk::SUCCESS,
        State::Cancel | State::Nok => tk::DANGER,
    }
}

/// Case d'état cliquable : carrée pour une tâche, ronde pour un choix.
pub fn state_box(ui: &mut egui::Ui, state: State, round: bool, tip: &str) -> egui::Response {
    let size = egui::vec2(20.0, 20.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let color = state_color(state);
        let painter = ui.painter();
        let radius = if round { 10.0 } else { 4.0 };
        if state == State::Todo {
            painter.rect_stroke(rect.shrink(1.0), radius, egui::Stroke::new(2.0, color), egui::StrokeKind::Inside);
        } else {
            painter.rect_filled(rect, radius, color);
            let mark = match state {
                State::Progress => "…",
                State::Done | State::Ok => "✓",
                _ => "✕",
            };
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, mark, Text::LabelStrong.font(), tk::ON_ACCENT);
        }
        if response.hovered() {
            painter.rect_stroke(rect.expand(2.0), radius + 2.0, egui::Stroke::new(1.0, tk::BORDER_STRONG), egui::StrokeKind::Outside);
        }
    }
    response.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Markdown en ligne → texte mis en forme : **gras**, *italique*, `code`, [lien](adresse)
/// (le lien est affiché, son adresse au survol ; rien n'est exécuté).
pub fn inline(text: &str, base: Text, color: egui::Color32) -> egui::text::LayoutJob {
    use egui::text::{LayoutJob, TextFormat};
    let mut job = LayoutJob::default();
    let plain = TextFormat { font_id: base.font(), color, ..Default::default() };
    let bold = TextFormat { font_id: Text::BodyStrong.font(), color, ..Default::default() };
    let italic = TextFormat { italics: true, ..plain.clone() };
    let code = TextFormat { font_id: Text::MonoSmall.font(), color: tk::ACCENT_TEAL_TEXT, background: tk::BG_INPUT, ..Default::default() };
    let link = TextFormat { color: tk::ACCENT_TEAL_TEXT, underline: egui::Stroke::new(1.0, tk::ACCENT_TEAL_TEXT), ..plain.clone() };
    let mut rest = text;
    while !rest.is_empty() {
        // Prochain élément de mise en forme.
        let candidates = [rest.find("**"), rest.find('`'), rest.find('['), rest.find('*')];
        let Some(start) = candidates.iter().flatten().min().copied() else {
            job.append(rest, 0.0, plain.clone());
            break;
        };
        if start > 0 {
            job.append(&rest[..start], 0.0, plain.clone());
            rest = &rest[start..];
        }
        let (consumed, piece, fmt) = if let Some(inner) = rest.strip_prefix("**").and_then(|r| r.find("**").map(|e| &r[..e])) {
            (inner.len() + 4, inner, &bold)
        } else if let Some(inner) = rest.strip_prefix('`').and_then(|r| r.find('`').map(|e| &r[..e])) {
            (inner.len() + 2, inner, &code)
        } else if let Some((label, total)) = link_at(rest) {
            (total, label, &link)
        } else if let Some(inner) = rest.strip_prefix('*').and_then(|r| r.find('*').map(|e| &r[..e])).filter(|i| !i.is_empty()) {
            (inner.len() + 2, inner, &italic)
        } else {
            // Caractère seul, sans mise en forme.
            let c = rest.chars().next().map(char::len_utf8).unwrap_or(1);
            (c, &rest[..c], &plain)
        };
        job.append(piece, 0.0, fmt.clone());
        rest = &rest[consumed..];
    }
    job
}

/// `[libellé](adresse)` au début du texte : (libellé, longueur totale).
fn link_at(s: &str) -> Option<(&str, usize)> {
    if !s.starts_with('[') {
        return None;
    }
    let close = s.find("](")?;
    let end = s[close..].find(')')? + close;
    Some((&s[1..close], end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(job: &egui::text::LayoutJob) -> String {
        job.text.clone()
    }

    #[test]
    fn inline_markdown_keeps_the_text_without_marks() {
        let job = inline("un **gras**, *ital*, `code` et [lien](https://x.ch) * seul", Text::Body, egui::Color32::WHITE);
        assert_eq!(plain(&job), "un gras, ital, code et lien * seul");
    }
}
