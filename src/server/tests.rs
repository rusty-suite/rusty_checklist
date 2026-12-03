//! Tests de la vue web, requêtes envoyées directement au routeur (sans réseau) : connexion,
//! droits, jeton anti-CSRF, échappement, chemins, modifications et création.

use super::accounts::{Accounts, Right};
use super::store::Store;
use super::web::{router, AppState};
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{header, Request, StatusCode};
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use tower::ServiceExt;

struct Fixture {
    app: axum::Router,
    root: std::path::PathBuf,
}

fn fixture(name: &str) -> Fixture {
    let root = std::env::temp_dir().join(format!("rcl_web_{}_{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("Clients")).unwrap();
    std::fs::create_dir_all(root.join("Interne")).unwrap();
    std::fs::write(root.join("Clients/audit.md"), "# Audit <script>alert(1)</script>\n- [ ] Vérifier <b>tout</b>\n- (OK) Sauvegarde\n").unwrap();
    std::fs::write(root.join("Interne/secret.md"), "# Secret\n- [ ] x\n").unwrap();
    let mut acc = Accounts::default();
    acc.set_password("alice", "mot-de-passe-long").unwrap();
    acc.set_password("lecteur", "mot-de-passe-long").unwrap();
    acc.accounts[0].rights.insert("Clients".into(), Right::Fill);
    acc.accounts[1].rights.insert("Clients".into(), Right::Read);
    let state = Arc::new(AppState {
        accounts: Arc::new(RwLock::new(acc)),
        store: Store::new(root.clone()),
        sessions: Default::default(),
        changes: tokio::sync::broadcast::channel(16).0,
        https: true,
        recent: Default::default(),
        t: Arc::new(|k: &str| k.to_string()),
    });
    Fixture { app: router(state), root }
}

fn addr() -> ConnectInfo<SocketAddr> {
    ConnectInfo("192.168.1.50:50000".parse().unwrap())
}

async fn call(app: &axum::Router, mut req: Request<Body>) -> (StatusCode, axum::http::HeaderMap, String) {
    req.extensions_mut().insert(addr());
    let res = app.clone().oneshot(req).await.unwrap();
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
    (status, headers, String::from_utf8_lossy(&bytes).into_owned())
}

/// Connexion : renvoie le cookie de session et le jeton CSRF (lu dans la page d'accueil).
async fn login(app: &axum::Router, name: &str) -> (String, String) {
    let req = Request::post("/login")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(format!("username={name}&password=mot-de-passe-long")))
        .unwrap();
    let (status, headers, _) = call(app, req).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let cookie = headers.get(header::SET_COOKIE).unwrap().to_str().unwrap().split(';').next().unwrap().to_string();
    let (_, _, home) = call(app, Request::get("/").header(header::COOKIE, &cookie).body(Body::empty()).unwrap()).await;
    let csrf = home.split("name=\"csrf\" content=\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    (cookie, csrf)
}

fn edit(cookie: &str, csrf: Option<&str>, body: &str) -> Request<Body> {
    let mut b = Request::post("/api/edit").header(header::CONTENT_TYPE, "application/json").header(header::COOKIE, cookie);
    if let Some(c) = csrf {
        b = b.header("x-csrf", c);
    }
    b.body(Body::from(body.to_string())).unwrap()
}

#[tokio::test]
async fn pages_require_login_and_security_headers() {
    let f = fixture("login");
    let (status, headers, _) = call(&f.app, Request::get("/l/Clients/audit.md").body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers.get(header::LOCATION).unwrap(), "/login");
    let (_, headers, _) = call(&f.app, Request::get("/login").body(Body::empty()).unwrap()).await;
    assert!(headers.get("content-security-policy").unwrap().to_str().unwrap().contains("script-src 'self'"));
    assert_eq!(headers.get("x-frame-options").unwrap(), "DENY");
    // Mauvais mot de passe : refusé.
    let bad = Request::post("/login").header(header::CONTENT_TYPE, "application/x-www-form-urlencoded").body(Body::from("name=alice&password=faux")).unwrap();
    let (status, _, page) = call(&f.app, bad).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // Ancien nom de champ (« name ») accepté, nom gardé après l'échec, champs reconnus des
    // gestionnaires de mots de passe.
    assert!(page.contains("value=\"alice\""), "{page}");
    assert!(page.contains("id=\"username\" name=\"username\"") && page.contains("autocomplete=\"username\""));
    assert!(page.contains("id=\"password\" name=\"password\" type=\"password\" autocomplete=\"current-password\""));
    assert!(page.contains("for=\"username\"") && page.contains("for=\"password\""));
    let _ = std::fs::remove_dir_all(&f.root);
}

#[tokio::test]
async fn list_is_escaped_and_rights_are_enforced() {
    let f = fixture("rights");
    let (cookie, _) = login(&f.app, "alice").await;
    let (status, headers, page) = call(&f.app, Request::get("/l/Clients/audit.md").header(header::COOKIE, &cookie).body(Body::empty()).unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers.get(header::SET_COOKIE).is_none());
    assert!(!page.contains("<script>alert") && page.contains("&lt;script&gt;"));
    assert!(!page.contains("<b>tout</b>"));
    // Dossier sans droit, chemin hors du dossier : refusés.
    assert_eq!(call(&f.app, Request::get("/l/Interne/secret.md").header(header::COOKIE, &cookie).body(Body::empty()).unwrap()).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call(&f.app, Request::get("/l/..%2F..%2Fsecret.md").header(header::COOKIE, &cookie).body(Body::empty()).unwrap()).await.0, StatusCode::FORBIDDEN);
    // Le résumé ne montre que les listes accessibles.
    let (_, _, summary) = call(&f.app, Request::get("/summary").header(header::COOKIE, &cookie).body(Body::empty()).unwrap()).await;
    assert!(summary.contains("audit") && !summary.contains("secret"));
    let _ = std::fs::remove_dir_all(&f.root);
}

#[tokio::test]
async fn edits_need_csrf_and_fill_right() {
    let f = fixture("edit");
    let (cookie, csrf) = login(&f.app, "alice").await;
    let body = r#"{"path":"Clients/audit.md","line":1,"state":"done","note":"fait <i>ok</i>"}"#;
    assert_eq!(call(&f.app, edit(&cookie, None, body)).await.0, StatusCode::FORBIDDEN, "sans jeton");
    assert_eq!(call(&f.app, edit(&cookie, Some("faux"), body)).await.0, StatusCode::FORBIDDEN, "mauvais jeton");
    let (status, _, json) = call(&f.app, edit(&cookie, Some(&csrf), body)).await;
    assert_eq!(status, StatusCode::OK, "{json}");
    assert!(json.contains("\"state\":\"done\""));
    let text = std::fs::read_to_string(f.root.join("Clients/audit.md")).unwrap();
    assert!(text.contains("- [Validé] Vérifier <b>tout</b> {fait <i>ok</i>}"), "{text}");
    // Un état d'un autre type de case est refusé.
    let wrong = r#"{"path":"Clients/audit.md","line":1,"state":"nok"}"#;
    assert_eq!(call(&f.app, edit(&cookie, Some(&csrf), wrong)).await.0, StatusCode::BAD_REQUEST);
    // Lecture seule : modification refusée.
    let (rc, rcsrf) = login(&f.app, "lecteur").await;
    assert_eq!(call(&f.app, edit(&rc, Some(&rcsrf), body)).await.0, StatusCode::FORBIDDEN);
    let _ = std::fs::remove_dir_all(&f.root);
}

#[tokio::test]
async fn creation_needs_edit_right() {
    let f = fixture("create");
    let (cookie, csrf) = login(&f.app, "alice").await;
    let form = |csrf: &str| {
        Request::post("/api/mklist")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::COOKIE, &cookie)
            .body(Body::from(format!("csrf={csrf}&parent=Clients&name=Visite")))
            .unwrap()
    };
    // Alice peut remplir mais pas créer.
    assert_eq!(call(&f.app, form(&csrf)).await.0, StatusCode::FORBIDDEN);
    assert!(!f.root.join("Clients/Visite.md").exists());
    let _ = std::fs::remove_dir_all(&f.root);
}

/// Vrai serveur HTTPS sur ce poste, interrogé avec curl (lancé à la main :
/// `cargo test live_https_server -- --ignored`).
#[test]
#[ignore]
fn live_https_server() {
    let dir = std::env::temp_dir().join(format!("rcl_live_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("listes")).unwrap();
    let settings = super::ServerSettings { root: dir.join("listes"), port: 18445, machine_name: "rcl-test".into(), extra_names: vec![], announce: false, loopback_only: true };
    let server = super::Server::start(&settings, &dir, Arc::new(RwLock::new(Accounts::default())), Arc::new(|k: &str| k.to_string())).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(800));
    let out = std::process::Command::new("curl").args(["-sk", "-D", "-", "https://127.0.0.1:18445/login"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let fp = server.info.fingerprint.clone();
    server.stop();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(text.starts_with("HTTP/1.1 200") || text.starts_with("HTTP/2 200"), "{text}");
    assert!(text.to_lowercase().contains("content-security-policy") && text.contains("Rusty Checklist"));
    assert_eq!(fp.len(), 95);
}

/// Annonce mDNS réelle puis recherche comme le client lourd. Le multicast passe par le
/// réseau (fenêtre du pare-feu Windows) : seulement si `RCL_LIVE_MDNS=1`, par exemple
/// `RCL_LIVE_MDNS=1 cargo test live_discovery -- --ignored`.
#[test]
#[ignore]
fn live_discovery() {
    if std::env::var("RCL_LIVE_MDNS").as_deref() != Ok("1") {
        eprintln!("live_discovery ignoré (RCL_LIVE_MDNS=1 pour le lancer)");
        return;
    }
    let dir = std::env::temp_dir().join(format!("rcl_disc_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("listes")).unwrap();
    let settings = super::ServerSettings { root: dir.join("listes"), port: 18446, machine_name: "rcl-disc-test".into(), extra_names: vec![], announce: true, loopback_only: false };
    let server = super::Server::start(&settings, &dir, Arc::new(RwLock::new(Accounts::default())), Arc::new(|k: &str| k.to_string())).unwrap();
    let found = rusty_server::mdns::browse(super::SERVICE_TYPE, std::time::Duration::from_secs(4)).unwrap();
    let fp = server.info.fingerprint.clone();
    server.stop();
    let _ = std::fs::remove_dir_all(&dir);
    let mine = found.iter().find(|f| f.port == 18446).expect("serveur non trouvé");
    assert!(mine.instance.starts_with("Rusty Checklist (rcl-disc-test)"), "{}", mine.instance);
    assert!(mine.properties.iter().any(|(k, v)| k == "fingerprint" && *v == fp));
}
