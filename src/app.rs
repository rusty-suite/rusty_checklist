//! État de Rusty Checklist : onglets ouverts, enregistrement automatique, tâches du kit
//! (réseau, langues, mise à jour vérifiée, signature) et châssis de la charte (menu
//! latéral, barre d'outils, barre d'état, fenêtres communes).

use crate::document::{OpenDoc, SaveOutcome};
use crate::export::{self, Format};
use crate::lang::{self, Lang};
use crate::model::State;
use rusty_core::settings::CommonSettings;
use rusty_core::update::{self, Release, UpdateStatus};
use rusty_ui::rusty_logo::{Logo, LogoAnim};
use rusty_ui::{self as ui_kit, Tone};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Identifiant (dossier portable, journal, dépôt, mises à jour).
pub const APP_ID: &str = "rusty_checklist";
pub const APP_NAME: &str = "Rusty Checklist";
pub const LICENSE: &str = env!("CARGO_PKG_LICENSE");
pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
pub const AUTHORS: &str = env!("CARGO_PKG_AUTHORS");

/// Argument de ligne de commande : fenêtre supplémentaire (voir `main`).
pub const NEW_WINDOW_ARG: &str = "--new-window";

/// Fichiers récents gardés.
const RECENT_MAX: usize = 12;

/// Agent HTTP générique (jamais d'information personnelle).
pub fn user_agent() -> String {
    format!("{APP_ID}/{VERSION}")
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub common: CommonSettings,
    /// Dernières checklists ouvertes (la plus récente d'abord).
    #[serde(default)]
    pub recent: Vec<PathBuf>,
    /// Affichage : liste à l'écran, feuille continue ou pages.
    #[serde(default)]
    pub view: crate::layout::ViewMode,
    /// Format du papier, orientation, marges (vues papier et export PDF).
    #[serde(default)]
    pub page: crate::layout::PageSetup,
    /// Réglages de l'ancien serveur intégré (versions ≤ 0.13), gardés tels quels : le
    /// programme `rusty_checklist_server` les reprend au premier démarrage. Jamais lus ici.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<toml::Value>,
    /// Révision des réglages d'affichage : permet de changer une valeur par défaut une fois
    /// pour les réglages déjà enregistrés (voir `App::migrate_settings`).
    #[serde(default)]
    pub layout_rev: u8,
    /// Serveurs déjà connus (hôte:port → empreinte du certificat), confirmés au premier contact.
    #[serde(default)]
    pub known_servers: std::collections::BTreeMap<String, String>,
    /// Dernière adresse de serveur et dernier compte utilisés (jamais le mot de passe).
    #[serde(default)]
    pub last_server: String,
    #[serde(default)]
    pub last_user: String,
    /// Connexions mémorisées (« Rester connecté »), par serveur (hôte:port) : compte et mot
    /// de passe chiffré pour ce compte sur ce poste (`rusty_core::secret`), jamais en clair.
    #[serde(default)]
    pub saved_logins: std::collections::BTreeMap<String, SavedLogin>,
}

/// Connexion mémorisée à un serveur.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct SavedLogin {
    pub user: String,
    /// Mot de passe chiffré (`rusty_core::secret::protect`).
    pub secret: String,
}

/// Révision actuelle des réglages d'affichage (1 : vue « Pages » par défaut).
const LAYOUT_REV: u8 = 1;

/// Manière de travailler sur la checklist ouverte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocMode {
    /// Cocher les cases, écrire les notes.
    Fill,
    /// Une rangée par ligne : type, texte, déplacer, ajouter, supprimer.
    Edit,
    /// Texte Markdown coloré, écrit directement.
    Text,
}

impl DocMode {
    pub const ALL: [DocMode; 3] = [DocMode::Fill, DocMode::Edit, DocMode::Text];

    pub fn key(self) -> &'static str {
        match self {
            DocMode::Fill => "editor.mode_fill",
            DocMode::Edit => "editor.mode_edit",
            DocMode::Text => "editor.mode_text",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Lists,
    Templates,
    Recent,
    /// Client : listes d'un serveur distant.
    Remote,
    /// Administration du serveur connecté (comptes, groupes, droits, dossiers) : visible
    /// seulement pour un compte administrateur.
    Admin,
}

/// Sections du menu : (section, clé de langue, icône).
pub const SECTIONS: [(Section, &str, &str); 5] = [
    (Section::Lists, "nav.lists", ui_kit::icons::phosphor::LIST_CHECKS),
    (Section::Templates, "nav.templates", ui_kit::icons::phosphor::CLIPBOARD_TEXT),
    (Section::Recent, "nav.recent", ui_kit::icons::phosphor::CLOCK_COUNTER_CLOCKWISE),
    (Section::Remote, "nav.remote", ui_kit::icons::phosphor::CLOUD),
    (Section::Admin, "nav.admin", ui_kit::icons::phosphor::USERS_THREE),
];

/// Question en attente.
#[derive(Clone, Debug, PartialEq)]
pub enum Confirm {
    /// Le fichier de l'onglet a changé sur le disque : relire ou écraser.
    Conflict(usize),
    /// Remettre toutes les cases à vide.
    Reset(usize),
}

pub struct App {
    pub lang: Lang,
    pub work_dir: PathBuf,
    pub settings: Settings,
    pub logo: Logo,
    pub toasts: ui_kit::Toasts,
    pub zones: ui_kit::Zones,
    pub key_help: ui_kit::KeyHelp,
    pub signature: ui_kit::SignatureBadge,
    signature_rx: Option<Receiver<ui_kit::SignatureBadge>>,
    pub show_language: bool,
    pub show_settings: bool,
    pub show_update: bool,
    pub online: Option<bool>,
    net_rx: Option<Receiver<bool>>,
    lang_rx: Option<Receiver<Result<usize, String>>>,
    pub update: Option<Release>,
    update_rx: Option<Receiver<UpdateStatus>>,
    update_manual: bool,
    pub install_rx: Option<Receiver<Result<(), String>>>,
    args_rx: Receiver<Vec<String>>,

    pub section: Section,
    pub docs: Vec<OpenDoc>,
    pub active: usize,
    /// Filtre d'affichage des cases (`None` : tout).
    pub filter: Option<State>,
    /// Modèles d'exemple (copie intégrée ou relue depuis le dépôt).
    pub templates: Vec<crate::templates::Template>,
    templates_rx: Option<Receiver<Result<usize, String>>>,
    /// Page des modèles : toutes les langues, ou seulement celle de l'interface.
    pub templates_all_languages: bool,
    /// Page Administration (serveur connecté, compte administrateur).
    pub admin_ui: crate::ui::admin::AdminUi,
    /// « Enregistrer sur le serveur » (connecté : jamais sur le disque).
    pub server_save: crate::ui::server_save::ServerSave,
    /// Cloche de notifications du serveur connecté.
    pub bell: crate::ui::bell::Bell,
    /// Client : connexion à un serveur et listes distantes.
    pub remote_ui: crate::ui::remote::RemoteUi,
    /// Checklist de travail tout juste créée depuis un modèle : nom proposé, à confirmer.
    pub rename_prompt: Option<crate::ui::remote::RenamePrompt>,
    /// Renommage envoyé au serveur : (onglet, nom, résultat).
    pub rename_rx: Option<Receiver<crate::ui::remote::RenameResult>>,
    /// Envois d'instructions en cours (onglet, résultat) et relectures (onglet, liste lue).
    syncs: Vec<(u64, Receiver<crate::remote::SyncResult>)>,
    fetches: Vec<(u64, Receiver<Result<crate::protocol::ListData, crate::remote::RemoteError>>)>,
    last_refresh: f64,
    /// Recherche des serveurs du réseau (page « Serveurs »).
    pub discovery: crate::discovery::Discovery,
    /// Remplir les cases, éditer les lignes, ou écrire le Markdown.
    pub mode: DocMode,
    pub edit_state: crate::ui::editor::EditState,
    pub confirm: Option<Confirm>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        lang: Lang,
        work_dir: PathBuf,
        settings: Settings,
        args_rx: Receiver<Vec<String>>,
        rolled_back: Option<String>,
        args: Vec<String>,
    ) -> Self {
        ui_kit::install(&cc.egui_ctx);
        let tr = lang.clone();
        ui_kit::set_texts(&cc.egui_ctx, ui_kit::KitTexts::from_lookup(|k| tr.t(k)));
        let mut logo = Logo::new(LogoAnim::Scan);
        logo.play_launch(0.0);
        let mut app = Self {
            lang,
            work_dir,
            settings,
            logo,
            toasts: ui_kit::Toasts::default(),
            zones: ui_kit::Zones::default(),
            key_help: ui_kit::KeyHelp::default(),
            signature: ui_kit::SignatureBadge::Checking,
            signature_rx: Some(spawn_signature_check()),
            show_language: false,
            show_settings: false,
            show_update: false,
            online: None,
            net_rx: Some(rusty_core::net::check_in_background(user_agent())),
            lang_rx: None,
            update: None,
            update_rx: None,
            update_manual: false,
            install_rx: None,
            args_rx,
            section: Section::Lists,
            docs: Vec::new(),
            active: 0,
            filter: None,
            confirm: None,
            templates: Vec::new(),
            templates_rx: None,
            templates_all_languages: false,
            admin_ui: Default::default(),
            server_save: Default::default(),
            bell: Default::default(),
            discovery: Default::default(),
            mode: DocMode::Fill,
            remote_ui: Default::default(),
            rename_prompt: None,
            rename_rx: None,
            syncs: Vec::new(),
            fetches: Vec::new(),
            last_refresh: 0.0,
            edit_state: Default::default(),
        };
        app.migrate_settings();
        app.templates = crate::templates::load(&app.work_dir);
        if let Some(v) = rolled_back {
            let text = app.lang.tf("kit.update_restored_text", &[("version", &v)]);
            app.toasts.push(Tone::Warning, app.lang.t("kit.update_restored"), text);
        }
        for a in args {
            app.open(Path::new(&a));
        }
        app
    }

    /// Réglages enregistrés par une version précédente : la vue « Pages » devient celle par
    /// défaut (avant : liste à l'écran, que presque personne n'avait changée).
    fn migrate_settings(&mut self) {
        if self.settings.layout_rev < LAYOUT_REV {
            self.settings.view = crate::layout::ViewMode::Paged;
            self.settings.layout_rev = LAYOUT_REV;
            self.save_settings();
        }
    }

    // ── Listes d'un serveur (client) ───────────────────────────────────────────

    /// Ouvre une liste du serveur dans un onglet (ou affiche son onglet).
    pub fn open_remote(&mut self, conn: std::sync::Arc<crate::remote::Connection>, data: &crate::protocol::ListData) {
        if let Some(i) = self.docs.iter().position(|d| d.remote.as_ref().is_some_and(|r| r.path == data.path && r.conn.base == conn.base)) {
            self.active = i;
            self.section = Section::Lists;
            return;
        }
        let label = format!("{}/{}", crate::remote::host_key(&conn.base), data.path);
        let link = crate::remote::RemoteLink::new(conn, data);
        self.docs.push(OpenDoc::remote(link, &label));
        self.active = self.docs.len() - 1;
        self.section = Section::Lists;
        // Une liste du serveur se remplit : pas d'édition de structure à distance.
        self.mode = DocMode::Fill;
    }

    /// Envoie au serveur les modifications d'un onglet distant (en arrière-plan).
    fn start_sync(&mut self, i: usize) {
        let Some(doc) = self.docs.get_mut(i) else { return };
        let id = doc.id;
        if self.syncs.iter().any(|(d, _)| *d == id) {
            return;
        }
        let Some(link) = &doc.remote else { return };
        // Liste en lecture seule pour ce compte : la modification est annulée tout de suite.
        if !link.can_fill {
            doc.doc = link.synced.clone();
            doc.dirty_since = None;
            self.toasts.push(Tone::Warning, self.lang.t("web.msg_unsaved"), self.lang.t("web.msg_refused"));
            return;
        }
        let ops = crate::remote::diff(&link.synced, &doc.doc);
        if ops.is_empty() {
            doc.dirty_since = None;
            return;
        }
        let (conn, path) = (link.conn.clone(), link.path.clone());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::remote::sync(&conn, &path, &ops));
        });
        self.syncs.push((id, rx));
    }

    /// Résultats des envois et relectures, et relecture régulière des onglets distants
    /// (modifications des autres personnes).
    fn poll_remote_docs(&mut self, ctx: &egui::Context, now: f64) {
        let mut done = Vec::new();
        for (k, (id, rx)) in self.syncs.iter().enumerate() {
            if let Ok(r) = rx.try_recv() {
                done.push((k, *id, r));
            }
        }
        for (k, id, result) in done.into_iter().rev() {
            self.syncs.remove(k);
            self.apply_sync(id, result, now);
        }
        let mut fetched = Vec::new();
        for (k, (id, rx)) in self.fetches.iter().enumerate() {
            if let Ok(r) = rx.try_recv() {
                fetched.push((k, *id, r));
            }
        }
        let mut gone = Vec::new();
        for (k, id, result) in fetched.into_iter().rev() {
            self.fetches.remove(k);
            // Accès retiré ou liste supprimée : l'onglet se ferme (rien ne reste affiché).
            if matches!(result, Err(crate::remote::RemoteError::Forbidden | crate::remote::RemoteError::NotFound)) {
                gone.push(id);
                continue;
            }
            let Some(doc) = self.docs.iter_mut().find(|d| d.id == id) else { continue };
            // Rien d'envoyé en attente ici : la version du serveur remplace l'affichage.
            if let (Ok(data), None, Some(link)) = (result, doc.dirty_since, doc.remote.as_mut()) {
                if data.version != link.version || data.path != link.path {
                    let fresh = crate::markdown::parse(&data.text);
                    link.synced = fresh.clone();
                    link.version = data.version;
                    link.path = data.path;
                    doc.doc = fresh;
                }
            }
        }
        if !gone.is_empty() {
            for id in &gone {
                if let Some(i) = self.docs.iter().position(|d| d.id == *id) {
                    let name = self.docs[i].name();
                    self.docs.remove(i);
                    self.toasts.push(Tone::Warning, self.lang.t("remote.closed_title"), self.lang.tf("remote.closed_text", &[("name", &name)]));
                }
            }
            self.active = self.active.min(self.docs.len().saturating_sub(1));
            // Les listes de la page Serveurs sont relues aussi.
            self.remote_ui.reload(ctx);
        }
        // Relecture toutes les 5 s des onglets distants sans modification en cours.
        if now - self.last_refresh >= 5.0 && self.docs.iter().any(|d| d.remote.is_some()) {
            self.last_refresh = now;
            for doc in self.docs.iter().filter(|d| d.remote.is_some() && d.dirty_since.is_none()) {
                let busy = self.syncs.iter().any(|(id, _)| *id == doc.id) || self.fetches.iter().any(|(id, _)| *id == doc.id);
                if busy {
                    continue;
                }
                let Some(link) = &doc.remote else { continue };
                let (conn, path) = (link.conn.clone(), link.path.clone());
                let (tx, rx) = mpsc::channel();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(conn.list(&path));
                    ctx.request_repaint();
                });
                self.fetches.push((doc.id, rx));
            }
        }
        if !self.syncs.is_empty() || !self.fetches.is_empty() || self.docs.iter().any(|d| d.remote.is_some()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    fn apply_sync(&mut self, id: u64, result: crate::remote::SyncResult, now: f64) {
        let lang = self.lang.clone();
        let Some(doc) = self.docs.iter_mut().find(|d| d.id == id) else { return };
        let Some(link) = doc.remote.as_mut() else { return };
        link.path = result.path;
        // Modèle commencé : la checklist de travail créée prend son nom, proposé au renommage.
        if let Some(name) = result.moved_name {
            link.name = name.clone();
            link.is_template = false;
            link.mine = true;
            self.rename_prompt = Some(crate::ui::remote::RenamePrompt { doc: id, name });
        }
        for (line, state, note) in &result.applied {
            crate::remote::set_line(&mut link.synced, *line, state, note);
        }
        // Conflit : la valeur de la personne passée avant remplace la nôtre, partout.
        for (line, state, note, by) in &result.conflicts {
            crate::remote::set_line(&mut link.synced, *line, state, note);
            crate::remote::set_line(&mut doc.doc, *line, state, note);
            let text = if by.is_empty() { lang.t("web.msg_conflict") } else { lang.t("web.msg_conflict_by").replace("{by}", by) };
            self.toasts.push(Tone::Warning, lang.t("remote.conflict"), text);
        }
        match result.error {
            None => {
                let pending = !crate::remote::diff(&link.synced, &doc.doc).is_empty();
                doc.dirty_since = if pending { Some(now) } else { None };
            }
            Some(e) => {
                // Gardé sur ce poste : nouvel essai dans quelques secondes.
                doc.dirty_since = Some(now + 5.0);
                self.toasts.push(Tone::Error, lang.t("web.msg_unsaved"), crate::ui::remote::error_text(&lang, &e));
            }
        }
    }

    // ── Checklists ─────────────────────────────────────────────────────────────

    /// Ouvre une checklist (ou affiche son onglet si elle est déjà ouverte).
    pub fn open(&mut self, path: &Path) {
        if let Some(i) = self.docs.iter().position(|d| d.path == path) {
            self.active = i;
            self.section = Section::Lists;
            return;
        }
        match OpenDoc::open(path) {
            Ok(doc) => {
                self.docs.push(doc);
                self.active = self.docs.len() - 1;
                self.section = Section::Lists;
                self.remember(path);
            }
            Err(e) => {
                self.toasts.push(Tone::Error, self.lang.t("open.failed"), format!("{} : {e}", path.display()));
            }
        }
    }

    fn remember(&mut self, path: &Path) {
        self.settings.recent.retain(|p| p != path);
        self.settings.recent.insert(0, path.to_path_buf());
        self.settings.recent.truncate(RECENT_MAX);
        self.save_settings();
    }

    pub fn browse_open(&mut self) {
        let dialog = rfd::FileDialog::new().add_filter(self.lang.t("open.filter"), &["md", "markdown", "txt"]);
        if let Some(files) = dialog.pick_files() {
            for f in files {
                self.open(&f);
            }
        }
    }

    pub fn current(&self) -> Option<&OpenDoc> {
        self.docs.get(self.active)
    }

    /// Enregistre l'onglet `i` ; un conflit ouvre la question « relire ou écraser ».
    pub fn save(&mut self, i: usize, force: bool) {
        if self.docs.get(i).is_some_and(|d| d.remote.is_some()) {
            self.start_sync(i);
            return;
        }
        let Some(doc) = self.docs.get_mut(i) else { return };
        match doc.save(force) {
            SaveOutcome::Saved => {}
            SaveOutcome::Conflict => self.confirm = Some(Confirm::Conflict(i)),
            SaveOutcome::Failed(e) => {
                // Pas de nouvel essai immédiat : la modification reste marquée, nouvel essai plus tard.
                doc.dirty_since = Some(f64::MAX / 2.0);
                self.toasts.push(Tone::Error, self.lang.t("save.failed"), e);
            }
        }
    }

    /// Enregistrement automatique des onglets modifiés depuis plus d'une seconde.
    fn autosave(&mut self, now: f64) {
        if self.confirm.is_some() {
            return;
        }
        for i in 0..self.docs.len() {
            if self.docs[i].autosave_due(now) {
                self.save(i, false);
            }
        }
    }

    /// Nouvelle fenêtre du programme, vide ou avec une checklist (processus séparé).
    pub fn new_window(&mut self, file: Option<&Path>) {
        let spawned = std::env::current_exe().and_then(|exe| {
            let mut cmd = std::process::Command::new(exe);
            cmd.arg(NEW_WINDOW_ARG);
            if let Some(f) = file {
                cmd.arg(f);
            }
            cmd.spawn().map(|_| ())
        });
        if let Err(e) = spawned {
            self.toasts.push(Tone::Error, self.lang.t("window.failed"), e.to_string());
        }
    }

    /// Déplace l'onglet `i` dans une nouvelle fenêtre (enregistré d'abord).
    pub fn detach(&mut self, i: usize) {
        let Some(path) = self.docs.get(i).map(|d| d.path.clone()) else { return };
        self.close(i);
        // Fermé seulement s'il a pu être enregistré : sinon il reste ici (question en cours).
        if !self.docs.iter().any(|d| d.path == path) {
            self.new_window(Some(&path));
        }
    }

    /// Ferme l'onglet `i` (enregistré d'abord s'il a des modifications).
    pub fn close(&mut self, i: usize) {
        if self.docs.get(i).is_some_and(|d| d.is_dirty()) {
            self.save(i, false);
            // Liste d'un serveur : l'envoi part en arrière-plan et se termine même onglet fermé.
            let remote = self.docs.get(i).is_some_and(|d| d.remote.is_some());
            if !remote && (self.confirm.is_some() || self.docs[i].is_dirty()) {
                return;
            }
        }
        if i < self.docs.len() {
            self.docs.remove(i);
        }
        self.active = self.active.min(self.docs.len().saturating_sub(1));
    }

    pub fn reload(&mut self, i: usize) {
        if let Some(doc) = self.docs.get_mut(i) {
            if let Err(e) = doc.reload() {
                self.toasts.push(Tone::Error, self.lang.t("open.failed"), e);
            }
        }
    }

    /// Démarre la vue web (dossier des listes, comptes, HTTPS).
    /// Nouvelle checklist depuis un modèle : copie nommée par l'utilisateur, puis ouverte.
    /// Le modèle lui-même n'est jamais modifié.
    pub fn create_from_template(&mut self, id: &str, lang: &str) {
        let Some(text) = crate::templates::content(&self.work_dir, id, lang) else { return };
        let title = self.templates.iter().find(|t| t.id == id).map(|t| t.title_in(lang).to_string()).unwrap_or_else(|| id.to_string());
        self.create_file(&title, &text);
    }

    /// Nouvelle checklist vierge, ouverte en mode édition.
    pub fn new_blank(&mut self) {
        let title = self.lang.t("editor.new_title");
        if self.create_file(&title, &crate::editor::blank(&title)) {
            self.mode = DocMode::Edit;
        }
    }

    /// Demande où créer une checklist, l'écrit puis l'ouvre ; `true` si elle est créée.
    /// Connecté à un serveur : brouillon interne (jamais d'explorateur de fichiers), à
    /// enregistrer ensuite sur le serveur.
    fn create_file(&mut self, title: &str, text: &str) -> bool {
        if self.remote_ui.conn.is_some() {
            return self.create_draft(title, text);
        }
        let mut dialog = rfd::FileDialog::new().set_file_name(crate::templates::suggested_file_name(title)).add_filter(self.lang.t("open.filter"), &["md"]);
        if let Some(dir) = self.settings.recent.first().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(dest) = dialog.save_file() else { return false };
        // Nom tapé sans « .md » : extension ajoutée (sinon le fichier ne s'ouvrirait plus d'un double-clic).
        let dest = crate::document::with_extension(dest, "md");
        match crate::document::write_atomic(&dest, text) {
            Ok(()) => {
                self.open(&dest);
                self.toasts.push(Tone::Success, self.lang.t("templates.created"), dest.display().to_string());
                true
            }
            Err(e) => {
                self.toasts.push(Tone::Error, self.lang.t("templates.failed"), e.to_string());
                false
            }
        }
    }

    /// Brouillon dans le dossier de données du programme, ouvert tout de suite.
    fn create_draft(&mut self, title: &str, text: &str) -> bool {
        let dir = self.work_dir.join("drafts");
        let base = crate::templates::suggested_file_name(title);
        let stem = base.trim_end_matches(".md").to_string();
        let mut dest = dir.join(&base);
        let mut n = 2;
        while dest.exists() {
            dest = dir.join(format!("{stem}-{n}.md"));
            n += 1;
        }
        let written = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| crate::document::write_atomic(&dest, text).map_err(|e| e.to_string()));
        if let Err(e) = written {
            self.toasts.push(Tone::Error, self.lang.t("templates.failed"), e);
            return false;
        }
        self.open(&dest);
        if let Some(d) = self.docs.iter_mut().rev().find(|d| d.path == dest) {
            d.draft = true;
        }
        self.toasts.push(Tone::Info, self.lang.t("save_server.draft_title"), self.lang.t("save_server.draft_text"));
        true
    }

    /// « Enregistrer » demandé par l'utilisateur : un brouillon part au serveur (fenêtre
    /// d'enregistrement), le reste s'enregistre comme d'habitude.
    pub fn user_save(&mut self, ctx: &egui::Context, i: usize) {
        if self.docs.get(i).is_some_and(|d| d.draft) && self.remote_ui.conn.is_some() {
            // Contenu à jour dans le brouillon avant l'envoi.
            self.save(i, false);
            crate::ui::server_save::start(self, ctx, i);
        } else {
            self.save(i, false);
        }
    }

    /// Export de l'onglet actif dans le format choisi.
    pub fn export(&mut self, ctx: &egui::Context, format: Format) {
        let Some(doc) = self.current() else { return };
        let stem = doc.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "checklist".into());
        let name = format!("{stem}-rapport.{}", format.extension());
        let dialog = rfd::FileDialog::new().set_file_name(&name).add_filter(self.lang.t(format.key()), &[format.extension()]);
        let dialog = match doc.path.parent() {
            Some(dir) => dialog.set_directory(dir),
            None => dialog,
        };
        let Some(dest) = dialog.save_file() else { return };
        let dest = crate::document::with_extension(dest, format.extension());
        let lang = self.lang.clone();
        let state = |s: State| lang.t(s.key());
        let generated = lang.tf("export.generated", &[("app", APP_NAME), ("date", &chrono::Local::now().format("%d.%m.%Y %H:%M").to_string())]);
        let bytes = match format {
            Format::Pdf => {
                let footer = |p: usize, t: usize| lang.tf("view.page_of", &[("page", &p.to_string()), ("total", &t.to_string())]);
                crate::pdf::render(ctx, &doc.doc, &self.settings.page, &doc.name(), &footer)
            }
            _ => export::render(&doc.doc, format, &export::Labels { state: &state, generated }).into_bytes(),
        };
        match std::fs::write(&dest, bytes) {
            Ok(()) => {
                self.toasts.push(Tone::Success, self.lang.t("export.done"), dest.display().to_string());
            }
            Err(e) => {
                self.toasts.push(Tone::Error, self.lang.t("export.failed"), e.to_string());
            }
        }
    }

    // ── Kit ───────────────────────────────────────────────────────────────────

    pub fn save_settings(&self) {
        if let Err(e) = rusty_core::settings::save(&self.work_dir, &self.settings) {
            log::warn!("Réglages non enregistrés : {e}");
        }
    }

    pub fn reload_language(&mut self, ctx: &egui::Context) {
        self.lang = lang::load(&self.work_dir, &self.settings.common.language);
        let tr = self.lang.clone();
        ui_kit::set_texts(ctx, ui_kit::KitTexts::from_lookup(|k| tr.t(k)));
    }

    /// « Exporter le journal » (À propos) : dossier personnel et nom du compte masqués.
    pub fn export_log(&mut self) {
        let Some(dest) = rfd::FileDialog::new().set_file_name(format!("{APP_ID}-journal.log")).add_filter("Log", &["log", "txt"]).save_file() else {
            return;
        };
        let log = self.work_dir.join(format!("{APP_ID}.log"));
        match rusty_core::journal::export(&log, &dest) {
            Ok(()) => {
                self.toasts.push(Tone::Success, self.lang.t("kit.log_exported"), dest.display().to_string());
            }
            Err(e) => {
                self.toasts.push(Tone::Error, self.lang.t("kit.log_exported"), e.to_string());
            }
        }
    }

    /// Réseau, langues distantes, mise à jour, signature, second lancement.
    fn poll_kit(&mut self, ctx: &egui::Context) {
        if let Some(online) = self.net_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.net_rx = None;
            self.online = Some(online);
            if online {
                let (dir, ua) = (self.work_dir.clone(), user_agent());
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(rusty_core::lang::refresh_remote(APP_ID, lang::PACKS, &dir, &ua));
                });
                self.lang_rx = Some(rx);
                // Modèles d'exemple : nouvelle version depuis le dépôt (copie intégrée sinon).
                let (dir, ua) = (self.work_dir.clone(), user_agent());
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(crate::templates::refresh_remote(&dir, &ua));
                });
                self.templates_rx = Some(rx);
                if self.settings.common.check_updates {
                    self.start_update_check(false);
                }
            }
        }
        if let Some(Ok(n)) = self.lang_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.lang_rx = None;
            if n > 0 {
                self.reload_language(ctx);
            }
        }
        if let Some(r) = self.templates_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.templates_rx = None;
            match r {
                Ok(_) => self.templates = crate::templates::load(&self.work_dir),
                Err(e) => log::info!("Modèles d'exemple non relus : {e}"),
            }
        }
        if let Some(sig) = self.signature_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.signature = sig;
            self.signature_rx = None;
        }
        if let Some(status) = self.update_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.update_rx = None;
            let manual = std::mem::take(&mut self.update_manual);
            match status {
                UpdateStatus::Available(release) => {
                    self.update = Some(release);
                    if manual {
                        self.show_update = true;
                    }
                }
                UpdateStatus::UpToDate => {
                    if manual {
                        self.toasts.push(Tone::Success, self.lang.t("kit.update_up_to_date"), String::new());
                    }
                }
                UpdateStatus::RateLimited => {
                    self.toasts.push(Tone::Warning, self.lang.t("kit.update_rate_limited"), String::new());
                }
                UpdateStatus::Failed(e) => {
                    log::warn!("Vérification des mises à jour impossible : {e}");
                    if manual {
                        self.toasts.push(Tone::Error, self.lang.t("kit.update_failed"), e);
                    }
                }
            }
        }
        if let Some(result) = self.install_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.install_rx = None;
            match result {
                Ok(()) => {
                    // Modifications enregistrées avant le redémarrage.
                    for i in 0..self.docs.len() {
                        if self.docs[i].is_dirty() {
                            self.save(i, false);
                        }
                    }
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).spawn();
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Err(e) => {
                    self.show_update = false;
                    self.toasts.push(Tone::Error, self.lang.t("kit.update_failed"), e);
                }
            }
        }
        // Second lancement (« Ouvrir avec ») : ses fichiers s'ouvrent ici.
        for args in self.args_rx.try_iter().collect::<Vec<_>>() {
            for a in args {
                self.open(Path::new(&a));
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    pub fn start_update_check(&mut self, manual: bool) {
        if self.update_rx.is_some() {
            return;
        }
        let (dir, ua) = (self.work_dir.clone(), user_agent());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let f = if manual { update::check_now } else { update::check_throttled };
            let _ = tx.send(f(&dir, APP_ID, APP_ID, VERSION, &ua));
        });
        self.update_rx = Some(rx);
        self.update_manual = manual;
    }

    pub fn checking_update(&self) -> bool {
        self.update_rx.is_some()
    }

    fn start_install(&mut self) {
        let Some(release) = self.update.clone() else { return };
        let (dir, ua) = (self.work_dir.clone(), user_agent());
        let (checksum_text, unsigned_text) = (self.lang.t("kit.update_checksum"), self.lang.t("kit.update_unsigned"));
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = update::install(&release, VERSION, &dir, &ua).map_err(|e| match e {
                update::UpdateError::Checksum => checksum_text,
                update::UpdateError::Unsigned => unsigned_text,
                other => other.to_string(),
            });
            let _ = tx.send(r);
        });
        self.install_rx = Some(rx);
    }

    pub fn app_info(&self) -> ui_kit::AppInfo {
        ui_kit::AppInfo { name: APP_NAME.into(), description: self.lang.t("app.description"), version: VERSION.into() }
    }

    fn kit_windows(&mut self, ctx: &egui::Context) {
        let lang = self.lang.clone();
        let tr = |k: &str| lang.t(k);
        let langs: Vec<(String, String)> = rusty_core::lang::STEMS.iter().map(|s| (s.to_string(), rusty_core::lang::language_name(lang::PACKS, s))).collect();
        let folder = self.work_dir.join("lang").display().to_string();
        if let Some(stem) = ui_kit::language_window(ctx, &mut self.show_language, &tr, &lang.stem, &langs, &folder) {
            self.settings.common.language = stem;
            self.save_settings();
            self.reload_language(ctx);
        }
        crate::ui::settings::show(self, ctx);
        let rows = crate::keys::help_rows(&lang);
        ui_kit::help_window(ctx, &mut self.key_help, &tr, &rows);
        if let Some(v) = self.update.as_ref().map(|r| r.version.clone()) {
            let installing = self.install_rx.is_some();
            if ui_kit::update_window(ctx, &mut self.show_update, &tr, &v, installing) == ui_kit::UpdateChoice::Install && !installing {
                self.start_install();
            }
        }
    }

    /// Raccourcis valables partout.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        if pressed(Modifiers::COMMAND, Key::O) {
            self.browse_open();
        }
        if pressed(Modifiers::COMMAND, Key::S) {
            self.user_save(ctx, self.active);
        }
        if pressed(Modifiers::COMMAND, Key::E) {
            self.export(ctx, Format::Pdf);
        }
        if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::N) {
            self.new_window(None);
        }
        if pressed(Modifiers::COMMAND, Key::W) {
            self.close(self.active);
        }
        if pressed(Modifiers::COMMAND, Key::Tab) && !self.docs.is_empty() {
            self.active = (self.active + 1) % self.docs.len();
        }
    }
}

/// Signature de l'exécutable, lue en arrière-plan au démarrage.
fn spawn_signature_check() -> Receiver<ui_kit::SignatureBadge> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        use rusty_core::signature::{check_self, Signature};
        let badge = match check_self() {
            Signature::Trusted { signer, timestamped } => ui_kit::SignatureBadge::Signed { signer, timestamped },
            Signature::Unknown(_) if !cfg!(windows) => ui_kit::SignatureBadge::Unsupported,
            _ => ui_kit::SignatureBadge::NotSigned,
        };
        let _ = tx.send(badge);
    });
    rx
}

impl eframe::App for App {
    /// Fermeture : les modifications en attente sont enregistrées (sauf conflit).
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        for d in self.docs.iter_mut().filter(|d| d.is_dirty()) {
            let _ = d.save(false);
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = ctx.input(|i| i.time);
        self.zones.begin_frame(ctx);
        self.key_help.begin_frame(ctx);
        self.poll_kit(ctx);
        crate::ui::remote::poll(self, ctx);
        crate::ui::bell::poll(self, ctx);
        self.poll_remote_docs(ctx, now);
        self.shortcuts(ctx);
        self.autosave(now);

        // Fichiers déposés sur la fenêtre.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        // Explorateur du serveur affiché (page « Serveurs », ou accueil des Listes connecté) :
        // les fichiers Markdown partent dans le dossier affiché (nouveaux modèles) ; ailleurs,
        // ils s'ouvrent ici.
        let explorer = self.section == Section::Remote || (self.section == Section::Lists && self.current().is_none());
        if explorer && self.remote_ui.conn.is_some() && dropped.iter().any(|f| crate::ui::remote::is_markdown(f)) {
            self.remote_ui.upload(ctx, dropped);
        } else {
            for f in dropped {
                self.open(&f);
            }
        }

        // ── Châssis : barre d'état, menu latéral, barre d'outils ─────────────────
        let languages = self.lang.tf("kit.languages_count", &[("count", &rusty_core::lang::STEMS.len().to_string())]);
        let update_version = self.update.as_ref().map(|r| r.version.clone());
        let mut action = ui_kit::status_bar(ctx, &ui_kit::StatusInfo { online: self.online, languages: &languages, update: update_version.as_deref(), version: VERSION });
        let info = self.app_info();
        // Administration : seulement connecté à un serveur avec un compte administrateur.
        let is_admin = self.remote_ui.conn.as_ref().is_some_and(|c| c.admin);
        if self.section == Section::Admin && !is_admin {
            self.section = Section::Remote;
        }
        let sections: Vec<&(Section, &str, &str)> = SECTIONS.iter().filter(|(s, _, _)| *s != Section::Admin || is_admin).collect();
        // Menu « Serveurs » : nombre de notifications non lues, visible depuis toutes les pages.
        let unread = self.bell.unread();
        let labels: Vec<String> = sections
            .iter()
            .map(|(s, key, _)| if *s == Section::Remote && unread > 0 { format!("{} ({unread})", self.lang.t(key)) } else { self.lang.t(key) })
            .collect();
        let items: Vec<ui_kit::SidebarItem> = sections.iter().zip(&labels).map(|((_, _, icon), label)| ui_kit::SidebarItem { icon, label }).collect();
        let mut selected = sections.iter().position(|(s, _, _)| *s == self.section).unwrap_or(0);
        let collapsed_before = self.settings.common.sidebar_collapsed;
        let a = ui_kit::sidebar(ctx, &mut self.logo, &info, &items, &mut selected, &mut self.settings.common.sidebar_collapsed);
        if a != ui_kit::ChromeAction::None {
            action = a;
        }
        self.section = sections[selected.min(sections.len() - 1)].0;
        if self.settings.common.sidebar_collapsed != collapsed_before {
            self.save_settings();
        }
        let title = match (self.section, self.current()) {
            (Section::Lists, Some(d)) => d.name(),
            _ => labels[selected.min(labels.len() - 1)].clone(),
        };
        let mut toolbar = crate::ui::ToolbarAction::None;
        let a = ui_kit::toolbar(ctx, &title, |ui| toolbar = crate::ui::toolbar(self, ui));
        if a != ui_kit::ChromeAction::None {
            action = a;
        }
        crate::ui::run_toolbar(self, ctx, toolbar);
        match action {
            // « À propos » est dans la fenêtre des paramètres (rouage).
            ui_kit::ChromeAction::Settings | ui_kit::ChromeAction::About => self.show_settings = true,
            ui_kit::ChromeAction::Language => self.show_language = true,
            ui_kit::ChromeAction::Update => self.show_update = true,
            ui_kit::ChromeAction::None => {}
        }

        match self.section {
            Section::Lists => crate::ui::list::show(self, ctx, now),
            Section::Templates => ui_kit::content(ctx, false, |ui| crate::ui::templates::show(self, ui)),
            Section::Recent => ui_kit::content(ctx, true, |ui| crate::ui::home::recent(self, ui)),
            Section::Remote => ui_kit::content(ctx, true, |ui| crate::ui::remote::show(self, ui)),
            Section::Admin => ui_kit::content(ctx, true, |ui| crate::ui::admin::show(self, ui)),
        }

        crate::ui::confirm(self, ctx);
        crate::ui::remote::rename_dialog(self, ctx);
        self.kit_windows(ctx);
        crate::ui::server_save::show(self, ctx);
        crate::ui::remote::splash(self, ctx);
        self.toasts.show(ctx);
        self.zones.end_frame(ctx);
        // Enregistrement automatique à venir : un redessin le déclenche à temps.
        if self.docs.iter().any(|d| d.is_dirty()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
    }
}
