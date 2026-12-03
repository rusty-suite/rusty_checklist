//! Mode « Éditer » : une rangée par ligne de la checklist (type, texte, « ne pas imprimer »,
//! déplacer, ajouter dessous, supprimer). Les opérations sont dans [`crate::editor`].

use crate::app::App;
use crate::editor::{self, LineType};
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text};

/// Saisie en cours : le texte tapé est gardé tel quel tant que le champ a le focus (sinon
/// un espace final, retiré à l'écriture, disparaîtrait pendant la frappe).
#[derive(Default)]
pub struct EditState {
    buffer: Option<(usize, String)>,
    /// Ligne dont le champ doit prendre le focus (ligne tout juste ajoutée).
    focus: Option<usize>,
}

/// Action demandée sur une rangée (appliquée après le dessin de toutes les rangées).
enum Op {
    Set(usize, LineType, String, bool),
    Insert(usize),
    Remove(usize),
    Shift(usize, bool),
}

pub fn show(app: &mut App, ui: &mut egui::Ui, now: f64) {
    let lang = app.lang.clone();
    let labels: Vec<String> = LineType::CHOICES.iter().map(|t| lang.t(t.key())).collect();
    let Some(open) = app.docs.get_mut(app.active) else { return };
    let state = &mut app.edit_state;
    let mut op: Option<Op> = None;
    ui.label(Text::Body.rich(lang.t("editor.help")).color(tk::TEXT_SECONDARY));
    ui.add_space(tk::SPACE_2);
    let count = open.doc.lines.len();
    for i in 0..count {
        let Some(view) = editor::view(&open.doc, i) else { continue };
        ui.horizontal(|ui| {
            ui.add_enabled_ui(i > 0, |ui| {
                if ui_kit::icon_button(ui, ui_kit::icons::phosphor::ARROW_UP, &lang.t("editor.up")).clicked() {
                    op = Some(Op::Shift(i, true));
                }
            });
            ui.add_enabled_ui(i + 1 < count, |ui| {
                if ui_kit::icon_button(ui, ui_kit::icons::phosphor::ARROW_DOWN, &lang.t("editor.down")).clicked() {
                    op = Some(Op::Shift(i, false));
                }
            });
            // Type : une ligne de tableau ou de code reste en Markdown (type non modifiable).
            if view.ty == LineType::Raw {
                ui.add_sized([130.0, 20.0], egui::Label::new(Text::Caption.rich(lang.t(LineType::Raw.key())).color(tk::TEXT_MUTED)));
            } else {
                let mut sel = LineType::CHOICES.iter().position(|t| *t == view.ty).unwrap_or(0);
                ui.scope(|ui| {
                    ui.set_width(130.0);
                    if ui_kit::select(ui, ("edit_type", i), &mut sel, &labels) {
                        op = Some(Op::Set(i, LineType::CHOICES[sel], view.text.clone(), view.noprint));
                    }
                });
            }
            // Boutons à droite, puis le texte dans la place restante.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui_kit::icon_button(ui, ui_kit::icons::phosphor::TRASH, &lang.t("editor.remove")).clicked() {
                    op = Some(Op::Remove(i));
                }
                if ui_kit::icon_button(ui, ui_kit::icons::phosphor::PLUS, &lang.t("editor.insert")).clicked() {
                    op = Some(Op::Insert(i));
                }
                if view.ty != LineType::Raw && view.ty.has_text() {
                    let icon = if view.noprint { ui_kit::icons::phosphor::EYE_SLASH } else { ui_kit::icons::phosphor::EYE };
                    let tip = lang.t(if view.noprint { "editor.noprint_on" } else { "editor.noprint_off" });
                    if ui_kit::icon_button(ui, icon, &tip).clicked() {
                        op = Some(Op::Set(i, view.ty, view.text.clone(), !view.noprint));
                    }
                }
                if view.ty.has_text() {
                    let mut text = match &state.buffer {
                        Some((line, buf)) if *line == i => buf.clone(),
                        _ => view.text.clone(),
                    };
                    let style = match view.ty {
                        LineType::Title => Text::Heading,
                        LineType::Section | LineType::Subsection => Text::BodyStrong,
                        LineType::Raw => Text::MonoSmall,
                        _ => Text::Body,
                    };
                    let field = egui::TextEdit::singleline(&mut text).font(style.font()).desired_width(ui.available_width()).hint_text(lang.t("editor.text_hint")).char_limit(2000);
                    let r = ui.add(field);
                    if state.focus == Some(i) {
                        r.request_focus();
                        state.focus = None;
                    }
                    if r.changed() {
                        op = Some(Op::Set(i, view.ty, text.clone(), view.noprint));
                        state.buffer = Some((i, text));
                    } else if r.lost_focus() && state.buffer.as_ref().is_some_and(|(line, _)| *line == i) {
                        state.buffer = None;
                    }
                }
            });
        });
    }
    ui.add_space(tk::SPACE_3);
    if ui_kit::button_icon(ui, ui_kit::icons::phosphor::PLUS, &lang.t("editor.add"), ButtonKind::Secondary).clicked() {
        op = Some(Op::Insert(count.saturating_sub(1)));
    }
    let Some(op) = op else { return };
    match op {
        Op::Set(i, ty, text, noprint) => editor::set(&mut open.doc, i, ty, &text, noprint),
        Op::Insert(i) => {
            // La nouvelle ligne reprend le type de celle du dessus si c'est une case.
            let ty = match editor::view(&open.doc, i).map(|v| v.ty) {
                Some(t @ (LineType::Task | LineType::Choice | LineType::Field)) => t,
                _ => LineType::Task,
            };
            let after = if open.doc.lines.is_empty() { None } else { Some(i) };
            state.focus = Some(editor::insert(&mut open.doc, after, ty, ""));
            state.buffer = None;
        }
        Op::Remove(i) => {
            editor::remove(&mut open.doc, i);
            state.buffer = None;
        }
        Op::Shift(i, up) => {
            editor::shift(&mut open.doc, i, up);
            state.buffer = None;
        }
    }
    open.touch(now);
}
