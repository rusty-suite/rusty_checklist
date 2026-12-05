//! Checklist ouverte : onglets, résumé (progression, compteurs, filtres), puis les lignes
//! du fichier. Un clic sur une case fait tourner son état ; clic droit pour en choisir un.
//! Les notes et les champs sont dans des vignettes à droite du texte.

use super::{inline, state_box, state_color};
use crate::app::{App, DocMode};
use crate::model::{ItemKind, LineKind, State};
use crate::stats;
use rusty_ui::{self as ui_kit, tokens as tk, Text};

pub fn show(app: &mut App, ctx: &egui::Context, now: f64) {
    if app.docs.is_empty() {
        ui_kit::content(ctx, true, |ui| super::home::empty(app, ui));
        return;
    }
    tabs(app, ctx);
    egui::CentralPanel::default().frame(egui::Frame::new().fill(tk::BG_WINDOW).inner_margin(ui_kit::theme::margin(tk::SPACE_4))).show(ctx, |ui| {
        summary(app, ui);
        ui.add_space(tk::SPACE_3);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if app.mode == DocMode::Text {
                centered(ui, tk::CONTENT_MAX + 240.0, |ui| super::text_editor::show(app, ui, now));
            } else if app.mode == DocMode::Edit {
                centered(ui, tk::CONTENT_MAX + 240.0, |ui| super::editor::show(app, ui, now));
            } else if app.settings.view == crate::layout::ViewMode::Screen {
                centered(ui, tk::CONTENT_MAX + 240.0, |ui| lines(app, ui, now));
            } else {
                super::page::show(app, ui, now);
            }
        });
    });
}

/// Colonne de largeur bornée, centrée dans la place disponible.
fn centered(ui: &mut egui::Ui, max: f32, add: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width().min(max);
    let side = ((ui.available_width() - w) / 2.0).max(0.0);
    ui.horizontal(|ui| {
        ui.add_space(side);
        ui.vertical(|ui| {
            ui.set_width(w);
            add(ui);
        });
    });
}

/// Onglets des checklists ouvertes, comme ceux d'un navigateur : un clic affiche la liste,
/// × (ou clic du milieu) la ferme, clic droit pour l'ouvrir dans une nouvelle fenêtre ;
/// + crée une checklist, en ouvre une ou part d'un modèle.
fn tabs(app: &mut App, ctx: &egui::Context) {
    let (mut show, mut close, mut detach) = (None, None, None);
    let mut add: Option<u8> = None;
    let lang = app.lang.clone();
    egui::TopBottomPanel::top("rcl_tabs").frame(egui::Frame::new().fill(tk::BG_PANEL).inner_margin(ui_kit::theme::margin_xy(tk::SPACE_3, tk::SPACE_2))).show(ctx, |ui| {
        egui::ScrollArea::horizontal().id_salt("rcl_tab_scroll").max_height(34.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, d) in app.docs.iter().enumerate() {
                    let active = i == app.active;
                    let fill = if active { tk::BG_RAISED } else { tk::BG_WINDOW };
                    let stroke = egui::Stroke::new(1.0, if active { tk::ACCENT_RUST } else { tk::BORDER });
                    egui::Frame::new().fill(fill).stroke(stroke).corner_radius(ui_kit::theme::radius(tk::RADIUS_LG)).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let name = d.name();
                            let short: String = if name.chars().count() > 28 { format!("{}…", name.chars().take(27).collect::<String>()) } else { name };
                            // Point : modifications pas encore enregistrées.
                            let label = if d.is_dirty() { format!("● {short}") } else { short };
                            let color = if active { tk::TEXT_PRIMARY } else { tk::TEXT_SECONDARY };
                            let r = ui.add(egui::Label::new(Text::Label.rich(label).color(color)).sense(egui::Sense::click())).on_hover_text(d.path.display().to_string());
                            if r.clicked() {
                                show = Some(i);
                            }
                            if r.middle_clicked() {
                                close = Some(i);
                            }
                            let local = d.remote.is_none();
                            r.context_menu(|ui| {
                                if local && ui.button(lang.t("window.detach")).clicked() {
                                    detach = Some(i);
                                    ui.close_menu();
                                }
                                if ui.button(lang.t("toolbar.close")).clicked() {
                                    close = Some(i);
                                    ui.close_menu();
                                }
                            });
                            if ui.add(egui::Button::new(ui_kit::icons::rich(ui_kit::icons::phosphor::X, 12.0)).frame(false)).on_hover_text(lang.t("toolbar.close")).clicked() {
                                close = Some(i);
                            }
                        });
                    });
                }
                let plus = ui_kit::icon_button(ui, ui_kit::icons::phosphor::PLUS, &lang.t("tabs.add"));
                let menu = ui.make_persistent_id("rcl_tab_add");
                if plus.clicked() {
                    ui.memory_mut(|m| m.toggle_popup(menu));
                }
                egui::popup::popup_below_widget(ui, menu, &plus, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                    ui.set_min_width(200.0);
                    if ui.button(lang.t("tabs.new_blank")).clicked() {
                        add = Some(0);
                    }
                    if ui.button(lang.t("toolbar.open")).clicked() {
                        add = Some(1);
                    }
                    if ui.button(lang.t("home.from_template")).clicked() {
                        add = Some(2);
                    }
                });
            });
        });
    });
    if let Some(i) = show {
        app.active = i;
    }
    if let Some(i) = close {
        app.close(i);
    }
    if let Some(i) = detach {
        app.detach(i);
    }
    match add {
        Some(0) => app.new_blank(),
        Some(1) => app.browse_open(),
        Some(2) => app.section = crate::app::Section::Templates,
        _ => {}
    }
}

/// Résumé : barre de progression par état, compteurs (cliquables comme filtres).
fn summary(app: &mut App, ui: &mut egui::Ui) {
    let Some(doc) = app.current() else { return };
    let (counts, _) = stats::compute(&doc.doc);
    let lang = app.lang.clone();
    ui_kit::card(ui, |ui| {
        // Barre segmentée : une couleur par état, dans l'ordre des états. Seulement pour
        // remplir : en édition, la place va à l'éditeur.
        let filling = app.mode == DocMode::Fill;
        let (rect, _) = if filling { ui.allocate_exact_size(egui::vec2(ui.available_width(), 10.0), egui::Sense::hover()) } else { (egui::Rect::NOTHING, ui.response()) };
        if filling {
            ui.painter().rect_filled(rect, 5.0, tk::BG_INPUT);
        }
        if filling && counts.total > 0 {
            let mut x = rect.left();
            for s in State::ALL {
                let n = counts.get(s);
                if n == 0 || s == State::Todo {
                    continue;
                }
                let w = rect.width() * n as f32 / counts.total as f32;
                ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(w, rect.height())), 2.0, state_color(s));
                x += w;
            }
        }
        if filling {
            ui.add_space(tk::SPACE_2);
        }
        ui.horizontal_wrapped(|ui| {
            // Brouillon pas encore sur le serveur : petite étiquette (le bouton « Enregistrer
            // sur le serveur » est dans la barre d'outils), pour laisser la place à l'éditeur.
            if app.current().is_some_and(|d| d.draft) && app.remote_ui.conn.is_some() {
                ui.label(Text::Label.rich(format!("{} {}", ui_kit::icons::phosphor::WARNING, lang.t("save_server.draft_title"))).color(tk::WARNING))
                    .on_hover_text(lang.t("save_server.draft_text"));
                ui.add_space(tk::SPACE_2);
            }
            // Remplir les cases, ou éditer le contenu (types et textes des lignes).
            // Liste d'un serveur : elle se remplit (sa structure se modifie sur le serveur).
            let remote = app.current().is_some_and(|d| d.remote.is_some());
            if remote {
                app.mode = DocMode::Fill;
                // Ce qui est ouvert : un modèle (les réponses créeront une checklist de travail)
                // ou une de ses checklists.
                let (template, mine) = app.current().and_then(|d| d.remote.as_ref()).map(|r| (r.is_template, r.mine)).unwrap_or((false, false));
                if template {
                    ui.label(egui::RichText::new(lang.t("web.badge_template")).strong().color(tk::ACCENT_TEAL_TEXT));
                    ui.label(egui::RichText::new(lang.t("remote.is_template")).color(tk::TEXT_SECONDARY));
                } else if mine {
                    ui.label(egui::RichText::new(lang.t("remote.is_mine")).strong().color(tk::ACCENT_RUST));
                }
                ui.label(egui::RichText::new(lang.t("remote.tab_note")).color(tk::ACCENT_TEAL_TEXT));
            } else {
                let modes: Vec<String> = DocMode::ALL.iter().map(|m| lang.t(m.key())).collect();
                let mut mi = DocMode::ALL.iter().position(|m| *m == app.mode).unwrap_or(0);
                if ui_kit::select(ui, "rcl_mode", &mut mi, &modes) {
                    app.mode = DocMode::ALL[mi];
                }
            }
            // Vue : écran, feuille continue, pages (aussi dans les paramètres).
            let views = crate::layout::ViewMode::ALL;
            let labels: Vec<String> = views.iter().map(|v| lang.t(v.key())).collect();
            let mut vi = views.iter().position(|v| *v == app.settings.view).unwrap_or(0);
            if ui_kit::select(ui, "rcl_view", &mut vi, &labels) {
                app.settings.view = views[vi];
                app.save_settings();
            }
            ui.add_space(tk::SPACE_3);
            let pct = (counts.progress() * 100.0).round() as u32;
            ui.label(Text::LabelStrong.rich(lang.tf("summary.progress", &[("pct", &pct.to_string()), ("total", &counts.total.to_string())])).color(tk::TEXT_PRIMARY));
            ui.add_space(tk::SPACE_3);
            // Filtres : « Tout », puis chaque état présent, avec son nombre.
            if ui.selectable_label(app.filter.is_none(), Text::Label.rich(lang.t("summary.all"))).clicked() {
                app.filter = None;
            }
            for s in State::ALL {
                let n = counts.get(s);
                if n == 0 && app.filter != Some(s) {
                    continue;
                }
                let text = egui::RichText::new(format!("● {} {n}", lang.t(s.key()))).color(state_color(s));
                if ui.selectable_label(app.filter == Some(s), text).clicked() {
                    app.filter = if app.filter == Some(s) { None } else { Some(s) };
                }
            }
        });
    });
}

/// Lignes du fichier, dans l'ordre.
fn lines(app: &mut App, ui: &mut egui::Ui, now: f64) {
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
                        ItemKind::Field => {
                            ui.label(inline(&it.label, Text::BodyStrong, tk::TEXT_PRIMARY));
                            let mut note = it.note.clone();
                            if note_field(ui, &mut note, ui.available_width().max(160.0), &lang.t("list.field_hint")) {
                                open.doc.edit_item(i, |x| x.note = note);
                                edited = true;
                            }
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
            LineKind::Text if filter.is_none() => {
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
fn choices(kind: ItemKind) -> Vec<(ItemKind, State)> {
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
