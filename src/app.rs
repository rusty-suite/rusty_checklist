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
    /// Dossiers favoris de l'explorateur local.
    #[serde(default)]
    pub favorites: Vec<PathBuf>,
    /// Dernier dossier local où une liste a été enregistrée ou copiée.
    #[serde(default)]
    pub last_local_dir: Option<PathBuf>,
    /// « Ne plus demander » : ouvrir un modèle (double-clic) l'utilise directement.
    #[serde(default)]
    pub use_on_double_click: bool,
    /// Mode Texte : aperçu de la page masqué (par défaut, il est à côté du Markdown).
    #[serde(default)]
    pub hide_text_preview: bool,
    /// Menu latéral réduit, par section (clé : nom de la section).
    #[serde(default)]
    pub collapsed: std::collections::BTreeMap<String, bool>,
    /// Profil d'écriture : comment la personne veut ses listes (style, niveau de détail,
    /// sections habituelles…), donné à l'assistant de création. Modifiable dans les réglages.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub writing_profile: String,
    /// Profil d'écriture utilisé par défaut par l'assistant.
    #[serde(default)]
    pub default_profile: Option<crate::profiles::ProfileRef>,
    /// Où faire tourner l'IA (processeur, carte graphique, automatique).
    #[serde(default)]
    pub ai_compute: crate::engine::Compute,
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

/// État de la vue propre à un onglet : chaque onglet est indépendant des autres (règle de
/// l'utilisateur) ; changer d'onglet range l'état du précédent et reprend celui du suivant.
#[derive(Clone, Debug)]
pub struct TabView {
    pub mode: DocMode,
    pub zoom: ui_kit::page_editor::Zoom,
    pub search: String,
}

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

/// Sections du menu (charte 12) : trouver une liste, la travailler, se connecter, administrer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// Explorateur unique, local ou serveur.
    Files,
    /// Les checklists ouvertes en onglets (éditeur).
    Checklist,
    /// Assistant : modèle local, modèle du serveur, profils d'écriture.
    Ai,
    /// Connexion à un serveur, empreinte, comptes mémorisés, notifications.
    Remote,
    /// Administration du serveur connecté (comptes, groupes, droits, dossiers) : visible
    /// seulement pour un compte administrateur.
    Admin,
}

impl Section {
    /// Clé du réglage « menu réduit » de la section.
    fn key(self) -> &'static str {
        match self {
            Section::Files => "files",
            Section::Checklist => "checklist",
            Section::Ai => "ai",
            Section::Remote => "remote",
            Section::Admin => "admin",
        }
    }
}

/// Sections du menu : (section, clé de langue, icône).
pub const SECTIONS: [(Section, &str, &str); 5] = [
    (Section::Files, "nav.files", ui_kit::icons::phosphor::FOLDER_OPEN),
    (Section::Checklist, "nav.checklist", ui_kit::icons::phosphor::LIST_CHECKS),
    (Section::Ai, "nav.ai", ui_kit::icons::phosphor::SPARKLE),
    (Section::Remote, "nav.remote", ui_kit::icons::phosphor::CLOUD),
    (Section::Admin, "nav.admin", ui_kit::icons::phosphor::USERS_THREE),
];

/// Modèle à utiliser ou à éditer.
#[derive(Clone, Debug, PartialEq)]
pub enum TemplateSource {
    Local(PathBuf),
    Server { path: String },
    /// Modèle d'exemple du programme (identifiant).
    Example(String),
}

/// Réponse d'un travail en arrière-plan lancé par l'explorateur ou l'éditeur.
pub enum Job {
    /// Liste du serveur à ouvrir (`true` : modèle ouvert pour être édité).
    OpenRemote(Result<crate::protocol::ListData, crate::remote::RemoteError>, bool),
    /// Modèle du serveur enregistré (onglet, texte envoyé).
    TemplateSaved(u64, Result<String, crate::remote::RemoteError>),
    /// Adresse de la vue web, déjà connectée (ticket), à ouvrir dans le navigateur.
    OpenWeb(String),
}

/// Question en attente.
#[derive(Clone, Debug, PartialEq)]
pub enum Confirm {
    /// Le fichier de l'onglet a changé sur le disque : relire ou écraser.
    Conflict(usize),
    /// Remettre toutes les cases à vide.
    Reset(usize),
    /// Retour à « Remplir » sur sa liste du serveur avec des changements de structure pas
    /// encore enregistrés : enregistrer ou abandonner.
    LeaveStructure(usize),
}

/// Extensions d'images proposées et reconnues au dépôt (le contenu est vérifié à l'import).
pub const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

pub fn is_image_file(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| IMAGE_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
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
    /// Assistant de rédaction : colonne de conversation et conversations par onglet.
    pub assistant: crate::ui::assistant::Assistant,
    /// Envois d'images en cours (tâches de fond).
    pub uploads: Vec<crate::ui::uploads::Upload>,
    /// Section IA : vue, téléchargement du modèle, éditeur de profils.
    pub ai: crate::ui::ai::AiState,
    pub show_update: bool,
    pub online: Option<bool>,
    net_rx: Option<Receiver<bool>>,
    lang_rx: Option<Receiver<Result<usize, String>>>,
    pub update: Option<Release>,
    update_rx: Option<Receiver<UpdateStatus>>,
    update_manual: bool,
    /// Vérification des mises à jour du démarrage pas encore terminée : la connexion
    /// automatique au serveur attend (la mise à jour d'abord, voir `ready_to_connect`).
    startup_update: bool,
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
    /// Page Administration (serveur connecté, compte administrateur).
    pub admin_ui: crate::ui::admin::AdminUi,
    /// Fenêtre « Enregistrer » (local ou serveur).
    pub save: crate::ui::save::Save,
    /// Assistant « Importer ».
    pub import: Option<crate::ui::import::ImportWizard>,
    /// Fenêtre « Ouvrir un modèle ».
    pub template_open: Option<crate::ui::template_open::TemplateOpen>,
    /// Listes d'un modèle du serveur (clic droit) et listes terminées.
    pub template_lists: crate::ui::template_lists::State,
    /// Fenêtre « Imprimer » (aperçu, imprimantes du poste et du serveur).
    pub print: crate::ui::print_dialog::State,
    /// Fenêtre « Dupliquer la liste » (onglet ou clic droit dans Fichiers).
    pub duplicate: Option<crate::ui::duplicate::Duplicate>,
    /// Section « Fichiers » (explorateur).
    pub files: crate::ui::files::FilesUi,
    /// Disponibilité des serveurs mémorisés (voyant de connexion, changement de profil).
    pub servers: crate::ui::servers::Reach,
    /// Contexte egui (travaux en arrière-plan qui doivent redessiner).
    pub ctx: egui::Context,
    /// Travaux en arrière-plan (ouverture d'une liste du serveur, modèle enregistré…).
    jobs: Vec<Receiver<Job>>,
    /// Éditeur : zoom, échelle « pleine largeur », colonne Plan / Pages, page et ligne
    /// visibles, défilement demandé, recherche.
    pub zoom: ui_kit::page_editor::Zoom,
    pub fit_scale: f32,
    pub outline_tab: usize,
    pub current_page: usize,
    pub page_count: usize,
    pub visible_line: Option<usize>,
    pub scroll_to_line: Option<usize>,
    pub scroll_to_page: Option<usize>,
    pub search: String,
    search_hit: usize,
    /// Mode Texte : extrait à insérer au curseur, position du curseur (ligne, colonne),
    /// ligne que l'aperçu doit montrer.
    pub text_insert: Option<usize>,
    pub text_cursor: Option<(usize, usize)>,
    pub preview_follow: Option<usize>,
    /// Heure du dernier enregistrement (barre d'état).
    pub last_saved: Option<String>,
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
    pub edit_state: crate::ui::page::EditState,
    /// Onglet dont l'état de vue est chargé (voir `switch_to`).
    pub view_doc: Option<u64>,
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
            assistant: Default::default(),
            uploads: Vec::new(),
            ai: Default::default(),
            show_update: false,
            online: None,
            net_rx: Some(rusty_core::net::check_in_background(user_agent())),
            lang_rx: None,
            update: None,
            update_rx: None,
            update_manual: false,
            startup_update: true,
            install_rx: None,
            args_rx,
            section: Section::Files,
            docs: Vec::new(),
            active: 0,
            filter: None,
            confirm: None,
            templates: Vec::new(),
            templates_rx: None,
            admin_ui: Default::default(),
            save: Default::default(),
            import: None,
            template_open: None,
            duplicate: None,
            template_lists: Default::default(),
            print: Default::default(),
            files: Default::default(),
            servers: Default::default(),
            ctx: cc.egui_ctx.clone(),
            jobs: Vec::new(),
            zoom: Default::default(),
            fit_scale: 1.0,
            outline_tab: 0,
            current_page: 0,
            page_count: 1,
            visible_line: None,
            scroll_to_line: None,
            scroll_to_page: None,
            search: String::new(),
            search_hit: 0,
            text_insert: None,
            text_cursor: None,
            preview_follow: None,
            last_saved: None,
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
            view_doc: None,
        };
        app.migrate_settings();
        app.templates = crate::templates::load(&app.work_dir);
        if !app.settings.writing_profile.trim().is_empty() {
            let profiles = crate::profiles::LocalProfiles::new(&app.work_dir);
            let name = crate::profiles::unique_name(&app.lang.t("ai.my_profile"), &profiles.names());
            if profiles.write(&name, &app.settings.writing_profile).is_ok() {
                app.settings.default_profile = Some(crate::profiles::ProfileRef { place: crate::profiles::Place::Local, name });
                app.settings.writing_profile.clear();
                app.save_settings();
            }
        }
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
            self.switch_to(i);
            self.section = Section::Checklist;
            return;
        }
        let label = format!("{}/{}", crate::remote::host_key(&conn.base), data.path);
        let link = crate::remote::RemoteLink::new(conn, data);
        self.docs.push(OpenDoc::remote(link, &label));
        self.switch_to(self.docs.len() - 1);
        self.section = Section::Checklist;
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
        // Modèle ou structure en édition, ou verrou d'un mot de passe changé sur sa propre
        // liste : le texte entier part au serveur, qui refuse s'il a changé depuis.
        if link.editing_text() || (link.can_edit_structure && crate::remote::inputs_changed(&link.synced, &doc.doc)) {
            let (conn, path, base, text) = (link.conn.clone(), link.path.clone(), link.base.clone(), crate::markdown::write(&doc.doc));
            // Sa propre liste (structure, verrou) : base relue au moment d'enregistrer (voir
            // `Connection::save_own_structure`) ; un modèle garde la base lue à l'ouverture
            // (d'autres peuvent le modifier en même temps : refus plutôt qu'écrasement).
            let own = !link.editing_template && link.can_edit_structure;
            doc.dirty_since = None;
            let (tx, rx) = mpsc::channel();
            let ctx = self.ctx.clone();
            std::thread::spawn(move || {
                let r = if own { conn.save_own_structure(&path, &text) } else { conn.save_template(&path, &base, &text) }.map(|_| text);
                let _ = tx.send(Job::TemplateSaved(id, r));
                ctx.request_repaint();
            });
            self.jobs.push(rx);
            return;
        }
        // Liste en lecture seule pour ce compte : la modification est annulée tout de suite.
        // Modèle : il ne se remplit jamais ; on propose d'en créer une liste.
        if !link.can_fill {
            let template = link.is_template;
            doc.doc = link.synced.clone();
            doc.dirty_since = None;
            if template {
                self.use_open_template();
            } else {
                self.toasts.push(Tone::Warning, self.lang.t("web.msg_unsaved"), self.lang.t("web.msg_refused"));
            }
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
                self.last_saved = Some(chrono::Local::now().format("%H:%M").to_string());
            }
            Some(e) => {
                // Gardé sur ce poste : nouvel essai dans quelques secondes.
                doc.dirty_since = Some(now + 5.0);
                self.toasts.push(Tone::Error, lang.t("web.msg_unsaved"), crate::ui::remote::error_text(&lang, &e));
            }
        }
    }

    // ── Checklists ─────────────────────────────────────────────────────────────

    /// Affiche l'onglet `i` : l'état de l'onglet quitté (mode, zoom, recherche) est rangé
    /// avec lui, celui de l'onglet affiché est repris. Un onglet tout juste ouvert part de
    /// l'état actuel (son mode est choisi par celui qui l'ouvre), recherche vide.
    pub fn switch_to(&mut self, i: usize) {
        if i >= self.docs.len() {
            return;
        }
        if i != self.active {
            let view = TabView { mode: self.mode, zoom: self.zoom, search: std::mem::take(&mut self.search) };
            if let Some(d) = self.docs.get_mut(self.active) {
                d.view = Some(view);
            }
            self.edit_state.clear();
        }
        self.active = i;
        self.restore_view();
    }

    /// Reprend l'état de vue de l'onglet affiché (après un changement d'onglet, ou la
    /// fermeture de celui qui était affiché).
    pub fn restore_view(&mut self) {
        let Some(d) = self.docs.get_mut(self.active) else { return };
        if self.view_doc == Some(d.id) {
            return;
        }
        if let Some(v) = d.view.take() {
            self.mode = v.mode;
            self.zoom = v.zoom;
            self.search = v.search;
        } else {
            self.search.clear();
        }
        self.view_doc = Some(d.id);
    }

    /// Ouvre une checklist (ou affiche son onglet si elle est déjà ouverte).
    pub fn open(&mut self, path: &Path) {
        if let Some(i) = self.docs.iter().position(|d| d.path == path) {
            self.switch_to(i);
            self.section = Section::Checklist;
            return;
        }
        match OpenDoc::open(path) {
            Ok(doc) => {
                self.docs.push(doc);
                self.switch_to(self.docs.len() - 1);
                self.section = Section::Checklist;
                self.set_mode(DocMode::Fill);
                self.remember(path);
            }
            Err(e) => {
                self.toasts.push(Tone::Error, self.lang.t("open.failed"), format!("{} : {e}", path.display()));
            }
        }
    }

    pub fn remember(&mut self, path: &Path) {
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
            SaveOutcome::Saved => self.last_saved = Some(chrono::Local::now().format("%H:%M").to_string()),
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
            // Un modèle du serveur en édition s'enregistre seulement sur demande (Ctrl+S) :
            // chaque enregistrement le remplace pour toutes les futures copies.
            let template = self.docs[i].remote.as_ref().is_some_and(|r| r.editing_template);
            if self.docs[i].autosave_due(now) && !template {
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

    /// Ferme l'onglet `i` (enregistré d'abord s'il a des modifications). Ne ferme jamais la
    /// fenêtre : sans onglet, la section affiche « Aucune checklist ouverte ».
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

    /// Nouvelle liste : un **modèle** vierge (règle de la suite), ouvert en mode Éditer comme
    /// brouillon interne ; « Enregistrer » choisit ensuite où le ranger (local ou serveur).
    pub fn new_blank(&mut self) {
        let title = self.lang.t("editor.new_title");
        if self.create_draft(&title, &crate::editor::blank(&title)) {
            self.mode = DocMode::Edit;
            if let Some(d) = self.docs.last_mut() {
                // Le texte du titre est sélectionné pour être renommé tout de suite.
                d.selected = Some(0);
                self.edit_state.focus = Some(0);
            }
        }
    }

    /// Nouvelle liste proposée par l'assistant et acceptée : brouillon ouvert en mode Éditer.
    pub fn use_assistant_list(&mut self, md: &str) {
        let doc = crate::markdown::parse(md);
        let title = doc.first_heading().map(str::to_string).unwrap_or_else(|| self.lang.t("editor.new_title"));
        if self.create_draft(&title, md) {
            self.mode = DocMode::Edit;
        }
    }

    /// Remplace tout le texte de l'onglet `id` (proposition de l'assistant appliquée, ou
    /// retour à l'état d'avant) : une seule étape d'annulation, enregistrée comme une
    /// modification ordinaire. Faux si l'onglet n'est plus ouvert.
    pub fn replace_doc_text(&mut self, id: u64, text: &str) -> bool {
        let now = self.ctx.input(|i| i.time);
        let Some(d) = self.docs.iter_mut().find(|d| d.id == id) else { return false };
        // L'état actuel devient une étape à part (pas fondue avec une frappe récente).
        d.observe(now);
        d.history.checkpoint();
        let newline = d.doc.newline.clone();
        d.doc = crate::markdown::parse(text);
        d.doc.newline = newline;
        d.selected = None;
        d.touch(now);
        self.edit_state.clear();
        true
    }

    /// Brouillon dans le dossier de données du programme, ouvert tout de suite.
    fn create_draft(&mut self, title: &str, text: &str) -> bool {
        let dir = self.work_dir.join("drafts");
        let dest = crate::explorer::free_path(&dir, title);
        let written = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| crate::document::write_atomic(&dest, text).map_err(|e| e.to_string()));
        if let Err(e) = written {
            self.toasts.push(Tone::Error, self.lang.t("templates.failed"), e);
            return false;
        }
        match OpenDoc::open(&dest) {
            Ok(mut d) => {
                d.draft = true;
                self.docs.push(d);
                self.switch_to(self.docs.len() - 1);
                self.section = Section::Checklist;
                true
            }
            Err(e) => {
                self.toasts.push(Tone::Error, self.lang.t("open.failed"), e);
                false
            }
        }
    }

    /// « Enregistrer » demandé par l'utilisateur : un brouillon ouvre la fenêtre Enregistrer,
    /// un modèle du serveur en édition envoie son texte, le reste s'enregistre comme d'habitude.
    pub fn user_save(&mut self, ctx: &egui::Context, i: usize) {
        if self.docs.get(i).is_some_and(|d| d.draft) {
            // Contenu à jour dans le brouillon avant l'envoi.
            self.save(i, false);
            crate::ui::save::start_doc(self, ctx, i);
        } else {
            self.save(i, false);
        }
    }

    /// Change le mode de l'éditeur (la saisie en cours sur la feuille est abandonnée).
    /// Curseur « Mode » : sur sa propre liste du serveur, ou sur un modèle que le compte peut
    /// modifier, Éditer / Texte ouvrent la modification du texte entier (sa liste :
    /// enregistrée comme le reste ; un modèle : sur « Enregistrer ») ; revenir à Remplir
    /// avec des changements pas encore partis demande d'enregistrer ou d'abandonner.
    pub fn request_mode(&mut self, mode: DocMode) {
        let i = self.active;
        let link = self.docs.get(i).and_then(|d| d.remote.as_ref());
        if link.is_some_and(|r| r.can_edit_text()) {
            let editing = link.is_some_and(|r| r.editing_text());
            let dirty = self.docs.get(i).is_some_and(|d| d.is_dirty());
            if mode == DocMode::Fill && editing {
                if dirty {
                    self.confirm = Some(Confirm::LeaveStructure(i));
                    return;
                }
                if let Some(link) = self.docs.get_mut(i).and_then(|d| d.remote.as_mut()) {
                    link.set_editing_text(false);
                }
            } else if mode != DocMode::Fill && !editing {
                // Changements de cases encore en route : ils partent d'abord, case par case.
                if dirty {
                    self.save(i, false);
                }
                if let Some(link) = self.docs.get_mut(i).and_then(|d| d.remote.as_mut()) {
                    link.set_editing_text(true);
                }
            }
        }
        self.set_mode(mode);
    }

    /// Réponse à « Enregistrer ou abandonner » en quittant la structure (`save` : enregistrer).
    pub fn leave_structure(&mut self, i: usize, save: bool) {
        if save {
            if let Some(link) = self.docs.get_mut(i).and_then(|d| d.remote.as_mut()) {
                link.finish_after_save = true;
            }
            self.save(i, false);
            return;
        }
        if let Some(d) = self.docs.get_mut(i) {
            if let Some(link) = d.remote.as_mut() {
                link.set_editing_text(false);
                link.finish_after_save = false;
                d.doc = link.synced.clone();
            }
            d.dirty_since = None;
        }
        self.set_mode(DocMode::Fill);
    }

    pub fn set_mode(&mut self, mode: DocMode) {
        self.mode = mode;
        self.edit_state.clear();
    }

    /// Annuler (`redo` faux) ou rétablir sur l'onglet actif.
    pub fn step_history(&mut self, redo: bool, now: f64) {
        if let Some(d) = self.docs.get_mut(self.active) {
            if d.step_history(redo, now) {
                self.edit_state.clear();
            }
        }
    }

    /// Insère une ligne du type voulu sous `after` (`None` : à la fin) et la choisit.
    pub fn insert_line(&mut self, ty: crate::editor::LineType, after: Option<usize>) {
        let now = self.ctx.input(|i| i.time);
        let Some(d) = self.docs.get_mut(self.active) else { return };
        let after = after.or(d.doc.lines.len().checked_sub(1));
        let at = crate::editor::insert(&mut d.doc, after, ty, "");
        d.selected = Some(at);
        d.touch(now);
        self.edit_state.clear();
        if ty.has_text() {
            self.edit_state.focus = Some(at);
        }
    }

    /// Joint des images à la liste active : copiées dans son dossier `.images` (un fichier
    /// par contenu) et ajoutées en galerie sous la ligne choisie (sous une case : décalées
    /// pour lui appartenir). Liste d'un serveur : après l'envoi au serveur (étape suivante).
    pub fn add_images(&mut self, files: Vec<PathBuf>) {
        let lang = self.lang.clone();
        let Some(d) = self.docs.get(self.active) else { return };
        // Liste d'un serveur : poser une image change la structure (modèle ou sa propre liste).
        if d.remote.as_ref().is_some_and(|r| !r.can_edit_structure) {
            self.toasts.push(Tone::Warning, lang.t("images.add_failed"), lang.t("images.no_structure_right"));
            return;
        }
        let after = d.selected.or(d.doc.lines.len().checked_sub(1));
        crate::ui::uploads::request(&self.ctx, crate::ui::uploads::Target::Line { after }, files);
    }

    /// Envois d'images (tâche de fond) : demandes des vues lancées, annulation, progression
    /// donnée aux vues, images écrites dans la liste à la fin, erreurs montrées.
    fn poll_uploads(&mut self, ctx: &egui::Context) {
        use crate::ui::uploads::{self as up, Target};
        let lang = self.lang.clone();
        for (target, files) in up::take_requests(ctx) {
            let (Some(base), Some(d)) = (self.image_base(self.active), self.docs.get(self.active)) else { continue };
            let doc = d.id;
            // Un seul envoi à la fois par champ (le suivant attend la fin du premier).
            if self.uploads.iter().any(|u| u.doc == doc && u.target == target) {
                self.toasts.push(Tone::Warning, lang.t("images.add_failed"), lang.t("images.upload_busy"));
                continue;
            }
            self.uploads.push(up::start(ctx, doc, target, base, files));
        }
        let active = self.docs.get(self.active).map(|d| d.id);
        if let Some(t) = up::take_cancel(ctx) {
            for u in self.uploads.iter().filter(|u| Some(u.doc) == active && u.target == t) {
                u.cancel();
            }
        }
        up::set_shown(ctx, self.uploads.iter().filter(|u| Some(u.doc) == active && !u.cancelled()).map(|u| (u.target, u.progress.lock().map(|p| p.clone()).unwrap_or_default())).collect());
        let now = ctx.input(|i| i.time);
        for f in up::finished(&mut self.uploads) {
            for e in &f.errors {
                self.toasts.push(Tone::Error, lang.t("images.add_failed"), e.clone());
            }
            if f.cancelled {
                self.toasts.push(Tone::Info, lang.t("images.upload_cancelled"), String::new());
            }
            if f.refs.is_empty() {
                continue;
            }
            let Some(d) = self.docs.iter_mut().find(|x| x.id == f.doc) else { continue };
            let mut describe = false;
            match f.target {
                Target::Field { line } => {
                    let mut written = false;
                    d.doc.edit_item(line, |it| {
                        if let crate::model::FieldInput::Images { describe: auto, .. } = it.input {
                            it.note = crate::ui::field_input::with_images(&it.note, &f.refs);
                            describe = auto;
                            written = true;
                        }
                    });
                    if !written {
                        // La ligne a changé pendant l'envoi : les images ne sont pas perdues.
                        let at = crate::editor::insert_raw(&mut d.doc, Some(line), &crate::images::line("", &f.refs, false));
                        d.selected = Some(at);
                    }
                }
                Target::Line { after } => {
                    let after = after.filter(|a| *a < d.doc.lines.len());
                    let indent = match after.and_then(|i| d.doc.lines.get(i)).map(|l| &l.kind) {
                        Some(crate::model::LineKind::Item(it)) => format!("{}  ", it.prefix.chars().take_while(|c| c.is_whitespace()).collect::<String>()),
                        Some(crate::model::LineKind::Images { indent, .. }) => indent.clone(),
                        _ => String::new(),
                    };
                    let at = crate::editor::insert_raw(&mut d.doc, after, &crate::images::line(&indent, &f.refs, false));
                    d.selected = Some(at);
                }
            }
            d.touch(now);
            self.edit_state.clear();
            // Champ qui demande la description : l'IA décrit les images envoyées.
            if describe && Some(f.doc) == active {
                for r in &f.refs {
                    crate::ui::field_input::describe_or_offer(ctx, &r.src);
                }
            }
        }
        // Zone d'état : tous les envois en cours (même d'un autre onglet), avec « Annuler ».
        if !self.uploads.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
            egui::Area::new(egui::Id::new("rcl_uploads")).anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -36.0)).show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(380.0);
                    for u in &self.uploads {
                        let p = u.progress.lock().map(|p| p.clone()).unwrap_or_default();
                        if crate::ui::uploads::progress_ui(ui, &lang, u.target, &p) {
                            u.cancel();
                        }
                    }
                });
            });
        }
    }

    /// Description des images par l'IA : état du modèle donné aux vues, installation
    /// demandée, descriptions terminées écrites dans les champs, erreurs montrées.
    fn poll_image_descriptions(&mut self, ctx: &egui::Context) {
        use crate::ui::image_describe as d;
        let lang = self.lang.clone();
        if self.ai.vision.poll() {
            match self.ai.vision.error.clone() {
                Some(e) => {
                    self.toasts.push(Tone::Error, lang.t("images.vision_title"), e);
                }
                None => {
                    self.toasts.push(Tone::Success, lang.t("images.vision_installed"), String::new());
                    d::offer_install(ctx, false);
                }
            }
        }
        let status = d::Status { installed: crate::llm_model::VISION.installed(&self.work_dir), downloading: self.ai.vision.progress.filter(|_| self.ai.vision.running()) };
        d::set_env(ctx, status, &self.work_dir, d::language_of(&self.settings.common.language));
        if d::take_install_request(ctx) && !self.ai.vision.running() {
            let dir = self.work_dir.clone();
            self.ai.vision.start_model(ctx, &dir, &crate::llm_model::VISION);
        }
        let now = ctx.input(|i| i.time);
        for done in d::finished() {
            match done.text {
                Ok(text) => {
                    let Some(doc) = self.docs.iter_mut().find(|x| x.id == done.doc) else { continue };
                    // L'image peut avoir changé de ligne : on la cherche dans tous les champs.
                    let lines: Vec<usize> = doc.doc.item_indices().collect();
                    let mut changed = false;
                    for l in lines {
                        doc.doc.edit_item(l, |it| {
                            if !matches!(it.input, crate::model::FieldInput::Images { .. }) {
                                return;
                            }
                            let mut refs = crate::images::of_field(&it.note);
                            if let Some(r) = refs.iter_mut().find(|r| r.src == done.src) {
                                r.alt = text.clone();
                                it.note = crate::images::line("", &refs, false);
                                changed = true;
                            }
                        });
                    }
                    if changed {
                        doc.touch(now);
                    }
                }
                Err(e) => {
                    self.toasts.push(Tone::Error, lang.t("images.describe_failed"), e);
                }
            }
        }
        // Description demandée sans modèle : proposer de l'installer (taille annoncée).
        if d::install_offered(ctx) && !status.installed {
            let mb = format!("{:.0}", crate::llm_model::VISION.total_size() as f64 / 1_048_576.0);
            let mut open = true;
            egui::Window::new(lang.t("images.vision_title")).collapsible(false).resizable(false).open(&mut open).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label(rusty_ui::Text::Body.rich(lang.tf("images.vision_missing", &[("mb", &mb)])));
                ui.label(rusty_ui::Text::Caption.rich(lang.t("images.vision_note")).color(rusty_ui::tokens::TEXT_MUTED));
                if self.ai.vision.running() {
                    self.ai.vision.show(ui, &lang);
                } else {
                    ui.horizontal(|ui| {
                        if rusty_ui::button(ui, &lang.tf("images.vision_install", &[("mb", &mb)]), rusty_ui::ButtonKind::Primary).clicked() {
                            d::ask_install(ctx);
                        }
                        if rusty_ui::button(ui, &lang.t("images.later"), rusty_ui::ButtonKind::Quiet).clicked() {
                            d::offer_install(ctx, false);
                        }
                    });
                }
            });
            if !open {
                d::offer_install(ctx, false);
            }
        }
    }

    /// Origine des images de l'onglet `i` : dossier du fichier, ou serveur (avec cache).
    pub fn image_base(&self, i: usize) -> Option<crate::image_store::Base> {
        let d = self.docs.get(i)?;
        Some(match &d.remote {
            Some(r) => crate::image_store::Base::Remote { conn: r.conn.clone(), path: r.path.clone(), cache: crate::image_store::cache_dir(&self.work_dir) },
            None => crate::image_store::Base::Local(d.path.parent()?.to_path_buf()),
        })
    }

    /// Choisir des images dans l'explorateur de fichiers.
    pub fn pick_images(&mut self) {
        let files = rfd::FileDialog::new().add_filter(self.lang.t("images.filter"), &IMAGE_EXTENSIONS).pick_files().unwrap_or_default();
        if !files.is_empty() {
            self.add_images(files);
        }
    }

    /// Nouvelle ligne du même type que `after` (une case, sinon une tâche), juste dessous.
    pub fn insert_line_like(&mut self, after: usize) {
        use crate::editor::LineType;
        let ty = match self.current().and_then(|d| crate::editor::view(&d.doc, after)).map(|v| v.ty) {
            Some(t) if t.is_field() || matches!(t, LineType::Task | LineType::Choice) => t,
            _ => LineType::Task,
        };
        self.insert_line(ty, Some(after));
    }

    /// Recherche de l'éditeur : va à la ligne suivante qui contient le texte cherché.
    pub fn next_search_hit(&mut self) {
        let needle = self.search.trim().to_lowercase();
        let Some(d) = self.docs.get_mut(self.active) else { return };
        if needle.is_empty() {
            return;
        }
        let hits: Vec<usize> = d.doc.lines.iter().enumerate().filter(|(_, l)| l.raw.to_lowercase().contains(&needle)).map(|(i, _)| i).collect();
        if hits.is_empty() {
            return;
        }
        self.search_hit = (self.search_hit + 1) % hits.len();
        d.selected = Some(hits[self.search_hit]);
        self.scroll_to_line = d.selected;
    }

    // ── Explorateur : ouvrir, utiliser, éditer ─────────────────────────────────

    /// Ouvre un élément de l'explorateur (double-clic, Entrée, bouton « Ouvrir »). Un modèle
    /// demande « Utiliser / Éditer » (sauf « Ne plus demander »).
    pub fn open_entry(&mut self, e: &crate::explorer::Entry) {
        use crate::explorer::{LocalPlace, ServerPlace, Target};
        let ctx = self.ctx.clone();
        match &e.target {
            Target::LocalDir(p) => self.files.local_place = LocalPlace::Dir(p.clone()),
            Target::Remote(r) if r.is_dir => {
                self.files.server_place = if r.path.starts_with('~') && r.path == "~" { ServerPlace::Mine } else { ServerPlace::Folder(r.path.clone()) };
                self.remote_ui.results = None;
                self.remote_ui.navigate(&ctx, r.path.clone());
            }
            // Modèle du serveur : c'est **le modèle** qui s'ouvre (jamais une de mes listes). En
            // mode normal, écrire dedans crée une nouvelle copie et la suite est enregistrée
            // dans cette copie ; le modèle ne change pas. « Utiliser… », ses listes et
            // « Éditer » sont au clic droit et dans l'aperçu.
            Target::Remote(r) if e.nature.is_template() => self.remote_ui.open(&ctx, r.path.clone()),
            // Modèle de ce poste : le remplir changerait le fichier lui-même ; on demande
            // (« Ne plus demander » : seulement le nom de la copie).
            _ if e.nature.is_template() => self.ask_template(e, self.settings.use_on_double_click),
            Target::LocalFile(p) => self.open(p),
            Target::Remote(r) => self.remote_ui.open(&ctx, r.path.clone()),
            Target::Example(_) => self.ask_template(e, false),
        }
    }

    fn template_source(e: &crate::explorer::Entry) -> Option<TemplateSource> {
        use crate::explorer::Target;
        Some(match &e.target {
            Target::LocalFile(p) => TemplateSource::Local(p.clone()),
            Target::Remote(r) => TemplateSource::Server { path: r.path.clone() },
            Target::Example(id) => TemplateSource::Example(id.clone()),
            Target::LocalDir(_) => return None,
        })
    }

    /// Fenêtre « Ouvrir un modèle » (`name_only` : seulement le nom de la copie).
    fn ask_template(&mut self, e: &crate::explorer::Entry, name_only: bool) {
        let Some(src) = Self::template_source(e) else { return };
        let refused = crate::ui::files::edit_refusal(self, e);
        let dest = match &src {
            TemplateSource::Local(p) => p.parent().map(Path::to_path_buf),
            _ => Some(crate::ui::save::default_dir(self)),
        };
        let name = self.copy_name(&e.name, &src, dest.as_deref());
        self.template_open = Some(crate::ui::template_open::TemplateOpen::new(src, name, refused, dest, name_only));
    }

    /// Fenêtre « nom de la nouvelle liste » pour le modèle du serveur `path` (fenêtre des
    /// listes d'un modèle, « Nouvelle liste »).
    pub fn ask_server_template(&mut self, path: &str, title: &str) {
        let src = TemplateSource::Server { path: path.to_string() };
        let dest = Some(crate::ui::save::default_dir(self));
        let name = self.copy_name(title, &src, None);
        self.template_open = Some(crate::ui::template_open::TemplateOpen::new(src, name, None, dest, true));
    }

    /// Nom proposé pour une copie de modèle : « Modèle – date », libre (voir `free_name` ;
    /// le dossier compte seulement pour une copie locale).
    fn copy_name(&self, title: &str, src: &TemplateSource, dest: Option<&Path>) -> String {
        let date = chrono::Local::now().format("%d.%m.%Y").to_string();
        let local = matches!(src, TemplateSource::Local(_)) || (matches!(src, TemplateSource::Example(_)) && !self.files.server);
        self.free_name(&format!("{title} – {date}"), dest.filter(|_| local))
    }

    /// « Utiliser ce modèle » (aperçu) : demande seulement le nom de la copie.
    pub fn use_entry(&mut self, e: &crate::explorer::Entry) {
        self.ask_template(e, true);
    }

    /// « Éditer le modèle » (aperçu).
    pub fn edit_entry(&mut self, e: &crate::explorer::Entry) {
        let Some(src) = Self::template_source(e) else { return };
        let ctx = self.ctx.clone();
        self.edit_template(&ctx, src);
    }

    /// Utiliser un modèle : crée la copie (l'original ne change jamais) puis l'ouvre.
    /// Serveur : la copie va dans « Mes listes » ; local : dans `dest` (à côté du modèle).
    pub fn use_template(&mut self, ctx: &egui::Context, src: TemplateSource, name: String, dest: Option<PathBuf>) {
        let lang = self.lang.clone();
        let example_text = |app: &App, id: &str| {
            let code = crate::templates::lang_code(&app.lang.stem);
            let l = app.templates.iter().find(|t| t.id == id).map(|t| t.best_language(&code)).unwrap_or(code);
            crate::templates::content(&app.work_dir, id, &l)
        };
        let server_copy = matches!(src, TemplateSource::Server { .. }) || (matches!(src, TemplateSource::Example(_)) && self.files.server);
        if server_copy {
            let Some(conn) = self.remote_ui.conn.clone() else { return };
            let example = match &src {
                TemplateSource::Example(id) => example_text(self, id),
                _ => None,
            };
            let (tx, rx) = mpsc::channel();
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                let result = match (&src, example) {
                    // Une nouvelle liste à chaque fois (une par client…) ; serveur avant 0.12 :
                    // sa liste existante.
                    (TemplateSource::Server { path }, _) => conn.new_list_from(path).and_then(|copy| {
                        // Nom choisi : la copie est renommée (le serveur lui donne d'abord un nom daté).
                        if !name.is_empty() {
                            let _ = conn.rename(&copy, &name);
                        }
                        conn.list(&copy)
                    }),
                    (_, Some(text)) => conn.create_list("~", &name, &crate::editor::copy_of_template(&text, &name)).and_then(|p| conn.list(&p)),
                    _ => Err(crate::remote::RemoteError::NotFound),
                };
                let _ = tx.send(Job::OpenRemote(result, false));
                ctx2.request_repaint();
            });
            self.jobs.push(rx);
            return;
        }
        // Copie locale : contenu du modèle, cases remises à vide, à côté du modèle.
        let text = match &src {
            TemplateSource::Local(p) => std::fs::read(p).ok().map(|b| String::from_utf8_lossy(&b).into_owned()),
            TemplateSource::Example(id) => example_text(self, id),
            TemplateSource::Server { .. } => None,
        };
        let Some(text) = text else {
            self.toasts.push(Tone::Error, lang.t("templates.failed"), String::new());
            return;
        };
        // Cases à vide, titre = nom choisi (deux copies du même modèle ont chacune leur nom).
        let text = crate::editor::copy_of_template(&text, &name);
        let dir = dest.unwrap_or_else(|| crate::ui::save::default_dir(self));
        let file = crate::explorer::free_path(&dir, &name);
        match crate::document::write_atomic(&file, &text) {
            Ok(()) => {
                self.settings.last_local_dir = Some(dir);
                self.open(&file);
                self.mode = DocMode::Fill;
                self.files.refresh_local();
                self.toasts.push(Tone::Success, lang.t("templates.created"), file.display().to_string());
            }
            Err(e) => {
                self.toasts.push(Tone::Error, lang.t("templates.failed"), e.to_string());
            }
        }
    }

    /// Éditer un modèle : l'original s'ouvre en mode Éditer (bandeau d'avertissement).
    pub fn edit_template(&mut self, ctx: &egui::Context, src: TemplateSource) {
        match src {
            TemplateSource::Local(p) => {
                self.open(&p);
                self.set_mode(DocMode::Edit);
            }
            TemplateSource::Server { path } => {
                let Some(conn) = self.remote_ui.conn.clone() else { return };
                let (tx, rx) = mpsc::channel();
                let ctx2 = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(Job::OpenRemote(conn.list(&path), true));
                    ctx2.request_repaint();
                });
                self.jobs.push(rx);
            }
            TemplateSource::Example(_) => {}
        }
    }

    /// « Utiliser plutôt » (bandeau du modèle en édition) : copie du modèle ouvert, au nom
    /// demandé.
    pub fn use_open_template(&mut self) {
        let Some(d) = self.current() else { return };
        let src = match &d.remote {
            Some(r) => TemplateSource::Server { path: r.path.clone() },
            None => TemplateSource::Local(d.path.clone()),
        };
        let dest = d.path.parent().map(Path::to_path_buf);
        let name = self.copy_name(&d.name(), &src, dest.as_deref());
        self.template_open = Some(crate::ui::template_open::TemplateOpen::new(src, name, None, dest, true));
    }

    // ── Dupliquer une liste ────────────────────────────────────────────────────

    /// Nom libre pour une nouvelle liste : `base` s'il est libre, sinon « base (2) »,
    /// « base (3) »… Libre : aucun onglet ouvert de ce nom et, en local (`dir`), aucun
    /// fichier de ce nom dans le dossier.
    pub fn free_name(&self, base: &str, dir: Option<&Path>) -> String {
        let taken = |name: &str| {
            self.docs.iter().any(|d| d.name() == name) || dir.is_some_and(|d| d.join(crate::explorer::safe_file_name(name)).exists())
        };
        let mut name = base.to_string();
        let mut n = 2;
        while taken(&name) && n < 1000 {
            name = format!("{base} ({n})");
            n += 1;
        }
        name
    }

    /// Crée une nouvelle liste copiée de `src`, nommée `name`, et l'ouvre dans un onglet.
    /// Local : à côté de l'original ; brouillon : nouveau brouillon ; serveur : « Mes listes ».
    pub fn duplicate(&mut self, ctx: &egui::Context, src: crate::ui::duplicate::DupSource, name: String, keep: crate::editor::Keep) {
        use crate::ui::duplicate::DupSource;
        let lang = self.lang.clone();
        // Liste du serveur pas encore lue : lecture, copie et création en arrière-plan.
        if let DupSource::Remote(path) = &src {
            let Some(conn) = self.remote_ui.conn.clone() else { return };
            let (tx, rx) = mpsc::channel();
            let (path, ctx2) = (path.clone(), ctx.clone());
            std::thread::spawn(move || {
                let result = conn.list(&path).and_then(|data| {
                    let text = crate::editor::copy_of(&data.text, &name, keep);
                    conn.create_list("~", &name, &text)
                }).and_then(|p| conn.list(&p));
                let _ = tx.send(Job::OpenRemote(result, false));
                ctx2.request_repaint();
            });
            self.jobs.push(rx);
            return;
        }
        // Onglet : son contenu actuel ; fichier local : relu sur le disque.
        let (text, dir, conn, draft) = match &src {
            DupSource::Tab(id) => {
                let Some(d) = self.docs.iter().find(|d| d.id == *id) else { return };
                (Some(crate::markdown::write(&d.doc)), d.path.parent().map(Path::to_path_buf), d.remote.as_ref().map(|r| r.conn.clone()), d.draft)
            }
            DupSource::Local(p) => (std::fs::read(p).ok().map(|b| String::from_utf8_lossy(&b).into_owned()), p.parent().map(Path::to_path_buf), None, false),
            DupSource::Remote(_) => unreachable!("traité plus haut"),
        };
        let Some(text) = text else {
            self.toasts.push(Tone::Error, lang.t("dup.failed"), String::new());
            return;
        };
        let text = crate::editor::copy_of(&text, &name, keep);
        if let Some(conn) = conn {
            let (tx, rx) = mpsc::channel();
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                let result = conn.create_list("~", &name, &text).and_then(|p| conn.list(&p));
                let _ = tx.send(Job::OpenRemote(result, false));
                ctx2.request_repaint();
            });
            self.jobs.push(rx);
            return;
        }
        if draft {
            if self.create_draft(&name, &text) {
                self.set_mode(DocMode::Fill);
            }
            return;
        }
        let dir = dir.unwrap_or_else(|| crate::ui::save::default_dir(self));
        let file = crate::explorer::free_path(&dir, &name);
        match crate::document::write_atomic(&file, &text) {
            Ok(()) => {
                self.open(&file);
                self.files.refresh_local();
                self.toasts.push(Tone::Success, lang.t("dup.created"), file.display().to_string());
            }
            Err(e) => {
                self.toasts.push(Tone::Error, lang.t("dup.failed"), e.to_string());
            }
        }
    }

    /// Ouvre la page `next` du serveur connecté dans le navigateur, sans redemander le mot
    /// de passe (ticket demandé en arrière-plan).
    pub fn open_web(&mut self, next: &str) {
        let Some(conn) = self.remote_ui.conn.clone() else { return };
        let (tx, rx) = mpsc::channel();
        let (next, ctx) = (next.to_string(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Job::OpenWeb(conn.web_url(&next)));
            ctx.request_repaint();
        });
        self.jobs.push(rx);
    }

    /// « Envoyer au serveur… » : fenêtre Enregistrer côté serveur pour un fichier local.
    pub fn send_to_server(&mut self, path: PathBuf) {
        let ctx = self.ctx.clone();
        crate::ui::save::start_file(self, &ctx, path);
    }

    /// Réponses des travaux en arrière-plan.
    fn poll_jobs(&mut self, ctx: &egui::Context) {
        let mut done = Vec::new();
        self.jobs.retain(|rx| match rx.try_recv() {
            Ok(j) => {
                done.push(j);
                false
            }
            Err(mpsc::TryRecvError::Empty) => true,
            Err(_) => false,
        });
        let lang = self.lang.clone();
        for job in done {
            match job {
                Job::OpenRemote(Ok(data), editing) => {
                    if let Some(conn) = self.remote_ui.conn.clone() {
                        self.open_remote(conn, &data);
                        if let Some(link) = self.docs.get_mut(self.active).and_then(|d| d.remote.as_mut()) {
                            link.editing_template = editing && link.can_edit_template;
                        }
                        self.set_mode(if editing { DocMode::Edit } else { DocMode::Fill });
                        self.remote_ui.reload(ctx);
                    }
                }
                Job::OpenWeb(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
                Job::OpenRemote(Err(e), _) => {
                    self.toasts.push(Tone::Error, lang.t("open.failed"), crate::ui::remote::error_text(&lang, &e));
                }
                Job::TemplateSaved(id, result) => {
                    let Some(d) = self.docs.iter_mut().find(|d| d.id == id) else { continue };
                    match result {
                        Ok(text) => {
                            let mut structure = false;
                            let mut finish = false;
                            if let Some(link) = d.remote.as_mut() {
                                link.synced = crate::markdown::parse(&text);
                                link.base = text;
                                structure = link.editing_structure;
                                // « Enregistrer et terminer » : retour au remplissage, case par case.
                                if std::mem::take(&mut link.finish_after_save) {
                                    link.set_editing_text(false);
                                    finish = true;
                                }
                            }
                            d.dirty_since = None;
                            self.last_saved = Some(chrono::Local::now().format("%H:%M").to_string());
                            // Modèle : enregistré sur demande, on le confirme. Sa liste : enregistrée
                            // seule au fil de la saisie ; l'heure dans la barre d'état suffit.
                            if !structure {
                                self.toasts.push(Tone::Success, lang.t("save.template_saved"), d.name());
                            }
                            if finish && self.docs.get(self.active).is_some_and(|a| a.id == id) {
                                self.set_mode(DocMode::Fill);
                            }
                        }
                        Err(e) => {
                            // Gardé ici : rien n'est perdu ; l'utilisateur peut réessayer.
                            d.dirty_since = Some(f64::MAX / 2.0);
                            let structure = d.remote.as_ref().is_some_and(|r| !r.editing_template);
                            if let Some(link) = d.remote.as_mut() {
                                link.finish_after_save = false;
                            }
                            // Refus du serveur pour sa propre liste : dire pourquoi (serveur trop
                            // ancien, ou liste partagée), pas « pas permis pour votre compte ».
                            let text = if structure && matches!(e, crate::remote::RemoteError::Forbidden) { lang.t("save.structure_refused") } else { crate::ui::remote::error_text(&lang, &e) };
                            self.toasts.push(Tone::Error, lang.t("web.msg_unsaved"), text);
                        }
                    }
                }
            }
        }
    }

    /// Export de l'onglet actif dans le format choisi.
    pub fn export(&mut self, ctx: &egui::Context, format: Format) {
        let Some(doc) = self.current() else { return };
        // Nom proposé : le premier titre de la liste (nom du fichier d'une liste du serveur :
        // identifiant illisible), sans les caractères refusés par Windows.
        let name = format!("{}.{}", doc.doc.export_name(&doc.name()), format.extension());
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
        // Mots de passe masqués si le réglage d'impression le demande (PDF, HTML, Markdown).
        let exported = if self.settings.page.hide_passwords { crate::ui::field_input::mask_passwords(&doc.doc) } else { doc.doc.clone() };
        let bytes = match format {
            Format::Pdf => {
                let footer = |p: usize, t: usize| lang.tf("view.page_of", &[("page", &p.to_string()), ("total", &t.to_string())]);
                crate::pdf::render(ctx, &exported, &self.settings.page, &doc.name(), &footer, self.docs.iter().position(|x| std::ptr::eq(x, doc)).and_then(|i| self.image_base(i)))
            }
            _ => export::render(&exported, format, &export::Labels { state: &state, generated }).into_bytes(),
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

    /// « Modèle vide » : la liste active enregistrée comme modèle, cases, notes et valeurs
    /// effacées (un mot de passe verrouillé reste), même titre.
    pub fn export_template(&mut self) {
        let Some(doc) = self.current() else { return };
        let name = format!("{} - {}.md", doc.doc.export_name(&doc.name()), self.lang.t("export.template_suffix"));
        let dialog = rfd::FileDialog::new().set_file_name(&name).add_filter(self.lang.t("export.markdown"), &["md"]);
        let dialog = match doc.path.parent().filter(|p| doc.remote.is_none() && p.is_dir()) {
            Some(dir) => dialog.set_directory(dir),
            None => dialog,
        };
        let Some(dest) = dialog.save_file() else { return };
        let dest = crate::document::with_extension(dest, "md");
        let text = crate::editor::copy_of(&crate::markdown::write(&doc.doc), &doc.name(), crate::editor::Keep::default());
        match crate::document::write_atomic(&dest, &text) {
            Ok(()) => {
                self.files.refresh_local();
                self.toasts.push(Tone::Success, self.lang.t("export.template_done"), dest.display().to_string());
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
            if !online || !self.settings.common.check_updates {
                self.startup_update = false;
            }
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
            // Mise à jour trouvée au démarrage : proposée avant la connexion au serveur.
            let startup = std::mem::take(&mut self.startup_update);
            match status {
                UpdateStatus::Available(release) => {
                    self.update = Some(release);
                    if manual || startup {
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

    /// Démarrage : la connexion automatique au serveur attend la vérification des mises à
    /// jour (au plus 6 s, puis elle part quand même).
    pub fn ready_to_connect(&self, now: f64) -> bool {
        !self.startup_update || now > 6.0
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

    /// Barre d'état (serveur, dernier enregistrement), menu latéral (nombre d'onglets,
    /// notifications, réduit par section) et barre d'outils (titre + nature du document).
    fn chrome(&mut self, ctx: &egui::Context) -> ui_kit::ChromeAction {
        let lang = self.lang.clone();
        let languages = lang.tf("kit.languages_count", &[("count", &rusty_core::lang::STEMS.len().to_string())]);
        let update_version = self.update.as_ref().map(|r| r.version.clone());
        let server = self.remote_ui.conn.as_ref().map(|c| format!("{} · {}", crate::remote::host_key(&c.base), c.user));
        let saved = self.last_saved.as_ref().map(|t| lang.tf("status.saved_at", &[("time", t)]));
        let local = lang.t("status.local");
        let server_tip = lang.t("status.server_tip");
        let mut extras = vec![match &server {
            Some(s) => ui_kit::StatusExtra { icon: Some(ui_kit::icons::phosphor::CLOUD_CHECK), icon_color: rusty_ui::tokens::SUCCESS, text: s, mono: true, hover: Some(&server_tip) },
            None => ui_kit::StatusExtra { icon: Some(ui_kit::icons::phosphor::DESKTOP), icon_color: rusty_ui::tokens::TEXT_SECONDARY, text: &local, mono: false, hover: Some(&server_tip) },
        }];
        if let Some(t) = &saved {
            extras.push(ui_kit::StatusExtra { icon: Some(ui_kit::icons::phosphor::FLOPPY_DISK), icon_color: rusty_ui::tokens::TEXT_SECONDARY, text: t, mono: false, hover: None });
        }
        let status = ui_kit::status_bar_with(ctx, &ui_kit::StatusInfo { online: self.online, languages: &languages, update: update_version.as_deref(), version: VERSION }, &extras);
        let mut action = status.action;
        if status.extra == Some(0) {
            self.section = Section::Remote;
        }
        let info = self.app_info();
        // Administration : seulement connecté à un serveur avec un compte administrateur.
        let is_admin = self.remote_ui.conn.as_ref().is_some_and(|c| c.admin);
        if self.section == Section::Admin && !is_admin {
            self.section = Section::Remote;
        }
        let sections: Vec<&(Section, &str, &str)> = SECTIONS.iter().filter(|(s, _, _)| *s != Section::Admin || is_admin).collect();
        let labels: Vec<String> = sections.iter().map(|(_, key, _)| lang.t(key)).collect();
        let unread = self.bell.unread();
        let entries: Vec<ui_kit::SidebarEntry> = sections
            .iter()
            .zip(&labels)
            .map(|((s, _, icon), label)| ui_kit::SidebarEntry {
                icon,
                label,
                count: (*s == Section::Checklist && !self.docs.is_empty()).then_some(self.docs.len()),
                alert: if *s == Section::Remote { unread } else { 0 },
            })
            .collect();
        let mut selected = sections.iter().position(|(s, _, _)| *s == self.section).unwrap_or(0);
        // Menu réduit mémorisé par section : réduit par défaut dans l'éditeur (place aux pages).
        let key = self.section.key();
        let mut collapsed = self.settings.collapsed.get(key).copied().unwrap_or(self.section == Section::Checklist);
        let before = collapsed;
        let a = ui_kit::sidebar_entries(ctx, &mut self.logo, &info, &entries, &mut selected, &mut collapsed);
        if a != ui_kit::ChromeAction::None {
            action = a;
        }
        if collapsed != before {
            self.settings.collapsed.insert(key.to_string(), collapsed);
            self.save_settings();
        }
        self.section = sections[selected.min(sections.len() - 1)].0;
        let (title, badge) = match (self.section, self.current()) {
            (Section::Checklist, Some(d)) => (d.name(), d.nature().badge().map(|(k, kind)| (lang.t(k), kind))),
            _ => (labels[selected.min(labels.len() - 1)].clone(), None),
        };
        let mut toolbar = crate::ui::ToolbarAction::None;
        let a = ui_kit::toolbar_titled(ctx, &title, badge.as_ref().map(|(t, k)| (t.as_str(), *k)), |ui| toolbar = crate::ui::toolbar(self, ui));
        if a != ui_kit::ChromeAction::None {
            action = a;
        }
        crate::ui::run_toolbar(self, ctx, toolbar);
        action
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
            self.switch_to((self.active + 1) % self.docs.len());
        }
        if pressed(Modifiers::COMMAND, Key::N) {
            self.new_blank();
        }
        if pressed(Modifiers::COMMAND, Key::I) {
            crate::ui::import::start(self, ctx);
        }
        if pressed(Modifiers::COMMAND, Key::P) {
            self.print(ctx);
        }
        if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::L) && self.remote_ui.conn.is_some() {
            self.files.server = !self.files.server;
            self.section = Section::Files;
        }
        // Modes de l'éditeur (seulement ceux permis pour l'onglet).
        for (k, mode) in [(Key::Num1, DocMode::Fill), (Key::Num2, DocMode::Edit), (Key::Num3, DocMode::Text)] {
            if self.section == Section::Checklist && pressed(Modifiers::COMMAND, k) {
                let i = DocMode::ALL.iter().position(|m| *m == mode).unwrap_or(0);
                if crate::ui::checklist::allowed_modes(self)[i] {
                    self.request_mode(mode);
                }
            }
        }
        // Annuler / rétablir du document (un champ de texte garde les siens).
        if self.section == Section::Checklist && !ctx.wants_keyboard_input() {
            let now = ctx.input(|i| i.time);
            if pressed(Modifiers::COMMAND, Key::Z) {
                self.step_history(false, now);
            }
            if pressed(Modifiers::COMMAND, Key::Y) || pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) {
                self.step_history(true, now);
            }
        }
    }

    /// Imprimer : la fenêtre d'impression (aperçu, imprimante, papier, copies).
    pub fn print(&mut self, _ctx: &egui::Context) {
        crate::ui::print_dialog::open(self);
    }

    /// PDF de l'onglet actif (même rendu que l'export) et son nom (premier titre).
    pub fn print_pdf(&self, ctx: &egui::Context) -> Option<(Vec<u8>, String)> {
        let doc = self.current()?;
        let lang = self.lang.clone();
        let footer = |p: usize, t: usize| lang.tf("view.page_of", &[("page", &p.to_string()), ("total", &t.to_string())]);
        let printed = if self.settings.page.hide_passwords { crate::ui::field_input::mask_passwords(&doc.doc) } else { doc.doc.clone() };
        let bytes = crate::pdf::render(ctx, &printed, &self.settings.page, &doc.name(), &footer, self.image_base(self.active));
        Some((bytes, doc.doc.export_name(&doc.name())))
    }

    /// Ouvre un PDF dans le lecteur du système (copie temporaire).
    pub fn open_pdf(&mut self, bytes: &[u8], name: &str) {
        let dir = std::env::temp_dir().join("rusty_checklist_print");
        let file = dir.join(format!("{name}.pdf"));
        match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, bytes)) {
            Ok(()) => ui_kit::open_path(&file.display().to_string()),
            Err(e) => {
                self.toasts.push(Tone::Error, self.lang.t("export.failed"), e.to_string());
            }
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
        crate::ui::servers::poll(self, ctx);
        self.poll_remote_docs(ctx, now);
        self.poll_jobs(ctx);
        self.poll_image_descriptions(ctx);
        self.poll_uploads(ctx);
        crate::ui::assistant::set_compute(self.settings.ai_compute);
        self.shortcuts(ctx);
        self.autosave(now);

        // Fichiers déposés sur la fenêtre : dans Fichiers, le bandeau de dépôt les reçoit ;
        // ailleurs, ils s'ouvrent ici.
        if self.section != Section::Files {
            let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
            // Images déposées sur une checklist ouverte : jointes à la liste ; le reste s'ouvre.
            let (images, others): (Vec<PathBuf>, Vec<PathBuf>) = dropped.into_iter().partition(|f| is_image_file(f));
            if !images.is_empty() && self.section == Section::Checklist && self.current().is_some() {
                self.add_images(images);
            } else {
                for f in images {
                    self.open(&f);
                }
            }
            for f in others {
                self.open(&f);
            }
        }

        // ── Châssis : barre d'état, menu latéral, barre d'outils ─────────────────
        let action = self.chrome(ctx);
        match action {
            // « À propos » est dans la fenêtre des paramètres (rouage).
            ui_kit::ChromeAction::Settings | ui_kit::ChromeAction::About => self.show_settings = true,
            ui_kit::ChromeAction::Language => self.show_language = true,
            ui_kit::ChromeAction::Update => self.show_update = true,
            ui_kit::ChromeAction::None => {}
        }

        match self.section {
            Section::Files => crate::ui::files::show(self, ctx),
            Section::Checklist => crate::ui::checklist::show(self, ctx, now),
            Section::Ai => ui_kit::content(ctx, true, |ui| crate::ui::ai::show(self, ui, now)),
            Section::Remote => ui_kit::content(ctx, true, |ui| crate::ui::remote::show(self, ui)),
            Section::Admin => ui_kit::content(ctx, true, |ui| crate::ui::admin::show(self, ui)),
        }

        crate::ui::confirm(self, ctx);
        crate::ui::remote::rename_dialog(self, ctx);
        self.kit_windows(ctx);
        crate::ui::save::show(self, ctx);
        crate::ui::import::show(self, ctx);
        crate::ui::template_open::show(self, ctx);
        crate::ui::duplicate::show(self, ctx);
        crate::ui::template_lists::show(self, ctx);
        crate::ui::print_dialog::show(self, ctx);
        crate::ui::remote::splash(self, ctx);
        self.toasts.show(ctx);
        self.zones.end_frame(ctx);
        // Enregistrement automatique à venir : un redessin le déclenche à temps.
        if self.docs.iter().any(|d| d.is_dirty()) || !self.jobs.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
    }
}
