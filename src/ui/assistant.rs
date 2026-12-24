//! Fenêtre de l'assistant de création (modèle de langage local, voir `crate::assistant`).
//!
//! 1. Modèle absent : explication et accord pour le télécharger (≈ 1,1 Go, une fois),
//!    progression, annulation.
//! 2. Demande : « Nouvelle liste » ou « Ajouter à la liste ouverte », texte libre ; le profil
//!    d'écriture des réglages est suivi.
//! 3. Rédaction mot à mot (tâche de fond), arrêtable.
//! 4. Proposition vérifiée : « Utiliser » (nouvelle liste en brouillon, ou lignes ajoutées
//!    sous la ligne choisie), « Recommencer » ou « Fermer ». Rien n'est changé sans accord.

use crate::app::App;
use crate::assistant::Task;
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex, OnceLock};

enum Msg {
    Partial(String),
    Done(Result<String, String>),
}

#[derive(Clone, PartialEq)]
enum Phase {
    Ask,
    Writing(String),
    Proposal(String),
    Failed(String),
}

pub struct State {
    request: String,
    task: Task,
    /// Profil d'écriture suivi (`None` : aucun).
    profile: Option<crate::profiles::ProfileRef>,
    phase: Phase,
    rx: Option<Receiver<Msg>>,
    cancel: Arc<AtomicBool>,
}

impl State {
    pub fn new(task: Task, profile: Option<crate::profiles::ProfileRef>) -> State {
        State { request: String::new(), task, profile, phase: Phase::Ask, rx: None, cancel: Arc::new(AtomicBool::new(false)) }
    }
}

/// Modèle chargé une fois et gardé ouvert (le recharger prend plusieurs secondes).
fn engine() -> &'static Mutex<Option<crate::llm::Llm>> {
    static E: OnceLock<Mutex<Option<crate::llm::Llm>>> = OnceLock::new();
    E.get_or_init(|| Mutex::new(None))
}

/// Action demandée par la fenêtre (appliquée après le dessin).
enum Act {
    Download,
    OpenProfiles,
    Write,
    Stop,
    Use(String),
    Close,
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut st) = app.assistant.take() else { return };
    // Messages de la tâche de fond.
    if let Some(rx) = &st.rx {
        for m in rx.try_iter() {
            st.phase = match m {
                Msg::Partial(t) => Phase::Writing(t),
                Msg::Done(Ok(answer)) => match crate::assistant::check(&answer) {
                    Ok(md) => Phase::Proposal(md),
                    Err(_) => Phase::Failed(app.lang.t("assistant.empty")),
                },
                Msg::Done(Err(e)) => Phase::Failed(e),
            };
        }
        if matches!(st.phase, Phase::Ask | Phase::Proposal(_) | Phase::Failed(_)) {
            st.rx = None;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
    }
    // Téléchargement partagé avec la section IA.
    app.ai.download.poll();
    let lang = app.lang.clone();
    let installed = crate::llm_model::installed(&app.work_dir);
    let profiles = crate::ui::ai::all_profiles(app);
    let can_extend = app.current().is_some_and(|d| d.remote.as_ref().is_none_or(|r| r.can_edit_structure));
    let mut act = None;
    let mut open = true;
    egui::Window::new(lang.t("assistant.title")).open(&mut open).collapsible(false).resizable(true).default_width(560.0).show(ctx, |ui| {
        ui.spacing_mut().item_spacing.y = tk::SPACE_2;
        match st.phase.clone() {
            _ if app.ai.download.running() => {
                ui.label(Text::Body.rich(lang.t("assistant.downloading")));
                app.ai.download.show(ui, &lang);
            }
            _ if !installed => {
                ui.label(Text::Body.rich(lang.tf("assistant.need_model", &[("mb", &format!("{:.0}", crate::llm_model::total_size() as f64 / 1_048_576.0))])));
                ui.label(Text::Caption.rich(lang.t("assistant.model_note")).color(tk::TEXT_MUTED));
                if let Some(e) = &app.ai.download.error {
                    ui.label(Text::Caption.rich(e).color(tk::DANGER));
                }
                ui.horizontal(|ui| {
                    if ui_kit::button(ui, &lang.t("assistant.download"), ButtonKind::Primary).clicked() {
                        act = Some(Act::Download);
                    }
                    if ui_kit::button(ui, &lang.t("assistant.cancel"), ButtonKind::Quiet).clicked() {
                        act = Some(Act::Close);
                    }
                });
            }
            Phase::Ask | Phase::Failed(_) => {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut st.task, Task::NewList, lang.t("assistant.task_new"));
                    ui.add_enabled_ui(can_extend, |ui| ui.radio_value(&mut st.task, Task::Extend, lang.t("assistant.task_extend")));
                });
                if !can_extend {
                    st.task = Task::NewList;
                }
                ui.add(egui::TextEdit::multiline(&mut st.request).hint_text(lang.t("assistant.request_hint")).desired_rows(3).desired_width(f32::INFINITY).char_limit(1000));
                // Profil d'écriture suivi (ce poste ou mon compte serveur).
                ui.horizontal(|ui| {
                    ui.label(Text::Label.rich(lang.t("assistant.profile")));
                    let shown = st.profile.as_ref().map(|r| r.name.clone()).unwrap_or_else(|| lang.t("assistant.profile_no"));
                    egui::ComboBox::from_id_salt("rcl_assistant_profile").selected_text(shown).width(240.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut st.profile, None, lang.t("assistant.profile_no"));
                        for r in &profiles {
                            let label = if r.place == crate::profiles::Place::Server { format!("{} ({})", r.name, lang.t("ai.place_server")) } else { r.name.clone() };
                            ui.selectable_value(&mut st.profile, Some(r.clone()), label);
                        }
                    });
                    if ui_kit::button(ui, &lang.t("assistant.edit_profiles"), ButtonKind::Quiet).clicked() {
                        act = Some(Act::OpenProfiles);
                    }
                });
                ui.label(Text::Caption.rich(lang.t("assistant.vars_tip")).color(tk::TEXT_MUTED));
                if let Phase::Failed(e) = &st.phase {
                    ui.label(Text::Caption.rich(e).color(tk::DANGER));
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(!st.request.trim().is_empty(), egui::Button::new(lang.t("assistant.write"))).clicked() {
                        act = Some(Act::Write);
                    }
                    if ui_kit::button(ui, &lang.t("assistant.close"), ButtonKind::Quiet).clicked() {
                        act = Some(Act::Close);
                    }
                });
            }
            Phase::Writing(partial) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(Text::Body.rich(lang.t("assistant.writing")));
                });
                egui::ScrollArea::vertical().max_height(320.0).stick_to_bottom(true).show(ui, |ui| {
                    ui.label(Text::Mono.rich(if partial.is_empty() { "…".to_string() } else { partial.clone() }));
                });
                if ui_kit::button(ui, &lang.t("assistant.stop"), ButtonKind::Quiet).clicked() {
                    act = Some(Act::Stop);
                }
            }
            Phase::Proposal(md) => {
                ui.label(Text::BodyStrong.rich(lang.t("assistant.proposal")));
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    ui.label(Text::Mono.rich(&md));
                });
                ui.horizontal(|ui| {
                    if ui_kit::button(ui, &lang.t(if st.task == Task::NewList { "assistant.use_new" } else { "assistant.use_extend" }), ButtonKind::Primary).clicked() {
                        act = Some(Act::Use(md.clone()));
                    }
                    if ui_kit::button(ui, &lang.t("assistant.again"), ButtonKind::Secondary).clicked() {
                        act = Some(Act::Write);
                    }
                    if ui_kit::button(ui, &lang.t("assistant.close"), ButtonKind::Quiet).clicked() {
                        act = Some(Act::Close);
                    }
                });
            }
        }
    });
    if !open {
        act = Some(Act::Close);
    }
    match act {
        Some(Act::Close) => {
            st.cancel.store(true, Ordering::Relaxed);
            return;
        }
        Some(Act::Stop) => st.cancel.store(true, Ordering::Relaxed),
        Some(Act::Download) => {
            let dir = app.work_dir.clone();
            app.ai.download.start(ctx, &dir);
        }
        Some(Act::OpenProfiles) => {
            app.section = crate::app::Section::Ai;
            app.ai.view = crate::ui::ai::AiView::Profiles;
            if let Some(r) = st.profile.clone() {
                crate::ui::ai::open_profile(app, r);
            }
        }
        Some(Act::Write) => {
            let current = (st.task == Task::Extend).then(|| app.current().map(|d| crate::markdown::write(&d.doc))).flatten();
            let profile = st.profile.as_ref().and_then(|r| crate::ui::ai::profile_text(app, r)).unwrap_or_default();
            let (system, user) = crate::assistant::prompt(st.task, &st.request, &profile, current.as_deref());
            let (tx, rx) = channel();
            st.cancel = Arc::new(AtomicBool::new(false));
            let (cancel, dir, ctx2) = (st.cancel.clone(), crate::llm_model::dir(&app.work_dir), ctx.clone());
            std::thread::spawn(move || {
                let mut guard = engine().lock().unwrap_or_else(|e| e.into_inner());
                if guard.is_none() {
                    match crate::llm::Llm::load(&dir) {
                        Ok(m) => *guard = Some(m),
                        Err(e) => {
                            let _ = tx.send(Msg::Done(Err(e)));
                            ctx2.request_repaint();
                            return;
                        }
                    }
                }
                let llm = guard.as_mut().expect("modèle chargé");
                let mut last = std::time::Instant::now();
                let r = llm.generate(&system, &user, &mut |t| {
                    // Interface rafraîchie quelques fois par seconde (pas à chaque jeton).
                    if last.elapsed().as_millis() > 120 {
                        let _ = tx.send(Msg::Partial(t.to_string()));
                        ctx2.request_repaint();
                        last = std::time::Instant::now();
                    }
                    !cancel.load(Ordering::Relaxed)
                });
                let _ = tx.send(Msg::Done(r));
                ctx2.request_repaint();
            });
            st.phase = Phase::Writing(String::new());
            st.rx = Some(rx);
        }
        Some(Act::Use(md)) => {
            app.use_assistant_text(st.task, &md);
            return;
        }
        None => {}
    }
    app.assistant = Some(st);
}
