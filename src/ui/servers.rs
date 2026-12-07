//! Profils de serveurs : plusieurs serveurs mémorisés (« Rester connecté »), une seule
//! connexion active à la fois.
//!
//! - **Disponibilité** : chaque profil est sondé en arrière-plan (empreinte du certificat,
//!   rien n'est envoyé) au démarrage puis toutes les [`PROBE_EVERY`] secondes : pastille
//!   verte s'il répond, rouge sinon.
//! - **Connexion automatique** : au démarrage, le dernier serveur utilisé s'il répond, sinon
//!   le premier profil joignable (voir `remote::auto_connect`).
//! - **Voyant** de la barre d'outils, à gauche de « Nouvelle fenêtre » : vert connecté, rouge
//!   non connecté ; au survol, le profil utilisé ; au clic, la liste des profils pour
//!   changer de serveur, se déconnecter ou gérer les serveurs.

use crate::app::{App, Section};
use crate::remote;
use rusty_ui::icons::phosphor as ph;
use rusty_ui::{self as ui_kit, tokens as tk, Text};
use std::collections::BTreeMap;
use std::sync::mpsc::{channel, Receiver};

/// Intervalle entre deux sondages des profils (secondes).
pub const PROBE_EVERY: f64 = 30.0;

/// Un profil mémorisé.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    /// Hôte et port (clé des réglages).
    pub key: String,
    /// Adresse complète (`https://…`).
    pub base: String,
    pub user: String,
    /// `Some(true)` joignable, `Some(false)` injoignable, `None` pas encore sondé.
    pub reachable: Option<bool>,
    /// Profil de la connexion en cours.
    pub active: bool,
}

/// Disponibilité des profils (sondée en arrière-plan).
#[derive(Default)]
pub struct Reach {
    status: BTreeMap<String, bool>,
    rx: Option<Receiver<Vec<(String, bool)>>>,
    last: Option<f64>,
}

impl Reach {
    pub fn get(&self, key: &str) -> Option<bool> {
        self.status.get(key).copied()
    }
}

/// Profils mémorisés, le dernier utilisé d'abord.
pub fn profiles(app: &App) -> Vec<Profile> {
    let last = remote::host_key(&remote::normalize(&app.settings.last_server));
    let active = app.remote_ui.conn.as_ref().map(|c| remote::host_key(&c.base));
    let mut v: Vec<Profile> = app
        .settings
        .saved_logins
        .iter()
        .map(|(key, s)| Profile { key: key.clone(), base: remote::normalize(key), user: s.user.clone(), reachable: app.servers.get(key), active: active.as_deref() == Some(key.as_str()) })
        .collect();
    v.sort_by_key(|p| (p.key != last, p.key.clone()));
    v
}

/// Sonde les profils au démarrage puis régulièrement (un fil pour tous, rien n'est envoyé
/// d'autre que la poignée de main TLS).
pub fn poll(app: &mut App, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    if let Some(r) = app.servers.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
        app.servers.rx = None;
        app.servers.status = r.into_iter().collect();
    }
    let due = app.servers.last.is_none_or(|t| now - t >= PROBE_EVERY);
    if !due || app.servers.rx.is_some() || app.settings.saved_logins.is_empty() {
        return;
    }
    app.servers.last = Some(now);
    let keys: Vec<String> = app.settings.saved_logins.keys().cloned().collect();
    let (tx, rx) = channel();
    let ctx2 = ctx.clone();
    std::thread::spawn(move || {
        let r: Vec<(String, bool)> = keys.into_iter().map(|k| {
            let ok = remote::probe(&remote::normalize(&k)).is_ok();
            (k, ok)
        }).collect();
        let _ = tx.send(r);
        ctx2.request_repaint();
    });
    app.servers.rx = Some(rx);
    ctx.request_repaint_after(std::time::Duration::from_secs(PROBE_EVERY as u64));
}

/// Pastille d'état (8) : verte, rouge, ou grise (inconnu).
fn dot(ui: &mut egui::Ui, state: Option<bool>, size: f32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let color = match state {
        Some(true) => tk::SUCCESS,
        Some(false) => tk::DANGER,
        None => tk::TEXT_MUTED,
    };
    ui.painter().circle_filled(r.center(), size / 2.0, color);
}

/// Voyant de connexion de la barre d'outils (à gauche de « Nouvelle fenêtre »).
pub fn indicator(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    let conn = app.remote_ui.conn.clone();
    let tip = match &conn {
        Some(c) => lang.tf("conn.connected_as", &[("user", &c.user), ("server", &remote::host_key(&c.base))]),
        None => lang.t("conn.offline"),
    };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(tk::ICON_BUTTON + 12.0, tk::ICON_BUTTON), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let hot = resp.hovered() || resp.has_focus();
        if hot {
            ui.painter().rect_filled(rect, ui_kit::theme::radius(tk::RADIUS_MD), tk::BG_RAISED);
        }
        let icon = if conn.is_some() { ph::CLOUD_CHECK } else { ph::CLOUD_SLASH };
        ui.painter().text(rect.center() - egui::vec2(4.0, 0.0), egui::Align2::CENTER_CENTER, icon, ui_kit::icons::font(18.0), if hot { tk::TEXT_PRIMARY } else { tk::TEXT_SECONDARY });
        let c = egui::pos2(rect.right() - 8.0, rect.top() + 9.0);
        ui.painter().circle_filled(c, 5.0, tk::BG_PANEL);
        ui.painter().circle_filled(c, 4.0, if conn.is_some() { tk::SUCCESS } else { tk::DANGER });
    }
    let resp = resp.on_hover_text(&tip).on_hover_cursor(egui::CursorIcon::PointingHand);
    let id = ui.make_persistent_id("rcl_conn_menu");
    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    let mut action: Option<MenuAction> = None;
    egui::popup::popup_below_widget(ui, id, &resp, egui::PopupCloseBehavior::CloseOnClick, |ui| {
        ui.set_min_width(260.0);
        ui.label(Text::Label.rich(&tip).color(tk::TEXT_PRIMARY));
        ui.separator();
        ui.label(Text::Overline.rich(lang.t("conn.profiles").to_uppercase()).color(tk::TEXT_MUTED));
        let list = profiles(app);
        if list.is_empty() {
            ui.label(Text::Caption.rich(lang.t("conn.no_profile")).color(tk::TEXT_MUTED));
        }
        for p in list {
            let r = ui.horizontal(|ui| {
                dot(ui, p.reachable, 8.0);
                let label = format!("{} · {}", p.user, p.key);
                let text = if p.active { Text::LabelStrong.rich(label) } else { Text::Label.rich(label) };
                let r = ui.add(egui::Button::new(text).frame(false));
                if p.active {
                    ui.label(ui_kit::icons::rich(ph::CHECK, 12.0).color(tk::SUCCESS));
                }
                r
            });
            let state = match p.reachable {
                Some(true) => lang.t("conn.reachable"),
                Some(false) => lang.t("conn.unreachable"),
                None => lang.t("conn.checking"),
            };
            if r.inner.on_hover_text(state).clicked() && !p.active {
                action = Some(MenuAction::Switch(p.key.clone()));
            }
        }
        ui.separator();
        if conn.is_some() && ui.button(lang.t("remote.disconnect")).clicked() {
            action = Some(MenuAction::Disconnect);
        }
        if ui.button(lang.t("conn.manage")).clicked() {
            action = Some(MenuAction::Manage);
        }
    });
    let ctx = ui.ctx().clone();
    match action {
        Some(MenuAction::Switch(key)) => switch_to(app, &ctx, &key),
        Some(MenuAction::Disconnect) => crate::ui::remote::disconnect_now(app),
        Some(MenuAction::Manage) => app.section = Section::Remote,
        None => {}
    }
}

enum MenuAction {
    Switch(String),
    Disconnect,
    Manage,
}

/// Change de serveur : la connexion en cours se ferme (les listes déjà ouvertes restent
/// liées à leur serveur), puis connexion avec le profil mémorisé.
pub fn switch_to(app: &mut App, ctx: &egui::Context, key: &str) {
    crate::ui::remote::disconnect_now(app);
    crate::ui::remote::connect_saved(app, ctx, &[key.to_string()]);
}
