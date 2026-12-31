//! Conversation avec l'assistant de rédaction (modèle de langage local, voir
//! `crate::assistant`), dans une colonne à droite de la checklist.
//!
//! Règles (demande de l'utilisateur) :
//! - l'assistant **propose**, il n'applique jamais rien lui-même : chaque proposition est
//!   montrée en différence ligne à ligne (ajouts, retraits) avec « Appliquer » / « Refuser » ;
//! - une proposition appliquée peut être **défaite** (« Revenir en arrière », ou Annuler /
//!   Ctrl+Z : l'application est une seule étape de l'historique) ;
//! - on peut affiner : tant qu'une proposition attend, le message suivant la reprend.
//!
//! Chaque onglet est indépendant (règle de l'utilisateur) : colonne ouverte ou fermée,
//! conversation et profil choisi sont propres à l'onglet (clé : identifiant du document ;
//! 0 = aucune liste ouverte, seulement « Nouvelle liste »). Une seule rédaction à la fois : le modèle tient en mémoire
//! une fois et travaille sur le processeur.

use crate::app::App;
use crate::assistant::Task;
use crate::line_diff::{self, Change};
use rusty_ui::icons::phosphor as ph;
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex, OnceLock};

/// Largeur de la colonne de conversation.
pub const WIDTH: f32 = 360.0;
/// Lignes inchangées montrées autour d'un changement (le reste est replié).
const CONTEXT_LINES: usize = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProposalState {
    Pending,
    Applied,
    Rejected,
    /// Affinée par le message suivant.
    Replaced,
    Reverted,
}

struct Proposal {
    task: Task,
    md: String,
    state: ProposalState,
    /// Liste juste avant l'application (modification seulement), pour revenir en arrière.
    before: Option<String>,
}

enum Who {
    Me,
    Ai,
}

struct Message {
    who: Who,
    text: String,
    proposal: Option<Proposal>,
}

/// Conversation d'un onglet.
pub struct Chat {
    messages: Vec<Message>,
    input: String,
    task: Task,
    /// Profil d'écriture suivi par cette conversation (`None` : aucun).
    profile: Option<crate::profiles::ProfileRef>,
}

impl Chat {
    fn new(task: Task, profile: Option<crate::profiles::ProfileRef>) -> Chat {
        Chat { messages: Vec::new(), input: String::new(), task, profile }
    }

    /// Proposition en attente (la dernière), que le prochain message affine.
    fn pending(&mut self) -> Option<&mut Proposal> {
        self.messages.iter_mut().rev().filter_map(|m| m.proposal.as_mut()).next().filter(|p| p.state == ProposalState::Pending)
    }
}

enum JobMsg {
    Partial(String),
    Done(Result<String, String>),
}

/// Rédaction en cours (une seule à la fois).
struct Job {
    key: u64,
    task: Task,
    /// Liste donnée au modèle (modification) : les cases gardées reprennent leur état.
    base: Option<String>,
    partial: String,
    rx: Receiver<JobMsg>,
    cancel: Arc<AtomicBool>,
}

/// État de l'assistant dans le programme.
#[derive(Default)]
pub struct Assistant {
    /// Onglets dont la colonne de conversation est ouverte.
    open: HashSet<u64>,
    chats: HashMap<u64, Chat>,
    job: Option<Job>,
}

impl Assistant {
    /// La colonne est-elle ouverte pour l'onglet `key` ?
    pub fn is_open(&self, key: u64) -> bool {
        self.open.contains(&key)
    }

    /// Ouvre (ou ferme) la colonne de l'onglet `key`, sans toucher aux autres.
    pub fn toggle(&mut self, key: u64) {
        if !self.open.remove(&key) {
            self.open.insert(key);
        }
    }
}

/// Moteur chargé une fois et gardé ouvert (le recharger prend plusieurs secondes) ; rechargé
/// si le réglage « Calcul de l'IA » change. Partagé par l'assistant et la traduction des
/// descriptions d'images.
struct Engine {
    compute: crate::engine::Compute,
    generator: Box<dyn crate::engine::Generator>,
}

fn engine() -> &'static Mutex<Option<Engine>> {
    static E: OnceLock<Mutex<Option<Engine>>> = OnceLock::new();
    E.get_or_init(|| Mutex::new(None))
}

/// Réglage « Calcul de l'IA » en cours (donné par le programme à chaque image).
static COMPUTE: Mutex<crate::engine::Compute> = Mutex::new(crate::engine::Compute::Auto);
/// Où le modèle a tourné la dernière fois (affiché dans la section IA).
static PLACE: Mutex<Option<crate::engine::Place>> = Mutex::new(None);

pub fn set_compute(c: crate::engine::Compute) {
    *COMPUTE.lock().unwrap_or_else(|e| e.into_inner()) = c;
}

pub fn last_place() -> Option<crate::engine::Place> {
    PLACE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Exécute `f` avec le moteur du modèle installé dans `dir` (chargé au besoin), un appel à la
/// fois.
pub(crate) fn with_engine<R>(dir: &std::path::Path, f: impl FnOnce(&mut dyn crate::engine::Generator) -> R) -> Result<R, String> {
    let compute = *COMPUTE.lock().unwrap_or_else(|e| e.into_inner());
    let mut guard = engine().lock().unwrap_or_else(|e| e.into_inner());
    if guard.as_ref().is_none_or(|e| e.compute != compute) {
        // Ancien moteur libéré avant de charger le nouveau (mémoire de la carte graphique).
        *guard = None;
        *guard = Some(Engine { compute, generator: crate::engine::load(dir, compute)? });
    }
    let e = guard.as_mut().expect("moteur chargé");
    *PLACE.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.generator.place());
    Ok(f(e.generator.as_mut()))
}

/// Action demandée par la colonne (appliquée après le dessin).
enum Act {
    Download,
    OpenProfiles,
    Send,
    /// « Corriger l'orthographe » de la liste ouverte.
    Spelling,
    Stop,
    Clear,
    Close,
    Apply(usize),
    Reject(usize),
    Revert(usize),
}

/// L'onglet actif peut-il être restructuré (sinon : nouvelle liste seulement) ?
fn can_edit(app: &App) -> bool {
    app.current().is_some() && crate::ui::checklist::allowed_modes(app)[1]
}

fn key_of(app: &App) -> u64 {
    app.current().map(|d| d.id).unwrap_or(0)
}

/// Colonne de conversation (dans la zone de travail de la checklist).
pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    poll(app, ui.ctx());
    app.ai.download.poll();
    let lang = app.lang.clone();
    let key = key_of(app);
    let editable = can_edit(app);
    let default_task = if editable { Task::Edit } else { Task::NewList };
    let profiles = crate::ui::ai::all_profiles(app);
    let installed = crate::llm_model::installed(&app.work_dir);
    let current = app.current().map(|d| crate::markdown::write(&d.doc));
    let busy_here = app.assistant.job.as_ref().map(|j| j.key == key);
    let mut act = None;

    ui.spacing_mut().item_spacing.y = tk::SPACE_2;
    ui.horizontal(|ui| {
        ui.label(Text::BodyStrong.rich(lang.t("assistant.title")));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui_kit::icon_button(ui, ph::X, &lang.t("assistant.close")).clicked() {
                act = Some(Act::Close);
            }
            let has = app.assistant.chats.get(&key).is_some_and(|c| !c.messages.is_empty());
            if has && busy_here.is_none() && ui_kit::icon_button(ui, ph::TRASH, &lang.t("assistant.clear")).clicked() {
                act = Some(Act::Clear);
            }
        });
    });

    // Modèle absent : explication et accord pour le télécharger (une fois).
    if app.ai.download.running() {
        ui.label(Text::Body.rich(lang.t("assistant.downloading")));
        app.ai.download.show(ui, &lang);
        finish(app, ui.ctx(), key, act);
        return;
    }
    if !installed {
        ui.label(Text::Body.rich(lang.tf("assistant.need_model", &[("mb", &format!("{:.0}", crate::llm_model::total_size() as f64 / 1_048_576.0))])));
        ui.label(Text::Caption.rich(lang.t("assistant.model_note")).color(tk::TEXT_MUTED));
        if let Some(e) = &app.ai.download.error {
            ui.label(Text::Caption.rich(e).color(tk::DANGER));
        }
        if ui_kit::button(ui, &lang.t("assistant.download"), ButtonKind::Primary).clicked() {
            act = Some(Act::Download);
        }
        finish(app, ui.ctx(), key, act);
        return;
    }

    let default_profile = app.settings.default_profile.clone();
    let chat = app.assistant.chats.entry(key).or_insert_with(|| Chat::new(default_task, default_profile));
    if !editable {
        chat.task = Task::NewList;
    }
    // Ce que l'on demande, et le profil suivi.
    ui.horizontal_wrapped(|ui| {
        ui.add_enabled_ui(editable, |ui| ui.radio_value(&mut chat.task, Task::Edit, lang.t("assistant.task_edit")));
        ui.radio_value(&mut chat.task, Task::NewList, lang.t("assistant.task_new"));
    });
    // Orthographe, grammaire et ponctuation de toute la liste, en un clic (proposition à
    // valider comme les autres).
    let busy_any = app.assistant.job.is_some();
    if editable && ui.add_enabled(!busy_any, egui::Button::new(format!("{} {}", ph::CHECK, lang.t("assistant.spelling")))).on_hover_text(lang.t("assistant.spelling_help")).clicked() {
        act = Some(Act::Spelling);
    }
    if !editable && key != 0 {
        ui.label(Text::Caption.rich(lang.t("assistant.read_only")).color(tk::TEXT_MUTED));
    }
    let profile = &mut chat.profile;
    ui.horizontal(|ui| {
        ui.label(Text::Label.rich(lang.t("assistant.profile")));
        let shown = profile.as_ref().map(|r| r.name.clone()).unwrap_or_else(|| lang.t("assistant.profile_no"));
        egui::ComboBox::from_id_salt("rcl_assistant_profile").selected_text(shown).width(170.0).show_ui(ui, |ui| {
            ui.selectable_value(profile, None, lang.t("assistant.profile_no"));
            for r in &profiles {
                let label = if r.place == crate::profiles::Place::Server { format!("{} ({})", r.name, lang.t("ai.place_server")) } else { r.name.clone() };
                ui.selectable_value(profile, Some(r.clone()), label);
            }
        });
        if ui_kit::icon_button(ui, ph::PENCIL_SIMPLE, &lang.t("assistant.edit_profiles")).clicked() {
            act = Some(Act::OpenProfiles);
        }
    });
    ui.separator();

    // Messages.
    let input_height = 120.0;
    let partial = app.assistant.job.as_ref().filter(|j| j.key == key).map(|j| j.partial.clone());
    let other_busy = busy_here == Some(false);
    let chat = app.assistant.chats.get_mut(&key).expect("conversation créée");
    egui::ScrollArea::vertical()
        .id_salt(("rcl_chat", key))
        .max_height((ui.available_height() - input_height).max(80.0))
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if chat.messages.is_empty() && partial.is_none() {
                ui.label(Text::Caption.rich(lang.t("assistant.chat_empty")).color(tk::TEXT_MUTED));
            }
            for (i, m) in chat.messages.iter().enumerate() {
                message(ui, &lang, i, m, current.as_deref(), &mut act);
            }
            if let Some(p) = &partial {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(Text::Caption.rich(lang.t("assistant.writing")).color(tk::TEXT_MUTED));
                });
                if !p.is_empty() {
                    ui.label(Text::Mono.rich(p).color(tk::TEXT_SECONDARY));
                }
                if ui_kit::button(ui, &lang.t("assistant.stop"), ButtonKind::Quiet).clicked() {
                    act = Some(Act::Stop);
                }
            }
        });

    // Saisie : Entrée envoie, Maj+Entrée passe à la ligne.
    ui.separator();
    if other_busy {
        ui.label(Text::Caption.rich(lang.t("assistant.busy_other")).color(tk::TEXT_MUTED));
    } else if chat.pending().is_some() {
        ui.label(Text::Caption.rich(lang.t("assistant.refine_note")).color(tk::TEXT_MUTED));
    }
    let id = ui.make_persistent_id(("rcl_chat_input", key));
    let can_send = partial.is_none() && !other_busy && !chat.input.trim().is_empty();
    if ui.memory(|m| m.has_focus(id)) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) && can_send {
        act = Some(Act::Send);
    }
    ui.add(egui::TextEdit::multiline(&mut chat.input).id(id).hint_text(lang.t("assistant.chat_hint")).desired_rows(2).desired_width(f32::INFINITY).char_limit(1000));
    if ui.add_enabled(can_send, egui::Button::new(format!("{} {}", ph::PAPER_PLANE_RIGHT, lang.t("assistant.send")))).clicked() {
        act = Some(Act::Send);
    }
    finish(app, ui.ctx(), key, act);
}

/// Un message de la conversation.
fn message(ui: &mut egui::Ui, lang: &crate::lang::Lang, i: usize, m: &Message, current: Option<&str>, act: &mut Option<Act>) {
    let (who, fill) = match m.who {
        Who::Me => (lang.t("assistant.me"), tk::BG_RAISED),
        Who::Ai => (lang.t("assistant.title"), tk::BG_WINDOW),
    };
    egui::Frame::new().fill(fill).corner_radius(ui_kit::theme::radius(tk::RADIUS_SM)).inner_margin(ui_kit::theme::margin(tk::SPACE_2)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(Text::Caption.rich(who).color(tk::TEXT_MUTED));
        if !m.text.is_empty() {
            ui.label(Text::Body.rich(&m.text));
        }
        let Some(p) = &m.proposal else { return };
        match p.task {
            Task::Edit | Task::Spelling => {
                // Différence avec la liste d'aujourd'hui ; une fois appliquée, avec celle d'avant.
                let before = match (p.state, &p.before) {
                    (ProposalState::Applied | ProposalState::Reverted, Some(b)) => b.as_str(),
                    _ => current.unwrap_or(""),
                };
                let changes = line_diff::diff(before, &p.md);
                let (added, removed) = line_diff::counts(&changes);
                if added + removed == 0 {
                    ui.label(Text::Caption.rich(lang.t("assistant.no_change")).color(tk::TEXT_MUTED));
                } else {
                    ui.label(Text::Caption.rich(lang.tf("assistant.proposal_counts", &[("added", &added.to_string()), ("removed", &removed.to_string())])).color(tk::TEXT_SECONDARY));
                    diff_view(ui, lang, &changes);
                }
            }
            Task::NewList => {
                egui::ScrollArea::vertical().id_salt(("rcl_chat_new", i)).max_height(260.0).show(ui, |ui| {
                    ui.label(Text::Mono.rich(&p.md));
                });
            }
        }
        ui.horizontal_wrapped(|ui| match p.state {
            ProposalState::Pending => {
                if ui_kit::button(ui, &lang.t(if p.task == Task::NewList { "assistant.use_new" } else { "assistant.apply" }), ButtonKind::Primary).clicked() {
                    *act = Some(Act::Apply(i));
                }
                if ui_kit::button(ui, &lang.t("assistant.reject"), ButtonKind::Quiet).clicked() {
                    *act = Some(Act::Reject(i));
                }
            }
            ProposalState::Applied => {
                ui.label(Text::Caption.rich(format!("{} {}", ph::CHECK, lang.t(if p.task == Task::NewList { "assistant.draft_created" } else { "assistant.applied" }))).color(tk::SUCCESS));
                if p.before.is_some() && ui_kit::button(ui, &lang.t("assistant.revert"), ButtonKind::Secondary).clicked() {
                    *act = Some(Act::Revert(i));
                }
            }
            ProposalState::Rejected => {
                ui.label(Text::Caption.rich(lang.t("assistant.rejected")).color(tk::TEXT_MUTED));
            }
            ProposalState::Replaced => {
                ui.label(Text::Caption.rich(lang.t("assistant.replaced")).color(tk::TEXT_MUTED));
            }
            ProposalState::Reverted => {
                ui.label(Text::Caption.rich(lang.t("assistant.reverted")).color(tk::TEXT_MUTED));
            }
        });
    });
}

/// Différence ligne à ligne : ajouts en vert, retraits en rouge barrés, le reste replié.
fn diff_view(ui: &mut egui::Ui, lang: &crate::lang::Lang, changes: &[Change]) {
    // Lignes inchangées gardées : près d'un changement seulement.
    let near: Vec<bool> = (0..changes.len())
        .map(|i| {
            let lo = i.saturating_sub(CONTEXT_LINES);
            let hi = (i + CONTEXT_LINES + 1).min(changes.len());
            changes[lo..hi].iter().any(|c| !matches!(c, Change::Same(_)))
        })
        .collect();
    let mut hidden = 0usize;
    let flush = |ui: &mut egui::Ui, hidden: &mut usize| {
        if *hidden > 0 {
            ui.label(Text::Caption.rich(lang.tf("assistant.unchanged_lines", &[("n", &hidden.to_string())])).color(tk::TEXT_MUTED));
            *hidden = 0;
        }
    };
    for (c, show) in changes.iter().zip(near) {
        match c {
            Change::Same(_) if !show => hidden += 1,
            Change::Same(l) => {
                flush(ui, &mut hidden);
                ui.label(Text::Mono.rich(format!("  {l}")).color(tk::TEXT_MUTED));
            }
            Change::Added(l) => {
                flush(ui, &mut hidden);
                ui.label(Text::Mono.rich(format!("+ {l}")).color(tk::ACCENT_TEAL));
            }
            Change::Removed(l) => {
                flush(ui, &mut hidden);
                ui.label(Text::Mono.rich(format!("− {l}")).color(tk::DANGER).strikethrough());
            }
        }
    }
    flush(ui, &mut hidden);
}

/// Messages de la rédaction en cours.
fn poll(app: &mut App, ctx: &egui::Context) {
    let Some(job) = app.assistant.job.as_mut() else { return };
    let mut done = None;
    for m in job.rx.try_iter() {
        match m {
            JobMsg::Partial(t) => job.partial = t,
            JobMsg::Done(r) => done = Some(r),
        }
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(150));
    let Some(result) = done else { return };
    let job = app.assistant.job.take().expect("rédaction en cours");
    let lang = app.lang.clone();
    let checked = result.and_then(|answer| {
        crate::assistant::check_for(job.task, &answer, job.base.as_deref()).map_err(|_| lang.t("assistant.empty"))
    });
    let msg = match checked {
        Ok(md) => Message { who: Who::Ai, text: lang.t("assistant.proposal"), proposal: Some(Proposal { task: job.task, md, state: ProposalState::Pending, before: None }) },
        Err(e) => Message { who: Who::Ai, text: e, proposal: None },
    };
    if let Some(chat) = app.assistant.chats.get_mut(&job.key) {
        chat.messages.push(msg);
    }
}

/// Applique l'action choisie (après le dessin : l'onglet et la conversation sont libres).
fn finish(app: &mut App, ctx: &egui::Context, key: u64, act: Option<Act>) {
    let Some(act) = act else { return };
    match act {
        Act::Close => {
            app.assistant.open.remove(&key);
        }
        Act::Clear => {
            app.assistant.chats.remove(&key);
        }
        Act::Stop => {
            if let Some(j) = &app.assistant.job {
                j.cancel.store(true, Ordering::Relaxed);
            }
        }
        Act::Download => {
            let dir = app.work_dir.clone();
            app.ai.download.start(ctx, &dir);
        }
        Act::OpenProfiles => {
            app.section = crate::app::Section::Ai;
            app.ai.view = crate::ui::ai::AiView::Profiles;
            if let Some(r) = app.assistant.chats.get(&key).and_then(|c| c.profile.clone()) {
                crate::ui::ai::open_profile(app, r);
            }
        }
        Act::Send => send(app, ctx, key, None),
        Act::Spelling => {
            let shown = app.lang.t("assistant.spelling_me");
            send(app, ctx, key, Some((Task::Spelling, shown)));
        }
        Act::Apply(i) => apply(app, key, i),
        Act::Reject(i) => set_state(app, key, i, ProposalState::Rejected),
        Act::Revert(i) => {
            let before = proposal(app, key, i).and_then(|p| p.before.clone());
            if let Some(before) = before {
                if app.replace_doc_text(key, &before) {
                    set_state(app, key, i, ProposalState::Reverted);
                }
            }
        }
    }
}

fn proposal(app: &App, key: u64, i: usize) -> Option<&Proposal> {
    app.assistant.chats.get(&key).and_then(|c| c.messages.get(i)).and_then(|m| m.proposal.as_ref())
}

fn proposal_mut(app: &mut App, key: u64, i: usize) -> Option<&mut Proposal> {
    app.assistant.chats.get_mut(&key).and_then(|c| c.messages.get_mut(i)).and_then(|m| m.proposal.as_mut())
}

fn set_state(app: &mut App, key: u64, i: usize, state: ProposalState) {
    if let Some(p) = proposal_mut(app, key, i) {
        p.state = state;
    }
}

/// Applique la proposition `i` : nouvelle liste (brouillon), ou liste ouverte remplacée par
/// la version proposée (une étape d'annulation ; l'état d'avant est gardé pour y revenir).
fn apply(app: &mut App, key: u64, i: usize) {
    let Some((task, md)) = proposal(app, key, i).map(|p| (p.task, p.md.clone())) else { return };
    match task {
        Task::NewList => {
            app.use_assistant_list(&md);
            set_state(app, key, i, ProposalState::Applied);
        }
        Task::Edit | Task::Spelling => {
            let Some(before) = app.current().filter(|d| d.id == key).map(|d| crate::markdown::write(&d.doc)) else { return };
            // États et valeurs repris de la liste d'aujourd'hui (elle a pu changer pendant
            // la rédaction).
            let md = crate::assistant::check_for(task, &md, Some(&before)).unwrap_or(md);
            if app.replace_doc_text(key, &md) {
                if let Some(p) = proposal_mut(app, key, i) {
                    p.state = ProposalState::Applied;
                    p.before = Some(before);
                }
            }
        }
    }
}

/// Envoie le message saisi, ou une demande toute faite (`fixed` : tâche et texte montré,
/// par exemple « Corriger l'orthographe ») : le modèle rédige dans une tâche de fond.
fn send(app: &mut App, ctx: &egui::Context, key: u64, fixed: Option<(Task, String)>) {
    if app.assistant.job.is_some() {
        return;
    }
    let current = app.current().filter(|d| d.id == key).map(|d| crate::markdown::write(&d.doc));
    let profile = app.assistant.chats.get(&key).and_then(|c| c.profile.clone()).and_then(|r| crate::ui::ai::profile_text(app, &r)).unwrap_or_default();
    let Some(chat) = app.assistant.chats.get_mut(&key) else { return };
    let (task, request) = match fixed {
        Some((t, text)) => (t, text),
        None => (chat.task, std::mem::take(&mut chat.input).trim().to_string()),
    };
    if request.is_empty() {
        return;
    }
    let earlier: Vec<String> = chat.messages.iter().filter(|m| matches!(m.who, Who::Me)).map(|m| m.text.clone()).collect();
    // Liste donnée au modèle : la proposition en attente si on l'affine, sinon la liste ouverte.
    let pending = chat.pending().map(|p| {
        p.state = ProposalState::Replaced;
        (p.task, p.md.clone())
    });
    let base = match (task, pending) {
        (t, Some((pt, md))) if t.rewrites() && pt.rewrites() => Some(md),
        (t, _) if t.rewrites() => current,
        _ => None,
    };
    chat.messages.push(Message { who: Who::Me, text: request.clone(), proposal: None });
    let (system, user) = crate::assistant::prompt(task, &request, &profile, base.as_deref(), &earlier);
    let max_tokens = crate::assistant::max_tokens(task, base.as_deref());
    let (tx, rx) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let (stop, dir, ctx2) = (cancel.clone(), crate::llm_model::dir(&app.work_dir), ctx.clone());
    std::thread::spawn(move || {
        let mut last = std::time::Instant::now();
        let r = with_engine(&dir, |llm| {
            llm.generate(&system, &user, max_tokens, &mut |t| {
                // Interface rafraîchie quelques fois par seconde (pas à chaque jeton).
                if last.elapsed().as_millis() > 120 {
                    let _ = tx.send(JobMsg::Partial(t.to_string()));
                    ctx2.request_repaint();
                    last = std::time::Instant::now();
                }
                !stop.load(Ordering::Relaxed)
            })
        })
        .and_then(|r| r);
        let _ = tx.send(JobMsg::Done(r));
        ctx2.request_repaint();
    });
    app.assistant.job = Some(Job { key, task, base, partial: String::new(), rx, cancel });
}
