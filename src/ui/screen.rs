//! Vue « Écran » d'une checklist : les lignes à la largeur de la fenêtre, sans papier.
//! Un clic sur une case fait tourner son état ; clic droit pour en choisir un. Les notes et
//! les champs sont dans des vignettes à droite du texte.

use super::{inline, state_box};
use crate::app::App;
use crate::model::{ItemKind, LineKind, State};
use crate::stats;
use rusty_ui::{self as ui_kit, tokens as tk, Text};

/// Lignes du fichier, dans l'ordre.
pub fn show(app: &mut App, ui: &mut egui::Ui, now: f64) {
    let lang = app.lang.clone();
    let filter = app.filter;
    let Some(open) = app.docs.get_mut(app.active) else { return };
    let (_, sections) = stats::compute(&open.doc);
    let mut edited = false;
    let mut in_code = false;
    for i in 0..open.doc.lines.len() {
        let line = open.doc.lines[i].clone();
        match &line.kind {
            LineKind::Heading { level, text, .. } => {
                let style = match level {
                    1 => Text::Title,
                    2 => Text::Heading,
                    _ => Text::BodyStrong,
                };
                ui.add_space(if *level <= 2 { tk::SPACE_4 } else { tk::SPACE_2 });
                ui.horizontal(|ui| {
                    ui.label(inline(text, style, tk::TEXT_PRIMARY));
                    if let Some(sec) = sections.iter().find(|s| s.line == i) {
                        let done = sec.counts.total - sec.counts.get(State::Todo) - sec.counts.get(State::Progress);
                        let complete = done == sec.counts.total;
                        let color = if complete { tk::SUCCESS } else { tk::TEXT_MUTED };
                        ui.label(Text::Caption.rich(format!("{done}/{}", sec.counts.total)).color(color));
                    }
                });
            }
            LineKind::Item(it) => {
                let state = it.kind.state(&it.note);
                if filter.is_some_and(|f| f != state) {
                    continue;
                }
                let indent = it.prefix.chars().take_while(|c| c.is_whitespace()).count() as f32 * 8.0;
                ui.horizontal(|ui| {
                    ui.add_space(indent);
                    let note_width = (ui.available_width() * 0.38).clamp(160.0, 360.0);
                    match it.kind {
                        ItemKind::Field if matches!(it.input, crate::model::FieldInput::Images { .. }) => {
                            // Images à joindre : vignettes et noms, pas leur texte Markdown.
                            ui.label(inline(&it.label, Text::BodyStrong, tk::TEXT_PRIMARY));
                            if let Some(v) = super::field_input::images_box(ui, &lang, it, i, true) {
                                open.doc.edit_item(i, |x| x.note = v);
                                edited = true;
                            }
                        }
                        ItemKind::Field => {
                            ui.label(inline(&it.label, Text::BodyStrong, tk::TEXT_PRIMARY));
                            // Date, mot de passe : boutons à droite ; mot de passe masqué hors saisie.
                            let can_lock = open.remote.as_ref().is_none_or(|r| r.can_edit_structure);
                            let tools_w = super::field_input::width(it.input, tk::ICON_BUTTON, can_lock);
                            let mut note = it.note.clone();
                            let width = (ui.available_width() - tools_w).max(160.0);
                            let id = ui.id().with(("screen_note", i));
                            let masked = matches!(it.input, crate::model::FieldInput::Password { .. }) && super::field_input::is_hidden(ui.ctx(), i) && !ui.memory(|m| m.has_focus(id));
                            let edit = egui::TextEdit::singleline(&mut note).id(id).password(masked).desired_width(width).hint_text(Text::Caption.rich(lang.t("list.field_hint")).color(tk::TEXT_MUTED)).char_limit(2000);
                            if ui.add_enabled(!super::field_input::locked(it), edit).changed() {
                                open.doc.edit_item(i, |x| x.note = note);
                                edited = true;
                            }
                            let t = super::field_input::tools(ui, &lang, ("screen_tools", i), it, i, tk::ICON_BUTTON, can_lock);
                            edited |= super::field_input::apply(&mut open.doc, i, t);
                        }
                        kind => {
                            let round = matches!(kind, ItemKind::Choice(_));
                            let r = state_box(ui, state, round, &lang.t(state.key()));
                            if r.clicked() {
                                open.doc.edit_item(i, |x| x.kind = x.kind.cycled());
                                edited = true;
                            }
                            r.context_menu(|ui| {
                                for choice in choices(kind) {
                                    if ui.button(lang.t(choice.1.key())).clicked() {
                                        open.doc.edit_item(i, |x| x.kind = choice.0);
                                        edited = true;
                                        ui.close_menu();
                                    }
                                }
                            });
                            let color = if matches!(state, State::Done | State::Cancel) { tk::TEXT_MUTED } else { tk::TEXT_PRIMARY };
                            let label_width = (ui.available_width() - note_width - tk::SPACE_3).max(120.0);
                            ui.allocate_ui_with_layout(egui::vec2(label_width, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.add(egui::Label::new(inline(&it.label, Text::Body, color)).wrap());
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let mut note = it.note.clone();
                                if note_field(ui, &mut note, note_width, &lang.t("list.note_hint")) {
                                    open.doc.edit_item(i, |x| x.note = note);
                                    edited = true;
                                }
                            });
                        }
                    }
                });
            }
            LineKind::Text if filter.is_none() && !crate::markdown::is_comment_line(&line.raw) => {
                ui.add(egui::Label::new(inline(line.raw.trim(), Text::Body, tk::TEXT_SECONDARY)).wrap());
            }
            LineKind::TableRow if filter.is_none() => {
                // Ligne de séparation d'un tableau (|---|) : non affichée.
                if !line.raw.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                    ui.label(Text::MonoSmall.rich(line.raw.trim()).color(tk::TEXT_SECONDARY));
                }
            }
            LineKind::Code if filter.is_none() => {
                let fence = line.raw.trim_start().starts_with("```") || line.raw.trim_start().starts_with("~~~");
                if fence {
                    in_code = !in_code;
                } else {
                    ui.label(Text::MonoSmall.rich(&line.raw).color(tk::ACCENT_TEAL_TEXT));
                }
            }
            LineKind::Rule if filter.is_none() => {
                ui_kit::row_separator(ui);
            }
            LineKind::Blank if filter.is_none() => {
                ui.add_space(tk::SPACE_1);
            }
            _ => {}
        }
    }
    if edited {
        open.touch(now);
    }
}

/// États proposés au clic droit.
pub fn choices(kind: ItemKind) -> Vec<(ItemKind, State)> {
    use crate::model::{ChoiceStatus, TaskStatus};
    match kind {
        ItemKind::Task(_) => TaskStatus::ALL.iter().map(|s| (ItemKind::Task(*s), ItemKind::Task(*s).state(""))).collect(),
        ItemKind::Choice(_) => ChoiceStatus::ALL.iter().map(|s| (ItemKind::Choice(*s), ItemKind::Choice(*s).state(""))).collect(),
        ItemKind::Field => vec![],
    }
}

/// Vignette de note : champ sur une ligne ; renvoie `true` si le texte a changé.
fn note_field(ui: &mut egui::Ui, text: &mut String, width: f32, hint: &str) -> bool {
    let before = text.clone();
    ui.add(egui::TextEdit::singleline(text).desired_width(width).hint_text(Text::Caption.rich(hint).color(tk::TEXT_MUTED)).char_limit(2000));
    *text != before
}
