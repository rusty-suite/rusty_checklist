//! Panneau contextuel de droite de l'éditeur (charte 12) : son contenu suit le mode, et les
//! commandes n'existent que pour la ligne choisie (jamais répétées sur chaque ligne).
//!
//! - Remplir : progression (barre par état, filtres), ligne choisie (états, note) ;
//! - Éditer : propriétés de la ligne choisie, actions, palette d'insertion ;
//! - Texte : insertion au curseur et aide-mémoire du format.

use super::state_color;
use crate::app::App;
use crate::editor::{self, LineType};
use crate::model::{ItemKind, State};
use crate::stats;
use rusty_ui::explorer::inset;
use rusty_ui::icons::phosphor as ph;
use rusty_ui::page_editor as pe;
use rusty_ui::{self as ui_kit, tokens as tk, Text};

// ── Remplir ─────────────────────────────────────────────────────────────────

pub fn fill(app: &mut App, ui: &mut egui::Ui, now: f64) {
    let lang = app.lang.clone();
    let Some(d) = app.docs.get(app.active) else { return };
    let (counts, _) = stats::compute(&d.doc);
    pe::panel_title(ui, &lang.t("panel.progress"));
    inset(ui, |ui| {
        ui.horizontal(|ui| {
            let pct = (counts.progress() * 100.0).round() as u32;
            ui.label(Text::Title.rich(format!("{pct} %")).color(tk::TEXT_PRIMARY));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let done = counts.total - counts.get(State::Todo) - counts.get(State::Progress);
                ui.label(Text::Mono.rich(format!("{done} / {}", counts.total)).color(tk::TEXT_SECONDARY));
            });
        });
        if counts.total > 0 {
            let t = counts.total as f32;
            // Ordre de lecture : fait (vert), en cours (jaune), refusé (rouge).
            let order = [State::Done, State::Ok, State::Progress, State::Cancel, State::Nok];
            let segs: Vec<(f32, egui::Color32)> = order.iter().map(|s| (counts.get(*s) as f32 / t, state_color(*s))).collect();
            ui_kit::segmented_bar(ui, 10.0, &segs);
        }
        ui.add_space(tk::SPACE_1);
        // Filtres : « Tout », puis chaque état présent, avec son nombre.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(tk::SPACE_1 + 2.0, tk::SPACE_1 + 2.0);
            if ui_kit::filter_chip(ui, app.filter.is_none(), None, &lang.t("summary.all"), counts.total).clicked() {
                app.filter = None;
            }
            for s in State::ALL {
                let n = counts.get(s);
                if n == 0 && app.filter != Some(s) {
                    continue;
                }
                let color = if s == State::Todo { None } else { Some(state_color(s)) };
                if ui_kit::filter_chip(ui, app.filter == Some(s), color, &lang.t(s.key()), n).clicked() {
                    app.filter = if app.filter == Some(s) { None } else { Some(s) };
                }
            }
        });
    });
    ui.add_space(tk::SPACE_3);
    pe::panel_title(ui, &lang.t("panel.selected"));
    let i = app.active;
    let selected = app.docs[i].selected;
    let item = selected.and_then(|l| app.docs[i].doc.item(l).cloned().map(|it| (l, it)));
    let Some((line, it)) = item else {
        ui.label(Text::Caption.rich(lang.t("panel.select_hint")).color(tk::TEXT_MUTED));
        pe::keys_hint(ui, &lang.t("panel.fill_keys"));
        return;
    };
    let mut changed = false;
    // Verrou d'un mot de passe : écrit dans le fichier, donc seulement pour une liste de ce poste.
    let remote_free = app.docs[i].remote.as_ref().is_none_or(|r| r.can_edit_structure);
    inset(ui, |ui| {
        ui.add(egui::Label::new(super::inline(&it.label, Text::BodyStrong, tk::TEXT_PRIMARY)).wrap());
        let doc = &mut app.docs[i].doc;
        if it.kind != ItemKind::Field {
            let choices = super::screen::choices(it.kind);
            let current = it.kind.state(&it.note);
            let w = (ui.available_width() - tk::SPACE_2) / 2.0;
            for pair in choices.chunks(2) {
                ui.horizontal(|ui| {
                    for (kind, st) in pair {
                        if ui_kit::state_button(ui, *st == current, state_color(*st), &lang.t(st.key()), w).clicked() {
                            doc.edit_item(line, |x| x.kind = *kind);
                            changed = true;
                        }
                    }
                });
            }
        }
        ui.label(Text::Label.rich(lang.t(if it.kind == ItemKind::Field { "panel.value" } else { "panel.note" })).color(tk::TEXT_SECONDARY));
        let mut note = it.note.clone();
        let input = super::field_input::input_of(&it);
        let r = if input == crate::model::FieldInput::Text {
            ui.add(egui::TextEdit::multiline(&mut note).id(egui::Id::new("rcl_panel_note")).desired_rows(3).desired_width(f32::INFINITY).char_limit(2000).hint_text(lang.t("list.note_hint")))
        } else {
            // Date ou mot de passe : une ligne, boutons à droite (mot de passe masqué hors saisie).
            let can_lock = remote_free;
            ui.horizontal(|ui| {
                let w = ui.available_width() - super::field_input::width(input, tk::ICON_BUTTON, can_lock) - tk::SPACE_2;
                let id = egui::Id::new("rcl_panel_note");
                // Mot de passe : lisible, sauf caché avec l'œil (et pas en saisie).
                let masked = matches!(input, crate::model::FieldInput::Password { .. }) && super::field_input::is_hidden(ui.ctx(), line) && !ui.memory(|m| m.has_focus(id));
                let r = ui.add_enabled(!super::field_input::locked(&it), egui::TextEdit::singleline(&mut note).id(id).password(masked).desired_width(w).char_limit(200));
                let t = super::field_input::tools(ui, &lang, ("rcl_panel_tools", line), &it, line, tk::ICON_BUTTON, can_lock);
                if super::field_input::apply(doc, line, t) {
                    changed = true;
                }
                r
            })
            .inner
        };
        if r.changed() {
            // Une note reste sur une ligne (le format la garde en fin de ligne).
            let clean = note.replace(['\r', '\n'], " ");
            doc.edit_item(line, |x| x.note = clean);
            changed = true;
        }
    });
    if changed {
        app.docs[i].touch(now);
    }
    ui.add_space(tk::SPACE_4);
    pe::keys_hint(ui, &lang.t("panel.fill_keys"));
    // Tout remettre à vide (avec confirmation), seulement pour une liste de ce poste.
    if app.docs[i].remote.is_none() && ui_kit::button_icon(ui, ph::ARROW_COUNTER_CLOCKWISE, &lang.t("toolbar.reset"), ui_kit::ButtonKind::Quiet).clicked() {
        app.confirm = Some(crate::app::Confirm::Reset(i));
    }
}

// ── Éditer ──────────────────────────────────────────────────────────────────

/// Types proposés dans la palette d'insertion : (type, icône, clé du libellé).
const INSERT: [(LineType, &str, &str); 8] = [
    (LineType::Section, ph::LIST, "insert.section"),
    (LineType::Task, ph::CHECK_SQUARE, "insert.task"),
    (LineType::Choice, ph::RADIO_BUTTON, "insert.choice"),
    (LineType::Field, ph::TEXTBOX, "insert.field"),
    (LineType::Date, ph::CALENDAR_BLANK, "insert.date"),
    (LineType::Password, ph::PASSWORD, "insert.password"),
    (LineType::Text, ph::PARAGRAPH, "insert.text"),
    (LineType::Rule, ph::MINUS, "insert.rule"),
];

pub fn edit(app: &mut App, ui: &mut egui::Ui, now: f64) {
    let lang = app.lang.clone();
    let i = app.active;
    let selected = app.docs[i].selected.filter(|l| *l < app.docs[i].doc.lines.len());
    match selected {
        Some(line) => {
            pe::panel_title(ui, &lang.tf("panel.selected_n", &[("n", &(line + 1).to_string())]));
            let view = editor::view(&app.docs[i].doc, line);
            let mut op: Option<u8> = None;
            let mut set: Option<(LineType, bool)> = None;
            inset(ui, |ui| {
                let Some(v) = &view else { return };
                ui_kit::setting_row(ui, &lang.t("panel.type"), None, |ui| {
                    if v.ty == LineType::Raw {
                        ui.label(Text::Caption.rich(lang.t(LineType::Raw.key())).color(tk::TEXT_MUTED));
                    } else {
                        let labels: Vec<String> = LineType::CHOICES.iter().map(|t| lang.t(t.key())).collect();
                        let mut sel = LineType::CHOICES.iter().position(|t| *t == v.ty).unwrap_or(0);
                        if ui_kit::select(ui, ("rcl_line_type", line), &mut sel, &labels) {
                            set = Some((LineType::CHOICES[sel], v.noprint));
                        }
                    }
                });
                if v.ty.has_text() && v.ty != LineType::Raw {
                    ui_kit::row_separator(ui);
                    ui_kit::setting_row(ui, &lang.t("panel.print"), None, |ui| {
                        let mut on = !v.noprint;
                        let label = lang.t(if on { "panel.yes" } else { "panel.no" });
                        if ui_kit::slider2(ui, &mut on, &label).changed() {
                            set = Some((v.ty, !on));
                        }
                    });
                }
                ui_kit::row_separator(ui);
                let n = app.docs[i].doc.lines.len();
                op = pe::item_actions(
                    ui,
                    &[(ph::ARROW_UP, &lang.t("editor.up"), line > 0), (ph::ARROW_DOWN, &lang.t("editor.down"), line + 1 < n), (ph::COPY, &lang.t("editor.duplicate"), true)],
                    (ph::TRASH, &lang.t("panel.delete")),
                )
                .map(|k| k as u8);
            });
            let d = &mut app.docs[i];
            if let (Some((ty, noprint)), Some(v)) = (set, &view) {
                editor::set(&mut d.doc, line, ty, &v.text, noprint);
                d.touch(now);
            }
            match op {
                Some(0) | Some(1) => {
                    d.selected = Some(editor::shift(&mut d.doc, line, op == Some(0)));
                    d.touch(now);
                }
                Some(2) => {
                    d.selected = Some(editor::duplicate(&mut d.doc, line));
                    d.touch(now);
                }
                Some(_) => {
                    editor::remove(&mut d.doc, line);
                    d.selected = None;
                    app.edit_state.clear();
                    d.touch(now);
                }
                None => {}
            }
        }
        None => {
            pe::panel_title(ui, &lang.t("panel.selected"));
            ui.label(Text::Caption.rich(lang.t("panel.select_hint_edit")).color(tk::TEXT_MUTED));
        }
    }
    ui.add_space(tk::SPACE_3);
    pe::panel_title(ui, &lang.t(if selected.is_some() { "panel.insert_below" } else { "panel.insert_end" }));
    let labels: Vec<String> = INSERT.iter().map(|(_, _, k)| lang.t(k)).collect();
    let items: Vec<(&str, &str)> = INSERT.iter().zip(&labels).map(|((_, icon, _), l)| (*icon, l.as_str())).collect();
    if let Some(k) = pe::insert_palette(ui, &items) {
        app.insert_line(INSERT[k].0, selected);
    }
    ui.add_space(tk::SPACE_4);
    pe::keys_hint(ui, &lang.t("panel.edit_keys"));
}

// ── Texte ───────────────────────────────────────────────────────────────────

/// Aide-mémoire du format : (syntaxe, clé de l'explication).
const CHEATSHEET: [(&str, &str); 6] = [
    ("- [ ]", "cheat.task"),
    ("[En cours]", "cheat.progress"),
    ("[Validé]", "cheat.done"),
    ("[Annulé]", "cheat.cancel"),
    ("- ( )", "cheat.choice"),
    ("{note}", "cheat.note"),
];

pub fn text(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    pe::panel_title(ui, &lang.t("panel.insert_cursor"));
    let labels: Vec<String> = super::text_editor::SNIPPETS.iter().map(|s| lang.t(s.key)).collect();
    let items: Vec<(&str, &str)> = super::text_editor::SNIPPETS.iter().zip(&labels).map(|(s, l)| (s.icon, l.as_str())).collect();
    if let Some(k) = pe::insert_palette(ui, &items) {
        app.text_insert = Some(k);
    }
    ui.add_space(tk::SPACE_3);
    pe::panel_title(ui, &lang.t("panel.cheatsheet"));
    inset(ui, |ui| {
        egui::Grid::new("rcl_cheat").num_columns(2).spacing([tk::SPACE_3, tk::SPACE_1]).show(ui, |ui| {
            for (syntax, key) in CHEATSHEET {
                let color = match syntax {
                    "[En cours]" => tk::WARNING,
                    "[Validé]" => tk::SUCCESS,
                    "[Annulé]" => tk::DANGER,
                    "{note}" => tk::ACCENT_TEAL_TEXT,
                    _ => tk::TEXT_PRIMARY,
                };
                ui.label(Text::MonoSmall.rich(syntax).color(color));
                ui.label(Text::Caption.rich(lang.t(key)).color(tk::TEXT_SECONDARY));
                ui.end_row();
            }
        });
    });
    ui.add_space(tk::SPACE_4);
    pe::keys_hint(ui, &lang.t("panel.text_keys"));
}
