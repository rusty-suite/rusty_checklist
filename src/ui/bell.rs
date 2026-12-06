//! Cloche de notifications du client (mêmes notifications que la cloche de la vue web) :
//! relues toutes les 20 s quand on est connecté ; chaque nouvelle s'annonce par une
//! notification du programme et la cloche s'anime 5 s ; nombre de non lues sur la cloche et
//! dans le menu « Serveurs » ; liste avec « Tout marquer comme lu ».

use crate::app::App;
use crate::protocol::NoteFeed;
use crate::remote::RemoteError;
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text, Tone};
use std::sync::mpsc::{channel, Receiver};

/// Intervalle de relecture (secondes), comme la vue web.
const POLL_SECS: f64 = 20.0;
/// Durée de l'animation à l'arrivée d'une notification (secondes).
const RING_SECS: f64 = 5.0;

#[derive(Default)]
pub struct Bell {
    pub feed: NoteFeed,
    rx: Option<Receiver<Result<NoteFeed, RemoteError>>>,
    last_poll: f64,
    /// Plus récente notification déjà vue (`None` : première lecture, rien n'est annoncé).
    last_top: Option<u64>,
    ring_until: f64,
    pub open: bool,
    /// Connexion pour laquelle les notifications ont été lues (serveur + compte).
    owner: String,
}

impl Bell {
    pub fn unread(&self) -> usize {
        self.feed.unread
    }
}

/// Relecture régulière et annonce des nouvelles notifications.
pub fn poll(app: &mut App, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    let Some(conn) = app.remote_ui.conn.clone() else {
        app.bell = Bell::default();
        return;
    };
    let owner = format!("{}|{}", conn.base, conn.user);
    if app.bell.owner != owner {
        app.bell = Bell { owner, ..Default::default() };
    }
    if let Some(result) = app.bell.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
        app.bell.rx = None;
        if let Ok(feed) = result {
            let top = feed.items.first().map(|n| n.id);
            // Nouvelle notification depuis la dernière lecture : annoncée (pas à la première).
            if let (Some(known), Some(new)) = (app.bell.last_top, top) {
                if new > known {
                    if let Some(n) = feed.items.iter().find(|n| n.id == new) {
                        app.toasts.push(Tone::Info, app.lang.t("bell.new"), n.text.clone());
                    }
                    app.bell.ring_until = now + RING_SECS;
                }
            }
            app.bell.last_top = top.or(app.bell.last_top).or(Some(0));
            app.bell.feed = feed;
        }
    }
    if app.bell.rx.is_none() && (app.bell.last_poll == 0.0 || now - app.bell.last_poll >= POLL_SECS) {
        app.bell.last_poll = now;
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(conn.notifications());
            ctx.request_repaint();
        });
        app.bell.rx = Some(rx);
    }
    ctx.request_repaint_after(std::time::Duration::from_secs(if now < app.bell.ring_until { 0 } else { 5 }));
}

/// Marque comme lues (une, ou toutes) puis relit tout de suite.
fn mark(app: &mut App, ctx: &egui::Context, id: Option<u64>) {
    let Some(conn) = app.remote_ui.conn.clone() else { return };
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let r = conn.notifications_read(id).and_then(|_| conn.notifications());
        let _ = tx.send(r);
        ctx.request_repaint();
    });
    app.bell.rx = Some(rx);
}

/// Bouton de la cloche (nombre de non lues ; secoué pendant l'animation) et sa liste.
pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    let now = ui.input(|i| i.time);
    let n = app.bell.unread();
    let ringing = now < app.bell.ring_until;
    // Petite oscillation de l'icône pendant 5 s (comme la cloche web).
    let wiggle = if ringing { ((now * 18.0).sin() * 2.5) as f32 } else { 0.0 };
    let label = if n > 0 { format!("{}  {}", ui_kit::icons::phosphor::BELL_RINGING, if n > 99 { "99+".to_string() } else { n.to_string() }) } else { ui_kit::icons::phosphor::BELL.to_string() };
    ui.add_space(wiggle.abs());
    let kind = if n > 0 { ButtonKind::Primary } else { ButtonKind::Secondary };
    let r = ui_kit::button(ui, &label, kind).on_hover_text(lang.t("bell.title"));
    if r.clicked() {
        app.bell.open = !app.bell.open;
    }
    r.context_menu(|ui| {
        if ui.button(lang.t("bell.mark_all")).clicked() {
            mark(app, ui.ctx(), None);
            ui.close_menu();
        }
    });
}

/// Liste des notifications (sous la carte de connexion, quand la cloche est ouverte).
pub fn list(app: &mut App, ui: &mut egui::Ui) {
    if !app.bell.open {
        return;
    }
    let lang = app.lang.clone();
    let mut read_one = None;
    let mut read_all = false;
    ui_kit::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(Text::LabelStrong.rich(lang.t("bell.title")).color(tk::TEXT_PRIMARY));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui_kit::button(ui, &lang.t("bell.mark_all"), ButtonKind::Quiet).clicked() {
                    read_all = true;
                }
            });
        });
        if app.bell.feed.items.is_empty() {
            ui.label(Text::Caption.rich(lang.t("bell.empty")).color(tk::TEXT_MUTED));
        }
        egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
            for note in &app.bell.feed.items {
                let when = chrono::DateTime::from_timestamp(note.at as i64, 0).map(|d| d.with_timezone(&chrono::Local).format("%d.%m.%Y %H:%M").to_string()).unwrap_or_default();
                let color = if note.read { tk::TEXT_SECONDARY } else { tk::TEXT_PRIMARY };
                let r = ui.horizontal_wrapped(|ui| {
                    if !note.read {
                        ui.label(Text::Label.rich("●").color(tk::ACCENT_RUST));
                    }
                    ui.label(Text::Body.rich(&note.text).color(color));
                    ui.label(Text::Caption.rich(when).color(tk::TEXT_MUTED));
                });
                if !note.read && r.response.interact(egui::Sense::click()).clicked() {
                    read_one = Some(note.id);
                }
            }
        });
    });
    if read_all {
        mark(app, ui.ctx(), None);
    } else if let Some(id) = read_one {
        mark(app, ui.ctx(), Some(id));
    }
}
