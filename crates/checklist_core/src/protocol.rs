//! Messages échangés entre le serveur et le client lourd (JSON). Un seul endroit pour les
//! deux côtés : le serveur les écrit (`server::web`), le client les lit (`remote`).
//!
//! Le client n'écrit jamais un fichier du serveur : il lit (`/api/browse`, `/api/home`,
//! `/api/list`) et envoie des **instructions** de modification (`/api/edit`, avec la valeur
//! vue avant), appliquées par le serveur selon les droits, avec historique et protection des
//! conflits.

use crate::model::{ChoiceStatus, ItemKind, State, TaskStatus};
use serde::{Deserialize, Serialize};

/// Ticket d'ouverture de la vue web (`POST /api/web_ticket`) : à usage unique, valable une
/// minute ; `GET /sso?t=<ticket>&next=<page>` ouvre la session web du même compte.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WebTicket {
    pub ticket: String,
}

/// Session ouverte : compte et jeton anti-CSRF à joindre aux modifications (`X-CSRF`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub user: String,
    pub csrf: String,
    /// Compte administrateur : le client montre la page Administration (absent des
    /// serveurs plus anciens : `false`).
    #[serde(default)]
    pub admin: bool,
}

// ─── Administration (comptes administrateurs seulement) ─────────────────────────────────
//
// `GET /api/admin` renvoie un [`AdminView`] ; `POST /api/admin` (JSON, en-tête `X-CSRF`)
// applique un [`AdminOp`] et renvoie un [`AdminReply`]. La page web « Administration »
// applique les mêmes opérations (même code côté serveur) : client et web restent pareils.

/// Droits par dossier : chemin relatif (`""` = racine) → identifiants des droits
/// (`read`, `use`, `collaborate`, `create`, `edit_templates`, `manage`).
pub type AdminRules = std::collections::BTreeMap<String, Vec<String>>;

/// Un compte vu par l'administration (jamais l'empreinte du mot de passe).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AdminAccount {
    pub name: String,
    pub admin: bool,
    pub groups: Vec<String>,
    pub rights: AdminRules,
    /// Droit « Assistant depuis le web » (le modèle du serveur rédige pour ce compte ; un
    /// administrateur l'a toujours). Absent d'un ancien serveur.
    #[serde(default)]
    pub assistant: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AdminGroup {
    pub name: String,
    pub rights: AdminRules,
}

/// Vue d'ensemble : comptes, groupes, dossiers de l'arborescence, droits existants (dans
/// l'ordre d'affichage) et longueur minimale des mots de passe.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AdminView {
    pub accounts: Vec<AdminAccount>,
    pub groups: Vec<AdminGroup>,
    pub folders: Vec<String>,
    pub rights: Vec<String>,
    pub min_password: usize,
    /// Modèle de l'assistant sur le serveur ; `None` : serveur sans assistant (ancien).
    #[serde(default)]
    pub assistant: Option<AssistantModel>,
}

/// Où faire tourner le modèle de rédaction (réglage « Calcul de l'IA », dans le programme et
/// pour le serveur ; voir `engine`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Compute {
    /// Carte graphique dédiée s'il y en a une, sinon le processeur.
    #[default]
    Auto,
    Cpu,
    /// Carte graphique (dédiée, sinon intégrée) ; processeur s'il n'y en a aucune d'utilisable.
    Gpu,
}

/// État du modèle de langage de l'assistant sur le serveur.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AssistantModel {
    pub installed: bool,
    /// Taille à télécharger (octets).
    pub size: u64,
    /// Téléchargement en cours : (reçus, total).
    #[serde(default)]
    pub downloading: Option<(u64, u64)>,
    /// Dernière erreur de téléchargement.
    #[serde(default)]
    pub error: String,
    /// Réglage « Calcul de l'IA » du serveur.
    #[serde(default)]
    pub compute: Compute,
    /// Cartes graphiques du serveur (nom, « intégrée » ou non).
    #[serde(default)]
    pub devices: Vec<(String, bool)>,
    /// Où le modèle a tourné la dernière fois (`""` : pas encore ; « cpu » ; nom de la carte).
    #[serde(default)]
    pub place: String,
}

/// État de l'assistant du serveur pour le compte connecté (`/api/assistant/status`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AssistantStatus {
    /// Le compte peut faire rédiger le serveur (droit « Assistant depuis le web »).
    pub allowed: bool,
    pub installed: bool,
    /// Une rédaction est en cours (une seule à la fois sur le serveur).
    pub busy: bool,
}

/// Une opération d'administration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum AdminOp {
    CreateAccount { name: String, password: String, admin: bool },
    SetPassword { name: String, password: String },
    SetAdmin { name: String, admin: bool },
    /// Renommer un compte (droits, groupes, listes partagées et espace personnel suivent).
    RenameAccount { name: String, new_name: String },
    DeleteAccount { name: String },
    CreateGroup { name: String },
    RenameGroup { name: String, new_name: String },
    DeleteGroup { name: String },
    SetMember { account: String, group: String, member: bool },
    /// Droits d'un compte (`group` faux) ou d'un groupe sur un dossier ; liste vide : retirés.
    SetRights { group: bool, subject: String, folder: String, rights: Vec<String> },
    /// Nouveau dossier dans l'arborescence partagée.
    Mkdir { parent: String, name: String },
    /// Droit « Assistant depuis le web » d'un compte.
    SetAssistant { name: String, assistant: bool },
    /// Modèle de l'assistant sur le serveur : télécharger (`true`) ou supprimer (`false`).
    AssistantModel { install: bool },
    /// Réglage « Calcul de l'IA » du serveur.
    AssistantCompute { compute: Compute },
}

/// Réponse à une opération : vue à jour, ou code d'erreur (`name`, `password`, `exists`,
/// `unknown`, `self`, `last_admin`, `right`, `folder`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AdminReply {
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub view: Option<AdminView>,
}

/// Un élément d'un dossier, ou une liste de l'accueil.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RemoteEntry {
    /// Chemin d'adresse (`~/…` pour l'espace personnel).
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    /// Liste partagée (sinon modèle, ou copie personnelle si `mine`).
    #[serde(default)]
    pub shared: bool,
    #[serde(default)]
    pub mine: bool,
    /// (traités, total, « Pas OK » + « Annulé »).
    #[serde(default)]
    pub progress: Option<(usize, usize, usize)>,
    /// État pour le compte : `start` (modèle pas commencé), `progress` (sa liste),
    /// `shared` (liste partagée) ; vide pour un dossier.
    #[serde(default)]
    pub state: String,
    /// Précision affichée sous le nom (« Invité par … », « Partagée avec : … »).
    #[serde(default)]
    pub sub: String,
    /// Actions permises au compte (menu du clic droit).
    #[serde(default)]
    pub can_rename: bool,
    #[serde(default)]
    pub can_leave: bool,
    #[serde(default)]
    pub can_remove: bool,
    /// Date de modification (secondes depuis 1970) ; absente des serveurs plus anciens.
    #[serde(default)]
    pub modified: Option<u64>,
    /// Modèle : nombre de mes listes **en cours** créées depuis lui (serveur 0.12 ou plus).
    #[serde(default)]
    pub lists: usize,
    /// Ma liste marquée « terminée » (rangée à part dans « Mes listes »).
    #[serde(default)]
    pub finished: bool,
}

/// Contenu d'un dossier visible par le compte.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Browse {
    pub path: String,
    pub entries: Vec<RemoteEntry>,
    /// Accès direct : dossier de premier niveau du compte qui contient `path` (vide : depuis
    /// la racine). Le fil d'Ariane commence là ; les dossiers parents ne sont jamais montrés.
    #[serde(default)]
    pub base: String,
    /// Le compte peut créer dans ce dossier (son espace, ou droit « Créer ») : le client y
    /// propose « Enregistrer ici ».
    #[serde(default)]
    pub can_create: bool,
}

/// Accueil : mes listes en cours, celles où l'on m'a invité, celles que j'ai partagées.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Home {
    pub mine: Vec<RemoteEntry>,
    pub shared_with_me: Vec<RemoteEntry>,
    #[serde(default)]
    pub shared_by_me: Vec<RemoteEntry>,
    pub recent: Vec<RemoteEntry>,
}

/// Résultats d'une recherche (les plus pertinents d'abord).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Search {
    pub query: String,
    pub entries: Vec<RemoteEntry>,
}

/// Une liste lue : son Markdown et ce que le compte peut en faire.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListData {
    pub path: String,
    pub text: String,
    pub version: u64,
    pub shared: bool,
    pub mine: bool,
    /// Changer les cases et notes (liste partagée, ou sa copie).
    pub fill: bool,
    /// Modèle utilisable : la première modification crée la copie personnelle.
    pub copy: bool,
    /// Nom affiché (checklist de travail : le nom qu'on lui a donné ; modèle : son nom).
    #[serde(default)]
    pub name: String,
    /// Le compte peut modifier ce modèle (droit « Modifier les modèles ») ; absent des
    /// serveurs plus anciens : faux.
    #[serde(default)]
    pub edit_template: bool,
}

/// Réponse à une instruction acceptée.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditReply {
    pub path: String,
    pub line: usize,
    pub state: String,
    pub note: String,
    pub version: u64,
    #[serde(default)]
    pub moved: Option<String>,
    /// Nom de la checklist de travail tout juste créée (à proposer de renommer).
    #[serde(default)]
    pub moved_name: Option<String>,
}

/// Réponse d'une instruction refusée (`error` : `conflict`, `changed`, `locked`…). Pour un
/// conflit : la valeur actuelle et qui l'a posée.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EditRefusal {
    pub error: String,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub by: Option<String>,
}

/// Nom d'un état dans les messages (`todo`, `done`…).
pub fn state_name(s: State) -> &'static str {
    match s {
        State::Todo => "todo",
        State::Progress => "progress",
        State::Done => "done",
        State::Cancel => "cancel",
        State::Ok => "ok",
        State::Nok => "nok",
    }
}

/// État demandé → nouvel état de la case (même type de case seulement).
pub fn parse_state(current: ItemKind, name: &str) -> Option<ItemKind> {
    Some(match (current, name) {
        (ItemKind::Task(_), "todo") => ItemKind::Task(TaskStatus::Todo),
        (ItemKind::Task(_), "progress") => ItemKind::Task(TaskStatus::Progress),
        (ItemKind::Task(_), "done") => ItemKind::Task(TaskStatus::Done),
        (ItemKind::Task(_), "cancel") => ItemKind::Task(TaskStatus::Cancel),
        (ItemKind::Choice(_), "todo") => ItemKind::Choice(ChoiceStatus::Todo),
        (ItemKind::Choice(_), "ok") => ItemKind::Choice(ChoiceStatus::Ok),
        (ItemKind::Choice(_), "nok") => ItemKind::Choice(ChoiceStatus::Nok),
        _ => return None,
    })
}

// ─── Notifications (cloche) ─────────────────────────────────────────────────
//
// `GET /api/notifications` (même format que `rusty_server::notify::Feed`) et
// `POST /api/notifications/read` (`{"id": n}` ou `{"all": true}`, en-tête `X-CSRF`).

/// Une notification du compte.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub id: u64,
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub link: String,
    /// Heure Unix (secondes).
    pub at: u64,
    #[serde(default)]
    pub read: bool,
}

/// Notifications du compte, les plus récentes d'abord.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NoteFeed {
    pub unread: usize,
    pub items: Vec<Note>,
}

/// Imprimante partagée par le serveur (`GET /api/printers`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ServerPrinter {
    pub name: String,
}

/// Compatibilité client / serveur (charte Rusty Suite, section 14), au même endroit pour les
/// deux côtés : le serveur se présente avec ces valeurs (`GET /api/info`), le programme les
/// compare avant d'utiliser une fonction.
pub mod compat {
    /// Protocole parlé : + 1 seulement pour une rupture (une fonction ajoutée = une capacité).
    pub const PROTOCOL: u32 = 1;
    /// Protocole minimal des programmes acceptés par le serveur : 0 = tous, même antérieurs
    /// au standard.
    pub const MIN_CLIENT_PROTOCOL: u32 = 0;
    /// Protocole minimal du serveur dont le programme a besoin : 0 = tout serveur ; les
    /// fonctions plus récentes sont vérifiées une à une (capacités ci-dessous).
    pub const MIN_SERVER_PROTOCOL: u32 = 0;

    /// Plusieurs listes par modèle (`/api/copies`, `/api/use` avec `new`).
    pub const COPIES: &str = "copies";
    /// Listes terminées (`/api/finish`).
    pub const FINISH: &str = "finish";
    /// Ouverture du site déjà connecté (`/api/web_ticket`).
    pub const WEB_TICKET: &str = "web_ticket";
    /// Changement de structure de sa propre liste.
    pub const OWN_STRUCTURE: &str = "own_structure";
    /// Navigation : un modèle s'ouvre lui-même, pas la liste qu'on en a faite.
    pub const TEMPLATE_FIRST: &str = "template_first";
    /// Génération réglable des mots de passe (marqueur `password` étendu).
    pub const PWGEN: &str = "pwgen";
    /// Impression sur les imprimantes partagées par le serveur (`/api/printers`, `/api/print`).
    pub const PRINT: &str = "print";

    /// Capacités annoncées par le serveur de cette version.
    pub const FEATURES: [&str; 7] = [COPIES, FINISH, WEB_TICKET, OWN_STRUCTURE, TEMPLATE_FIRST, PWGEN, PRINT];
}
