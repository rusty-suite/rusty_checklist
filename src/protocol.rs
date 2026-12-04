//! Messages échangés entre le serveur et le client lourd (JSON). Un seul endroit pour les
//! deux côtés : le serveur les écrit (`server::web`), le client les lit (`remote`).
//!
//! Le client n'écrit jamais un fichier du serveur : il lit (`/api/browse`, `/api/home`,
//! `/api/list`) et envoie des **instructions** de modification (`/api/edit`, avec la valeur
//! vue avant), appliquées par le serveur selon les droits, avec historique et protection des
//! conflits.

use crate::model::{ChoiceStatus, ItemKind, State, TaskStatus};
use serde::{Deserialize, Serialize};

/// Session ouverte : compte et jeton anti-CSRF à joindre aux modifications (`X-CSRF`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub user: String,
    pub csrf: String,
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
}

/// Contenu d'un dossier visible par le compte.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Browse {
    pub path: String,
    pub entries: Vec<RemoteEntry>,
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
