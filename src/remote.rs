//! Client lourd : connexion à un serveur Rusty Checklist, lecture des listes et envoi des
//! modifications sous forme d'**instructions** (le serveur les applique : droits, historique,
//! protection des conflits). Rien n'est jamais écrit directement dans un fichier du serveur.
//!
//! Sécurité : le serveur a un certificat auto-signé ; le client vérifie son **empreinte
//! SHA-256** (épinglée au premier contact après confirmation de l'utilisateur, puis exigée à
//! chaque connexion). Une empreinte différente refuse la connexion.
//!
//! Appels bloquants : à lancer hors du fil de l'interface (voir `ui::remote`).

use crate::protocol::{Browse, EditRefusal, EditReply, Home, ListData, SessionInfo};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Délai maximal d'une requête.
const TIMEOUT: Duration = Duration::from_secs(15);

/// Raison d'un échec, à montrer en clair.
#[derive(Clone, Debug, PartialEq)]
pub enum RemoteError {
    /// Le certificat présenté n'a pas l'empreinte attendue (`seen` : celle vue).
    Certificate { seen: Option<String> },
    /// Nom de compte ou mot de passe refusé (ou trop d'essais).
    Login,
    /// Session expirée : il faut se reconnecter.
    Session,
    Forbidden,
    NotFound,
    /// Modification refusée par le serveur (`conflict`, `changed`, `locked`…).
    Refused(EditRefusal),
    Network(String),
}

/// Empreinte SHA-256 d'un certificat, au format du serveur (`AB:CD:…`).
pub fn fingerprint(der: &[u8]) -> String {
    Sha256::digest(der).iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

/// Vérifie que le serveur présente le certificat d'empreinte attendue (et note celle vue).
#[derive(Debug)]
struct Pinned {
    expect: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(&self, end_entity: &CertificateDer<'_>, _intermediates: &[CertificateDer<'_>], _name: &ServerName<'_>, _ocsp: &[u8], _now: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        let fp = fingerprint(end_entity.as_ref());
        if let Ok(mut s) = self.seen.lock() {
            *s = Some(fp.clone());
        }
        match &self.expect {
            Some(e) if e.eq_ignore_ascii_case(&fp) => Ok(ServerCertVerified::assertion()),
            _ => Err(rustls::Error::General("empreinte du certificat inattendue".into())),
        }
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// Agent HTTPS épinglé sur `expect` ; `seen` reçoit l'empreinte présentée.
fn agent(expect: Option<String>, seen: Arc<Mutex<Option<String>>>) -> Result<ureq::Agent, RemoteError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| RemoteError::Network(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned { expect, seen, provider }))
        .with_no_client_auth();
    Ok(ureq::AgentBuilder::new().tls_config(Arc::new(config)).redirects(0).timeout(TIMEOUT).user_agent(&crate::app::user_agent()).build())
}

/// Adresse normalisée : `https://hôte:port` sans `/` final (le schéma est ajouté s'il manque).
pub fn normalize(address: &str) -> String {
    let a = address.trim().trim_end_matches('/');
    let a = a.strip_prefix("http://").unwrap_or(a);
    if a.starts_with("https://") { a.to_string() } else { format!("https://{a}") }
}

/// Hôte et port d'une adresse normalisée (clé des empreintes connues).
pub fn host_key(base: &str) -> String {
    base.trim_start_matches("https://").split('/').next().unwrap_or("").to_lowercase()
}

/// Premier contact : empreinte du certificat présenté par le serveur (rien n'est envoyé).
pub fn probe(base: &str) -> Result<String, RemoteError> {
    let seen = Arc::new(Mutex::new(None));
    let a = agent(None, seen.clone())?;
    let _ = a.get(&format!("{base}/login")).call();
    let fp = seen.lock().ok().and_then(|s| s.clone());
    fp.ok_or_else(|| RemoteError::Network("serveur injoignable".into()))
}

/// Session ouverte sur un serveur.
pub struct Connection {
    pub base: String,
    pub fingerprint: String,
    pub user: String,
    agent: ureq::Agent,
    cookie: String,
    csrf: String,
}

impl std::fmt::Debug for Connection {
    // Ni le cookie ni le jeton dans les journaux.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection").field("base", &self.base).field("user", &self.user).finish()
    }
}

fn status_error(code: u16, body: String) -> RemoteError {
    match code {
        401 => RemoteError::Session,
        403 => RemoteError::Forbidden,
        404 => RemoteError::NotFound,
        _ => serde_json::from_str::<EditRefusal>(&body).map(RemoteError::Refused).unwrap_or_else(|_| RemoteError::Network(format!("HTTP {code}"))),
    }
}

fn call_error(e: ureq::Error, seen: &Arc<Mutex<Option<String>>>, expect: &str) -> RemoteError {
    match e {
        ureq::Error::Status(code, resp) => status_error(code, resp.into_string().unwrap_or_default()),
        ureq::Error::Transport(t) => {
            let seen = seen.lock().ok().and_then(|s| s.clone());
            if seen.as_deref().is_some_and(|s| !s.eq_ignore_ascii_case(expect)) {
                RemoteError::Certificate { seen }
            } else {
                RemoteError::Network(t.to_string())
            }
        }
    }
}

/// Connexion : vérifie l'empreinte, envoie le compte et le mot de passe, lit la session.
pub fn connect(base: &str, fingerprint: &str, user: &str, password: &str) -> Result<Connection, RemoteError> {
    let seen = Arc::new(Mutex::new(None));
    let a = agent(Some(fingerprint.to_string()), seen.clone())?;
    let resp = match a.post(&format!("{base}/login")).send_form(&[("username", user), ("password", password)]) {
        Ok(r) => r,
        Err(ureq::Error::Status(401 | 429, _)) => return Err(RemoteError::Login),
        Err(e) => return Err(call_error(e, &seen, fingerprint)),
    };
    let cookie = resp.header("set-cookie").and_then(|c| c.split(';').next()).map(str::to_string).ok_or(RemoteError::Login)?;
    let info: SessionInfo = a.get(&format!("{base}/api/session")).set("Cookie", &cookie).call().map_err(|e| call_error(e, &seen, fingerprint))?.into_json().map_err(|e| RemoteError::Network(e.to_string()))?;
    Ok(Connection { base: base.to_string(), fingerprint: fingerprint.to_string(), user: info.user, agent: a, cookie, csrf: info.csrf })
}

impl Connection {
    fn get<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, RemoteError> {
        let seen = Arc::new(Mutex::new(None));
        self.agent
            .get(&format!("{}{path}", self.base))
            .set("Cookie", &self.cookie)
            .call()
            .map_err(|e| call_error(e, &seen, &self.fingerprint))?
            .into_json()
            .map_err(|e| RemoteError::Network(e.to_string()))
    }

    pub fn browse(&self, path: &str) -> Result<Browse, RemoteError> {
        self.get(&format!("/api/browse?path={}", rusty_server::web::enc(path)))
    }

    pub fn home(&self) -> Result<Home, RemoteError> {
        self.get("/api/home")
    }

    /// Recherche de checklists (mots, fautes de frappe tolérées), comme sur le site.
    pub fn search(&self, query: &str) -> Result<crate::protocol::Search, RemoteError> {
        self.get(&format!("/api/search?q={}", rusty_server::web::enc(query)))
    }

    pub fn list(&self, path: &str) -> Result<ListData, RemoteError> {
        self.get(&format!("/api/list?path={}", rusty_server::web::enc(path)))
    }

    /// Renomme une liste (sa checklist de travail, ou une liste partagée qu'on gère).
    pub fn rename(&self, path: &str, name: &str) -> Result<(), RemoteError> {
        let seen = Arc::new(Mutex::new(None));
        self.agent
            .post(&format!("{}/api/rename", self.base))
            .set("Cookie", &self.cookie)
            .send_form(&[("path", path), ("name", name), ("csrf", &self.csrf)])
            .map_err(|e| call_error(e, &seen, &self.fingerprint))?;
        Ok(())
    }

    /// Envoie un fichier Markdown comme nouveau modèle (ou liste de son espace) dans `parent`.
    pub fn import(&self, parent: &str, name: &str, text: &str) -> Result<(), RemoteError> {
        self.post_form("/api/import", &[("parent", parent), ("name", name), ("text", text)])
    }

    /// Se retirer d'une liste partagée (le serveur exige la confirmation explicite).
    pub fn leave(&self, path: &str) -> Result<(), RemoteError> {
        self.post_form("/api/leave", &[("path", path), ("confirm", "1")])
    }

    /// Supprimer une liste (corbeille du serveur), selon les droits.
    pub fn remove(&self, path: &str) -> Result<(), RemoteError> {
        self.post_form("/api/remove", &[("path", path)])
    }

    /// Formulaire envoyé comme par la page web (jeton anti-CSRF joint).
    fn post_form(&self, route: &str, fields: &[(&str, &str)]) -> Result<(), RemoteError> {
        let seen = Arc::new(Mutex::new(None));
        let mut all: Vec<(&str, &str)> = fields.to_vec();
        all.push(("csrf", &self.csrf));
        self.agent
            .post(&format!("{}{route}", self.base))
            .set("Cookie", &self.cookie)
            .send_form(&all)
            .map_err(|e| call_error(e, &seen, &self.fingerprint))?;
        Ok(())
    }

    /// Instruction de modification d'une case ou d'une note, avec la valeur vue avant.
    pub fn edit(&self, path: &str, line: usize, state: Option<&str>, note: Option<&str>, expect_state: Option<&str>, expect_note: Option<&str>) -> Result<EditReply, RemoteError> {
        let body = serde_json::json!({ "path": path, "line": line, "state": state, "note": note, "expect_state": expect_state, "expect_note": expect_note });
        let seen = Arc::new(Mutex::new(None));
        let resp = self
            .agent
            .post(&format!("{}/api/edit", self.base))
            .set("Cookie", &self.cookie)
            .set("X-CSRF", &self.csrf)
            .send_json(body)
            .map_err(|e| call_error(e, &seen, &self.fingerprint))?;
        resp.into_json().map_err(|e| RemoteError::Network(e.to_string()))
    }
}

// ─── Listes ouvertes depuis un serveur ───────────────────────────────────────

/// Lien entre un onglet et une liste du serveur.
#[derive(Clone, Debug)]
pub struct RemoteLink {
    pub conn: Arc<Connection>,
    /// Chemin d'adresse de la liste (change quand un modèle devient sa liste : `~/…`).
    pub path: String,
    /// Dernier état confirmé par le serveur : la base des instructions (valeurs vues avant).
    pub synced: crate::model::Document,
    pub version: u64,
    /// Changer les cases (liste partagée, sa liste, ou modèle dont la liste se crée).
    pub can_fill: bool,
    /// Nom affiché (onglet) : celui de la checklist de travail, ou du modèle.
    pub name: String,
    /// Modèle : la première modification crée une checklist de travail à son nom.
    pub is_template: bool,
    /// Checklist de travail du compte (son espace personnel).
    pub mine: bool,
}

impl RemoteLink {
    pub fn new(conn: Arc<Connection>, data: &ListData) -> Self {
        Self {
            conn,
            path: data.path.clone(),
            synced: crate::markdown::parse(&data.text),
            version: data.version,
            can_fill: data.fill || data.copy,
            name: data.name.clone(),
            is_template: data.copy && !data.fill && !data.mine && !data.shared,
            mine: data.mine,
        }
    }
}

/// Une instruction : la ligne, la nouvelle valeur et la valeur vue avant.
#[derive(Clone, Debug, PartialEq)]
pub struct Op {
    pub line: usize,
    pub state: Option<String>,
    pub note: Option<String>,
    pub expect_state: Option<String>,
    pub expect_note: Option<String>,
}

/// Instructions qui mènent de `synced` (confirmé par le serveur) à `doc` (modifié ici).
pub fn diff(synced: &crate::model::Document, doc: &crate::model::Document) -> Vec<Op> {
    use crate::protocol::state_name;
    let mut ops = Vec::new();
    for i in doc.item_indices() {
        let (Some(new), Some(old)) = (doc.item(i), synced.item(i)) else { continue };
        if std::mem::discriminant(&new.kind) != std::mem::discriminant(&old.kind) {
            continue;
        }
        let state_changed = new.kind != old.kind;
        let note_changed = new.note != old.note;
        if !state_changed && !note_changed {
            continue;
        }
        let (ns, os) = (state_name(new.kind.state(&new.note)), state_name(old.kind.state(&old.note)));
        ops.push(Op {
            line: i,
            state: state_changed.then(|| ns.to_string()),
            note: note_changed.then(|| new.note.clone()),
            expect_state: state_changed.then(|| os.to_string()),
            expect_note: note_changed.then(|| old.note.clone()),
        });
    }
    ops
}

/// Résultat d'un envoi d'instructions.
#[derive(Debug)]
pub struct SyncResult {
    /// Chemin de la liste après l'envoi (sa liste, si un modèle vient d'être commencé).
    pub path: String,
    /// Nom de la checklist de travail créée par cet envoi (modèle commencé).
    pub moved_name: Option<String>,
    /// Valeurs acceptées par le serveur : (ligne, état, note).
    pub applied: Vec<(usize, String, String)>,
    /// Conflits : (ligne, état actuel, note actuelle, qui est passé avant).
    pub conflicts: Vec<(usize, String, String, String)>,
    /// Échec qui a arrêté l'envoi (les instructions suivantes repartiront plus tard).
    pub error: Option<RemoteError>,
}

/// Envoie les instructions dans l'ordre (appel bloquant, hors du fil de l'interface).
pub fn sync(conn: &Connection, path: &str, ops: &[Op]) -> SyncResult {
    let mut out = SyncResult { path: path.to_string(), moved_name: None, applied: Vec::new(), conflicts: Vec::new(), error: None };
    for op in ops {
        match conn.edit(&out.path, op.line, op.state.as_deref(), op.note.as_deref(), op.expect_state.as_deref(), op.expect_note.as_deref()) {
            Ok(reply) => {
                if let Some(moved) = reply.moved {
                    out.path = moved;
                    out.moved_name = reply.moved_name.or(out.moved_name.take());
                }
                out.applied.push((reply.line, reply.state, reply.note));
            }
            Err(RemoteError::Refused(r)) if r.error == "conflict" => {
                out.conflicts.push((op.line, r.state.unwrap_or_default(), r.note.unwrap_or_default(), r.by.unwrap_or_default()));
            }
            Err(e) => {
                out.error = Some(e);
                break;
            }
        }
    }
    out
}

/// Pose sur une ligne l'état et la note reçus du serveur.
pub fn set_line(doc: &mut crate::model::Document, line: usize, state: &str, note: &str) {
    let Some(kind) = doc.item(line).map(|it| it.kind) else { return };
    let new_kind = crate::protocol::parse_state(kind, state).unwrap_or(kind);
    doc.edit_item(line, |it| {
        it.kind = new_kind;
        it.note = note.to_string();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_become_instructions_with_the_value_seen_before() {
        let synced = crate::markdown::parse("# T\n- [ ] a\n- ( ) b {x}\n- Champ {}\n");
        let mut doc = synced.clone();
        set_line(&mut doc, 1, "done", "");
        doc.edit_item(2, |it| it.note = "y".into());
        doc.edit_item(3, |it| it.note = "ACME".into());
        let ops = diff(&synced, &doc);
        assert_eq!(ops.len(), 3);
        assert_eq!((ops[0].state.as_deref(), ops[0].expect_state.as_deref(), ops[0].note.as_deref()), (Some("done"), Some("todo"), None));
        assert_eq!((ops[1].note.as_deref(), ops[1].expect_note.as_deref(), ops[1].state.as_deref()), (Some("y"), Some("x"), None));
        assert_eq!(ops[2].line, 3);
        assert!(diff(&synced, &synced).is_empty());
    }

    #[test]
    fn addresses_are_normalized() {
        assert_eq!(normalize("poste.local:8445/"), "https://poste.local:8445");
        assert_eq!(normalize("http://10.0.0.5:8445"), "https://10.0.0.5:8445");
        assert_eq!(normalize(" https://Liste.Exemple.ch:8445 "), "https://Liste.Exemple.ch:8445");
        assert_eq!(host_key("https://Liste.Exemple.ch:8445"), "liste.exemple.ch:8445");
        assert_eq!(fingerprint(b"abc").len(), 95);
    }
}
