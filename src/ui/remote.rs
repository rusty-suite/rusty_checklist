//! Page « Serveurs » : se connecter à un serveur Rusty Checklist (trouvé sur le réseau ou
//! adresse saisie), confirmer son empreinte au premier contact, puis voir **mes checklists**
//! et les dossiers, chercher une checklist, et ouvrir une liste dans un onglet du programme
//! (mode client : les modifications partent au serveur). Mêmes états que la page web :
//! à commencer, en cours, partagée. Le site peut aussi s'ouvrir dans le navigateur.
//!
//! Les appels réseau tournent dans un fil séparé ; la page relève leurs résultats.

use crate::app::App;
use crate::protocol::{Browse, Home, ListData, RemoteEntry, Search};
use crate::remote::{self, Connection, RemoteError};
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text, Tone};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

/// Résultat d'un appel réseau de la page.
enum Task {
    Probed { base: String, fingerprint: Result<String, RemoteError> },
    Connected(Result<Connection, RemoteError>),
    Loaded(Result<(Home, Browse), RemoteError>),
    Opened(Result<ListData, RemoteError>),
    Searched(Result<Search, RemoteError>),
    /// Action d'un menu (renommer, se retirer, supprimer) : clé du message de réussite.
    Acted(Result<(), RemoteError>, &'static str),
    /// Fichiers envoyés comme modèles : (envoyés, refusés).
    Imported(usize, usize),
}

/// Action du menu du clic droit d'une liste.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryAction {
    Rename,
    Leave,
    Remove,
}

/// Fenêtre ouverte par le menu : renommer (nom saisi) ou confirmer (case « je confirme »).
#[derive(Clone, Debug)]
pub(crate) enum EntryDialog {
    Rename { path: String, name: String },
    Confirm { action: EntryAction, path: String, name: String, checked: bool },
}

/// État de la page (pas enregistré, sauf l'adresse et le compte dans les réglages).
#[derive(Default)]
pub struct RemoteUi {
    pub address: String,
    pub user: String,
    pub password: String,
    pub conn: Option<Arc<Connection>>,
    pub(crate) home: Home,
    pub(crate) browse: Browse,
    task: Option<Receiver<Task>>,
    pub(crate) error: Option<String>,
    /// Premier contact : empreinte à confirmer (adresse, empreinte, empreinte annoncée).
    trust: Option<(String, String, Option<String>)>,
    /// Certificat changé depuis la dernière connexion (serveur réinstallé ?) : (adresse,
    /// ancienne empreinte, nouvelle, empreinte annoncée sur le réseau local). Rien n'est
    /// envoyé tant que la personne ne l'a pas acceptée.
    changed: Option<(String, String, String, Option<String>)>,
    /// Case « je suis sûr » cochée pour le certificat changé.
    changed_sure: bool,
    /// Serveur mémorisé à retirer (confirmation en deux clics).
    forget_ask: Option<String>,
    /// Dernière lecture des listes (relues seules toutes les 15 s quand la page est ouverte).
    loaded_at: f64,
    /// Recherche saisie et ses derniers résultats.
    pub(crate) search: String,
    pub(crate) results: Option<Search>,
    /// Fenêtre du menu du clic droit en cours.
    pub(crate) dialog: Option<EntryDialog>,
    /// « Rester connecté » coché dans le formulaire.
    pub remember: bool,
    /// Mot de passe de la connexion en cours, gardé jusqu'à la réponse pour être mémorisé
    /// (chiffré) si elle réussit ; effacé ensuite.
    remember_pw: Option<String>,
    /// Reconnexion automatique déjà tentée dans cette session (une seule fois : après une
    /// déconnexion voulue ou un refus, on ne réessaie pas en boucle).
    auto_tried: bool,
    /// Connexion lancée par la reconnexion automatique (refus : mot de passe mémorisé oublié).
    auto_running: bool,
    /// Animation d'ouverture : logo et serveur, de la connexion jusqu'au résultat affiché.
    splash: Option<(rusty_ui::rusty_logo::Logo, String)>,
    /// Début de l'animation (horloge de l'interface) : « Arrêter » après `STOP_AFTER`.
    splash_at: f64,
    /// Serveur et empreinte de la connexion en cours (pour le second pas).
    connecting: Option<(String, String)>,
    /// Double authentification : (serveur, empreinte, jeton) en attente du code saisi.
    two_factor: Option<(String, String, String)>,
    code: String,
}

impl RemoteUi {
    pub fn busy(&self) -> bool {
        self.task.is_some()
    }

    /// Lance l'animation d'ouverture (logo en chargement) pour `server`.
    fn start_splash(&mut self, ctx: &egui::Context, server: &str) {
        let mut logo = rusty_ui::rusty_logo::Logo::new(rusty_ui::rusty_logo::LogoAnim::Launch);
        let now = ctx.input(|i| i.time);
        logo.start(now);
        self.splash = Some((logo, server.to_string()));
        self.splash_at = now;
    }

    /// Fin de la connexion : le logo montre la réussite ou l'échec, puis disparaît.
    fn end_splash(&mut self, ctx: &egui::Context, ok: bool) {
        if let Some((logo, _)) = self.splash.as_mut() {
            logo.finish(ok, ctx.input(|i| i.time));
        }
    }

    fn run(&mut self, ctx: &egui::Context, f: impl FnOnce() -> Task + Send + 'static) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
        self.task = Some(rx);
        self.error = None;
    }

    /// Recharge l'accueil et le dossier affiché.
    pub fn reload(&mut self, ctx: &egui::Context) {
        let Some(conn) = self.conn.clone() else { return };
        if self.task.is_some() {
            return;
        }
        self.loaded_at = ctx.input(|i| i.time);
        let path = self.browse.path.clone();
        self.run(ctx, move || Task::Loaded(conn.home().and_then(|h| conn.browse(&path).map(|b| (h, b)))));
    }

    pub(crate) fn navigate(&mut self, ctx: &egui::Context, path: String) {
        let Some(conn) = self.conn.clone() else { return };
        self.run(ctx, move || Task::Loaded(conn.home().and_then(|h| conn.browse(&path).map(|b| (h, b)))));
    }

    pub(crate) fn search(&mut self, ctx: &egui::Context) {
        let Some(conn) = self.conn.clone() else { return };
        let q = self.search.trim().to_string();
        if q.is_empty() {
            self.results = None;
            return;
        }
        self.run(ctx, move || Task::Searched(conn.search(&q)));
    }

    /// Envoie des fichiers Markdown locaux dans le dossier affiché (un par un, en arrière-plan).
    pub fn upload(&mut self, ctx: &egui::Context, files: Vec<std::path::PathBuf>) {
        let Some(conn) = self.conn.clone() else { return };
        let parent = self.browse.path.clone();
        let files: Vec<_> = files.into_iter().filter(|f| is_markdown(f)).collect();
        if files.is_empty() || self.task.is_some() {
            return;
        }
        self.run(ctx, move || {
            let (mut sent, mut refused) = (0, 0);
            for f in files {
                let name = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let ok = std::fs::read_to_string(&f).ok().filter(|t| !t.trim().is_empty() && t.len() <= IMPORT_MAX).is_some_and(|text| conn.import(&parent, &name, &text).is_ok());
                if ok {
                    sent += 1;
                } else {
                    refused += 1;
                }
            }
            Task::Imported(sent, refused)
        });
    }

    /// Ouvre la fenêtre d'une action du menu (renommer, ou confirmer se retirer / supprimer).
    pub(crate) fn ask(&mut self, action: EntryAction, e: &RemoteEntry) {
        self.dialog = Some(match action {
            EntryAction::Rename => EntryDialog::Rename { path: e.path.clone(), name: e.name.clone() },
            a => EntryDialog::Confirm { action: a, path: e.path.clone(), name: e.name.clone(), checked: false },
        });
    }

    /// Crée un dossier dans `parent` puis relit les listes.
    pub(crate) fn create_folder(&mut self, ctx: &egui::Context, parent: String, name: String) {
        let Some(conn) = self.conn.clone() else { return };
        self.run(ctx, move || Task::Acted(conn.create_folder(&parent, &name).map(|_| ()), "files.folder_created"));
    }

    pub(crate) fn open(&mut self, ctx: &egui::Context, path: String) {
        let Some(conn) = self.conn.clone() else { return };
        self.run(ctx, move || Task::Opened(conn.list(&path)));
    }
}

/// Taille maximale d'un fichier envoyé (comme l'import web).
const IMPORT_MAX: usize = 200_000;

/// Fichier Markdown (ou texte) envoyable comme modèle.
pub fn is_markdown(p: &std::path::Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["md", "markdown", "txt"].contains(&e.to_ascii_lowercase().as_str()))
}

/// Texte d'une erreur réseau.
pub fn error_text(lang: &crate::lang::Lang, e: &RemoteError) -> String {
    match e {
        RemoteError::Certificate { .. } => lang.t("remote.err_certificate"),
        RemoteError::Login => lang.t("remote.err_login"),
        RemoteError::Session => lang.t("remote.err_session"),
        RemoteError::Forbidden => lang.t("web.msg_refused"),
        RemoteError::NotFound => lang.t("web.msg_missing"),
        RemoteError::Refused(r) => lang.t(&format!("web.msg_{}", if r.error.is_empty() { "error" } else { &r.error })),
        RemoteError::Network(detail) => format!("{} ({detail})", lang.t("remote.err_network")),
        RemoteError::TwoFactor(_) => lang.t("remote.code_needed"),
        RemoteError::Conflict => lang.t("remote.err_conflict"),
        RemoteError::Version(v) => match v.message_key() {
            Some((key, version)) => lang.tf(key, &[("version", version)]),
            None => lang.t("web.msg_error"),
        },
    }
}

/// Relève le résultat d'un appel réseau terminé.
/// Renommage envoyé au serveur : (onglet, nom, résultat).
pub type RenameResult = (u64, String, Result<(), RemoteError>);

/// Checklist de travail tout juste créée depuis un modèle (onglet, nom en cours de saisie).
pub struct RenamePrompt {
    pub doc: u64,
    pub name: String,
}

/// Fenêtre « Nommer votre checklist de travail » : le nom proposé (modèle + date) peut être
/// gardé ou changé ; le nouveau nom part au serveur.
pub fn rename_dialog(app: &mut App, ctx: &egui::Context) {
    if let Some(rx) = &app.rename_rx {
        if let Ok((doc, name, result)) = rx.try_recv() {
            app.rename_rx = None;
            match result {
                Ok(()) => {
                    if let Some(link) = app.docs.iter_mut().find(|d| d.id == doc).and_then(|d| d.remote.as_mut()) {
                        link.name = name.clone();
                    }
                    app.toasts.push(Tone::Success, app.lang.t("remote.renamed"), name);
                }
                Err(e) => {
                    app.toasts.push(Tone::Error, app.lang.t("remote.rename_failed"), error_text(&app.lang, &e));
                }
            }
        }
    }
    let Some(prompt) = app.rename_prompt.as_mut() else { return };
    let lang = app.lang.clone();
    let mut open = true;
    let mut choice: Option<bool> = None;
    let mut enter = false;
    ui_kit::dialog(
        ctx,
        "rename_working",
        ui_kit::icons::phosphor::PENCIL_SIMPLE,
        &lang.t("remote.rename_title"),
        &mut open,
        |ui| {
            ui.label(Text::Body.rich(lang.t("remote.rename_text")).color(tk::TEXT_SECONDARY));
            let r = ui.add(egui::TextEdit::singleline(&mut prompt.name).char_limit(120).desired_width(320.0));
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                enter = true;
            }
        },
        |ui| {
            if ui_kit::button(ui, &lang.t("remote.rename_ok"), ButtonKind::Primary).clicked() {
                choice = Some(true);
            }
            if ui_kit::button(ui, &lang.t("remote.rename_keep"), ButtonKind::Quiet).clicked() {
                choice = Some(false);
            }
        },
    );
    if enter {
        choice = Some(true);
    }
    if !open {
        choice = Some(false);
    }
    let Some(rename) = choice else { return };
    let Some(prompt) = app.rename_prompt.take() else { return };
    let name = prompt.name.trim().to_string();
    if !rename || name.is_empty() {
        return;
    }
    let Some(link) = app.docs.iter().find(|d| d.id == prompt.doc).and_then(|d| d.remote.as_ref()) else { return };
    let (conn, path, doc) = (link.conn.clone(), link.path.clone(), prompt.doc);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let r = conn.rename(&path, &name);
        let _ = tx.send((doc, name, r));
    });
    app.rename_rx = Some(rx);
}

pub fn poll(app: &mut App, ctx: &egui::Context) {
    auto_connect(app, ctx);
    let Some(rx) = &app.remote_ui.task else { return };
    let Ok(task) = rx.try_recv() else { return };
    app.remote_ui.task = None;
    let lang = app.lang.clone();
    match task {
        Task::Probed { base, fingerprint } => match fingerprint {
            Ok(fp) => {
                let key = remote::host_key(&base);
                // Connexion mémorisée : identifiants du profil qui a répondu.
                if app.remote_ui.auto_running && !load_saved(app, &base) {
                    app.remote_ui.end_splash(ctx, false);
                    app.remote_ui.auto_running = false;
                    return;
                }
                match app.settings.known_servers.get(&key) {
                    Some(known) if known.eq_ignore_ascii_case(&fp) => login(app, ctx, base, fp),
                    // Empreinte différente de celle déjà connue (serveur réinstallé, ou usurpé) :
                    // rien n'est envoyé ; la personne compare et décide (voir `connect_form`).
                    Some(old) => {
                        let old = old.clone();
                        app.remote_ui.end_splash(ctx, false);
                        app.remote_ui.auto_running = false;
                        let announced = app.discovery.found.iter().find(|r| r.urls.iter().any(|u| remote::host_key(&remote::normalize(u)) == key)).map(|r| r.fingerprint.clone());
                        app.remote_ui.changed = Some((base, old, fp, announced));
                        app.remote_ui.changed_sure = false;
                    }
                    None => {
                        app.remote_ui.splash = None;
                        let announced = app.discovery.found.iter().find(|r| r.urls.iter().any(|u| remote::host_key(&remote::normalize(u)) == key)).map(|r| r.fingerprint.clone());
                        app.remote_ui.trust = Some((base, fp, announced));
                    }
                }
            }
            Err(e) => {
                app.remote_ui.end_splash(ctx, false);
                app.remote_ui.auto_running = false;
                app.remote_ui.password.clear();
                app.remote_ui.error = Some(error_text(&lang, &e));
            }
        },
        Task::Connected(result) => match result {
            Ok(conn) => {
                app.remote_ui.end_splash(ctx, true);
                app.remote_ui.auto_running = false;
                app.remote_ui.two_factor = None;
                app.remote_ui.code.clear();
                // « Rester connecté » : mot de passe chiffré pour ce compte sur ce poste.
                if let Some(pw) = app.remote_ui.remember_pw.take() {
                    match rusty_core::secret::protect(&pw) {
                        Ok(secret) => {
                            app.settings.saved_logins.insert(remote::host_key(&conn.base), crate::app::SavedLogin { user: conn.user.clone(), secret });
                        }
                        Err(e) => log::warn!("Connexion non mémorisée : {e}"),
                    }
                }
                app.remote_ui.password.clear();
                app.settings.last_server = app.remote_ui.address.clone();
                app.settings.last_user = conn.user.clone();
                app.save_settings();
                app.remote_ui.conn = Some(Arc::new(conn));
                // Connecté : l'explorateur passe sur le serveur (« Mes listes »).
                app.files.connected();
                app.section = crate::app::Section::Files;
                app.remote_ui.browse = Browse::default();
                app.remote_ui.reload(ctx);
            }
            // Mot de passe accepté, double authentification active : le code est demandé (le
            // mot de passe à mémoriser est gardé jusqu'à la réussite du second pas).
            Err(RemoteError::TwoFactor(token)) => {
                app.remote_ui.splash = None;
                app.remote_ui.auto_running = false;
                app.remote_ui.password.clear();
                if let Some((base, fp)) = app.remote_ui.connecting.clone() {
                    app.remote_ui.two_factor = Some((base, fp, token));
                }
                app.remote_ui.code.clear();
            }
            // Code faux pendant le second pas : on peut réessayer (jeton encore valable).
            Err(RemoteError::Login) if app.remote_ui.two_factor.is_some() => {
                app.remote_ui.end_splash(ctx, false);
                app.remote_ui.code.clear();
                app.remote_ui.error = Some(lang.t("remote.code_wrong"));
            }
            Err(e) => {
                app.remote_ui.end_splash(ctx, false);
                app.remote_ui.remember_pw = None;
                app.remote_ui.password.clear();
                app.remote_ui.two_factor = None;
                // Mot de passe mémorisé refusé (changé sur le serveur) : oublié, à ressaisir.
                if std::mem::take(&mut app.remote_ui.auto_running) && matches!(e, RemoteError::Login) {
                    let base = remote::normalize(&app.remote_ui.address);
                    forget(app, &base);
                    app.remote_ui.error = Some(lang.t("remote.saved_invalid"));
                } else {
                    app.remote_ui.error = Some(error_text(&lang, &e));
                }
            }
        },
        Task::Loaded(result) => match result {
            Ok((home, browse)) => {
                app.remote_ui.home = home;
                app.remote_ui.browse = browse;
            }
            Err(RemoteError::Session) => disconnect(app, Some(lang.t("remote.err_session"))),
            Err(e) => app.remote_ui.error = Some(error_text(&lang, &e)),
        },
        Task::Imported(sent, refused) => {
            let mut text = lang.t("web.import_done").replace("{n}", &sent.to_string());
            if refused > 0 {
                text = format!("{text} {}", lang.t("web.import_failed").replace("{n}", &refused.to_string()));
            }
            app.toasts.push(if refused == 0 { Tone::Success } else { Tone::Warning }, lang.t("remote.uploaded"), text);
            app.remote_ui.reload(ctx);
        }
        Task::Acted(result, done) => match result {
            Ok(()) => {
                app.toasts.push(Tone::Success, lang.t(done), String::new());
                app.remote_ui.reload(ctx);
            }
            Err(e) => app.remote_ui.error = Some(error_text(&lang, &e)),
        },
        Task::Searched(result) => match result {
            Ok(s) => app.remote_ui.results = Some(s),
            Err(RemoteError::Session) => disconnect(app, Some(lang.t("remote.err_session"))),
            Err(e) => app.remote_ui.error = Some(error_text(&lang, &e)),
        },
        Task::Opened(result) => match result {
            Ok(data) => {
                if let Some(conn) = app.remote_ui.conn.clone() {
                    app.open_remote(conn, &data);
                }
            }
            Err(e) => {
                app.remote_ui.error = Some(error_text(&lang, &e));
                // Plus d'accès ou liste supprimée : les listes affichées sont relues.
                if matches!(e, RemoteError::Forbidden | RemoteError::NotFound) {
                    app.remote_ui.reload(ctx);
                }
            }
        },
    }
}

fn login(app: &mut App, ctx: &egui::Context, base: String, fp: String) {
    let (user, password) = (app.remote_ui.user.trim().to_string(), app.remote_ui.password.clone());
    app.remote_ui.remember_pw = app.remote_ui.remember.then(|| password.clone());
    app.remote_ui.connecting = Some((base.clone(), fp.clone()));
    if app.remote_ui.splash.is_none() {
        app.remote_ui.start_splash(ctx, &remote::host_key(&base));
    }
    app.remote_ui.run(ctx, move || Task::Connected(remote::connect(&base, &fp, &user, &password)));
}

/// Une fois par session : connexion mémorisée, lancée seule. Le dernier serveur utilisé
/// d'abord ; s'il ne répond pas, le premier autre profil joignable (voir `ui::servers`).
fn auto_connect(app: &mut App, ctx: &egui::Context) {
    if app.remote_ui.auto_tried || app.remote_ui.conn.is_some() || app.remote_ui.busy() {
        return;
    }
    // La mise à jour du programme d'abord, la connexion ensuite.
    if !app.ready_to_connect(ctx.input(|i| i.time)) {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        return;
    }
    app.remote_ui.auto_tried = true;
    // Pas de réseau : rien à chercher, on le dit tout de suite.
    if !crate::ui::servers::profiles(app).is_empty() && !crate::discovery::has_network() {
        app.toasts.push(Tone::Warning, app.lang.t("remote.no_network"), app.lang.t("remote.no_network_text"));
        return;
    }
    let keys: Vec<String> = crate::ui::servers::profiles(app).into_iter().map(|p| p.key).collect();
    connect_saved(app, ctx, &keys);
}

/// Connexion avec un profil mémorisé : les profils `keys` sont sondés dans l'ordre et le
/// premier qui répond est utilisé (identifiants lus à ce moment, voir `poll`). Seulement les
/// serveurs dont l'empreinte est déjà confirmée : jamais de mot de passe envoyé à un inconnu.
pub fn connect_saved(app: &mut App, ctx: &egui::Context, keys: &[String]) {
    let keys: Vec<String> = keys.iter().filter(|k| app.settings.saved_logins.contains_key(*k) && app.settings.known_servers.contains_key(*k)).cloned().collect();
    let Some(first) = keys.first().cloned() else { return };
    app.remote_ui.auto_running = true;
    app.remote_ui.error = None;
    app.remote_ui.start_splash(ctx, &first);
    app.remote_ui.run(ctx, move || {
        let mut last = None;
        for k in &keys {
            let base = remote::normalize(k);
            match remote::probe(&base) {
                Ok(fp) => return Task::Probed { base, fingerprint: Ok(fp) },
                Err(e) => last = Some(e),
            }
        }
        Task::Probed { base: remote::normalize(&first), fingerprint: Err(last.unwrap_or(RemoteError::NotFound)) }
    });
}

/// Identifiants mémorisés du serveur `base` placés dans le formulaire (mot de passe
/// déchiffré pour cette connexion seulement) ; `false` s'ils sont illisibles.
fn load_saved(app: &mut App, base: &str) -> bool {
    let key = remote::host_key(base);
    let Some(saved) = app.settings.saved_logins.get(&key).cloned() else { return false };
    let Ok(password) = rusty_core::secret::unprotect(&saved.secret) else {
        // Secret illisible (autre poste, autre compte) : on l'oublie, le formulaire reste.
        app.settings.saved_logins.remove(&key);
        app.save_settings();
        return false;
    };
    app.remote_ui.address = base.to_string();
    app.remote_ui.user = saved.user;
    app.remote_ui.password = password;
    app.remote_ui.remember = true;
    true
}

/// Retire la connexion mémorisée du serveur `base`.
fn forget(app: &mut App, base: &str) {
    if app.settings.saved_logins.remove(&remote::host_key(base)).is_some() {
        app.save_settings();
    }
}

/// Animation d'ouverture : logo de l'application au centre de la fenêtre pendant la
/// connexion, puis la réussite (ou l'échec) avant de laisser place aux listes.
pub fn splash(app: &mut App, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    let Some((logo, server)) = app.remote_ui.splash.as_mut() else { return };
    if !logo.showing(now) {
        app.remote_ui.splash = None;
        return;
    }
    let text = app.lang.tf("remote.connecting", &[("server", server)]);
    let (busy, started, stop) = (app.remote_ui.task.is_some(), app.remote_ui.splash_at, app.lang.t("remote.stop"));
    let mut cancel = false;
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("remote_splash")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        // Voile sur toute la fenêtre : rien n'est cliquable pendant l'ouverture.
        let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
        ui.painter().rect_filled(rect, 0.0, tk::BG_WINDOW.gamma_multiply(0.94));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_center_size(rect.center(), egui::vec2(360.0, 200.0))).layout(egui::Layout::top_down(egui::Align::Center)));
        rusty_ui::rusty_logo::ui::logo(&mut child, logo, 96.0);
        child.add_space(tk::SPACE_3);
        child.label(Text::Body.rich(text).color(tk::TEXT_SECONDARY));
        // Rien après quelques secondes : on peut arrêter la recherche et travailler en local.
        if busy && now - started > STOP_AFTER {
            child.add_space(tk::SPACE_3);
            if ui_kit::button(&mut child, &stop, ButtonKind::Secondary).clicked() {
                cancel = true;
            }
        }
    });
    if cancel {
        // Le fil en cours se termine seul ; son résultat n'est plus attendu.
        app.remote_ui.task = None;
        app.remote_ui.auto_running = false;
        app.remote_ui.connecting = None;
        app.remote_ui.splash = None;
        app.toasts.push(Tone::Info, app.lang.t("remote.stopped"), String::new());
    }
    ctx.request_repaint();
}

/// Délai avant de proposer « Arrêter » pendant une connexion (secondes).
const STOP_AFTER: f64 = 3.0;

/// Déconnexion demandée (voyant de la barre d'outils, changement de profil) : l'explorateur
/// repasse sur ce poste.
pub fn disconnect_now(app: &mut App) {
    disconnect(app, None);
}

fn disconnect(app: &mut App, message: Option<String>) {
    // Plus de serveur : l'explorateur passe automatiquement en local.
    app.files.server = false;
    if app.section == crate::app::Section::Admin {
        app.section = crate::app::Section::Remote;
    }
    app.remote_ui.conn = None;
    app.remote_ui.home = Home::default();
    app.remote_ui.browse = Browse::default();
    app.remote_ui.results = None;
    app.remote_ui.error = message;
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    ui.label(Text::Title.rich(lang.t("remote.title")).color(tk::TEXT_PRIMARY));
    ui.label(Text::Body.rich(lang.t("remote.intro")).color(tk::TEXT_SECONDARY));
    ui.add_space(tk::SPACE_3);
    if let Some(e) = app.remote_ui.error.clone() {
        ui_kit::banner(ui, Tone::Error, &e, None);
    }
    if app.remote_ui.conn.is_none() {
        connect_form(app, ui);
    } else {
        connected(app, ui);
    }
}

fn connect_form(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    if app.remote_ui.address.is_empty() && !app.settings.last_server.is_empty() {
        app.remote_ui.address = app.settings.last_server.clone();
        app.remote_ui.user = app.settings.last_user.clone();
        app.remote_ui.remember = app.settings.saved_logins.contains_key(&remote::host_key(&remote::normalize(&app.settings.last_server)));
    }
    // Double authentification : code de l'application d'authentification.
    if let Some((base, fp, token)) = app.remote_ui.two_factor.clone() {
        let mut send = false;
        let mut cancel = false;
        ui_kit::card(ui, |ui| {
            ui.label(Text::LabelStrong.rich(lang.t("remote.code_title")).color(tk::TEXT_PRIMARY));
            ui.label(Text::Body.rich(lang.t("remote.code_help")).color(tk::TEXT_SECONDARY));
            ui.horizontal_wrapped(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut app.remote_ui.code).desired_width(120.0).char_limit(7).hint_text("123456"));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if app.remote_ui.busy() {
                    ui.spinner();
                } else if ui_kit::button(ui, &lang.t("remote.connect"), ButtonKind::Primary).clicked() || enter {
                    send = !app.remote_ui.code.trim().is_empty();
                }
                if ui_kit::button(ui, &lang.t("web.cancel"), ButtonKind::Quiet).clicked() {
                    cancel = true;
                }
            });
        });
        if cancel {
            app.remote_ui.two_factor = None;
            app.remote_ui.remember_pw = None;
        } else if send {
            let code = app.remote_ui.code.trim().to_string();
            app.remote_ui.start_splash(ui.ctx(), &remote::host_key(&base));
            app.remote_ui.run(ui.ctx(), move || Task::Connected(remote::connect_code(&base, &fp, &token, &code)));
        }
        return;
    }
    // Certificat changé : comparaison et accord explicite avant tout envoi.
    if let Some((base, old, new, announced)) = app.remote_ui.changed.clone() {
        ui_kit::card(ui, |ui| {
            ui.label(Text::LabelStrong.rich(lang.t("remote.changed_title")).color(tk::TEXT_PRIMARY));
            ui_kit::banner(ui, Tone::Warning, &lang.tf("remote.changed_text", &[("server", &base)]), None);
            ui.label(Text::Caption.rich(lang.t("remote.changed_old")).color(tk::TEXT_MUTED));
            ui_kit::copy_value(ui, "remote_fp_old", &old);
            ui.label(Text::Caption.rich(lang.t("remote.changed_new")).color(tk::TEXT_MUTED));
            ui_kit::copy_value(ui, "remote_fp_new", &new);
            match &announced {
                Some(a) if a.eq_ignore_ascii_case(&new) => ui_kit::banner(ui, Tone::Success, &lang.t("remote.trust_announced_same"), None),
                Some(_) => ui_kit::banner(ui, Tone::Error, &lang.t("remote.trust_announced_diff"), None),
                None => {
                    ui.label(Text::Caption.rich(lang.t("remote.trust_check")).color(tk::TEXT_MUTED));
                }
            }
            ui.checkbox(&mut app.remote_ui.changed_sure, lang.t("remote.changed_sure"));
            ui.horizontal_wrapped(|ui| {
                let sure = app.remote_ui.changed_sure;
                if ui.add_enabled(sure, egui::Button::new(lang.t("remote.changed_trust"))).clicked() {
                    app.settings.known_servers.insert(remote::host_key(&base), new.clone());
                    app.save_settings();
                    app.remote_ui.changed = None;
                    login(app, ui.ctx(), base.clone(), new.clone());
                }
                if ui_kit::button(ui, &lang.t("web.cancel"), ButtonKind::Quiet).clicked() {
                    app.remote_ui.changed = None;
                    app.remote_ui.password.clear();
                }
            });
        });
        return;
    }
    // Premier contact : l'empreinte est montrée avant d'envoyer le mot de passe.
    if let Some((base, fp, announced)) = app.remote_ui.trust.clone() {
        ui_kit::card(ui, |ui| {
            ui.label(Text::LabelStrong.rich(lang.t("remote.trust_title")).color(tk::TEXT_PRIMARY));
            ui.label(Text::Body.rich(lang.tf("remote.trust_text", &[("server", &base)])).color(tk::TEXT_SECONDARY));
            ui_kit::copy_value(ui, "remote_fp", &fp);
            match &announced {
                Some(a) if a.eq_ignore_ascii_case(&fp) => ui_kit::banner(ui, Tone::Success, &lang.t("remote.trust_announced_same"), None),
                Some(_) => ui_kit::banner(ui, Tone::Error, &lang.t("remote.trust_announced_diff"), None),
                None => {
                    ui.label(Text::Caption.rich(lang.t("remote.trust_check")).color(tk::TEXT_MUTED));
                }
            }
            ui.horizontal(|ui| {
                if ui_kit::button(ui, &lang.t("remote.trust_ok"), ButtonKind::Primary).clicked() {
                    app.settings.known_servers.insert(remote::host_key(&base), fp.clone());
                    app.save_settings();
                    app.remote_ui.trust = None;
                    login(app, ui.ctx(), base.clone(), fp.clone());
                }
                if ui_kit::button(ui, &lang.t("web.cancel"), ButtonKind::Quiet).clicked() {
                    app.remote_ui.trust = None;
                }
            });
        });
        return;
    }
    // Serveurs mémorisés : se connecter à l'un d'eux, ou le retirer (identifiants et
    // empreinte oubliés : la prochaine connexion redemandera de confirmer le certificat).
    let saved = crate::ui::servers::profiles(app);
    if !saved.is_empty() {
        let mut connect: Option<String> = None;
        let mut remove: Option<String> = None;
        ui_kit::card(ui, |ui| {
            ui.label(Text::LabelStrong.rich(lang.t("remote.saved_title")).color(tk::TEXT_PRIMARY));
            for p in &saved {
                ui.horizontal_wrapped(|ui| {
                    let (dot, color) = match p.reachable {
                        Some(true) => ("●", tk::SUCCESS),
                        Some(false) => ("●", tk::DANGER),
                        None => ("○", tk::TEXT_MUTED),
                    };
                    ui.label(Text::Body.rich(dot).color(color));
                    ui.label(Text::Body.rich(format!("{} — {}", p.key, p.user)).color(tk::TEXT_SECONDARY));
                    if ui_kit::button(ui, &lang.t("remote.saved_connect"), ButtonKind::Secondary).clicked() {
                        connect = Some(p.key.clone());
                    }
                    let asking = app.remote_ui.forget_ask.as_deref() == Some(p.key.as_str());
                    let label = lang.t(if asking { "remote.saved_remove_confirm" } else { "remote.saved_remove" });
                    if ui_kit::button(ui, &label, if asking { ButtonKind::Destructive } else { ButtonKind::Quiet }).clicked() {
                        if asking {
                            remove = Some(p.key.clone());
                        } else {
                            app.remote_ui.forget_ask = Some(p.key.clone());
                        }
                    }
                });
            }
        });
        if let Some(key) = remove {
            app.settings.saved_logins.remove(&key);
            app.settings.known_servers.remove(&key);
            if remote::host_key(&remote::normalize(&app.settings.last_server)) == key {
                app.settings.last_server.clear();
            }
            app.save_settings();
            app.remote_ui.forget_ask = None;
            app.toasts.push(Tone::Success, lang.t("remote.saved_removed"), key);
        }
        if let Some(key) = connect {
            app.remote_ui.forget_ask = None;
            connect_saved(app, ui.ctx(), &[key]);
        }
        ui.add_space(tk::SPACE_2);
    }
    ui_kit::card(ui, |ui| {
        // Serveurs trouvés sur le réseau : un clic remplit l'adresse.
        app.discovery.poll();
        if !app.discovery.done && !app.discovery.searching() {
            app.discovery.start(ui.ctx());
        }
        if !app.discovery.found.is_empty() {
            ui.label(Text::Label.rich(lang.t("server.network")).color(tk::TEXT_SECONDARY));
            ui.horizontal_wrapped(|ui| {
                for r in app.discovery.found.clone() {
                    if let Some(url) = r.urls.first() {
                        if ui_kit::button(ui, &r.name, ButtonKind::Secondary).on_hover_text(url).clicked() {
                            app.remote_ui.address = remote::normalize(url);
                        }
                    }
                }
            });
        }
        ui_kit::setting_row(ui, &lang.t("remote.address"), None, |ui| {
            ui.add(egui::TextEdit::singleline(&mut app.remote_ui.address).desired_width(260.0).hint_text("https://poste.local:8445"));
        });
        ui_kit::setting_row(ui, &lang.t("web.user"), None, |ui| {
            ui.add(egui::TextEdit::singleline(&mut app.remote_ui.user).desired_width(200.0).char_limit(64));
        });
        ui_kit::setting_row(ui, &lang.t("web.password"), None, |ui| {
            ui_kit::password_field(ui, &mut app.remote_ui.password, None, None);
        });
        ui_kit::setting_row(ui, &lang.t("remote.remember"), Some(&lang.t("remote.remember_help")), |ui| {
            let text = lang.t(if app.remote_ui.remember { "settings.on" } else { "settings.off" });
            ui_kit::slider2(ui, &mut app.remote_ui.remember, &text);
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if app.remote_ui.busy() {
                ui.spinner();
            } else if ui_kit::button(ui, &lang.t("remote.connect"), ButtonKind::Primary).clicked() && !app.remote_ui.address.trim().is_empty() {
                if !crate::discovery::has_network() {
                    app.remote_ui.error = Some(lang.t("remote.no_network_text"));
                    return;
                }
                let base = remote::normalize(&app.remote_ui.address);
                app.remote_ui.address = base.clone();
                app.remote_ui.run(ui.ctx(), move || {
                    let fingerprint = remote::probe(&base);
                    Task::Probed { base, fingerprint }
                });
            }
        });
    });
}

fn connected(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    let Some(conn) = app.remote_ui.conn.clone() else { return };
    keep_fresh(app, ui.ctx());
    let mut open_web = false;
    ui_kit::card(ui, |ui| {
        // Texte sur sa propre ligne (qui passe à la ligne), boutons sur la suivante : le nom du
        // serveur, le compte et les textes plus longs de certaines langues (allemand…) ne
        // passent jamais sous les boutons.
        ui.horizontal_wrapped(|ui| {
            ui.label(ui_kit::icons::rich(ui_kit::icons::phosphor::CLOUD_CHECK, 18.0).color(tk::SUCCESS));
            ui.label(Text::Body.rich(lang.tf("remote.connected", &[("server", &remote::host_key(&conn.base)), ("user", &conn.user)])).color(tk::TEXT_PRIMARY));
        });
        ui.add_space(tk::SPACE_1);
        ui.horizontal_wrapped(|ui| {
            // Cloche : mêmes notifications que la vue web.
            crate::ui::bell::show(app, ui);
            if app.remote_ui.busy() {
                ui.spinner();
            } else if ui_kit::icon_button(ui, ui_kit::icons::phosphor::ARROW_CLOCKWISE, &lang.t("remote.refresh")).clicked() {
                app.remote_ui.reload(ui.ctx());
            }
            // Le même serveur dans le navigateur (gestion des partages, modèles…).
            // Déjà connecté dans le navigateur (ticket à usage unique).
            if ui_kit::button(ui, &lang.t("remote.open_site"), ButtonKind::Secondary).clicked() {
                open_web = true;
            }
            if app.settings.saved_logins.contains_key(&remote::host_key(&conn.base)) && ui_kit::button(ui, &lang.t("remote.forget"), ButtonKind::Quiet).clicked() {
                forget(app, &conn.base);
                app.toasts.push(Tone::Success, lang.t("remote.forgotten"), String::new());
            }
            if ui_kit::button(ui, &lang.t("remote.disconnect"), ButtonKind::Quiet).clicked() {
                disconnect(app, None);
            }
        });
    });
    if open_web {
        app.open_web("/");
    }
    if app.remote_ui.conn.is_none() {
        return;
    }
    // Les listes du serveur se parcourent dans Fichiers (même explorateur qu'en local).
    if ui_kit::button_icon(ui, ui_kit::icons::phosphor::FOLDER_OPEN, &lang.t("remote.browse_files"), ButtonKind::Primary).clicked() {
        app.files.connected();
        app.section = crate::app::Section::Files;
    }
    crate::ui::bell::list(app, ui);
    let ctx = ui.ctx().clone();
    entry_dialog(app, &ctx);
}

/// Listes relues seules toutes les 15 s tant qu'une vue du serveur est affichée : un accès
/// retiré ou une liste supprimée disparaît sans « Actualiser ».
pub fn keep_fresh(app: &mut App, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    if now - app.remote_ui.loaded_at > 15.0 && !app.remote_ui.busy() {
        app.remote_ui.reload(ctx);
    }
    ctx.request_repaint_after(std::time::Duration::from_secs(5));
}

/// Fenêtres du menu : renommer, ou confirmer (double validation : case puis bouton).
pub fn entry_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(dialog) = app.remote_ui.dialog.as_mut() else { return };
    let lang = app.lang.clone();
    let mut open = true;
    let mut go = false;
    let mut cancel = false;
    let (title, icon) = match dialog {
        EntryDialog::Rename { .. } => (lang.t("web.rename"), ui_kit::icons::phosphor::PENCIL_SIMPLE),
        EntryDialog::Confirm { action: EntryAction::Leave, .. } => (lang.t("web.leave"), ui_kit::icons::phosphor::SIGN_OUT),
        EntryDialog::Confirm { .. } => (lang.t("web.remove"), ui_kit::icons::phosphor::TRASH),
    };
    let mut enter = false;
    // Bouton principal : calculé avant la fenêtre (le contenu modifie la saisie).
    let ready = match &*dialog {
        EntryDialog::Rename { name, .. } => !name.trim().is_empty(),
        EntryDialog::Confirm { checked, .. } => *checked,
    };
    let (label, kind) = match &*dialog {
        EntryDialog::Rename { .. } => (lang.t("web.rename_save"), ButtonKind::Primary),
        EntryDialog::Confirm { action: EntryAction::Leave, .. } => (lang.t("web.leave_confirm"), ButtonKind::Destructive),
        EntryDialog::Confirm { .. } => (lang.t("web.remove_confirm"), ButtonKind::Destructive),
    };
    ui_kit::dialog(
        ctx,
        "remote_entry_dialog",
        icon,
        &title,
        &mut open,
        |ui| match dialog {
            EntryDialog::Rename { name, .. } => {
                let r = ui.add(egui::TextEdit::singleline(name).char_limit(120).desired_width(320.0));
                enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            }
            EntryDialog::Confirm { action, name, checked, .. } => {
                let warn = if *action == EntryAction::Leave { "web.leave_warning" } else { "web.remove_mine" };
                ui.label(Text::BodyStrong.rich(name.as_str()).color(tk::TEXT_PRIMARY));
                ui.label(Text::Body.rich(lang.t(warn)).color(tk::TEXT_SECONDARY));
                ui.checkbox(checked, lang.t("web.leave_check"));
            }
        },
        |ui| {
            if ui_kit::button_enabled(ui, ready, &label, kind).clicked() {
                go = true;
            }
            if ui_kit::button(ui, &lang.t("confirm.cancel"), ButtonKind::Quiet).clicked() {
                cancel = true;
            }
        },
    );
    if enter && matches!(dialog, EntryDialog::Rename { name, .. } if !name.trim().is_empty()) {
        go = true;
    }
    if !open || cancel {
        app.remote_ui.dialog = None;
        return;
    }
    if !go {
        return;
    }
    let Some(dialog) = app.remote_ui.dialog.take() else { return };
    let Some(conn) = app.remote_ui.conn.clone() else { return };
    match dialog {
        EntryDialog::Rename { path, name } => {
            let name = name.trim().to_string();
            app.remote_ui.run(ctx, move || Task::Acted(conn.rename(&path, &name), "remote.renamed"));
        }
        EntryDialog::Confirm { action: EntryAction::Leave, path, .. } => {
            app.remote_ui.run(ctx, move || Task::Acted(conn.leave(&path), "remote.left"));
        }
        EntryDialog::Confirm { path, .. } => {
            app.remote_ui.run(ctx, move || Task::Acted(conn.remove(&path), "remote.removed"));
        }
    }
}
