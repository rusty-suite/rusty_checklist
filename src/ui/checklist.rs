//! Section « Checklist » : l'éditeur de pages de la charte (12), comme Rusty PDF.
//!
//! ```text
//! onglets (doc_tabs) ............................................................ +
//! bandeau du document (modèle en édition, liste du serveur, brouillon)
//! outils : ↶ ↷ │ Mode │ Vue (ou Aperçu) │ zoom │ format │ chercher
//! ├ Plan / Pages ┬ feuilles ┬ panneau contextuel (Remplir / Éditer / Texte) ┤
//! ```
//!
//! Ce module assemble ; le rendu des feuilles est dans `page`, les panneaux de droite dans
//! `panels`, le mode Texte dans `text_editor`, les opérations sur les lignes dans `editor`.

use super::page::{self, PageMode, PageOpts};
use crate::app::{App, DocMode, Section};
use crate::editor::{self, LineType};
use crate::layout::{Paper, ViewMode};
use crate::nature::Nature;
use rusty_ui::icons::phosphor as ph;
use rusty_ui::page_editor as pe;
use rusty_ui::panes::{self, Side, Width};
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text, Tone};

pub fn show(app: &mut App, ctx: &egui::Context, now: f64) {
    if app.docs.is_empty() {
        // Sans liste ouverte, l'assistant peut rédiger une nouvelle liste.
        if app.assistant.is_open(0) {
            egui::SidePanel::right("rcl_chat_empty").exact_width(super::assistant::WIDTH).frame(egui::Frame::new().fill(tk::BG_PANEL).inner_margin(ui_kit::theme::margin(tk::SPACE_3))).show(ctx, |ui| super::assistant::panel(app, ui));
        }
        ui_kit::content(ctx, true, |ui| empty(app, ui));
        return;
    }
    app.active = app.active.min(app.docs.len() - 1);
    // Onglet affiché changé (fermeture de celui qui l'était…) : son propre état de vue.
    app.restore_view();
    super::field_input::set_current_doc(ctx, app.docs[app.active].id);
    // Origine des images de la liste affichée, avant toute vue (écran, panneau, feuille) :
    // sans elle, ajouter une image était impossible et les vignettes restaient vides.
    crate::image_store::set_base(ctx, app.image_base(app.active));
    enforce_mode(app);
    panes::workspace(ctx, |ui| {
        panes::top_strip(ui, "rcl_tabs", tk::TABS_ROW, tk::BG_PANEL, |ui| tabs(app, ui));
        // Un onglet vient d'être fermé dans la bande des onglets (le dernier, ou celui de
        // droite) : la suite de l'image ne doit jamais viser un onglet qui n'existe plus
        // (plantage « index out of bounds » des versions 0.19 à 0.21). Sans onglet, la page
        // « Aucune checklist ouverte » s'affiche à l'image suivante.
        if app.docs.is_empty() {
            ui.ctx().request_repaint();
            return;
        }
        app.active = app.active.min(app.docs.len() - 1);
        doc_banner(app, ui);
        panes::top_strip(ui, "rcl_tools", tk::TOOLS_ROW, tk::BG_WINDOW, |ui| tools(app, ui));
        // Conversation avec l'assistant : colonne tout à droite, dans tous les modes ; ouverte
        // pour cet onglet seulement (chaque onglet est indépendant).
        if app.assistant.is_open(app.docs[app.active].id) {
            panes::side_column(ui, "rcl_chat", Side::Right, Width::Resizable { default: super::assistant::WIDTH, min: 280.0, max: 560.0 }, tk::BG_PANEL, |ui| super::assistant::panel(app, ui));
        }
        if app.mode == DocMode::Text {
            panes::side_column(ui, "rcl_text_panel", Side::Right, Width::Fixed(tk::PROPS_WIDTH), tk::BG_PANEL, |ui| super::panels::text(app, ui));
            panes::center_area(ui, tk::BG_WINDOW, 0.0, |ui| super::text_editor::show(app, ui, now));
        } else {
            panes::side_column(ui, "rcl_outline", Side::Left, Width::Resizable { default: tk::OUTLINE_WIDTH, min: 160.0, max: 280.0 }, tk::BG_WINDOW, |ui| outline(app, ui));
            panes::side_column(ui, "rcl_props", Side::Right, Width::Fixed(tk::PROPS_WIDTH), tk::BG_PANEL, |ui| match app.mode {
                DocMode::Edit => super::panels::edit(app, ui, now),
                _ => super::panels::fill(app, ui, now),
            });
            panes::center_area(ui, tk::BG_PANEL, 0.0, |ui| pages(app, ui, now));
        }
    });
    if app.section == Section::Checklist && !ctx.wants_keyboard_input() {
        keyboard(app, ctx, now);
    }
    if let Some(d) = app.docs.get_mut(app.active) {
        d.observe(now);
    }
}

/// Aucune checklist ouverte : aller aux fichiers ou en créer une.
fn empty(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    ui.label(Text::Title.rich(lang.t("checklist.empty_title")).color(tk::TEXT_PRIMARY));
    ui.label(Text::Body.rich(lang.t("checklist.empty_text")).color(tk::TEXT_SECONDARY));
    ui.horizontal(|ui| {
        if ui_kit::button_icon(ui, ph::PLUS, &lang.t("files.new_list"), ButtonKind::Primary).clicked() {
            app.new_blank();
        }
        if ui_kit::button_icon(ui, ph::FOLDER_OPEN, &lang.t("checklist.go_files"), ButtonKind::Secondary).clicked() {
            app.section = Section::Files;
        }
        if !app.assistant.is_open(0) && ui_kit::button_icon(ui, ph::SPARKLE, &lang.t("assistant.create_with"), ButtonKind::Secondary).clicked() {
            app.assistant.toggle(0);
        }
    });
}

/// Modes permis pour l'onglet actif : une liste du serveur se remplit seulement ; un modèle
/// que le compte peut modifier passe de Remplir (sa copie se crée) à Éditer / Texte (le
/// modèle lui-même) ; ouvert par « Éditer », il s'édite seulement.
pub fn allowed_modes(app: &App) -> [bool; 3] {
    match app.current().and_then(|d| d.remote.as_ref()) {
        Some(r) if r.is_template && r.template_editable() => [true, true, true],
        Some(r) if r.editing_template => [false, true, true],
        // Sa propre liste : Remplir, Éditer (structure) et Texte, comme une liste de ce poste.
        Some(r) if r.can_edit_structure => [true, true, true],
        Some(_) => [true, false, false],
        None => [true, true, true],
    }
}

fn enforce_mode(app: &mut App) {
    let allowed = allowed_modes(app);
    let i = DocMode::ALL.iter().position(|m| *m == app.mode).unwrap_or(0);
    if !allowed[i] {
        app.mode = DocMode::ALL[allowed.iter().position(|a| *a).unwrap_or(0)];
    }
}

// ── Onglets ─────────────────────────────────────────────────────────────────

fn tabs(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    let list: Vec<pe::DocTab> = app
        .docs
        .iter()
        .map(|d| {
            let n = d.nature();
            // Survol : liste du serveur → seulement le nom choisi (jamais l'identifiant caché
            // du fichier) ; fichier de ce poste → son chemin.
            let hover = if d.remote.is_some() { d.name() } else { d.path.display().to_string() };
            pe::DocTab { icon: n.icon(), icon_color: n.color(), title: d.name(), dirty: d.is_dirty(), hover }
        })
        .collect();
    let mut detach = None;
    let mut close = None;
    let mut duplicate = None;
    let mut open_web = None;
    let texts = pe::TabTexts { close: &lang.t("toolbar.close"), add: &lang.t("tabs.add") };
    let ev = pe::doc_tabs(ui, &list, app.active, &texts, |ui, i| {
        // Même liste pour un autre client : nouvelle liste au nom à choisir.
        if ui.button(lang.t("dup.menu_tab")).clicked() {
            duplicate = Some(i);
            ui.close_menu();
        }
        // Liste d'un serveur : sa page web, déjà connecté.
        if let Some(path) = app.docs.get(i).and_then(|d| d.remote.as_ref()).map(|r| r.path.clone()) {
            if ui.button(lang.t("tabs.open_web")).clicked() {
                // Même forme d'adresse que le site : chaque segment encodé, « / » et « ~ » gardés.
                let href = path.split('/').map(|s| if s == "~" { "~".to_string() } else { crate::remote::enc(s) }).collect::<Vec<_>>().join("/");
                open_web = Some(format!("/l/{href}"));
                ui.close_menu();
            }
        }
        if app.docs.get(i).is_some_and(|d| d.remote.is_none() && !d.draft) && ui.button(lang.t("window.detach")).clicked() {
            detach = Some(i);
            ui.close_menu();
        }
        if ui.button(lang.t("toolbar.close")).clicked() {
            close = Some(i);
            ui.close_menu();
        }
    });
    if let Some(i) = ev.select {
        app.switch_to(i);
    }
    if let Some(i) = ev.close.or(close) {
        app.close(i);
    }
    if let Some(i) = detach {
        app.detach(i);
    }
    if let Some(i) = duplicate {
        super::duplicate::start_tab(app, i);
    }
    if let Some(page) = open_web {
        app.open_web(&page);
    }
    // + : nouvelle liste, ouvrir, ou partir d'un modèle (section Fichiers, modèles d'exemple).
    if let Some(plus) = ev.add {
        let menu = ui.make_persistent_id("rcl_tab_add");
        if plus.clicked() {
            ui.memory_mut(|m| m.toggle_popup(menu));
        }
        egui::popup::popup_below_widget(ui, menu, &plus, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            ui.set_min_width(200.0);
            if ui.button(lang.t("files.new_list")).clicked() {
                app.new_blank();
            }
            if ui.button(lang.t("toolbar.open")).clicked() {
                app.section = Section::Files;
            }
            if ui.button(lang.t("home.from_template")).clicked() {
                app.files.show_examples(app.remote_ui.conn.is_some());
                app.section = Section::Files;
            }
        });
    }
}

// ── Bandeau du document ─────────────────────────────────────────────────────

/// Bandeau sous les onglets : modèle d'origine en édition (avec « Utiliser plutôt »), liste
/// du serveur (« chaque case part au serveur »), brouillon pas encore enregistré.
fn doc_banner(app: &mut App, ui: &mut egui::Ui) {
    let Some(d) = app.current() else { return };
    let lang = app.lang.clone();
    let editing = app.mode != DocMode::Fill;
    let remote = d.remote.as_ref();
    let (tone, title, text, action): (Tone, String, String, Option<(&str, u8)>) = if d.draft {
        (Tone::Warning, lang.t("banner.draft_title"), lang.t("banner.draft_text"), Some(("banner.save_now", 0)))
    } else if remote.is_some_and(|r| r.editing_template) || (remote.is_none() && editing && d.nature() == Nature::Template) {
        (Tone::Warning, lang.t("banner.template_title"), lang.t("banner.template_text"), Some(("banner.use_instead", 1)))
    } else if remote.is_some_and(|r| r.is_template) {
        (Tone::Info, lang.t("banner.remote_template_title"), lang.t("remote.is_template"), Some(("files.use_template", 1)))
    } else if remote.is_some() {
        (Tone::Info, lang.t("banner.remote_title"), lang.t("remote.tab_note"), None)
    } else {
        return;
    };
    let mut clicked = None;
    panes::top_band(ui, "rcl_doc_banner", tk::BG_WINDOW, |ui| {
        ui.horizontal(|ui| {
            if let Some((label, code)) = action {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui_kit::button(ui, &lang.t(label), ButtonKind::Secondary).clicked() {
                        clicked = Some(code);
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui_kit::banner(ui, tone, &title, Some(&text)));
                });
            } else {
                ui_kit::banner(ui, tone, &title, Some(&text));
            }
        });
    });
    match clicked {
        Some(0) => app.user_save(ui.ctx(), app.active),
        Some(1) => app.use_open_template(),
        _ => {}
    }
}

// ── Rangée d'outils ─────────────────────────────────────────────────────────

/// Formats de papier proposés : chaque format en portrait puis en paysage.
fn paper_choices() -> Vec<(Paper, bool)> {
    Paper::ALL.iter().flat_map(|p| [(*p, false), (*p, true)]).collect()
}

fn tools(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    let now = ui.input(|i| i.time);
    let (can_undo, can_redo) = app.current().map(|d| (d.history.can_undo(), d.history.can_redo())).unwrap_or((false, false));
    ui.add_enabled_ui(can_undo, |ui| {
        if ui_kit::shortcut_hint(ui_kit::icon_button(ui, ph::ARROW_COUNTER_CLOCKWISE, &lang.t("tools.undo")), crate::keys::UNDO).clicked() {
            app.step_history(false, now);
        }
    });
    ui.add_enabled_ui(can_redo, |ui| {
        if ui_kit::shortcut_hint(ui_kit::icon_button(ui, ph::ARROW_CLOCKWISE, &lang.t("tools.redo")), crate::keys::REDO).clicked() {
            app.step_history(true, now);
        }
    });
    panes::group_separator(ui);
    // Mode : Remplir · Éditer · Texte (une liste du serveur se remplit seulement).
    let allowed = allowed_modes(app);
    let mut mi = DocMode::ALL.iter().position(|m| *m == app.mode).unwrap_or(0) as u8;
    let several = allowed.iter().filter(|a| **a).count() > 1;
    // Modèle du serveur sans le droit de le modifier : dire pourquoi Éditer reste fermé.
    let no_right = app.current().and_then(|d| d.remote.as_ref()).is_some_and(|r| r.is_template && !r.can_edit_template);
    let resp = ui.add_enabled_ui(several, |ui| {
        let label = lang.t(DocMode::ALL[mi as usize].key());
        if pe::labeled_slider3(ui, &lang.t("tools.mode"), &mut mi, &label, 64.0) && allowed[mi as usize] {
            app.request_mode(DocMode::ALL[mi as usize]);
        }
    });
    if no_right {
        resp.response.on_hover_text(lang.t("files.edit_right_missing"));
    }
    panes::group_separator(ui);
    if app.mode == DocMode::Text {
        let mut on = !app.settings.hide_text_preview;
        let label = lang.t(if on { "tools.preview_side" } else { "tools.preview_hidden" });
        if pe::labeled_slider2(ui, &lang.t("tools.preview"), &mut on, &label, 64.0) {
            app.settings.hide_text_preview = !on;
            app.save_settings();
        }
    } else {
        let mut vi = ViewMode::ALL.iter().position(|v| *v == app.settings.view).unwrap_or(2) as u8;
        let label = lang.t(ViewMode::ALL[vi as usize].key());
        if pe::labeled_slider3(ui, &lang.t("tools.view"), &mut vi, &label, 72.0) {
            app.settings.view = ViewMode::ALL[vi as usize];
            app.save_settings();
        }
    }
    panes::group_separator(ui);
    let zt = pe::ZoomTexts { zoom_in: &lang.t("tools.zoom_in"), zoom_out: &lang.t("tools.zoom_out"), fit_width: &lang.t("tools.fit_width") };
    pe::zoom_controls(ui, &mut app.zoom, app.fit_scale, page::ACTUAL, &zt);
    panes::group_separator(ui);
    let choices = paper_choices();
    let labels: Vec<String> = choices.iter().map(|(p, land)| lang.tf(if *land { "tools.paper_landscape" } else { "tools.paper_portrait" }, &[("paper", p.label())])).collect();
    let mut pi = choices.iter().position(|(p, l)| *p == app.settings.page.paper && *l == app.settings.page.landscape).unwrap_or(0);
    if ui_kit::select(ui, "rcl_paper", &mut pi, &labels) {
        app.settings.page.paper = choices[pi].0;
        app.settings.page.landscape = choices[pi].1;
        app.save_settings();
    }
    // Assistant de rédaction (modèle local) : conversation dans une colonne à droite.
    let key = app.current().map(|d| d.id).unwrap_or(0);
    if pe::toggle_icon(ui, app.assistant.is_open(key), ph::SPARKLE, &lang.t("assistant.open")).clicked() {
        app.assistant.toggle(key);
    }
    // Images jointes (mode Éditer) : choix dans l'explorateur ; dépôt sur la fenêtre aussi.
    if app.mode == DocMode::Edit && app.current().is_some() && pe::toggle_icon(ui, false, ph::IMAGE, &lang.t("images.add")).clicked() {
        app.pick_images();
    }
    // Réglage du document (écrit en tête du fichier) : sections entières sur une page.
    // Changer le fichier : seulement pour une liste de ce poste (une liste d'un serveur ne
    // reçoit que des cases et des valeurs).
    if app.current().is_some_and(|d| d.remote.is_none()) {
        let i = app.active;
        let on = app.docs[i].doc.keeps_sections();
        if pe::toggle_icon(ui, on, ph::ROWS, &lang.t("tools.keep_sections")).clicked() {
            crate::editor::set_keep_sections(&mut app.docs[i].doc, !on);
            let now = ui.input(|inp| inp.time);
            app.docs[i].touch(now);
        }
    }
    // Recherche à droite : surligne les lignes trouvées, Entrée va à la suivante.
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let id = egui::Id::new("rcl_search");
        let field = ui.add(egui::TextEdit::singleline(&mut app.search).id(id).desired_width(190.0).hint_text(lang.t("tools.search_hint")).char_limit(200));
        if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) {
            field.request_focus();
        }
        if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            app.next_search_hit();
        }
    });
}

// ── Colonne Plan / Pages ────────────────────────────────────────────────────

fn outline(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    pe::side_tabs(ui, &mut app.outline_tab, &[(ph::LIST, &lang.t("outline.plan")), (ph::SQUARES_FOUR, &lang.t("outline.pages"))]);
    ui.add_space(tk::SPACE_2);
    let Some(d) = app.current() else { return };
    let doc = d.doc.clone();
    if app.outline_tab == 1 {
        thumbnails(app, ui, &doc);
        return;
    }
    let editing = app.mode == DocMode::Edit;
    let items = editor::outline(&doc);
    let active_line = app.visible_line;
    let current = items.iter().rev().find(|o| active_line.is_some_and(|l| l >= o.line)).map(|o| o.line);
    let mut go = None;
    let mut dragged = None;
    let mut rects: Vec<(usize, egui::Rect)> = Vec::new();
    for o in &items {
        let title = if o.title.is_empty() { lang.t("outline.header") } else { o.title.clone() };
        let counter = if editing {
            o.lines.to_string()
        } else if o.total > 0 {
            format!("{}/{}", o.done + o.refused, o.total)
        } else {
            lang.tf("outline.fields", &[("n", &o.fields.to_string())])
        };
        let segs = if !editing && o.total > 0 {
            let t = o.total as f32;
            vec![(o.done as f32 / t, tk::SUCCESS), (o.progress as f32 / t, tk::WARNING), (o.refused as f32 / t, tk::DANGER)]
        } else {
            Vec::new()
        };
        let r = pe::outline_entry(ui, &pe::OutlineEntry { label: &title, counter: &counter, segments: &segs, active: current == Some(o.line), handle: editing && !o.title.is_empty() });
        if r.clicked() {
            go = Some(o.line);
        }
        rects.push((o.line, r.rect));
        // Mode Éditer : glisser une section (titre et lignes) pour la placer ailleurs.
        if editing && r.drag_stopped() {
            dragged = ui.ctx().pointer_interact_pos().map(|p| (o.line, p.y));
        }
    }
    if editing && ui_kit::button_icon(ui, ph::PLUS, &lang.t("outline.add_section"), ButtonKind::Link).clicked() {
        app.insert_line(LineType::Section, None);
    }
    ui.add_space(tk::SPACE_4);
    pe::keys_hint(ui, &lang.t(if editing { "outline.hint_edit" } else { "outline.hint" }));
    if let Some(line) = go {
        app.scroll_to_line = Some(line);
        if let Some(d) = app.docs.get_mut(app.active) {
            d.selected = Some(line);
        }
    }
    // Section lâchée : placée avant la première entrée dont le milieu est sous le pointeur
    // (après la dernière sinon).
    if let Some((from, y)) = dragged {
        let now = ui.input(|i| i.time);
        if let Some(d) = app.docs.get_mut(app.active) {
            let before = rects.iter().find(|(_, r)| r.center().y > y).map(|(l, _)| *l).unwrap_or(d.doc.lines.len());
            let at = editor::move_section(&mut d.doc, from, before);
            d.selected = Some(at);
            d.touch(now);
        }
    }
}

/// Miniatures des pages : clic pour y aller, page courante entourée d'orange.
fn thumbnails(app: &mut App, ui: &mut egui::Ui, doc: &crate::model::Document) {
    let setup = app.settings.page;
    let (pw, ph_) = setup.page_pt();
    let w = ui.available_width().min(150.0);
    let h = w * ph_ / pw;
    let lang = app.lang.clone();
    let mut total = 1;
    let mut page = 0;
    while page < total {
        let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h + 22.0), egui::Sense::click());
        let sheet = egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + h / 2.0 + 2.0), egui::vec2(w, h));
        total = page::thumbnail(ui, doc, &setup, page, sheet, &lang).max(1);
        if page == app.current_page {
            ui.painter().rect_stroke(sheet.expand(2.0), 3.0, egui::Stroke::new(2.0, tk::ACCENT_RUST), egui::StrokeKind::Outside);
        }
        ui.painter().text(egui::pos2(rect.center().x, rect.bottom() - 8.0), egui::Align2::CENTER_CENTER, (page + 1).to_string(), Text::MonoSmall.font(), tk::TEXT_MUTED);
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            app.scroll_to_page = Some(page);
        }
        page += 1;
    }
}

// ── Feuilles ────────────────────────────────────────────────────────────────

fn pages(app: &mut App, ui: &mut egui::Ui, now: f64) {
    app.fit_scale = page::fit_scale(ui.available_width(), &app.settings.page);
    let full = ui.max_rect();
    app.zoom = app.zoom.from_input(ui, full, app.fit_scale);
    if app.mode == DocMode::Fill && app.settings.view == ViewMode::Screen {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().fill(tk::BG_WINDOW).inner_margin(ui_kit::theme::margin(tk::SPACE_4)).show(ui, |ui| super::screen::show(app, ui, now));
        });
        return;
    }
    let lang = app.lang.clone();
    let opts = PageOpts {
        mode: if app.mode == DocMode::Edit { PageMode::Edit } else { PageMode::Fill },
        view: app.settings.view,
        setup: app.settings.page,
        scale: app.zoom.scale(app.fit_scale),
        search: &app.search,
        cursor_line: None,
        scroll_to_line: app.scroll_to_line.take(),
        scroll_to_page: app.scroll_to_page.take(),
        id: egui::Id::new(("rcl_pages", app.docs[app.active].id)),
        can_lock: app.docs[app.active].remote.as_ref().is_none_or(|r| r.can_edit_structure),
    };
    let i = app.active;
    let selected = app.docs[i].selected;
    crate::image_store::set_base(ui.ctx(), app.image_base(i));
    let out = page::view(ui, &mut app.docs[i].doc, selected, &opts, &lang, &mut app.edit_state);
    app.current_page = out.current_page;
    app.page_count = out.pages;
    app.visible_line = out.top_line;
    let d = &mut app.docs[i];
    if out.deselect && out.select.is_none() && d.selected.is_some() {
        d.selected = None;
        app.edit_state.clear();
    }
    if let Some(l) = out.select {
        if d.selected != Some(l) {
            app.edit_state.clear();
        }
        d.selected = Some(l);
    }
    if out.edited {
        d.touch(now);
    }
    if let Some(after) = out.insert_after {
        app.insert_line_like(after);
    }
    if let Some((from, before)) = out.moved {
        let d = &mut app.docs[i];
        let at = editor::move_to(&mut d.doc, from, before);
        d.selected = Some(at);
        d.touch(now);
    }
}

// ── Clavier ─────────────────────────────────────────────────────────────────

/// Raccourcis de la feuille (aucun champ de texte n'a le focus) : Remplir — `Espace` état
/// suivant, `1`…`4` choisir l'état, `↑` `↓` ligne ; Éditer — `Ctrl+↑` `Ctrl+↓` déplacer,
/// `Entrée` nouvelle ligne du même type, `Suppr` retire la ligne.
fn keyboard(app: &mut App, ctx: &egui::Context, now: f64) {
    use egui::Key;
    let Some(d) = app.docs.get_mut(app.active) else { return };
    let (up, down, space, enter, del, cmd) = ctx.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Space), i.key_pressed(Key::Enter), i.key_pressed(Key::Delete), i.modifiers.command));
    let digit = ctx.input(|i| [Key::Num1, Key::Num2, Key::Num3, Key::Num4].iter().position(|k| i.key_pressed(*k) && !i.modifiers.any()));
    let lines: Vec<usize> = (0..d.doc.lines.len()).filter(|&i| !matches!(d.doc.lines[i].kind, crate::model::LineKind::Blank)).collect();
    let pos = d.selected.and_then(|s| lines.iter().position(|l| *l == s));
    match app.mode {
        DocMode::Fill => {
            let items: Vec<usize> = d.doc.item_indices().collect();
            let ipos = d.selected.and_then(|s| items.iter().position(|l| *l == s));
            if (up || down) && !items.is_empty() {
                let next = match ipos {
                    Some(p) if up => p.saturating_sub(1),
                    Some(p) => (p + 1).min(items.len() - 1),
                    None => 0,
                };
                d.selected = Some(items[next]);
                app.scroll_to_line = d.selected;
            }
            if let Some(line) = d.selected.filter(|_| ipos.is_some()) {
                if space {
                    d.doc.edit_item(line, |x| x.kind = x.kind.cycled());
                    d.touch(now);
                }
                if let Some(k) = digit {
                    if let Some(kind) = d.doc.item(line).and_then(|it| super::screen::choices(it.kind).get(k).map(|c| c.0)) {
                        d.doc.edit_item(line, |x| x.kind = kind);
                        d.touch(now);
                    }
                }
            }
            if ctx.input(|i| i.key_pressed(Key::N) && !i.modifiers.any()) && d.selected.is_some() {
                ctx.memory_mut(|m| m.request_focus(egui::Id::new("rcl_panel_note")));
            }
        }
        DocMode::Edit => {
            if let Some(sel) = d.selected {
                if cmd && (up || down) {
                    let at = editor::shift(&mut d.doc, sel, up);
                    d.selected = Some(at);
                    d.touch(now);
                } else if up || down {
                    if let Some(p) = pos {
                        let next = if up { p.saturating_sub(1) } else { (p + 1).min(lines.len().saturating_sub(1)) };
                        d.selected = lines.get(next).copied();
                    }
                } else if enter {
                    app.insert_line_like(sel);
                } else if del && ctx.input(|i| i.modifiers.is_none()) {
                    editor::remove(&mut d.doc, sel);
                    d.selected = Some(sel.min(d.doc.lines.len().saturating_sub(1)));
                    d.touch(now);
                }
            } else if (up || down) && !lines.is_empty() {
                d.selected = Some(lines[0]);
            }
        }
        DocMode::Text => {}
    }
}
