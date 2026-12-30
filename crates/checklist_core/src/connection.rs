//! Client lourd : connexion à un serveur Rusty Checklist, lecture des listes et envoi des
//! modifications sous forme d'**instructions** (le serveur les applique : droits, historique,
//! protection des conflits). Rien n'est jamais écrit directement dans un fichier du serveur.
//!
//! Sécurité : le serveur a un certificat auto-signé ; le client vérifie son **empreinte
//! SHA-256** (épinglée au premier contact après confirmation de l'utilisateur, puis exigée à
//! chaque connexion). Une empreinte différente refuse la connexion.
//!
//! Appels bloquants : à lancer hors du fil de l'interface (voir `ui::remote`).

use crate::protocol::compat::{MIN_SERVER_PROTOCOL, PROTOCOL};
use crate::protocol::{Browse, EditRefusal, EditReply, Home, ListData, SessionInfo, WebTicket};
use rusty_core::compat::{ApiError, ApiInfo, Verdict, INFO_PATH, PROTOCOL_HEADER};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Délai maximal d'une requête.
const TIMEOUT: Duration = Duration::from_secs(15);

/// Agent utilisateur des requêtes (`programme/version`), fixé au démarrage par le programme.
static USER_AGENT: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Fixe l'agent utilisateur (une fois ; les appels suivants sont ignorés).
pub fn set_user_agent(ua: &str) {
    let _ = USER_AGENT.set(ua.to_string());
}

fn user_agent() -> String {
    USER_AGENT.get().cloned().unwrap_or_else(|| "rusty_checklist".into())
}

/// Encodage d'un paramètre d'adresse (espaces, accents, `/`…).
pub fn enc(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
}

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
    /// Mot de passe accepté, double authentification active : le code temporaire est demandé
    /// (jeton du second pas, à renvoyer avec le code par [`connect_code`]).
    TwoFactor(String),
    /// Le document a changé sur le serveur depuis sa lecture : rien n'a été écrit.
    Conflict,
    /// Conflit de version (charte 14) : qui mettre à jour, le serveur ou le programme.
    Version(Verdict),
}

/// Empreinte d'un texte telle que le serveur la calcule (`rusty_server::auth::token_hash` :
/// SHA-256 en hexadécimal) : base d'un enregistrement sans écrasement silencieux.
pub fn content_hash(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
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
    // Chaque requête annonce le protocole du programme : le serveur refuse proprement (426)
    // un programme trop ancien au lieu de mal le comprendre.
    let announce = |req: ureq::Request, next: ureq::MiddlewareNext| next.handle(req.set(PROTOCOL_HEADER, &PROTOCOL.to_string()));
    Ok(ureq::AgentBuilder::new().tls_config(Arc::new(config)).redirects(0).timeout(TIMEOUT).user_agent(&user_agent()).middleware(announce).build())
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
    /// Compte administrateur (page Administration du client).
    pub admin: bool,
    /// Ce que le serveur dit de lui-même ; `None` : serveur antérieur au standard (< 0.14).
    pub server: Option<ApiInfo>,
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
    // Erreur standard (fonction inconnue, programme trop ancien) : le message dit qui mettre à jour.
    if let Some(e) = ApiError::parse(&body) {
        return RemoteError::Version(e.verdict());
    }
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
    let Some(cookie) = resp.header("set-cookie").and_then(|c| c.split(';').next()).map(str::to_string) else {
        // Pas de session mais la page du code : double authentification active sur ce compte.
        let page = resp.into_string().unwrap_or_default();
        return Err(match page.split("name=\"token\" value=\"").nth(1).and_then(|r| r.split('"').next()) {
            Some(token) if !token.is_empty() => RemoteError::TwoFactor(token.to_string()),
            _ => RemoteError::Login,
        });
    };
    session(a, base, fingerprint, cookie, &seen)
}

/// Second pas de la connexion : le code temporaire de l'application d'authentification, avec
/// le jeton reçu dans [`RemoteError::TwoFactor`].
pub fn connect_code(base: &str, fingerprint: &str, token: &str, code: &str) -> Result<Connection, RemoteError> {
    let seen = Arc::new(Mutex::new(None));
    let a = agent(Some(fingerprint.to_string()), seen.clone())?;
    let resp = match a.post(&format!("{base}/login/code")).send_form(&[("token", token), ("code", code)]) {
        Ok(r) => r,
        Err(ureq::Error::Status(401 | 429, _)) => return Err(RemoteError::Login),
        Err(e) => return Err(call_error(e, &seen, fingerprint)),
    };
    // Jeton expiré (5 minutes) : le serveur renvoie vers la page de connexion, sans session.
    let cookie = resp.header("set-cookie").and_then(|c| c.split(';').next()).map(str::to_string).ok_or(RemoteError::Session)?;
    session(a, base, fingerprint, cookie, &seen)
}

/// Session ouverte : lit le compte et le jeton anti-CSRF.
fn session(a: ureq::Agent, base: &str, fingerprint: &str, cookie: String, seen: &Arc<Mutex<Option<String>>>) -> Result<Connection, RemoteError> {
    // Version du serveur : une erreur ici n'empêche pas la connexion (serveur ancien = `None`).
    let server = a.get(&format!("{base}{INFO_PATH}")).call().ok().and_then(|r| r.into_json::<ApiInfo>().ok());
    let verdict = rusty_core::compat::check(server.as_ref(), PROTOCOL, MIN_SERVER_PROTOCOL);
    if verdict.is_conflict() {
        return Err(RemoteError::Version(verdict));
    }
    let info: SessionInfo = a.get(&format!("{base}/api/session")).set("Cookie", &cookie).call().map_err(|e| call_error(e, seen, fingerprint))?.into_json().map_err(|e| RemoteError::Network(e.to_string()))?;
    Ok(Connection { base: base.to_string(), fingerprint: fingerprint.to_string(), user: info.user, admin: info.admin, server, agent: a, cookie, csrf: info.csrf })
}

impl Connection {
    /// Appel d'une fonction apparue après les premières versions du serveur : un serveur qui
    /// se présente sans cette capacité est signalé **avant** l'envoi ; un serveur antérieur au
    /// standard qui répond « introuvable » l'est après (la fonction lui est inconnue).
    fn feature<T>(&self, feature: &str, call: impl FnOnce() -> Result<T, RemoteError>) -> Result<T, RemoteError> {
        if self.server.is_some() {
            let verdict = rusty_core::compat::check_feature(self.server.as_ref(), feature);
            if verdict.is_conflict() {
                return Err(RemoteError::Version(verdict));
            }
        }
        match call() {
            Err(RemoteError::NotFound) if self.server.is_none() => Err(RemoteError::Version(Verdict::ServerTooOld { server_version: String::new() })),
            other => other,
        }
    }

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
        self.get(&format!("/api/browse?path={}", enc(path)))
    }

    pub fn home(&self) -> Result<Home, RemoteError> {
        self.get("/api/home")
    }

    /// Recherche de checklists (mots, fautes de frappe tolérées), comme sur le site.
    pub fn search(&self, query: &str) -> Result<crate::protocol::Search, RemoteError> {
        self.get(&format!("/api/search?q={}", enc(query)))
    }

    /// Envoie une image pour la liste `path` (droit de la remplir ou d'en modifier le modèle) ;
    /// renvoie le chemin à écrire dans la liste (`.images/<nom>`).
    pub fn upload_image(&self, path: &str, data: &[u8]) -> Result<String, RemoteError> {
        let seen = Arc::new(Mutex::new(None));
        let v: serde_json::Value = self
            .agent
            .post(&format!("{}/api/image?path={}", self.base, enc(path)))
            .set("Cookie", &self.cookie)
            .set("X-CSRF", &self.csrf)
            .send_bytes(data)
            .map_err(|e| call_error(e, &seen, &self.fingerprint))?
            .into_json()
            .map_err(|e| RemoteError::Network(e.to_string()))?;
        v.get("src").and_then(|s| s.as_str()).filter(|s| crate::images::stored_name(s).is_some()).map(str::to_string).ok_or_else(|| RemoteError::Network("réponse inattendue".into()))
    }

    /// Envoie une image par morceaux (`images::CHUNK`) : chaque morceau passe dans le délai
    /// ordinaire, une coupure est reprise là où le serveur s'est arrêté (jusqu'à `RETRIES`
    /// essais par morceau, délai croissant), `cancel()` vrai arrête et efface l'envoi en cours
    /// sur le serveur. `progress(envoyé, total)` suit l'envoi. Serveur plus ancien (sans
    /// envoi par morceaux) : un seul envoi, avec un délai plus long.
    pub fn upload_image_resumable(&self, path: &str, data: &[u8], progress: &dyn Fn(u64, u64), cancel: &dyn Fn() -> bool) -> Result<String, RemoteError> {
        const RETRIES: u32 = 6;
        let name = crate::images::upload_name(data).ok_or_else(|| RemoteError::Network("format non pris en charge (PNG, JPEG, GIF, WebP)".into()))?;
        let total = data.len() as u64;
        let query = |extra: &str| format!("{}/api/image/part?path={}&name={}{extra}", self.base, enc(path), enc(&name));
        let seen = Arc::new(Mutex::new(None));
        // Où en est le serveur (reprise d'un envoi interrompu, image déjà présente).
        let status = |seen: &Arc<Mutex<Option<String>>>| -> Result<serde_json::Value, RemoteError> {
            self.agent.get(&query("")).set("Cookie", &self.cookie).call().map_err(|e| call_error(e, seen, &self.fingerprint))?.into_json().map_err(|e| RemoteError::Network(e.to_string()))
        };
        let done = |v: &serde_json::Value| v.get("src").and_then(|s| s.as_str()).filter(|s| crate::images::stored_name(s).is_some()).map(str::to_string);
        let mut state = match status(&seen) {
            Ok(v) => v,
            // Serveur sans envoi par morceaux : un seul envoi, plus long que le délai ordinaire.
            Err(RemoteError::NotFound) => return self.upload_image_whole(path, data),
            Err(e) => return Err(e),
        };
        let mut failures = 0u32;
        loop {
            if let Some(src) = done(&state) {
                progress(total, total);
                return Ok(src);
            }
            let sent = state.get("received").and_then(|r| r.as_u64()).unwrap_or(0).min(total);
            progress(sent, total);
            if cancel() {
                let _ = self.agent.post(&query("&cancel=1")).set("Cookie", &self.cookie).set("X-CSRF", &self.csrf).send_bytes(&[]);
                return Err(RemoteError::Network("cancelled".into()));
            }
            let end = (sent as usize + crate::images::CHUNK).min(data.len());
            let reply = self
                .agent
                .post(&query(&format!("&offset={sent}&total={total}")))
                .set("Cookie", &self.cookie)
                .set("X-CSRF", &self.csrf)
                .send_bytes(&data[sent as usize..end])
                .map_err(|e| call_error(e, &seen, &self.fingerprint))
                .and_then(|r| r.into_json::<serde_json::Value>().map_err(|e| RemoteError::Network(e.to_string())));
            match reply {
                Ok(v) => {
                    failures = 0;
                    state = v;
                }
                // Coupure : on attend un peu, puis on redemande où en est le serveur.
                Err(RemoteError::Network(e)) if failures < RETRIES => {
                    failures += 1;
                    log::warn!("Envoi d'image interrompu ({e}), reprise {failures}/{RETRIES}");
                    std::thread::sleep(Duration::from_secs(1 << failures.min(4)));
                    if let Ok(v) = status(&seen) {
                        state = v;
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Envoi en une fois (serveur sans envoi par morceaux), délai allongé pour une grande image.
    fn upload_image_whole(&self, path: &str, data: &[u8]) -> Result<String, RemoteError> {
        let seen = Arc::new(Mutex::new(None));
        let v: serde_json::Value = self
            .agent
            .post(&format!("{}/api/image?path={}", self.base, enc(path)))
            .set("Cookie", &self.cookie)
            .set("X-CSRF", &self.csrf)
            .timeout(Duration::from_secs(300))
            .send_bytes(data)
            .map_err(|e| call_error(e, &seen, &self.fingerprint))?
            .into_json()
            .map_err(|e| RemoteError::Network(e.to_string()))?;
        v.get("src").and_then(|s| s.as_str()).filter(|s| crate::images::stored_name(s).is_some()).map(str::to_string).ok_or_else(|| RemoteError::Network("réponse inattendue".into()))
    }

    /// Octets d'une image de la liste `path` (mêmes droits que la liste), 10 Mo au plus.
    pub fn image(&self, path: &str, src: &str) -> Result<Vec<u8>, RemoteError> {
        use std::io::Read;
        let seen = Arc::new(Mutex::new(None));
        let res = self
            .agent
            .get(&format!("{}/api/image?path={}&src={}", self.base, enc(path), enc(src)))
            .set("Cookie", &self.cookie)
            .call()
            .map_err(|e| call_error(e, &seen, &self.fingerprint))?;
        let mut data = Vec::new();
        res.into_reader().take(crate::images::MAX_BYTES as u64 + 1).read_to_end(&mut data).map_err(|e| RemoteError::Network(e.to_string()))?;
        if data.len() > crate::images::MAX_BYTES || crate::images::Format::sniff(&data).is_none() {
            return Err(RemoteError::Network("image refusée".into()));
        }
        Ok(data)
    }

    pub fn list(&self, path: &str) -> Result<ListData, RemoteError> {
        self.get(&format!("/api/list?path={}", enc(path)))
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

    /// Enregistre une checklist sur le serveur (liste de son espace `~…`, ou modèle d'un dossier
    /// où l'on peut créer) ; renvoie son chemin, pour l'ouvrir aussitôt.
    pub fn create_list(&self, parent: &str, name: &str, text: &str) -> Result<String, RemoteError> {
        let seen = Arc::new(Mutex::new(None));
        let resp = self
            .agent
            .post(&format!("{}/api/import", self.base))
            .set("Cookie", &self.cookie)
            .send_form(&[("parent", parent), ("name", name), ("text", text), ("csrf", &self.csrf)])
            .map_err(|e| call_error(e, &seen, &self.fingerprint))?;
        // Réussite : redirection vers la page de la liste créée (`/l/<chemin encodé>`).
        let location = resp.header("location").unwrap_or_default();
        let encoded = location.strip_prefix("/l/").ok_or(RemoteError::Forbidden)?;
        Ok(percent_encoding::percent_decode_str(encoded).decode_utf8_lossy().into_owned())
    }

    /// Crée un dossier dans `parent` (son espace `~…`, ou un dossier où l'on peut créer) ;
    /// renvoie son chemin, pour l'ouvrir aussitôt.
    pub fn create_folder(&self, parent: &str, name: &str) -> Result<String, RemoteError> {
        let seen = Arc::new(Mutex::new(None));
        let resp = self
            .agent
            .post(&format!("{}/api/mkdir", self.base))
            .set("Cookie", &self.cookie)
            .send_form(&[("parent", parent), ("name", name), ("csrf", &self.csrf)])
            .map_err(|e| call_error(e, &seen, &self.fingerprint))?;
        // Réussite : redirection vers la page du dossier créé (`/f/<chemin encodé>`).
        let location = resp.header("location").unwrap_or_default();
        let encoded = location.strip_prefix("/f/").ok_or(RemoteError::Forbidden)?;
        Ok(percent_encoding::percent_decode_str(encoded).decode_utf8_lossy().into_owned())
    }

    /// Utiliser un modèle : le serveur crée (ou retrouve : une copie par modèle et par compte)
    /// la copie personnelle ; renvoie son chemin (`~/…`), pour l'ouvrir aussitôt.
    pub fn use_template(&self, path: &str) -> Result<String, RemoteError> {
        let seen = Arc::new(Mutex::new(None));
        let resp = self
            .agent
            .post(&format!("{}/api/use", self.base))
            .set("Cookie", &self.cookie)
            .send_form(&[("path", path), ("csrf", &self.csrf)])
            .map_err(|e| call_error(e, &seen, &self.fingerprint))?;
        let location = resp.header("location").unwrap_or_default();
        let encoded = location.strip_prefix("/l/").ok_or(RemoteError::Forbidden)?;
        Ok(percent_encoding::percent_decode_str(encoded).decode_utf8_lossy().into_owned())
    }

    /// Enregistre la nouvelle structure de **sa propre liste** (non partagée) : la base est
    /// relue juste avant, car le fichier change à chaque case remplie (seule la personne
    /// elle-même la remplit, son texte contient déjà toutes ses valeurs). Sans cette relecture,
    /// le serveur refusait l'enregistrement comme un conflit et le changement se perdait.
    pub fn save_own_structure(&self, path: &str, text: &str) -> Result<(), RemoteError> {
        self.feature(crate::protocol::compat::OWN_STRUCTURE, || {
            let current = self.list(path)?.text;
            self.save_template(path, &current, text)
        })
    }

    /// Nouvelle liste depuis le modèle `path`, **même si** j'en ai déjà (une par client…) ;
    /// renvoie son chemin. Serveur avant 0.12 : sa liste existante (une seule par modèle).
    pub fn new_list_from(&self, path: &str) -> Result<String, RemoteError> {
        let seen = Arc::new(Mutex::new(None));
        let resp = self
            .agent
            .post(&format!("{}/api/use", self.base))
            .set("Cookie", &self.cookie)
            .send_form(&[("path", path), ("new", "1"), ("csrf", &self.csrf)])
            .map_err(|e| call_error(e, &seen, &self.fingerprint))?;
        let location = resp.header("location").unwrap_or_default();
        let encoded = location.strip_prefix("/l/").ok_or(RemoteError::Forbidden)?;
        Ok(percent_encoding::percent_decode_str(encoded).decode_utf8_lossy().into_owned())
    }

    /// Mes listes **en cours** créées depuis le modèle `path` (serveur 0.12 ou plus).
    pub fn lists_of(&self, path: &str) -> Result<Vec<crate::protocol::RemoteEntry>, RemoteError> {
        self.feature(crate::protocol::compat::COPIES, || self.get(&format!("/api/copies?path={}", enc(path))))
    }

    /// Marque ma liste `path` (`~/…`) comme terminée, ou la rouvre.
    pub fn set_finished(&self, path: &str, finished: bool) -> Result<(), RemoteError> {
        self.feature(crate::protocol::compat::FINISH, || self.post_form("/api/finish", &[("path", path), ("finished", if finished { "1" } else { "0" })]))
    }

    /// Enregistre le texte modifié d'un modèle (droit « Modifier les modèles »). `base` : le
    /// texte lu à l'ouverture ; si le modèle a changé depuis sur le serveur, rien n'est écrit
    /// et l'erreur est `RemoteError::Conflict`.
    pub fn save_template(&self, path: &str, base: &str, text: &str) -> Result<(), RemoteError> {
        let seen = Arc::new(Mutex::new(None));
        let hash = content_hash(base);
        let resp = self
            .agent
            .post(&format!("{}/api/template", self.base))
            .set("Cookie", &self.cookie)
            .send_form(&[("path", path), ("base", &hash), ("text", text), ("csrf", &self.csrf)]);
        match resp {
            // Réussite : redirection vers la liste ; la page de l'éditeur revient en cas de conflit.
            Ok(r) if r.header("location").is_some() => Ok(()),
            Ok(_) | Err(ureq::Error::Status(409, _)) => Err(RemoteError::Conflict),
            Err(e) => Err(call_error(e, &seen, &self.fingerprint)),
        }
    }

    /// Se retirer d'une liste partagée (le serveur exige la confirmation explicite).
    pub fn leave(&self, path: &str) -> Result<(), RemoteError> {
        self.post_form("/api/leave", &[("path", path), ("confirm", "1")])
    }

    /// Supprimer une liste (corbeille du serveur), selon les droits.
    pub fn remove(&self, path: &str) -> Result<(), RemoteError> {
        self.post_form("/api/remove", &[("path", path)])
    }

    /// Administration : comptes, groupes, droits, dossiers (compte administrateur).
    pub fn admin_view(&self) -> Result<crate::protocol::AdminView, RemoteError> {
        self.get("/api/admin")
    }

    /// Applique une opération d'administration ; renvoie la réponse du serveur (vue à jour
    /// ou code d'erreur).
    pub fn admin(&self, op: &crate::protocol::AdminOp) -> Result<crate::protocol::AdminReply, RemoteError> {
        let seen = Arc::new(Mutex::new(None));
        self.agent
            .post(&format!("{}/api/admin", self.base))
            .set("Cookie", &self.cookie)
            .set("X-CSRF", &self.csrf)
            .send_json(op)
            .map_err(|e| call_error(e, &seen, &self.fingerprint))?
            .into_json()
            .map_err(|e| RemoteError::Network(e.to_string()))
    }

    /// Notifications du compte (cloche) ; serveur sans notifications (avant 0.5) : liste vide.
    pub fn notifications(&self) -> Result<crate::protocol::NoteFeed, RemoteError> {
        match self.get("/api/notifications") {
            Err(RemoteError::NotFound) => Ok(Default::default()),
            other => other,
        }
    }

    /// Marque une notification (`Some(id)`) ou toutes (`None`) comme lues.
    pub fn notifications_read(&self, id: Option<u64>) -> Result<(), RemoteError> {
        let body = match id {
            Some(id) => serde_json::json!({ "id": id }),
            None => serde_json::json!({ "all": true }),
        };
        let seen = Arc::new(Mutex::new(None));
        self.agent
            .post(&format!("{}/api/notifications/read", self.base))
            .set("Cookie", &self.cookie)
            .set("X-CSRF", &self.csrf)
            .send_json(body)
            .map_err(|e| call_error(e, &seen, &self.fingerprint))?;
        Ok(())
    }

    /// Formulaire envoyé comme par la page web (jeton anti-CSRF joint).
    /// Adresse pour ouvrir la page `next` (chemin du site, `/` pour l'accueil) dans le
    /// navigateur **déjà connecté** au même compte : ticket à usage unique (une minute).
    /// Serveur plus ancien sans tickets : l'adresse simple (la page de connexion y ramènera).
    pub fn web_url(&self, next: &str) -> String {
        let seen = Arc::new(Mutex::new(None));
        let ticket = self
            .agent
            .post(&format!("{}/api/web_ticket", self.base))
            .set("Cookie", &self.cookie)
            .send_form(&[("csrf", &self.csrf)])
            .map_err(|e| call_error(e, &seen, &self.fingerprint))
            .and_then(|r| r.into_json::<WebTicket>().map_err(|e| RemoteError::Network(e.to_string())));
        match ticket {
            Ok(t) => format!("{}/sso?t={}&next={}", self.base, enc(&t.ticket), enc(next)),
            Err(_) => format!("{}{next}", self.base),
        }
    }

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

    /// Profils d'écriture de son compte (privés : seul le compte connecté les voit).
    /// Assistant du serveur pour ce compte (droit, modèle installé, occupé). Erreur sur un
    /// serveur sans assistant (version plus ancienne).
    pub fn assistant_status(&self) -> Result<crate::protocol::AssistantStatus, RemoteError> {
        self.get("/api/assistant/status")
    }

    pub fn profiles(&self) -> Result<Vec<String>, RemoteError> {
        let v: serde_json::Value = self.get("/api/profiles")?;
        Ok(v.get("names").and_then(|n| n.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default())
    }

    /// Texte d'un profil de son compte.
    pub fn profile(&self, name: &str) -> Result<String, RemoteError> {
        let v: serde_json::Value = self.get(&format!("/api/profile?name={}", enc(name)))?;
        Ok(v.get("text").and_then(|t| t.as_str()).unwrap_or_default().to_string())
    }

    /// Crée ou remplace un profil de son compte.
    pub fn save_profile(&self, name: &str, text: &str) -> Result<(), RemoteError> {
        self.post_form("/api/profile", &[("name", name), ("text", text)])
    }

    /// Renomme un profil de son compte (refusé si le nom est pris).
    pub fn rename_profile(&self, name: &str, new: &str) -> Result<(), RemoteError> {
        self.post_form("/api/profile/rename", &[("name", name), ("new", new)])
    }

    pub fn delete_profile(&self, name: &str) -> Result<(), RemoteError> {
        self.post_form("/api/profile/delete", &[("name", name)])
    }

    /// Imprimantes partagées par le serveur.
    pub fn printers(&self) -> Result<Vec<crate::protocol::ServerPrinter>, RemoteError> {
        self.feature(crate::protocol::compat::PRINT, || self.get("/api/printers"))
    }

    /// Envoie un PDF à une imprimante du serveur (papier et orientation : ceux du PDF).
    pub fn print(&self, printer: &str, title: &str, copies: u32, pdf: &[u8]) -> Result<(), RemoteError> {
        self.feature(crate::protocol::compat::PRINT, || {
            let seen = Arc::new(Mutex::new(None));
            let url = format!("{}/api/print?printer={}&title={}&copies={copies}", self.base, enc(printer), enc(title));
            self.agent
                .post(&url)
                .set("Cookie", &self.cookie)
                .set("X-CSRF", &self.csrf)
                .set("Content-Type", "application/pdf")
                // Impression de plusieurs pages : plus long qu'une requête ordinaire.
                .timeout(Duration::from_secs(120))
                .send_bytes(pdf)
                .map_err(|e| match e {
                    // Refus de l'imprimante du serveur : son message, tel quel.
                    ureq::Error::Status(502, resp) => RemoteError::Network(resp.into_string().unwrap_or_default()),
                    e => call_error(e, &seen, &self.fingerprint),
                })?;
            Ok(())
        })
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

#[cfg(test)]
mod compat_tests {
    use super::*;

    fn info(version: &str) -> ApiInfo {
        ApiInfo { app: "rusty_checklist_server".into(), version: version.into(), protocol: 1, min_client_protocol: 0, features: vec![] }
    }

    /// L'erreur standard du serveur devient un conflit de version, le reste ne change pas.
    #[test]
    fn standard_errors_say_who_to_update() {
        let unknown = serde_json::to_string(&ApiError::new(rusty_core::compat::UNKNOWN_API, &info("0.14.0"))).unwrap();
        assert_eq!(status_error(404, unknown), RemoteError::Version(Verdict::ServerTooOld { server_version: "0.14.0".into() }));
        let old = serde_json::to_string(&ApiError::new(rusty_core::compat::CLIENT_TOO_OLD, &info("2.0.0"))).unwrap();
        assert_eq!(status_error(426, old), RemoteError::Version(Verdict::ClientTooOld { server_version: "2.0.0".into() }));
        // Serveur ancien : 404 simple, erreurs de modification inchangées.
        assert_eq!(status_error(404, String::new()), RemoteError::NotFound);
        assert_eq!(status_error(403, String::new()), RemoteError::Forbidden);
    }
}
