//! Vue web du serveur : connexion, accueil (mes listes récentes, dossiers), dossier, liste
//! (modifiable selon les droits), résumé, événements en direct.
//!
//! Sécurité (voir aussi `rusty_server::web`) :
//! - pages rendues par le serveur, **tout texte échappé** ; aucun HTML du fichier n'est
//!   interprété ; le seul script est `/static/app.js` (pas de script en ligne, CSP stricte) ;
//! - session par cookie `HttpOnly` / `SameSite=Strict` / `Secure` ; chaque modification exige
//!   le jeton anti-CSRF de la session ; essais de connexion limités par adresse ;
//! - droits vérifiés **côté serveur** à chaque requête (lecture, remplissage, édition) ;
//! - chemins vérifiés par `store` (jamais hors du dossier des listes).

use super::accounts::{Accounts, Right};
use super::store::{EditOutcome, Store};
use crate::model::{ChoiceStatus, ItemKind, LineKind, State, TaskStatus};
use axum::extract::{ConnectInfo, Form, Path as UrlPath, Query, State as AxState};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rusty_server::auth::Sessions;
use rusty_server::web::{enc, esc};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, RwLock};

const COOKIE: &str = "rcl_session";
const APP_JS: &str = include_str!("static/app.js");
const STYLE_CSS: &str = include_str!("static/style.css");
/// Listes récentes gardées par compte.
const RECENT_MAX: usize = 10;

/// Modification annoncée aux pages ouvertes sur la même liste.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Change {
    pub path: String,
    pub line: usize,
    pub state: String,
    pub note: String,
    pub version: u64,
    pub by: String,
}

/// Textes de la vue web (traduits par le programme, langue de l'interface).
pub type Texts = Arc<dyn Fn(&str) -> String + Send + Sync>;

pub struct AppState {
    pub accounts: Arc<RwLock<Accounts>>,
    pub store: Store,
    pub sessions: Sessions<String>,
    pub changes: tokio::sync::broadcast::Sender<Change>,
    pub https: bool,
    pub recent: Mutex<HashMap<String, Vec<String>>>,
    pub t: Texts,
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(home))
        .route("/login", get(login_page).post(login))
        .route("/logout", post(logout))
        .route("/f", get(folder_root))
        .route("/f/{*path}", get(folder))
        .route("/l/{*path}", get(list))
        .route("/summary", get(summary))
        .route("/api/edit", post(api_edit))
        .route("/api/mkdir", post(api_mkdir))
        .route("/api/mklist", post(api_mklist))
        .route("/api/events", get(events))
        .route("/static/app.js", get(|| async { ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], APP_JS) }))
        .route("/static/style.css", get(|| async { ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], STYLE_CSS) }))
        .with_state(state)
        .layer(axum::middleware::map_response(rusty_server::web::security_headers))
        .layer(axum::extract::DefaultBodyLimit::max(256 * 1024))
}

// ─── Session ──────────────────────────────────────────────────────────────────

/// Compte et jeton CSRF de la session, ou `None` (non connecté).
fn session(st: &AppState, headers: &HeaderMap) -> Option<(String, String)> {
    let cookie = headers.get(header::COOKIE)?.to_str().ok()?;
    let token = rusty_server::web::cookie_value(cookie, COOKIE)?;
    let s = st.sessions.get(token)?;
    // Compte supprimé depuis l'ouverture de la session : plus d'accès.
    st.accounts.read().ok()?.find(&s.who)?;
    Some((s.who, s.csrf))
}

fn to_login() -> Response {
    Redirect::to("/login").into_response()
}

fn forbidden(st: &AppState) -> Response {
    (StatusCode::FORBIDDEN, Html(page(st, &(st.t)("web.forbidden"), "", &format!("<p class=\"msg\">{}</p>", esc(&(st.t)("web.forbidden_text"))), None))).into_response()
}

fn right(st: &AppState, who: &str, path: &str) -> Option<Right> {
    st.accounts.read().ok()?.right(who, path)
}

/// Le compte a-t-il au moins `need` sur `path` ? (refus si les comptes sont illisibles)
fn allows(st: &AppState, who: &str, path: &str, need: Right) -> bool {
    st.accounts.read().is_ok_and(|a| a.allows(who, path, need))
}

// ─── Gabarit ──────────────────────────────────────────────────────────────────

/// Page complète. `csrf` : jeton placé dans une balise meta lue par le script.
fn page(st: &AppState, title: &str, user: &str, body: &str, csrf: Option<&str>) -> String {
    let t = &st.t;
    let meta = csrf.map(|c| format!("<meta name=\"csrf\" content=\"{}\">", esc(c))).unwrap_or_default();
    let nav = if user.is_empty() {
        String::new()
    } else {
        format!(
            "<nav><a href=\"/\">{home}</a><a href=\"/f\">{folders}</a><a href=\"/summary\">{summary}</a>\
             <form method=\"post\" action=\"/logout\" class=\"logout\"><input type=\"hidden\" name=\"csrf\" value=\"{csrf}\"><span>{user}</span><button>{out}</button></form></nav>",
            home = esc(&t("web.home")),
            folders = esc(&t("web.folders")),
            summary = esc(&t("web.summary")),
            csrf = esc(csrf.unwrap_or("")),
            user = esc(user),
            out = esc(&t("web.logout")),
        )
    };
    format!(
        "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">{meta}\
         <title>{title} · Rusty Checklist</title><link rel=\"stylesheet\" href=\"/static/style.css\"></head>\
         <body><header><strong>Rusty Checklist</strong>{nav}</header><main>{body}</main><script src=\"/static/app.js\"></script></body></html>",
        lang = esc(&t("web.lang")),
        title = esc(title),
    )
}

// ─── Connexion ────────────────────────────────────────────────────────────────

async fn login_page(AxState(st): AxState<Arc<AppState>>) -> Html<String> {
    Html(login_html(&st, None, ""))
}

/// Formulaire de connexion. Champs nommés et marqués selon les conventions (`id`/`name`
/// « username » et « password », `autocomplete`, étiquettes liées) pour que les
/// gestionnaires de mots de passe les reconnaissent, les remplissent et proposent de les
/// enregistrer ; après un échec, le nom reste rempli.
fn login_html(st: &AppState, error: Option<&str>, username: &str) -> String {
    let t = &st.t;
    let err = error.map(|e| format!("<p class=\"error\" role=\"alert\">{}</p>", esc(e))).unwrap_or_default();
    let body = format!(
        "<form id=\"login\" name=\"login\" method=\"post\" action=\"/login\" autocomplete=\"on\" class=\"card login\"><h1>{title}</h1>{err}\
         <label for=\"username\">{user}</label>\
         <input id=\"username\" name=\"username\" type=\"text\" value=\"{name}\" autocomplete=\"username\" autocapitalize=\"none\" autocorrect=\"off\" spellcheck=\"false\" required maxlength=\"64\" autofocus>\
         <label for=\"password\">{pass}</label>\
         <input id=\"password\" name=\"password\" type=\"password\" autocomplete=\"current-password\" required maxlength=\"256\">\
         <button type=\"submit\" class=\"primary\">{go}</button></form>",
        name = esc(username),
        title = esc(&t("web.login")),
        user = esc(&t("web.user")),
        pass = esc(&t("web.password")),
        go = esc(&t("web.login_button")),
    );
    page(st, &t("web.login"), "", &body, None)
}

#[derive(Deserialize)]
struct LoginForm {
    /// `name` : nom du champ des versions 0.3 et 0.4 (page restée ouverte dans un navigateur).
    #[serde(alias = "name")]
    username: String,
    password: String,
}

async fn login(AxState(st): AxState<Arc<AppState>>, ConnectInfo(addr): ConnectInfo<SocketAddr>, Form(f): Form<LoginForm>) -> Response {
    let ip = addr.ip();
    if st.sessions.locked(ip) {
        return (StatusCode::TOO_MANY_REQUESTS, Html(login_html(&st, Some(&(st.t)("web.locked")), &f.username))).into_response();
    }
    let who = st.accounts.read().ok().and_then(|a| a.login(&f.username, &f.password));
    let Some(who) = who else {
        st.sessions.failed(ip);
        log::warn!("Connexion refusée depuis {ip}");
        return (StatusCode::UNAUTHORIZED, Html(login_html(&st, Some(&(st.t)("web.login_failed")), &f.username))).into_response();
    };
    st.sessions.succeeded(ip);
    log::info!("Connexion de {who} depuis {ip}");
    let (token, _) = st.sessions.create(who);
    let mut res = Redirect::to("/").into_response();
    if let Ok(v) = HeaderValue::from_str(&rusty_server::web::session_cookie(COOKIE, &token, st.https)) {
        res.headers_mut().insert(header::SET_COOKIE, v);
    }
    res
}

#[derive(Deserialize)]
struct CsrfForm {
    csrf: String,
}

async fn logout(AxState(st): AxState<Arc<AppState>>, headers: HeaderMap, Form(f): Form<CsrfForm>) -> Response {
    if let Some((_, csrf)) = session(&st, &headers) {
        if rusty_server::auth::constant_eq(&csrf, &f.csrf) {
            if let Some(token) = headers.get(header::COOKIE).and_then(|c| c.to_str().ok()).and_then(|c| rusty_server::web::cookie_value(c, COOKIE)) {
                st.sessions.remove(token);
            }
        }
    }
    let mut res = to_login();
    res.headers_mut().insert(header::SET_COOKIE, HeaderValue::from_static("rcl_session=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict"));
    res
}

// ─── Accueil, dossiers, résumé ────────────────────────────────────────────────

fn progress_html(p: Option<(usize, usize, usize)>, t: &dyn Fn(&str) -> String) -> String {
    let Some((done, total, bad)) = p else { return String::new() };
    let pct = if total == 0 { 0 } else { done * 100 / total };
    let bad_html = if bad > 0 { format!(" <span class=\"bad\">{}</span>", esc(&t("web.issues").replace("{n}", &bad.to_string()))) } else { String::new() };
    format!("<div class=\"bar\"><span style=\"width:{pct}%\"></span></div><small>{done}/{total} · {pct} %{bad_html}</small>")
}

async fn home(AxState(st): AxState<Arc<AppState>>, headers: HeaderMap) -> Response {
    let Some((who, csrf)) = session(&st, &headers) else { return to_login() };
    let t = &st.t;
    let recent: Vec<String> = st.recent.lock().ok().and_then(|r| r.get(&who).cloned()).unwrap_or_default();
    let mut body = format!("<h1>{}</h1>", esc(&t("web.my_lists")));
    let visible: Vec<&String> = recent.iter().filter(|p| right(&st, &who, p).is_some()).collect();
    if visible.is_empty() {
        body.push_str(&format!("<p class=\"msg\">{}</p>", esc(&t("web.no_recent"))));
    } else {
        body.push_str("<div class=\"grid\">");
        for p in visible {
            let prog = st.store.read(p).map(|(d, _)| super::store::progress_of(&d));
            body.push_str(&format!("<a class=\"card\" href=\"/l/{}\"><strong>{}</strong>{}</a>", path_url(p), esc(p), progress_html(prog, &**t)));
        }
        body.push_str("</div>");
    }
    body.push_str(&folder_html(&st, &who, ""));
    Html(page(&st, &t("web.home"), &who, &body, Some(&csrf))).into_response()
}

/// Chemin relatif → adresse (chaque segment encodé).
fn path_url(p: &str) -> String {
    p.split('/').map(enc).collect::<Vec<_>>().join("/")
}

fn folder_html(st: &AppState, who: &str, path: &str) -> String {
    let t = &st.t;
    let entries = st.store.list_dir(path).unwrap_or_default();
    let mut html = format!("<h2>{}</h2><ul class=\"tree\">", esc(&if path.is_empty() { t("web.folders") } else { path.to_string() }));
    let mut any = false;
    for e in entries {
        // Un dossier est montré s'il contient au moins un élément accessible ; une liste, si elle est lisible.
        let visible = if e.is_dir { right(st, who, &e.path).is_some() || subtree_visible(st, who, &e.path) } else { right(st, who, &e.path).is_some() };
        if !visible {
            continue;
        }
        any = true;
        if e.is_dir {
            html.push_str(&format!("<li class=\"dir\"><a href=\"/f/{}\">📁 {}</a></li>", path_url(&e.path), esc(&e.name)));
        } else {
            html.push_str(&format!("<li class=\"list\"><a href=\"/l/{}\">{}</a>{}</li>", path_url(&e.path), esc(e.name.trim_end_matches(".md")), progress_html(e.progress, &**t)));
        }
    }
    if !any {
        html.push_str(&format!("<li class=\"msg\">{}</li>", esc(&t("web.empty_folder"))));
    }
    html.push_str("</ul>");
    html
}

/// Un compte a-t-il un droit sur un sous-dossier (pour montrer le chemin qui y mène) ?
fn subtree_visible(st: &AppState, who: &str, path: &str) -> bool {
    let Ok(acc) = st.accounts.read() else { return false };
    let Some(a) = acc.find(who) else { return false };
    let prefix = format!("{path}/");
    let has = |rights: &BTreeMap<String, Right>| rights.keys().any(|f| super::accounts::norm_folder(f).starts_with(&prefix));
    has(&a.rights) || acc.groups.iter().filter(|g| a.groups.iter().any(|n| n.eq_ignore_ascii_case(&g.name))).any(|g| has(&g.rights))
}

async fn folder_root(st: AxState<Arc<AppState>>, headers: HeaderMap) -> Response {
    folder(st, headers, UrlPath(String::new())).await
}

async fn folder(AxState(st): AxState<Arc<AppState>>, headers: HeaderMap, UrlPath(path): UrlPath<String>) -> Response {
    let Some((who, csrf)) = session(&st, &headers) else { return to_login() };
    let path = path.trim_matches('/').to_string();
    if super::store::segments(&path).is_none() || st.store.list_dir(&path).is_none() {
        return forbidden(&st);
    }
    if !path.is_empty() && right(&st, &who, &path).is_none() && !subtree_visible(&st, &who, &path) {
        return forbidden(&st);
    }
    let t = &st.t;
    let mut body = folder_html(&st, &who, &path);
    if allows(&st, &who, &path, Right::Edit) {
        body.push_str(&format!(
            "<div class=\"actions\"><form method=\"post\" action=\"/api/mkdir\" class=\"inline\"><input type=\"hidden\" name=\"csrf\" value=\"{c}\"><input type=\"hidden\" name=\"parent\" value=\"{p}\">\
             <input name=\"name\" required maxlength=\"120\" placeholder=\"{dir_ph}\"><button>{dir}</button></form>\
             <form method=\"post\" action=\"/api/mklist\" class=\"inline\"><input type=\"hidden\" name=\"csrf\" value=\"{c}\"><input type=\"hidden\" name=\"parent\" value=\"{p}\">\
             <input name=\"name\" required maxlength=\"120\" placeholder=\"{list_ph}\"><button class=\"primary\">{list}</button></form></div>",
            c = esc(&csrf),
            p = esc(&path),
            dir_ph = esc(&t("web.folder_name")),
            dir = esc(&t("web.new_folder")),
            list_ph = esc(&t("web.list_name")),
            list = esc(&t("web.new_list")),
        ));
    }
    let title = if path.is_empty() { t("web.folders") } else { path.clone() };
    Html(page(&st, &title, &who, &body, Some(&csrf))).into_response()
}

async fn summary(AxState(st): AxState<Arc<AppState>>, headers: HeaderMap) -> Response {
    let Some((who, csrf)) = session(&st, &headers) else { return to_login() };
    let t = &st.t;
    let lists = st.store.all_lists(&|p| right(&st, &who, p).is_some());
    let mut body = format!("<h1>{}</h1><div class=\"grid\">", esc(&t("web.summary")));
    for e in &lists {
        let when = e.modified.and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| format_date(d.as_secs())).unwrap_or_default();
        body.push_str(&format!(
            "<a class=\"card\" href=\"/l/{}\"><strong>{}</strong><small class=\"muted\">{}</small>{}<small class=\"muted\">{}</small></a>",
            path_url(&e.path),
            esc(e.name.trim_end_matches(".md")),
            esc(e.path.rsplit_once('/').map(|(d, _)| d).unwrap_or("")),
            progress_html(e.progress, &**t),
            esc(&when),
        ));
    }
    if lists.is_empty() {
        body.push_str(&format!("<p class=\"msg\">{}</p>", esc(&t("web.empty_folder"))));
    }
    body.push_str("</div>");
    Html(page(&st, &t("web.summary"), &who, &body, Some(&csrf))).into_response()
}

/// Date UTC lisible `AAAA-MM-JJ HH:MM` (algorithme de H. Hinnant).
fn format_date(secs: u64) -> String {
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", rem / 3600, rem % 3600 / 60)
}

// ─── Liste ────────────────────────────────────────────────────────────────────

fn state_name(s: State) -> &'static str {
    match s {
        State::Todo => "todo",
        State::Progress => "progress",
        State::Done => "done",
        State::Cancel => "cancel",
        State::Ok => "ok",
        State::Nok => "nok",
    }
}

/// État demandé par la page → nouvel état de la case (même type de case seulement).
fn parse_state(current: ItemKind, name: &str) -> Option<ItemKind> {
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

async fn list(AxState(st): AxState<Arc<AppState>>, headers: HeaderMap, UrlPath(path): UrlPath<String>) -> Response {
    let Some((who, csrf)) = session(&st, &headers) else { return to_login() };
    let Some(r) = right(&st, &who, &path) else { return forbidden(&st) };
    let Some((doc, version)) = st.store.read(&path) else { return forbidden(&st) };
    if let Ok(mut recent) = st.recent.lock() {
        let list = recent.entry(who.clone()).or_default();
        list.retain(|p| p != &path);
        list.insert(0, path.clone());
        list.truncate(RECENT_MAX);
    }
    let t = &st.t;
    let can_fill = r >= Right::Fill;
    let (done, total, bad) = super::store::progress_of(&doc);
    let mut body = format!(
        "<div class=\"listhead\" data-path=\"{p}\" data-version=\"{version}\" data-fill=\"{fill}\"><small class=\"muted\">{p}</small>{prog}</div><div class=\"doc\">",
        p = esc(&path),
        fill = can_fill,
        prog = progress_html(Some((done, total, bad)), &**t),
    );
    for (i, line) in doc.lines.iter().enumerate() {
        match &line.kind {
            LineKind::Heading { level, text, .. } => body.push_str(&format!("<h{l}>{}</h{l}>", esc(text), l = (*level).clamp(1, 6))),
            LineKind::Item(it) => {
                let state = it.kind.state(&it.note);
                let kind = match it.kind {
                    ItemKind::Task(_) => "task",
                    ItemKind::Choice(_) => "choice",
                    ItemKind::Field => "field",
                };
                let control = if it.kind == ItemKind::Field {
                    String::new()
                } else {
                    format!("<button class=\"box {kind}\" data-state=\"{s}\" title=\"{title}\"{dis}></button>", s = state_name(state), title = esc(&t(state.key())), dis = if can_fill { "" } else { " disabled" })
                };
                body.push_str(&format!(
                    "<div class=\"item {kind}\" data-line=\"{i}\" data-state=\"{s}\">{control}<span class=\"label\">{label}</span>\
                     <input class=\"note\" value=\"{note}\" maxlength=\"2000\" placeholder=\"{ph}\"{ro}></div>",
                    s = state_name(state),
                    label = esc(&it.label),
                    note = esc(&it.note),
                    ph = esc(&t(if it.kind == ItemKind::Field { "list.field_hint" } else { "list.note_hint" })),
                    ro = if can_fill { "" } else { " readonly" },
                ));
            }
            LineKind::Text => body.push_str(&format!("<p>{}</p>", esc(line.raw.trim()))),
            LineKind::TableRow | LineKind::Code => body.push_str(&format!("<pre>{}</pre>", esc(&line.raw))),
            LineKind::Rule => body.push_str("<hr>"),
            LineKind::Blank => {}
        }
    }
    body.push_str("</div>");
    let title = doc.title().unwrap_or(&path).to_string();
    Html(page(&st, &title, &who, &body, Some(&csrf))).into_response()
}

// ─── API ──────────────────────────────────────────────────────────────────────

/// Le jeton anti-CSRF envoyé (en-tête `X-CSRF` ou champ de formulaire) est-il le bon ?
fn csrf_ok(expected: &str, given: &str) -> bool {
    !given.is_empty() && rusty_server::auth::constant_eq(expected, given)
}

#[derive(Deserialize)]
struct EditRequest {
    path: String,
    line: usize,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    note: Option<String>,
}

async fn api_edit(AxState(st): AxState<Arc<AppState>>, headers: HeaderMap, Json(req): Json<EditRequest>) -> Response {
    let Some((who, csrf)) = session(&st, &headers) else { return StatusCode::UNAUTHORIZED.into_response() };
    let given = headers.get("x-csrf").and_then(|v| v.to_str().ok()).unwrap_or("");
    if !csrf_ok(&csrf, given) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !allows(&st, &who, &req.path, Right::Fill) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some((doc, _)) = st.store.read(&req.path) else { return StatusCode::NOT_FOUND.into_response() };
    let Some(item) = doc.item(req.line) else { return StatusCode::BAD_REQUEST.into_response() };
    let kind = match req.state.as_deref() {
        Some(s) => match parse_state(item.kind, s) {
            Some(k) => Some(k),
            None => return StatusCode::BAD_REQUEST.into_response(),
        },
        None => None,
    };
    match st.store.edit(&req.path, req.line, kind, req.note.clone()) {
        EditOutcome::Saved(version) => {
            let (doc, _) = st.store.read(&req.path).unwrap_or_default();
            let it = doc.item(req.line).cloned().unwrap_or_else(|| item.clone());
            let change = Change { path: req.path, line: req.line, state: state_name(it.kind.state(&it.note)).into(), note: it.note, version, by: who };
            let _ = st.changes.send(change.clone());
            Json(change).into_response()
        }
        EditOutcome::NotAnItem => StatusCode::BAD_REQUEST.into_response(),
        EditOutcome::Failed(e) => {
            log::warn!("Modification refusée : {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

#[derive(Deserialize)]
struct CreateForm {
    csrf: String,
    parent: String,
    name: String,
}

async fn api_mkdir(AxState(st): AxState<Arc<AppState>>, headers: HeaderMap, Form(f): Form<CreateForm>) -> Response {
    create(&st, &headers, f, true)
}

async fn api_mklist(AxState(st): AxState<Arc<AppState>>, headers: HeaderMap, Form(f): Form<CreateForm>) -> Response {
    create(&st, &headers, f, false)
}

fn create(st: &AppState, headers: &HeaderMap, f: CreateForm, dir: bool) -> Response {
    let Some((who, csrf)) = session(st, headers) else { return to_login() };
    if !csrf_ok(&csrf, &f.csrf) || !allows(st, &who, &f.parent, Right::Edit) {
        return forbidden(st);
    }
    let name = f.name.trim();
    let result = if dir {
        st.store.create_dir(&f.parent, name)
    } else {
        // Nouvelle liste : titre = nom saisi (échappé à la lecture, jamais interprété).
        st.store.create_list(&f.parent, name, &format!("# {}\n\n- [ ] \n", name.replace(['\r', '\n'], " ")))
    };
    match result {
        Ok(path) => {
            log::info!("{who} a créé {path}");
            Redirect::to(&if dir { format!("/f/{}", path_url(&path)) } else { format!("/l/{}", path_url(&path)) }).into_response()
        }
        Err(e) => {
            log::info!("Création refusée ({e})");
            forbidden(st)
        }
    }
}

#[derive(Deserialize)]
struct EventsQuery {
    path: String,
}

/// Événements en direct (Server-Sent Events) d'une liste : modifications faites par les autres.
async fn events(AxState(st): AxState<Arc<AppState>>, headers: HeaderMap, Query(q): Query<EventsQuery>) -> Response {
    let Some((who, _)) = session(&st, &headers) else { return StatusCode::UNAUTHORIZED.into_response() };
    if right(&st, &who, &q.path).is_none() {
        return StatusCode::FORBIDDEN.into_response();
    }
    use tokio_stream::StreamExt;
    let path = q.path.clone();
    let stream = tokio_stream::wrappers::BroadcastStream::new(st.changes.subscribe()).filter_map(move |c| match c {
        Ok(c) if c.path == path => Some(Ok::<_, std::convert::Infallible>(SseEvent::default().json_data(&c).unwrap_or_default())),
        _ => None,
    });
    Sse::new(stream).keep_alive(KeepAlive::default()).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_keep_the_kind_of_box() {
        let task = ItemKind::Task(TaskStatus::Todo);
        assert_eq!(parse_state(task, "done"), Some(ItemKind::Task(TaskStatus::Done)));
        assert_eq!(parse_state(task, "ok"), None);
        assert_eq!(parse_state(ItemKind::Choice(ChoiceStatus::Todo), "nok"), Some(ItemKind::Choice(ChoiceStatus::Nok)));
        assert_eq!(parse_state(ItemKind::Field, "done"), None);
        assert_eq!(parse_state(task, "<script>"), None);
    }

    #[test]
    fn dates_and_urls() {
        assert_eq!(format_date(0), "1970-01-01 00:00 UTC");
        assert_eq!(format_date(1_764_633_600), "2025-12-02 00:00 UTC");
        assert_eq!(path_url("Clients/A B/é.md"), "Clients/A%20B/%C3%A9%2Emd");
    }

    #[test]
    fn csrf_must_match() {
        assert!(csrf_ok("abc", "abc"));
        assert!(!csrf_ok("abc", "abd") && !csrf_ok("abc", ""));
    }
}
