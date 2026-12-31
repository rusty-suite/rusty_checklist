//! Section « IA » : modèle local (état, téléchargement, suppression), modèle du serveur,
//! profils d'écriture (résumé) et éditeur de profils (`AiView::Profiles`) — d'après la
//! maquette validée (`ui/rusty_checklist.rmock`, pages « AI » et « AI › Writing profiles »).
//!
//! Éditeur : profils de ce poste et de mon compte serveur (privés), nom unique (renommer),
//! copier / déplacer d'un emplacement à l'autre, dupliquer, supprimer, profil par défaut ;
//! zone de texte où les variables `@…` sont colorées, avec autocomplétion après `@` et
//! description au survol (voir `crate::tag_vars`). Enregistrement automatique.

use crate::app::App;
use crate::profiles::{LocalProfiles, Place, ProfileRef};
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text};

/// Vue de la section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AiView {
    #[default]
    Overview,
    Profiles,
}

/// État de la section (gardé par l'application).
#[derive(Default)]
pub struct AiState {
    pub view: AiView,
    pub download: super::model_download::Download,
    /// Téléchargement du modèle de description d'images.
    pub vision: super::model_download::Download,
    /// Cartes graphiques vues par llama.cpp (lues une fois, en tâche de fond).
    devices: Option<Vec<crate::engine::Device>>,
    devices_rx: Option<std::sync::mpsc::Receiver<Vec<crate::engine::Device>>>,
    /// Profil ouvert dans l'éditeur, son texte et son nom en cours de saisie.
    pub open: Option<ProfileRef>,
    text: String,
    name: String,
    /// Texte modifié depuis l'enregistrement (instant de la modification).
    dirty_since: Option<f64>,
    /// Noms des profils de mon compte serveur (relus en entrant dans l'éditeur).
    pub server_names: Vec<String>,
    server_loaded: bool,
    /// Autocomplétion : choix en surbrillance.
    pick: usize,
    pub show_vars: bool,
    vars_filter: String,
    message: Option<(bool, String)>,
    confirm_delete: bool,
    /// Assistant du serveur connecté (relu en ouvrant la section) : serveur visé, réponse.
    server_status: Option<(String, Result<crate::protocol::AssistantStatus, String>)>,
    status_rx: Option<std::sync::mpsc::Receiver<(String, Result<crate::protocol::AssistantStatus, String>)>>,
}

/// Délai avant l'enregistrement automatique d'un profil (secondes).
const SAVE_DELAY: f64 = 1.0;

impl AiState {
    /// Relit la liste des profils du compte serveur (si connecté).
    pub fn refresh_server(&mut self, conn: Option<&crate::remote::Connection>) {
        self.server_names = conn.and_then(|c| c.profiles().ok()).unwrap_or_default();
        self.server_loaded = true;
    }
}

/// Tous les profils connus : (emplacement, nom).
pub fn all_profiles(app: &App) -> Vec<ProfileRef> {
    let mut out: Vec<ProfileRef> = LocalProfiles::new(&app.work_dir).names().into_iter().map(|name| ProfileRef { place: Place::Local, name }).collect();
    out.extend(app.ai.server_names.iter().map(|n| ProfileRef { place: Place::Server, name: n.clone() }));
    out
}

/// Texte d'un profil (local, ou de mon compte serveur).
pub fn profile_text(app: &App, r: &ProfileRef) -> Option<String> {
    match r.place {
        Place::Local => LocalProfiles::new(&app.work_dir).read(&r.name),
        Place::Server => app.remote_ui.conn.as_ref()?.profile(&r.name).ok(),
    }
}

fn save_profile(app: &App, r: &ProfileRef, text: &str) -> Result<(), String> {
    match r.place {
        Place::Local => LocalProfiles::new(&app.work_dir).write(&r.name, text),
        Place::Server => app.remote_ui.conn.as_ref().ok_or("conn")?.save_profile(&r.name, text).map_err(|e| format!("{e:?}")),
    }
}

fn delete_profile(app: &App, r: &ProfileRef) -> Result<(), String> {
    match r.place {
        Place::Local => LocalProfiles::new(&app.work_dir).delete(&r.name),
        Place::Server => app.remote_ui.conn.as_ref().ok_or("conn")?.delete_profile(&r.name).map_err(|e| format!("{e:?}")),
    }
}

fn names_in(app: &App, place: Place) -> Vec<String> {
    match place {
        Place::Local => LocalProfiles::new(&app.work_dir).names(),
        Place::Server => app.ai.server_names.clone(),
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui, now: f64) {
    if app.ai.download.poll() {
        ui.ctx().request_repaint();
    }
    match app.ai.view {
        AiView::Overview => overview(app, ui),
        AiView::Profiles => profiles(app, ui, now),
    }
    vars_dialog(app, ui.ctx());
}

// ─── Vue d'ensemble ─────────────────────────────────────────────────────────

fn overview(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    let installed = crate::llm_model::installed(&app.work_dir);
    let mb = format!("{:.0}", crate::llm_model::total_size() as f64 / 1_048_576.0);
    ui.columns(2, |cols| {
        ui_kit::card(&mut cols[0], |ui| {
            ui.label(Text::Heading.rich(lang.t("ai.model_local")).color(tk::TEXT_PRIMARY));
            ui.label(Text::Body.rich("Qwen2.5 1.5B Instruct · Apache 2.0").color(tk::TEXT_SECONDARY));
            if installed {
                ui_kit::banner(ui, ui_kit::Tone::Success, &lang.tf("ai.model_installed", &[("mb", &mb)]), None);
            } else {
                ui_kit::banner(ui, ui_kit::Tone::Info, &lang.t("ai.model_missing"), None);
            }
            ui.label(Text::Caption.rich(lang.t("ai.model_privacy")).color(tk::TEXT_MUTED));
            if let Some(e) = &app.ai.download.error {
                ui.label(Text::Caption.rich(e).color(tk::DANGER));
            }
            if app.ai.download.running() {
                app.ai.download.show(ui, &lang);
            } else {
                ui.horizontal(|ui| {
                    if !installed && ui_kit::button(ui, &lang.tf("ai.download", &[("mb", &mb)]), ButtonKind::Primary).clicked() {
                        let dir = app.work_dir.clone();
                        app.ai.download.start(ui.ctx(), &dir);
                    }
                    if installed && ui_kit::button(ui, &lang.t("assistant.model_remove"), ButtonKind::Destructive).clicked() {
                        match crate::llm_model::remove(&app.work_dir) {
                            Ok(()) => {
                                app.toasts.push(ui_kit::Tone::Success, lang.t("assistant.model_removed"), String::new());
                            }
                            Err(e) => {
                                app.toasts.push(ui_kit::Tone::Error, lang.t("assistant.model_remove"), e.to_string());
                            }
                        }
                    }
                });
            }
        });
        ui_kit::card(&mut cols[1], |ui| {
            ui.label(Text::Heading.rich(lang.t("ai.model_server")).color(tk::TEXT_PRIMARY));
            server_status(app, ui, &lang);
            ui.label(Text::Caption.rich(lang.t("ai.server_note")).color(tk::TEXT_MUTED));
        });
    });
    ui.add_space(tk::SPACE_3);
    compute_card(app, ui, &lang);
    ui.add_space(tk::SPACE_3);
    vision_card(app, ui, &lang);
    ui.add_space(tk::SPACE_3);
    ui_kit::card(ui, |ui| {
        ui.label(Text::Heading.rich(lang.t("ai.profiles")).color(tk::TEXT_PRIMARY));
        let list = all_profiles(app);
        if list.is_empty() {
            ui.label(Text::Body.rich(lang.t("ai.profiles_empty")).color(tk::TEXT_SECONDARY));
        }
        egui::Grid::new("ai_profiles").num_columns(3).striped(true).spacing([tk::SPACE_4, tk::SPACE_1]).show(ui, |ui| {
            for r in &list {
                let place = lang.t(if r.place == Place::Local { "ai.place_local" } else { "ai.place_server" });
                let default = app.settings.default_profile.as_ref() == Some(r);
                if ui.selectable_label(false, Text::Body.rich(&r.name)).double_clicked() {
                    open_profile(app, r.clone());
                }
                ui.label(Text::Caption.rich(place).color(tk::TEXT_MUTED));
                ui.label(if default { "✓" } else { "" });
                ui.end_row();
            }
        });
        ui.horizontal(|ui| {
            if ui_kit::button(ui, &lang.t("ai.open_editor"), ButtonKind::Primary).clicked() {
                app.ai.view = AiView::Profiles;
            }
            if ui_kit::button(ui, &lang.t("ai.new_profile"), ButtonKind::Secondary).clicked() {
                new_profile(app);
            }
            if ui_kit::button(ui, &lang.t("ai.vars"), ButtonKind::Quiet).clicked() {
                app.ai.show_vars = true;
            }
        });
        ui.label(Text::Caption.rich(lang.t("ai.profiles_private")).color(tk::TEXT_MUTED));
    });
}

pub fn open_profile(app: &mut App, r: ProfileRef) {
    app.ai.text = profile_text(app, &r).unwrap_or_default();
    app.ai.name = r.name.clone();
    app.ai.open = Some(r);
    app.ai.dirty_since = None;
    app.ai.view = AiView::Profiles;
    app.ai.confirm_delete = false;
}

fn new_profile(app: &mut App) {
    let base = app.lang.t("ai.new_profile_name");
    let name = crate::profiles::unique_name(&base, &names_in(app, Place::Local));
    let r = ProfileRef { place: Place::Local, name };
    if save_profile(app, &r, "").is_ok() {
        open_profile(app, r);
    }
}

// ─── Éditeur de profils ─────────────────────────────────────────────────────

fn profiles(app: &mut App, ui: &mut egui::Ui, now: f64) {
    let lang = app.lang.clone();
    if !app.ai.server_loaded {
        let conn = app.remote_ui.conn.clone();
        app.ai.refresh_server(conn.as_deref());
    }
    flush(app, now, false);
    ui.horizontal(|ui| {
        if ui_kit::button(ui, &lang.t("ai.new_profile"), ButtonKind::Primary).clicked() {
            new_profile(app);
        }
        if ui_kit::button(ui, &lang.t("ai.import"), ButtonKind::Secondary).clicked() {
            import_profile(app);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui_kit::button(ui, &lang.t("ai.back"), ButtonKind::Quiet).clicked() {
                flush(app, now, true);
                app.ai.view = AiView::Overview;
            }
        });
    });
    ui.add_space(tk::SPACE_2);
    let avail = ui.available_size();
    ui.horizontal_top(|ui| {
        // Liste à gauche.
        ui.allocate_ui(egui::vec2(300.0_f32.min(avail.x * 0.3), avail.y), |ui| {
            ui_kit::card(ui, |ui| {
                ui.set_min_width(260.0);
                list_group(app, ui, Place::Local, &lang.t("ai.place_local"), now);
                ui.add_space(tk::SPACE_3);
                if app.remote_ui.conn.is_some() {
                    list_group(app, ui, Place::Server, &lang.t("ai.place_server"), now);
                } else {
                    ui.label(Text::Caption.rich(lang.t("ai.server_connect_hint")).color(tk::TEXT_MUTED));
                }
            });
        });
        // Éditeur à droite.
        ui.vertical(|ui| editor(app, ui, now));
    });
}

fn list_group(app: &mut App, ui: &mut egui::Ui, place: Place, title: &str, now: f64) {
    ui.label(Text::LabelStrong.rich(title).color(tk::TEXT_SECONDARY));
    let names = names_in(app, place);
    if names.is_empty() {
        ui.label(Text::Caption.rich("—").color(tk::TEXT_MUTED));
    }
    for n in names {
        let r = ProfileRef { place, name: n.clone() };
        let selected = app.ai.open.as_ref() == Some(&r);
        if ui.selectable_label(selected, Text::Body.rich(&n)).clicked() && !selected {
            flush(app, now, true);
            open_profile(app, r);
        }
    }
}

/// Enregistre le texte modifié (après le délai, ou tout de suite si `force`).
fn flush(app: &mut App, now: f64, force: bool) {
    let (Some(since), Some(r)) = (app.ai.dirty_since, app.ai.open.clone()) else { return };
    if !force && now - since < SAVE_DELAY {
        return;
    }
    match save_profile(app, &r, &app.ai.text) {
        Ok(()) => app.ai.dirty_since = None,
        Err(e) => app.ai.message = Some((false, e)),
    }
}

fn editor(app: &mut App, ui: &mut egui::Ui, now: f64) {
    let lang = app.lang.clone();
    let Some(r) = app.ai.open.clone() else {
        ui.label(Text::Body.rich(lang.t("ai.pick_profile")).color(tk::TEXT_SECONDARY));
        return;
    };
    let other = if r.place == Place::Local { Place::Server } else { Place::Local };
    let can_other = other == Place::Local || app.remote_ui.conn.is_some();
    // Nom unique et emplacement.
    ui.horizontal(|ui| {
        ui.label(Text::Label.rich(lang.t("ai.name")));
        ui.add(egui::TextEdit::singleline(&mut app.ai.name).desired_width(280.0).char_limit(crate::profile_names::NAME_MAX));
        ui.label(Text::Caption.rich(lang.t(if r.place == Place::Local { "ai.place_local" } else { "ai.place_server" })).color(tk::TEXT_MUTED));
    });
    let mut action: Option<&str> = None;
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(app.ai.name.trim() != r.name, egui::Button::new(lang.t("ai.rename"))).clicked() {
            action = Some("rename");
        }
        let (copy_key, move_key) = if other == Place::Server { ("ai.copy_server", "ai.move_server") } else { ("ai.copy_local", "ai.move_local") };
        if ui.add_enabled(can_other, egui::Button::new(lang.t(copy_key))).clicked() {
            action = Some("copy");
        }
        if ui.add_enabled(can_other, egui::Button::new(lang.t(move_key))).clicked() {
            action = Some("move");
        }
        if ui.button(lang.t("ai.duplicate")).clicked() {
            action = Some("duplicate");
        }
        let del = if app.ai.confirm_delete { lang.t("ai.delete_confirm") } else { lang.t("ai.delete") };
        if ui.add(egui::Button::new(egui::RichText::new(del).color(tk::DANGER))).clicked() {
            action = Some(if app.ai.confirm_delete { "delete" } else { "ask_delete" });
        }
    });
    let mut is_default = app.settings.default_profile.as_ref() == Some(&r);
    if ui.checkbox(&mut is_default, lang.t("ai.default")).changed() {
        app.settings.default_profile = is_default.then(|| r.clone());
        app.save_settings();
    }
    if let Some((ok, m)) = &app.ai.message {
        ui.label(Text::Caption.rich(m).color(if *ok { tk::SUCCESS } else { tk::DANGER }));
    }
    // Zone de texte : variables colorées, autocomplétion, survol.
    text_area(app, ui, now);
    ui.horizontal(|ui| {
        if ui_kit::button(ui, &lang.t("ai.vars"), ButtonKind::Quiet).clicked() {
            app.ai.show_vars = true;
        }
        let state = if app.ai.dirty_since.is_some() { lang.t("ai.saving") } else { lang.t("ai.saved") };
        ui.label(Text::Caption.rich(state).color(tk::TEXT_MUTED));
    });
    if let Some(a) = action {
        flush(app, now, true);
        apply(app, a, r, other);
    }
}

/// Applique une action sur le profil ouvert.
fn apply(app: &mut App, action: &str, r: ProfileRef, other: Place) {
    let lang = app.lang.clone();
    let text = app.ai.text.clone();
    let result: Result<Option<ProfileRef>, String> = match action {
        "ask_delete" => {
            app.ai.confirm_delete = true;
            return;
        }
        "rename" => (|| {
            let new = crate::profile_names::clean_name(&app.ai.name).ok_or_else(|| lang.t("ai.bad_name"))?;
            if !new.eq_ignore_ascii_case(&r.name) && names_in(app, r.place).iter().any(|n| n.eq_ignore_ascii_case(&new)) {
                return Err(lang.t("ai.name_taken"));
            }
            match r.place {
                Place::Local => LocalProfiles::new(&app.work_dir).rename(&r.name, &new)?,
                Place::Server => app.remote_ui.conn.as_ref().ok_or("conn")?.rename_profile(&r.name, &new).map_err(|e| format!("{e:?}"))?,
            }
            Ok(Some(ProfileRef { place: r.place, name: new }))
        })(),
        "copy" | "move" => (|| {
            let name = crate::profiles::unique_name(&r.name, &names_in(app, other));
            let dest = ProfileRef { place: other, name };
            save_profile(app, &dest, &text)?;
            if action == "move" {
                delete_profile(app, &r)?;
            }
            Ok(Some(dest))
        })(),
        "duplicate" => (|| {
            let name = crate::profiles::unique_name(&r.name, &names_in(app, r.place));
            let dest = ProfileRef { place: r.place, name };
            save_profile(app, &dest, &text)?;
            Ok(Some(dest))
        })(),
        "delete" => delete_profile(app, &r).map(|_| None),
        _ => return,
    };
    // Listes relues (le compte serveur a pu changer).
    let conn = app.remote_ui.conn.clone();
    app.ai.refresh_server(conn.as_deref());
    match result {
        Ok(next) => {
            // Profil par défaut qui change de nom ou d'emplacement : suivi.
            if app.settings.default_profile.as_ref() == Some(&r) && action != "copy" && action != "duplicate" {
                app.settings.default_profile = next.clone();
                app.save_settings();
            }
            app.ai.message = None;
            match next {
                Some(n) => open_profile(app, n),
                None => {
                    app.ai.open = None;
                    app.ai.text.clear();
                    app.ai.name.clear();
                    app.ai.confirm_delete = false;
                }
            }
        }
        Err(e) => app.ai.message = Some((false, e)),
    }
}

/// Import d'un fichier texte comme nouveau profil de ce poste.
fn import_profile(app: &mut App) {
    let Some(f) = rfd::FileDialog::new().add_filter("Markdown / texte", &["md", "txt"]).pick_file() else { return };
    let Ok(text) = std::fs::read_to_string(&f) else { return };
    let stem = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let base = crate::profile_names::clean_name(&stem).unwrap_or_else(|| app.lang.t("ai.new_profile_name"));
    let name = crate::profiles::unique_name(&base, &names_in(app, Place::Local));
    let r = ProfileRef { place: Place::Local, name };
    let text: String = text.chars().take(crate::assistant::PROFILE_MAX * 10).collect();
    if save_profile(app, &r, &text).is_ok() {
        open_profile(app, r);
    }
}

/// Zone de texte du profil : variables `@…` colorées (inconnues soulignées en rouge),
/// autocomplétion après `@` (↑↓, Tab/Entrée, Échap), description au survol.
fn text_area(app: &mut App, ui: &mut egui::Ui, now: f64) {
    let lang = app.lang.clone();
    let id = egui::Id::new("rcl_profile_text");
    // Mot `@…` sous le curseur (état de l'image précédente) : propositions.
    let cursor = egui::TextEdit::load_state(ui.ctx(), id).and_then(|s| s.cursor.char_range()).map(|r| r.primary.index);
    let byte_at = |t: &str, ci: usize| t.char_indices().nth(ci).map(|(b, _)| b).unwrap_or(t.len());
    let word = cursor.and_then(|ci| {
        let b = byte_at(&app.ai.text, ci);
        crate::tag_vars::word_at(&app.ai.text, b).filter(|(_, e)| *e == b)
    });
    let suggestions = word.map(|(s, e)| crate::tag_vars::completions(&app.ai.text[s..e])).unwrap_or_default();
    let popup = !suggestions.is_empty() && word.is_some_and(|(s, e)| crate::tag_vars::find(&app.ai.text[s..e]).is_none() || suggestions.len() > 1);
    let mut insert: Option<&'static str> = None;
    if popup {
        app.ai.pick = app.ai.pick.min(suggestions.len() - 1);
        ui.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                app.ai.pick = (app.ai.pick + 1) % suggestions.len();
            }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                app.ai.pick = (app.ai.pick + suggestions.len() - 1) % suggestions.len();
            }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::Tab) || i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
                insert = Some(suggestions[app.ai.pick].name);
            }
        });
    }
    let mut layouter = |ui: &egui::Ui, text: &str, wrap: f32| {
        let mut job = highlight(text);
        job.wrap.max_width = wrap;
        ui.fonts(|f| f.layout_job(job))
    };
    let out = egui::TextEdit::multiline(&mut app.ai.text)
        .id(id)
        .hint_text(lang.t("assistant.profile_hint"))
        .desired_rows(14)
        .desired_width(f32::INFINITY)
        .char_limit(crate::assistant::PROFILE_MAX)
        .layouter(&mut layouter)
        .show(ui);
    if out.response.changed() {
        app.ai.dirty_since = Some(now);
    }
    // Insertion du choix de l'autocomplétion à la place du mot commencé.
    if let (Some(name), Some((s, e))) = (insert, word) {
        app.ai.text.replace_range(s..e, name);
        let ci = app.ai.text[..s + name.len()].chars().count();
        let mut st = out.state.clone();
        st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(ci))));
        st.store(ui.ctx(), id);
        app.ai.dirty_since = Some(now);
    }
    // Liste des propositions sous le curseur.
    if popup && insert.is_none() {
        if let Some(c) = out.cursor_range {
            let pos = out.galley_pos + out.galley.pos_from_cursor(&c.primary).left_bottom().to_vec2();
            egui::Area::new(id.with("complete")).order(egui::Order::Foreground).fixed_pos(pos + egui::vec2(0.0, 4.0)).show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(320.0);
                    for (k, v) in suggestions.iter().enumerate() {
                        let label = format!("{} — {}", v.name, lang.t(&format!("tags.{}", v.key)));
                        if ui.selectable_label(k == app.ai.pick, Text::Body.rich(label)).clicked() {
                            if let Some((s, e)) = word {
                                app.ai.text.replace_range(s..e, v.name);
                                app.ai.dirty_since = Some(now);
                            }
                        }
                    }
                });
            });
        }
    }
    // Survol d'une variable : sa description.
    if let Some(p) = out.response.hover_pos() {
        let c = out.galley.cursor_from_pos(p - out.galley_pos);
        let b = byte_at(&app.ai.text, c.ccursor.index);
        if let Some(v) = crate::tag_vars::word_at(&app.ai.text, b).and_then(|(s, e)| crate::tag_vars::find(&app.ai.text[s..e])) {
            egui::show_tooltip_at_pointer(ui.ctx(), ui.layer_id(), id.with("hover"), |ui| {
                ui.label(Text::BodyStrong.rich(v.name));
                ui.label(Text::Body.rich(lang.t(&format!("tags.{}", v.key))));
                ui.label(Text::Mono.rich(v.syntax).color(tk::TEXT_MUTED));
            });
        }
    }
}

/// Texte coloré : variables connues en teal, inconnues en rouge souligné.
fn highlight(text: &str) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let normal = egui::TextFormat { font_id: Text::Body.font(), color: tk::TEXT_PRIMARY, ..Default::default() };
    let mut i = 0;
    while i < text.len() {
        let next = text[i..].find('@').map(|o| i + o);
        match next.and_then(|at| crate::tag_vars::word_at(text, at + 1).filter(|(s, _)| *s == at)) {
            Some((s, e)) => {
                job.append(&text[i..s], 0.0, normal.clone());
                let known = crate::tag_vars::find(&text[s..e]).is_some();
                let mut f = normal.clone();
                if known {
                    f.color = tk::ACCENT_TEAL;
                } else {
                    f.color = tk::DANGER;
                    f.underline = egui::Stroke::new(1.0, tk::DANGER);
                }
                job.append(&text[s..e], 0.0, f);
                i = e;
            }
            None => {
                let end = next.map(|n| n + 1).unwrap_or(text.len());
                job.append(&text[i..end], 0.0, normal.clone());
                i = end;
            }
        }
    }
    job
}

/// Fenêtre « Variables de balises » : liste filtrable ; un clic insère la variable.
fn vars_dialog(app: &mut App, ctx: &egui::Context) {
    if !app.ai.show_vars {
        return;
    }
    let lang = app.lang.clone();
    let mut open = true;
    egui::Window::new(lang.t("ai.vars")).open(&mut open).collapsible(false).default_width(640.0).show(ctx, |ui| {
        ui.add(egui::TextEdit::singleline(&mut app.ai.vars_filter).hint_text(lang.t("ai.vars_filter")).desired_width(260.0));
        let f = app.ai.vars_filter.to_lowercase();
        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
            egui::Grid::new("tag_vars").num_columns(3).striped(true).spacing([tk::SPACE_4, tk::SPACE_1]).show(ui, |ui| {
                for v in crate::tag_vars::VARS.iter() {
                    let desc = lang.t(&format!("tags.{}", v.key));
                    if !f.is_empty() && !v.name.contains(&f) && !desc.to_lowercase().contains(&f) {
                        continue;
                    }
                    let r = ui.selectable_label(false, Text::BodyStrong.rich(v.name).color(tk::ACCENT_TEAL)).on_hover_text(lang.t("ai.vars_insert"));
                    if r.clicked() && app.ai.open.is_some() {
                        if !app.ai.text.is_empty() && !app.ai.text.ends_with([' ', '\n']) {
                            app.ai.text.push(' ');
                        }
                        app.ai.text.push_str(v.name);
                        app.ai.dirty_since = Some(ctx.input(|i| i.time));
                    }
                    ui.label(Text::Body.rich(desc));
                    ui.label(Text::Mono.rich(v.syntax).color(tk::TEXT_MUTED));
                    ui.end_row();
                }
            });
        });
        ui.label(Text::Caption.rich(lang.t("ai.vars_help")).color(tk::TEXT_MUTED));
    });
    if !open {
        app.ai.show_vars = false;
    }
}

/// État de l'assistant du serveur connecté (modèle, droit du compte), relu en tâche de fond
/// quand le serveur change. Le programme, lui, utilise toujours son modèle local.
fn server_status(app: &mut App, ui: &mut egui::Ui, lang: &crate::lang::Lang) {
    let Some(conn) = app.remote_ui.conn.clone() else {
        ui_kit::banner(ui, ui_kit::Tone::Info, &lang.t("ai.server_offline"), None);
        return;
    };
    let key = format!("{}|{}", conn.base, conn.user);
    let st = &mut app.ai;
    if let Some(r) = st.status_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
        st.server_status = Some(r);
        st.status_rx = None;
    }
    let known = st.server_status.as_ref().is_some_and(|(k, _)| *k == key);
    if !known && st.status_rx.is_none() {
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ui.ctx().clone();
        let k = key.clone();
        std::thread::spawn(move || {
            let _ = tx.send((k, conn.assistant_status().map_err(|e| format!("{e:?}"))));
            ctx.request_repaint();
        });
        st.status_rx = Some(rx);
    }
    match st.server_status.as_ref().filter(|(k, _)| *k == key).map(|(_, r)| r) {
        None => {
            ui.spinner();
        }
        // Serveur plus ancien, sans assistant.
        Some(Err(_)) => ui_kit::banner(ui, ui_kit::Tone::Info, &lang.t("ai.server_not_yet"), None),
        Some(Ok(s)) => {
            let (tone, model) = if s.installed { (ui_kit::Tone::Success, lang.t("ai.server_installed")) } else { (ui_kit::Tone::Info, lang.t("ai.server_missing")) };
            ui_kit::banner(ui, tone, &model, None);
            ui.label(Text::Body.rich(lang.t(if s.allowed { "ai.server_allowed" } else { "ai.server_denied" })).color(tk::TEXT_SECONDARY));
        }
    }
}

/// Modèle de description d'images (champs « images à joindre ») : état, téléchargement,
/// suppression.
fn vision_card(app: &mut App, ui: &mut egui::Ui, lang: &crate::lang::Lang) {
    let model = &crate::llm_model::VISION;
    let installed = model.installed(&app.work_dir);
    let mb = format!("{:.0}", model.total_size() as f64 / 1_048_576.0);
    ui_kit::card(ui, |ui| {
        ui.label(Text::Heading.rich(lang.t("images.vision_title")).color(tk::TEXT_PRIMARY));
        if installed {
            ui_kit::banner(ui, ui_kit::Tone::Success, &lang.tf("ai.model_installed", &[("mb", &mb)]), None);
        } else {
            ui_kit::banner(ui, ui_kit::Tone::Info, &lang.t("ai.vision_missing"), None);
        }
        ui.label(Text::Caption.rich(lang.t("images.vision_note")).color(tk::TEXT_MUTED));
        if let Some(e) = &app.ai.vision.error {
            ui.label(Text::Caption.rich(e).color(tk::DANGER));
        }
        if app.ai.vision.running() {
            app.ai.vision.show(ui, lang);
        } else if !installed {
            if ui_kit::button(ui, &lang.tf("ai.download", &[("mb", &mb)]), ButtonKind::Primary).clicked() {
                let dir = app.work_dir.clone();
                app.ai.vision.start_model(ui.ctx(), &dir, model);
            }
        } else if ui_kit::button(ui, &lang.t("assistant.model_remove"), ButtonKind::Destructive).clicked() {
            match model.remove(&app.work_dir) {
                Ok(()) => {
                    app.toasts.push(ui_kit::Tone::Success, lang.t("assistant.model_removed"), String::new());
                }
                Err(e) => {
                    app.toasts.push(ui_kit::Tone::Error, lang.t("assistant.model_remove"), e.to_string());
                }
            }
        }
    });
}

/// « Calcul de l'IA » : processeur, carte graphique ou automatique ; cartes détectées et
/// endroit où le modèle a tourné la dernière fois.
fn compute_card(app: &mut App, ui: &mut egui::Ui, lang: &crate::lang::Lang) {
    use crate::engine::{Compute, Place};
    // Cartes graphiques : lues une fois en tâche de fond (Vulkan peut prendre un instant).
    if app.ai.devices.is_none() && app.ai.devices_rx.is_none() {
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ui.ctx().clone();
        std::thread::spawn(move || {
            let _ = tx.send(crate::engine::devices());
            ctx.request_repaint();
        });
        app.ai.devices_rx = Some(rx);
    }
    if let Some(d) = app.ai.devices_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
        app.ai.devices = Some(d);
        app.ai.devices_rx = None;
    }
    let mut changed = false;
    ui_kit::card(ui, |ui| {
        ui.label(Text::Heading.rich(lang.t("ai.compute_title")).color(tk::TEXT_PRIMARY));
        for (c, key, help) in [(Compute::Auto, "ai.compute_auto", "ai.compute_auto_help"), (Compute::Cpu, "ai.compute_cpu", "ai.compute_cpu_help"), (Compute::Gpu, "ai.compute_gpu", "ai.compute_gpu_help")] {
            if ui.radio_value(&mut app.settings.ai_compute, c, lang.t(key)).on_hover_text(lang.t(help)).changed() {
                changed = true;
            }
        }
        match &app.ai.devices {
            None => {
                ui.spinner();
            }
            Some(list) if list.is_empty() => {
                let key = if crate::engine::vulkan_available() { "ai.compute_no_card" } else { "ai.compute_no_vulkan" };
                ui.label(Text::Caption.rich(lang.t(key)).color(tk::TEXT_MUTED));
            }
            Some(list) => {
                for d in list {
                    let kind = lang.t(if d.integrated { "ai.compute_integrated" } else { "ai.compute_dedicated" });
                    ui.label(Text::Caption.rich(format!("{} — {kind} · {:.1} Go", d.name, d.memory as f64 / 1_073_741_824.0)).color(tk::TEXT_SECONDARY));
                }
            }
        }
        if let Some(p) = crate::ui::assistant::last_place() {
            let text = match p {
                Place::Cpu => lang.t("ai.compute_ran_cpu"),
                Place::Gpu(name) => lang.tf("ai.compute_ran_gpu", &[("name", &name)]),
            };
            ui.label(Text::Caption.rich(text).color(tk::TEXT_MUTED));
        }
    });
    if changed {
        app.save_settings();
    }
}

