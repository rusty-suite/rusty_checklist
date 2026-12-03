//! Tests de la vue web, requêtes envoyées directement au routeur (sans réseau) : connexion,
//! droits, jeton anti-CSRF, échappement, chemins, modifications, création, modèles et
//! copies personnelles, listes partagées, dossiers montés.

use super::accounts::{Accounts, Right};
use super::store::{Mount, Store};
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
    data: std::path::PathBuf,
}

fn fixture(name: &str) -> Fixture {
    let root = std::env::temp_dir().join(format!("rcl_web_{}_{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("Clients")).unwrap();
    std::fs::create_dir_all(root.join("Interne")).unwrap();
    std::fs::write(root.join("Clients/audit.md"), "# Audit <script>alert(1)</script>\n- [ ] Vérifier <b>tout</b>\n- (OK) Sauvegarde\n").unwrap();
    std::fs::write(root.join("Interne/secret.md"), "# Secret\n- [ ] x\n").unwrap();
    std::fs::write(root.join("Clients/visite.md"), "# Visite\n- [ ] Accueil\n").unwrap();
    // Second dossier monté dans un dossier virtuel « Technique ».
    let extra = root.with_extension("audits");
    let _ = std::fs::remove_dir_all(&extra);
    std::fs::create_dir_all(&extra).unwrap();
    std::fs::write(extra.join("reseau.md"), "# Réseau\n- [ ] Pare-feu\n").unwrap();
    let data = root.with_extension("data");
    let _ = std::fs::remove_dir_all(&data);
    let mut acc = Accounts::default();
    acc.set_password("alice", "mot-de-passe-long").unwrap();
    acc.set_password("lecteur", "mot-de-passe-long").unwrap();
    acc.set_password("chef", "mot-de-passe-long").unwrap();
    acc.set_password("bob", "mot-de-passe-long").unwrap();
    acc.accounts[0].rights.insert("Clients".into(), Right::Collaborate);
    acc.accounts[0].rights.insert("Technique".into(), Right::Use);
    acc.accounts[1].rights.insert("Clients".into(), Right::Read);
    acc.accounts[2].rights.insert("Clients".into(), Right::EditTemplates);
    acc.accounts[3].rights.insert("".into(), Right::Use);
    // « audit » est une liste partagée ; « visite » reste un modèle.
    let mut shares = super::shares::Shares::default();
    shares.set("Clients/audit.md", true);
    let mounts = [Mount { at: String::new(), path: root.clone() }, Mount { at: "Technique/Audits".into(), path: extra }];
    let state = Arc::new(AppState {
        accounts: Arc::new(RwLock::new(acc)),
        store: Arc::new(Store::with_mounts(&mounts)),
        shares: RwLock::new(shares),
        history: super::history::History::new(&data),
        data_dir: data.clone(),
        personal_root: data.join("personal"),
        personal: Default::default(),
        copies_lock: Default::default(),
        sessions: Default::default(),
        changes: tokio::sync::broadcast::channel(16).0,
        https: true,
        recent: Default::default(),
        t: Arc::new(|k: &str| k.to_string()),
    });
    Fixture { app: router(state), root, data }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
        let _ = std::fs::remove_dir_all(&self.data);
        let _ = std::fs::remove_dir_all(self.root.with_extension("audits"));
    }
}

/// Fichier (identifiant caché) de la copie personnelle d'un modèle, d'après l'index.
fn my_copy(f: &Fixture, user: &str, source: &str) -> String {
    let dir = f.data.join("personal").join(format!("u_{user}"));
    super::copies::Copies::load(&dir).of_source(&dir, source).expect("copie")
}

fn get(path: &str, cookie: &str) -> Request<Body> {
    Request::get(path).header(header::COOKIE, cookie).body(Body::empty()).unwrap()
}

fn form(path: &str, cookie: &str, body: &str) -> Request<Body> {
    Request::post(path).header(header::CONTENT_TYPE, "application/x-www-form-urlencoded").header(header::COOKIE, cookie).body(Body::from(body.to_string())).unwrap()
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
    // Ligne qui n'est pas une case : raison claire (liste changée).
    let (status, _, json) = call(&f.app, edit(&cookie, Some(&csrf), r#"{"path":"Clients/audit.md","line":0,"state":"done"}"#)).await;
    assert_eq!((status, json.as_str()), (StatusCode::CONFLICT, r#"{"error":"changed"}"#));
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
            .body(Body::from(format!("csrf={csrf}&parent=Clients&name=Rapport")))
            .unwrap()
    };
    // Alice peut remplir mais pas créer.
    assert_eq!(call(&f.app, form(&csrf)).await.0, StatusCode::FORBIDDEN);
    assert!(!f.root.join("Clients/Rapport.md").exists());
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
    let settings = super::ServerSettings { root: dir.join("listes"), mounts: vec![], port: 18445, machine_name: "rcl-test".into(), extra_names: vec![], announce: false, auto_start: false, loopback_only: true };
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
    let settings = super::ServerSettings { root: dir.join("listes"), mounts: vec![], port: 18446, machine_name: "rcl-disc-test".into(), extra_names: vec![], announce: true, auto_start: false, loopback_only: false };
    let server = super::Server::start(&settings, &dir, Arc::new(RwLock::new(Accounts::default())), Arc::new(|k: &str| k.to_string())).unwrap();
    let found = rusty_server::mdns::browse(super::SERVICE_TYPE, std::time::Duration::from_secs(4)).unwrap();
    let fp = server.info.fingerprint.clone();
    server.stop();
    let _ = std::fs::remove_dir_all(&dir);
    let mine = found.iter().find(|f| f.port == 18446).expect("serveur non trouvé");
    assert!(mine.instance.starts_with("Rusty Checklist (rcl-disc-test)"), "{}", mine.instance);
    assert!(mine.properties.iter().any(|(k, v)| k == "fingerprint" && *v == fp));
}

#[tokio::test]
async fn templates_are_copied_never_changed() {
    let f = fixture("templates");
    let (cookie, csrf) = login(&f.app, "alice").await;
    // Lecture seule : ni modification, ni copie automatique.
    let (lc, lcsrf) = login(&f.app, "lecteur").await;
    let body = r#"{"path":"Clients/visite.md","line":1,"state":"done"}"#;
    assert_eq!(call(&f.app, edit(&lc, Some(&lcsrf), body)).await.0, StatusCode::FORBIDDEN);
    let (_, _, page) = call(&f.app, get("/l/Clients/visite.md", &cookie)).await;
    assert!(page.contains("web.badge_template") && page.contains("action=\"/api/use\""), "{page}");
    // Utiliser : copie personnelle, puis remplie ; l'original ne change pas.
    let (status, headers, _) = call(&f.app, form("/api/use", &cookie, &format!("csrf={csrf}&path=Clients%2Fvisite.md"))).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let first = headers.get(header::LOCATION).unwrap().to_str().unwrap().to_string();
    let copy = my_copy(&f, "alice", "Clients/visite.md");
    assert!(copy.starts_with("c-") && first.starts_with("/l/~/c"), "identifiant caché : {first}");
    let mine = format!(r#"{{"path":"~/{copy}","line":1,"state":"done"}}"#);
    assert_eq!(call(&f.app, edit(&cookie, Some(&csrf), &mine)).await.0, StatusCode::OK);
    assert!(std::fs::read_to_string(f.root.join("Clients/visite.md")).unwrap().contains("- [ ] Accueil"));
    let text = std::fs::read_to_string(f.data.join("personal/u_alice").join(&copy)).unwrap();
    assert!(text.contains("- [Validé] Accueil"), "{text}");
    // Une seule liste par modèle : l'utiliser à nouveau rouvre la même.
    let (_, headers, _) = call(&f.app, form("/api/use", &cookie, &format!("csrf={csrf}&path=Clients%2Fvisite.md"))).await;
    assert_eq!(headers.get(header::LOCATION).unwrap().to_str().unwrap(), first);
    // Ouvrir le modèle mène à sa liste ; « voir le modèle » le montre en lecture seule.
    let (status, headers, _) = call(&f.app, get("/l/Clients/visite.md", &cookie)).await;
    assert_eq!((status, headers.get(header::LOCATION).unwrap().to_str().unwrap()), (StatusCode::SEE_OTHER, first.as_str()));
    let (_, _, tpl) = call(&f.app, get("/l/Clients/visite.md?view=template", &cookie)).await;
    assert!(tpl.contains("data-fill=\"false\"") && tpl.contains("web.back_to_my_list"), "{tpl}");
    // L'accueil montre « Mes listes » sous le nom du modèle, jamais l'identifiant.
    let (_, _, home) = call(&f.app, get("/", &cookie)).await;
    assert!(home.contains(&first) && home.contains("web.badge_mine") && home.contains("<strong>visite</strong>") && !home.contains(&format!(">{copy}<")), "{home}");
    let (_, _, page) = call(&f.app, get(&first, &cookie)).await;
    assert!(page.contains("web.view_template") && page.contains("web.explain_my_list"));
}

#[tokio::test]
async fn personal_spaces_are_private() {
    let f = fixture("private");
    let (alice, acsrf) = login(&f.app, "alice").await;
    call(&f.app, form("/api/use", &alice, &format!("csrf={acsrf}&path=Clients%2Fvisite.md"))).await;
    let copy = my_copy(&f, "alice", "Clients/visite.md");
    // Bob n'a pas cette copie : « ~/… » désigne son propre espace, vide.
    let (bob, bcsrf) = login(&f.app, "bob").await;
    assert_eq!(call(&f.app, get(&format!("/l/~/{copy}"), &bob)).await.0, StatusCode::FORBIDDEN);
    let body = format!(r#"{{"path":"~/{copy}","line":1,"state":"done"}}"#);
    assert_eq!(call(&f.app, edit(&bob, Some(&bcsrf), &body)).await.0, StatusCode::NOT_FOUND);
    // Supprimer : seulement dans son espace, jamais dans l'arborescence partagée.
    assert_eq!(call(&f.app, form("/api/delete", &alice, &format!("csrf={acsrf}&path=Clients%2Fvisite.md"))).await.0, StatusCode::FORBIDDEN);
    assert!(f.root.join("Clients/visite.md").exists());
    assert_eq!(call(&f.app, form("/api/delete", &alice, &format!("csrf={acsrf}&path=~%2F{copy}"))).await.0, StatusCode::SEE_OTHER);
    assert!(!f.data.join("personal/u_alice").join(&copy).exists());
}

#[tokio::test]
async fn sharing_creates_a_new_list_and_never_changes_the_template() {
    let f = fixture("share");
    let original = std::fs::read_to_string(f.root.join("Clients/visite.md")).unwrap();
    let (alice, acsrf) = login(&f.app, "alice").await;
    let share = |c: &str, csrf: &str| form("/api/share", c, &format!("csrf={csrf}&path=Clients%2Fvisite.md&name=Visite+ACME"));
    // « Collaborer » ne permet pas de créer une liste partagée.
    assert_eq!(call(&f.app, share(&alice, &acsrf)).await.0, StatusCode::FORBIDDEN);
    let (chef, ccsrf) = login(&f.app, "chef").await;
    // Même avec « Modifier les modèles », remplir un modèle passe par une copie personnelle.
    let fill = r#"{"path":"Clients/visite.md","line":1,"state":"done"}"#;
    let (_, _, json) = call(&f.app, edit(&chef, Some(&ccsrf), fill)).await;
    assert!(json.contains("\"moved\""), "{json}");
    // Partager : nouvelle liste partagée à côté du modèle, sous le nom choisi.
    let (status, headers, _) = call(&f.app, share(&chef, &ccsrf)).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers.get(header::LOCATION).unwrap(), "/l/Clients/Visite%20ACME%2Emd");
    assert!(super::shares::Shares::load(&f.data).is_shared("Clients/Visite ACME.md"));
    assert!(!super::shares::Shares::load(&f.data).is_shared("Clients/visite.md"));
    assert_eq!(std::fs::read_to_string(f.root.join("Clients/visite.md")).unwrap(), original, "modèle intact");
    // La liste partagée se remplit à plusieurs (Alice : « Collaborer »).
    let shared = r#"{"path":"Clients/Visite ACME.md","line":1,"state":"done"}"#;
    let (_, _, json) = call(&f.app, edit(&alice, Some(&acsrf), shared)).await;
    assert!(!json.contains("moved") && json.contains("\"state\":\"done\""), "{json}");
    // En refaire un modèle : seulement avec « Modifier les modèles ».
    let unshare = |c: &str, csrf: &str| form("/api/unshare", c, &format!("csrf={csrf}&path=Clients%2FVisite+ACME.md"));
    assert_eq!(call(&f.app, unshare(&alice, &acsrf)).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call(&f.app, unshare(&chef, &ccsrf)).await.0, StatusCode::SEE_OTHER);
    assert!(!super::shares::Shares::load(&f.data).is_shared("Clients/Visite ACME.md"));
    assert_eq!(std::fs::read_to_string(f.root.join("Clients/visite.md")).unwrap(), original, "modèle toujours intact");
}

#[tokio::test]
async fn my_list_is_moved_when_shared() {
    let f = fixture("publish");
    let (chef, ccsrf) = login(&f.app, "chef").await;
    call(&f.app, form("/api/use", &chef, &format!("csrf={ccsrf}&path=Clients%2Fvisite.md"))).await;
    let copy = my_copy(&f, "chef", "Clients/visite.md");
    let (_, _, page) = call(&f.app, get(&format!("/l/~/{copy}"), &chef)).await;
    assert!(page.contains("action=\"/api/publish\"") && page.contains("<option value=\"Clients\">"), "{page}");
    assert!(!page.contains("<option value=\"Interne\">"), "dossier sans droit « Créer »");
    // Dossier non permis : refusé, la copie reste.
    let bad = form("/api/publish", &chef, &format!("csrf={ccsrf}&path=~%2F{copy}&folder=Interne"));
    assert_eq!(call(&f.app, bad).await.0, StatusCode::FORBIDDEN);
    assert!(f.data.join("personal/u_chef").join(&copy).exists());
    // Partagée dans « Clients » : déplacée (une seule version), marquée partagée.
    let ok = form("/api/publish", &chef, &format!("csrf={ccsrf}&path=~%2F{copy}&folder=Clients"));
    let (status, headers, _) = call(&f.app, ok).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers.get(header::LOCATION).unwrap(), "/l/Clients/visite%20%282%29%2Emd");
    assert!(!f.data.join("personal/u_chef").join(&copy).exists());
    assert!(super::shares::Shares::load(&f.data).is_shared("Clients/visite (2).md"), "nom du modèle, jamais l'identifiant");
    assert!(std::fs::read_to_string(f.root.join("Clients/visite.md")).unwrap().contains("- [ ] Accueil"), "modèle intact");
    // Alice n'a pas « Créer » : pas de bouton pour partager sa copie.
    let (alice, acsrf) = login(&f.app, "alice").await;
    call(&f.app, form("/api/use", &alice, &format!("csrf={acsrf}&path=Clients%2Fvisite.md"))).await;
    let copy = my_copy(&f, "alice", "Clients/visite.md");
    let (_, _, page) = call(&f.app, get(&format!("/l/~/{copy}"), &alice)).await;
    assert!(!page.contains("/api/publish"));
}

#[tokio::test]
async fn list_page_has_readable_status_messages() {
    let f = fixture("status");
    let (alice, _) = login(&f.app, "alice").await;
    let (_, _, page) = call(&f.app, get("/l/Clients/audit.md", &alice)).await;
    assert!(page.contains("id=\"status\"") && page.contains("data-msg-offline=\"web.msg_offline\"") && page.contains("data-msg-refused=\"web.msg_refused\""), "{page}");
}

#[tokio::test]
async fn mounted_folders_and_cards() {
    let f = fixture("mounts");
    let (alice, _) = login(&f.app, "alice").await;
    let (_, _, root) = call(&f.app, get("/f", &alice)).await;
    // Dossiers et listes en cartes distinctes ; « Technique » est un dossier virtuel.
    assert!(root.contains("class=\"card entry dir\" href=\"/f/Technique\"") && root.contains("ico folder"), "{root}");
    assert!(!root.contains("Interne"), "dossier sans droit caché");
    let (_, _, tech) = call(&f.app, get("/f/Technique/Audits", &alice)).await;
    assert!(tech.contains("ico list") && tech.contains("reseau"), "{tech}");
    let (status, _, page) = call(&f.app, get("/l/Technique/Audits/reseau.md", &alice)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("web.use"), "Utiliser permis dans Technique");
    // Rien à créer dans un dossier virtuel, même pour un administrateur de dossier.
    let (chef, ccsrf) = login(&f.app, "chef").await;
    assert_eq!(call(&f.app, form("/api/mkdir", &chef, &format!("csrf={ccsrf}&parent=Technique&name=x"))).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn filling_a_template_creates_the_copy_automatically() {
    let f = fixture("autocopy");
    let (cookie, csrf) = login(&f.app, "alice").await;
    let (_, _, page) = call(&f.app, get("/l/Clients/visite.md", &cookie)).await;
    assert!(page.contains("data-fill=\"true\" data-copy=\"true\""), "{page}");
    // Première modification d'un modèle : copie créée, modification enregistrée dedans.
    let body = r#"{"path":"Clients/visite.md","line":1,"state":"done"}"#;
    let (status, _, json) = call(&f.app, edit(&cookie, Some(&csrf), body)).await;
    assert_eq!(status, StatusCode::OK, "{json}");
    let copy = my_copy(&f, "alice", "Clients/visite.md");
    assert!(json.contains(&format!("\"moved\":\"~/{copy}\"")), "{json}");
    assert!(std::fs::read_to_string(f.root.join("Clients/visite.md")).unwrap().contains("- [ ] Accueil"), "original intact");
    assert!(std::fs::read_to_string(f.data.join("personal/u_alice").join(&copy)).unwrap().contains("- [Validé] Accueil"));
    // La suite va dans la copie (sauvegarde automatique), sans nouvelle copie.
    let next = format!(r#"{{"path":"~/{copy}","line":1,"note":"fait"}}"#);
    let (_, _, json) = call(&f.app, edit(&cookie, Some(&csrf), &next)).await;
    assert!(!json.contains("moved"), "{json}");
    // Une seule copie dans l'espace personnel (plus l'index).
    let count = |d: &std::path::Path| std::fs::read_dir(d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".md")).count();
    assert_eq!(count(&f.data.join("personal/u_alice")), 1);
    // Une ligne qui n'est pas une case ne crée pas de copie.
    let title = r#"{"path":"Clients/visite.md","line":0,"state":"done"}"#;
    assert_eq!(call(&f.app, edit(&cookie, Some(&csrf), title)).await.0, StatusCode::FORBIDDEN);
    assert_eq!(count(&f.data.join("personal/u_alice")), 1);
}

#[tokio::test]
async fn simultaneous_changes_first_wins_and_history_shows_who() {
    let f = fixture("conflict");
    let (alice, acsrf) = login(&f.app, "alice").await;
    let (chef, ccsrf) = login(&f.app, "chef").await;
    // Les deux voyaient « à faire » sur la liste partagée ; Alice arrive la première.
    let a = r#"{"path":"Clients/audit.md","line":1,"state":"done","expect_state":"todo"}"#;
    let c = r#"{"path":"Clients/audit.md","line":1,"state":"cancel","expect_state":"todo"}"#;
    assert_eq!(call(&f.app, edit(&alice, Some(&acsrf), a)).await.0, StatusCode::OK);
    let (status, _, json) = call(&f.app, edit(&chef, Some(&ccsrf), c)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(json.contains("\"error\":\"conflict\"") && json.contains("\"by\":\"alice\"") && json.contains("\"state\":\"done\""), "{json}");
    assert!(std::fs::read_to_string(f.root.join("Clients/audit.md")).unwrap().contains("- [Validé] Vérifier"), "la première modification reste");
    // Renvoi de l'instruction d'Alice (après une coupure) : accepté, sans effet ni entrée en double.
    assert_eq!(call(&f.app, edit(&alice, Some(&acsrf), a)).await.0, StatusCode::OK);
    // Note de Chef, à partir de la valeur actuelle : acceptée.
    let note = r#"{"path":"Clients/audit.md","line":1,"note":"vu <b>ok</b>","expect_note":""}"#;
    assert_eq!(call(&f.app, edit(&chef, Some(&ccsrf), note)).await.0, StatusCode::OK);
    // Historique sur la page : qui, quoi, échappé ; une entrée par vraie modification.
    let (_, _, page) = call(&f.app, get("/l/Clients/audit.md", &alice)).await;
    let hist = page.split("id=\"history\"").nth(1).unwrap_or_default().to_string();
    assert!(hist.contains("<strong>alice</strong>") && hist.contains("<strong>chef</strong>"), "{hist}");
    assert!(hist.contains("vu &lt;b&gt;ok&lt;/b&gt;") && !hist.contains("<b>ok</b>"));
    assert_eq!(hist.matches("<li>").count(), 2, "{hist}");
    // Pas d'historique pour un modèle.
    let (_, _, tpl) = call(&f.app, get("/l/Clients/visite.md", &alice)).await;
    assert!(!tpl.contains("id=\"history\""));
}

#[tokio::test]
async fn a_list_can_be_shared_with_chosen_people_only() {
    let f = fixture("audience");
    // Chef (Modifier les modèles sur Clients) partage le modèle « visite » avec Bob seulement.
    let (chef, ccsrf) = login(&f.app, "chef").await;
    let (_, _, tpl) = call(&f.app, get("/l/Clients/visite.md", &chef)).await;
    assert!(tpl.contains("name=\"account\" value=\"bob\"") && !tpl.contains("value=\"chef\""), "{tpl}");
    let body = format!("csrf={ccsrf}&path=Clients%2Fvisite.md&name=Visite+Bob&account=bob&account=inconnu");
    let (status, headers, _) = call(&f.app, form("/api/share", &chef, &body)).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let url = headers.get(header::LOCATION).unwrap().to_str().unwrap().to_string();
    let a = super::shares::Shares::load(&f.data).audience("Clients/Visite Bob.md");
    assert_eq!((a.owner.as_str(), a.accounts.clone(), a.groups.len()), ("chef", vec!["bob".to_string()], 0), "compte inconnu ignoré");
    // Bob (aucun droit sur Clients) la voit dans « Partagées avec moi » et la remplit.
    let (bob, bcsrf) = login(&f.app, "bob").await;
    let (_, _, home) = call(&f.app, get("/", &bob)).await;
    assert!(home.contains("web.shared_with_me") && home.contains("Visite Bob"), "{home}");
    assert_eq!(call(&f.app, get(&url, &bob)).await.0, StatusCode::OK);
    let fill = r#"{"path":"Clients/Visite Bob.md","line":1,"state":"done","expect_state":"todo"}"#;
    assert_eq!(call(&f.app, edit(&bob, Some(&bcsrf), fill)).await.0, StatusCode::OK);
    // Alice (Collaborer sur Clients) n'est pas dans le partage : ni vue, ni modification, ni dans le dossier.
    let (alice, acsrf) = login(&f.app, "alice").await;
    assert_eq!(call(&f.app, get(&url, &alice)).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call(&f.app, edit(&alice, Some(&acsrf), fill)).await.0, StatusCode::FORBIDDEN);
    let (_, _, folder) = call(&f.app, get("/f/Clients", &alice)).await;
    assert!(!folder.contains("Visite Bob"), "{folder}");
    // Bob ne peut pas changer le partage ; Chef ajoute Alice.
    let add = |c: &str, csrf: &str| form("/api/audience", c, &format!("csrf={csrf}&path=Clients%2FVisite+Bob.md&account=bob&account=alice"));
    assert_eq!(call(&f.app, add(&bob, &bcsrf)).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call(&f.app, add(&chef, &ccsrf)).await.0, StatusCode::SEE_OTHER);
    assert_eq!(call(&f.app, get(&url, &alice)).await.0, StatusCode::OK);
    let (_, _, page) = call(&f.app, get(&url, &chef)).await;
    assert!(page.contains("class=\"shared-with\""), "{page}");
}

#[tokio::test]
async fn who_has_access_is_shown_and_access_can_be_removed() {
    let f = fixture("revoke");
    let (chef, ccsrf) = login(&f.app, "chef").await;
    // « audit » est partagée avec tout le dossier : Alice (Collaborer) et Lecteur (Lire) y ont accès.
    let (_, _, page) = call(&f.app, get("/l/Clients/audit.md", &chef)).await;
    let panel = page.split("id=\"access\"").nth(1).unwrap_or_default().split("</details>").next().unwrap_or_default().to_string();
    assert!(panel.contains("<strong>alice</strong> · web.access_fill") && panel.contains("<strong>lecteur</strong> · web.access_view"), "{panel}");
    // Bob a « Utiliser » sur la racine : il voit la liste, sans la remplir.
    assert!(panel.contains("<strong>bob</strong> · web.access_view"), "{panel}");
    // Lecteur ne voit pas de bouton « Retirer » et ne peut pas retirer.
    let (lc, lcsrf) = login(&f.app, "lecteur").await;
    let (_, _, lpage) = call(&f.app, get("/l/Clients/audit.md", &lc)).await;
    assert!(!lpage.contains("/api/revoke"));
    let revoke = |c: &str, csrf: &str, who: &str| form("/api/revoke", c, &format!("csrf={csrf}&path=Clients%2Faudit.md&account={who}"));
    assert_eq!(call(&f.app, revoke(&lc, &lcsrf, "alice")).await.0, StatusCode::FORBIDDEN);
    // Chef retire Alice : la liste devient partagée avec les autres personnes, sans elle.
    assert_eq!(call(&f.app, revoke(&chef, &ccsrf, "alice")).await.0, StatusCode::SEE_OTHER);
    let (alice, _) = login(&f.app, "alice").await;
    assert_eq!(call(&f.app, get("/l/Clients/audit.md", &alice)).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call(&f.app, get("/l/Clients/audit.md", &chef)).await.0, StatusCode::OK, "qui a partagé garde l'accès");
    let a = super::shares::Shares::load(&f.data).audience("Clients/audit.md");
    assert!(a.restricted() && !a.accounts.iter().any(|n| n == "alice"), "{a:?}");
    // La personne qui a partagé ne peut pas être retirée.
    assert_eq!(call(&f.app, revoke(&chef, &ccsrf, "chef")).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn templates_are_edited_on_the_web_with_conflict_protection() {
    let f = fixture("tpledit");
    // Alice (Collaborer) : ni bouton, ni page, ni enregistrement.
    let (alice, acsrf) = login(&f.app, "alice").await;
    let (_, _, page) = call(&f.app, get("/l/Clients/visite.md", &alice)).await;
    assert!(!page.contains("/e/Clients"));
    assert_eq!(call(&f.app, get("/e/Clients/visite.md", &alice)).await.0, StatusCode::FORBIDDEN);
    // Chef (Modifier les modèles) : éditeur avec le texte échappé et son empreinte.
    let (chef, ccsrf) = login(&f.app, "chef").await;
    let (_, _, page) = call(&f.app, get("/l/Clients/visite.md", &chef)).await;
    assert!(page.contains("href=\"/e/Clients/visite%2Emd\""), "{page}");
    let (status, _, editor) = call(&f.app, get("/e/Clients/visite.md", &chef)).await;
    assert_eq!(status, StatusCode::OK);
    let base = editor.split("name=\"base\" value=\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    assert!(editor.contains("class=\"md-text\"") && editor.contains("- [ ] Accueil"));
    let save = |c: &str, csrf: &str, base: &str, text: &str| form("/api/template", c, &format!("csrf={csrf}&path=Clients%2Fvisite.md&base={base}&text={}", text.replace(' ', "+").replace('\n', "%0A").replace('[', "%5B").replace(']', "%5D")));
    assert_eq!(call(&f.app, save(&alice, &acsrf, &base, "# x")).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call(&f.app, save(&chef, &ccsrf, &base, "# Visite v2\n- [ ] Accueil\n- [ ] Badge\n")).await.0, StatusCode::SEE_OTHER);
    assert!(std::fs::read_to_string(f.root.join("Clients/visite.md")).unwrap().contains("- [ ] Badge"));
    // Ancienne empreinte (éditeur ouvert avant) : refusé, texte saisi gardé dans la page.
    let (status, _, page) = call(&f.app, save(&chef, &ccsrf, &base, "# Ecrase\n")).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(page.contains("web.template_conflict") && page.contains("# Ecrase"));
    assert!(std::fs::read_to_string(f.root.join("Clients/visite.md")).unwrap().contains("- [ ] Badge"), "rien d'écrasé");
    // Une liste partagée ne s'édite pas comme un modèle.
    assert_eq!(call(&f.app, get("/e/Clients/audit.md", &chef)).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn heavy_client_api_follows_the_same_rights() {
    let f = fixture("clientapi");
    assert_eq!(call(&f.app, Request::get("/api/session").body(Body::empty()).unwrap()).await.0, StatusCode::UNAUTHORIZED);
    let (alice, csrf) = login(&f.app, "alice").await;
    let (_, _, json) = call(&f.app, get("/api/session", &alice)).await;
    let s: crate::protocol::SessionInfo = serde_json::from_str(&json).unwrap();
    assert_eq!((s.user.as_str(), s.csrf.as_str()), ("alice", csrf.as_str()));
    // Racine : Clients et le dossier virtuel Technique ; pas Interne.
    let (_, _, json) = call(&f.app, get("/api/browse?path=", &alice)).await;
    let b: crate::protocol::Browse = serde_json::from_str(&json).unwrap();
    let names: Vec<&str> = b.entries.iter().map(|e| e.name.as_str()).collect();
    assert!(names.contains(&"Clients") && names.contains(&"Technique") && !names.contains(&"Interne"), "{names:?}");
    let (_, _, json) = call(&f.app, get("/api/browse?path=Clients", &alice)).await;
    let b: crate::protocol::Browse = serde_json::from_str(&json).unwrap();
    assert!(b.entries.iter().any(|e| e.path == "Clients/audit.md" && e.shared) && b.entries.iter().any(|e| e.path == "Clients/visite.md" && !e.shared));
    assert_eq!(call(&f.app, get("/api/browse?path=Interne", &alice)).await.0, StatusCode::FORBIDDEN);
    // Lire une liste : texte brut et droits ; modèle → copie au premier changement.
    let (_, _, json) = call(&f.app, get("/api/list?path=Clients%2Fvisite.md", &alice)).await;
    let l: crate::protocol::ListData = serde_json::from_str(&json).unwrap();
    assert!(l.text.contains("- [ ] Accueil") && l.copy && !l.fill && !l.shared);
    assert_eq!(call(&f.app, get("/api/list?path=Interne%2Fsecret.md", &alice)).await.0, StatusCode::FORBIDDEN);
    let body = r#"{"path":"Clients/visite.md","line":1,"state":"done","expect_state":"todo"}"#;
    let (_, _, json) = call(&f.app, edit(&alice, Some(&csrf), body)).await;
    let r: crate::protocol::EditReply = serde_json::from_str(&json).unwrap();
    let copy = my_copy(&f, "alice", "Clients/visite.md");
    assert_eq!(r.moved, Some(format!("~/{copy}")));
    // Accueil : la copie dans « mes listes » sous le nom du modèle, la liste ouverte dans les récentes.
    let (_, _, json) = call(&f.app, get("/api/home", &alice)).await;
    let h: crate::protocol::Home = serde_json::from_str(&json).unwrap();
    assert!(h.mine.iter().any(|e| e.path == format!("~/{copy}") && e.mine && e.name == "visite") && h.recent.iter().any(|e| e.path == "Clients/visite.md"), "{h:?}");
    // Refus de conflit lisible par le client.
    let conflict = format!(r#"{{"path":"~/{copy}","line":1,"state":"cancel","expect_state":"todo"}}"#);
    let (_, _, json) = call(&f.app, edit(&alice, Some(&csrf), &conflict)).await;
    let refusal: crate::protocol::EditRefusal = serde_json::from_str(&json).unwrap();
    assert_eq!((refusal.error.as_str(), refusal.state.as_deref()), ("conflict", Some("done")));
}
