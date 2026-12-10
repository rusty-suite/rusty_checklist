//! Section « Fichiers » : un explorateur, deux sources (charte 12).
//!
//! ```text
//! barre :  Local ◯━ Serveur │ fil d'Ariane ............ recherche │ puce serveur
//! ├ arbre (accès rapide, dossiers) ┬ tableau du dossier + dépôt ┬ aperçu + actions ┤
//! ```
//!
//! Le modèle (emplacements, éléments, tri) est dans `crate::explorer` ; ce module affiche et
//! traduit les gestes en actions de l'application (`App::open_entry`, modèles…).

use crate::app::App;
use crate::explorer::{self, Entry, LocalCache, LocalPlace, ServerPlace, Sort, Target};
use crate::model::Document;
use crate::nature::Nature;
use crate::protocol::{Browse, ListData, RemoteEntry};
use crate::remote::RemoteError;
use rusty_ui::explorer::{self as ex, Cell, Column, TableRow, TreeRow};
use rusty_ui::icons::phosphor as ph;
use rusty_ui::panes::{self, Side, Width};
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text, Tone};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

/// Aperçu de l'élément choisi.
enum Preview {
    Loading,
    Ready { doc: Document, data: Option<ListData> },
    None,
}

/// État de l'explorateur (gardé pour la session).
pub struct FilesUi {
    /// Source affichée : serveur (sinon ce poste).
    pub server: bool,
    pub server_place: ServerPlace,
    pub local_place: LocalPlace,
    selected: Option<String>,
    pub search: String,
    sort: usize,
    local: LocalCache,
    /// Contenu local affiché : (emplacement, lu à, éléments, erreur).
    listing: Option<(LocalPlace, f64, Vec<Entry>, Option<String>)>,
    /// Arbre du serveur : sous-dossiers déjà lus, dossiers dépliés, lectures en cours.
    tree: BTreeMap<String, Vec<RemoteEntry>>,
    open: BTreeSet<String>,
    tree_jobs: Vec<(String, Receiver<Result<Browse, RemoteError>>)>,
    /// Arbre des favoris locaux : dossiers dépliés.
    local_open: BTreeSet<PathBuf>,
    preview: (String, Preview),
    preview_rx: Option<(String, Receiver<Result<ListData, RemoteError>>)>,
    /// Nom du dossier à créer (fenêtre « Nouveau dossier »).
    new_folder: Option<String>,
}

impl Default for FilesUi {
    fn default() -> Self {
        let start = explorer::quick_dirs().into_iter().find(|(k, _)| *k == "files.documents").map(|(_, p)| LocalPlace::Dir(p)).unwrap_or(LocalPlace::Recent);
        Self {
            server: false,
            server_place: ServerPlace::Mine,
            local_place: start,
            selected: None,
            search: String::new(),
            sort: 0,
            local: LocalCache::default(),
            listing: None,
            tree: BTreeMap::new(),
            open: BTreeSet::new(),
            tree_jobs: Vec::new(),
            local_open: BTreeSet::new(),
            preview: (String::new(), Preview::None),
            preview_rx: None,
            new_folder: None,
        }
    }
}

impl FilesUi {
    /// Affiche les modèles d'exemple (menu + des onglets, « Partir d'un modèle »).
    pub fn show_examples(&mut self, server: bool) {
        self.server = server;
        self.server_place = ServerPlace::Examples;
        self.local_place = LocalPlace::Examples;
    }

    /// Connexion réussie : l'explorateur passe sur le serveur, dans « Mes listes ».
    pub fn connected(&mut self) {
        self.server = true;
        self.server_place = ServerPlace::Mine;
        self.tree.clear();
        self.open.clear();
    }

    /// Relit le dossier local affiché à la prochaine image (après une création, un import…).
    pub fn refresh_local(&mut self) {
        self.listing = None;
    }

    fn select(&mut self, key: Option<String>) {
        if self.selected != key {
            self.selected = key;
            self.preview = (String::new(), Preview::None);
        }
    }
}

// ── Écran ───────────────────────────────────────────────────────────────────

pub fn show(app: &mut App, ctx: &egui::Context) {
    poll(app, ctx);
    if app.files.server && app.remote_ui.conn.is_some() {
        // Listes du serveur relues seules : un accès retiré disparaît sans « Actualiser ».
        crate::ui::remote::keep_fresh(app, ctx);
    }
    let connected = app.remote_ui.conn.is_some();
    if !connected {
        app.files.server = false;
    }
    let entries = entries(app, ctx);
    panes::workspace(ctx, |ui| {
        panes::top_strip(ui, "rcl_explorer_bar", tk::EXPLORER_BAR, tk::BG_WINDOW, |ui| bar(app, ui));
        panes::side_column(ui, "rcl_tree", Side::Left, Width::Fixed(tk::TREE_WIDTH), tk::BG_WINDOW, |ui| tree(app, ui));
        panes::side_column(ui, "rcl_preview", Side::Right, Width::Fixed(tk::PREVIEW_WIDTH), tk::BG_PANEL, |ui| preview(app, ui, &entries));
        panes::center_area(ui, tk::BG_WINDOW, tk::SPACE_4, |ui| {
            egui::ScrollArea::vertical().id_salt("rcl_files_table").auto_shrink([false, false]).show(ui, |ui| table(app, ui, &entries));
        });
    });
    new_folder_dialog(app, ctx);
    crate::ui::remote::entry_dialog(app, ctx);
}

/// Éléments de l'emplacement affiché, triés et filtrés.
fn entries(app: &mut App, ctx: &egui::Context) -> Vec<Entry> {
    let sort = Sort::ALL[app.files.sort.min(2)];
    let now = ctx.input(|i| i.time);
    if app.files.server {
        if let Some(res) = &app.remote_ui.results {
            return explorer::arrange(res.entries.iter().map(explorer::remote).collect(), sort, "");
        }
        let home = &app.remote_ui.home;
        let v: Vec<Entry> = match &app.files.server_place {
            ServerPlace::Recent => home.recent.iter().map(explorer::remote).collect(),
            ServerPlace::Shared => home.shared_with_me.iter().chain(&home.shared_by_me).map(explorer::remote).collect(),
            ServerPlace::Examples => examples(app),
            ServerPlace::Mine => browse_entries(app, "~"),
            ServerPlace::Folder(p) => browse_entries(app, &p.clone()),
        };
        let mut v = explorer::arrange(v, sort, "");
        // Listes terminées rangées après les listes en cours (ordre gardé dans chaque groupe).
        v.sort_by_key(|e| matches!(&e.target, Target::Remote(r) if r.finished));
        return v;
    }
    let place = app.files.local_place.clone();
    let stale = app.files.listing.as_ref().is_none_or(|(p, t, _, _)| *p != place || now - t > 3.0);
    if stale {
        let (v, err) = match &place {
            LocalPlace::Recent => (app.settings.recent.iter().filter(|p| p.is_file()).map(|p| explorer::local_file(p, &mut app.files.local)).collect(), None),
            LocalPlace::Examples => (examples(app), None),
            LocalPlace::Dir(d) => match explorer::local_dir(d, &mut app.files.local) {
                Ok(v) => (v, None),
                Err(e) => (Vec::new(), Some(e.to_string())),
            },
        };
        app.files.listing = Some((place, now, v, err));
    }
    let v = app.files.listing.as_ref().map(|l| l.2.clone()).unwrap_or_default();
    // Récents : dans l'ordre d'ouverture (filtrés, jamais triés).
    if app.files.local_place == LocalPlace::Recent {
        return explorer::filter(v, &app.files.search);
    }
    explorer::arrange(v, sort, &app.files.search)
}

/// Même emplacement du serveur : le serveur écrit son espace personnel `~/` (et peut ajouter
/// une barre finale) ; sans cette comparaison, la page redemanderait le dossier sans fin.
pub fn same_path(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

/// Contenu d'un dossier du serveur (relu par la page si ce n'est pas celui en mémoire).
fn browse_entries(app: &mut App, path: &str) -> Vec<Entry> {
    if !same_path(&app.remote_ui.browse.path, path) && !app.remote_ui.busy() {
        let ctx = app.ctx.clone();
        app.remote_ui.navigate(&ctx, path.to_string());
    }
    if same_path(&app.remote_ui.browse.path, path) {
        app.remote_ui.browse.entries.iter().map(explorer::remote).collect()
    } else {
        Vec::new()
    }
}

/// Modèles d'exemple du programme, dans la langue de l'interface.
fn examples(app: &App) -> Vec<Entry> {
    let code = crate::templates::lang_code(&app.lang.stem);
    app.templates
        .iter()
        .map(|t| Entry {
            name: t.title_in(&code).to_string(),
            sub: Some(t.description_in(&code).to_string()).filter(|s| !s.is_empty()),
            nature: Nature::Template,
            target: Target::Example(t.id.clone()),
            progress: None,
            items: None,
            modified: None,
        })
        .collect()
}

// ── Barre de l'explorateur ──────────────────────────────────────────────────

fn bar(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    let connected = app.remote_ui.conn.is_some();
    let mut server = app.files.server;
    if ex::source_switch(ui, &mut server, connected, &lang.t("files.local"), &lang.t("files.server")) {
        app.files.server = server;
        app.files.select(None);
        app.remote_ui.results = None;
    }
    panes::group_separator(ui);
    let (segments, targets) = crumbs(app);
    let segs: Vec<&str> = segments.iter().map(String::as_str).collect();
    if let Some(i) = ex::breadcrumb(ui, &segs, !app.files.server) {
        if let Some(t) = targets.get(i).cloned().flatten() {
            go(app, t);
        }
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        match app.remote_ui.conn.clone() {
            Some(conn) if app.files.server => {
                let unread = app.bell.unread();
                let chip = ex::server_chip(ui, &crate::remote::host_key(&conn.base), &conn.user, unread, app.bell.ringing(ui.input(|i| i.time)), &lang.t("bell.title"));
                if chip.clicked || chip.bell {
                    app.section = crate::app::Section::Remote;
                }
            }
            Some(_) => {}
            None => {
                if ui_kit::button_icon(ui, ph::CLOUD, &lang.t("files.connect"), ButtonKind::Secondary).clicked() {
                    app.section = crate::app::Section::Remote;
                }
            }
        }
        // Recherche : côté serveur (mots, fautes tolérées) ; en local, filtre du dossier.
        let hint = lang.t(if app.files.server { "files.search_server" } else { "files.search_local" });
        let r = ui.add(egui::TextEdit::singleline(&mut app.files.search).desired_width(240.0).hint_text(hint).char_limit(200));
        if app.files.server && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            app.remote_ui.search = app.files.search.clone();
            let ctx = ui.ctx().clone();
            app.remote_ui.search(&ctx);
        }
        if app.files.server && app.files.search.is_empty() && app.remote_ui.results.is_some() {
            app.remote_ui.results = None;
        }
    });
}

/// Où l'on va en cliquant un segment du fil d'Ariane.
#[derive(Clone)]
enum Go {
    Server(ServerPlace),
    Local(LocalPlace),
}

fn go(app: &mut App, to: Go) {
    app.files.select(None);
    app.remote_ui.results = None;
    match to {
        Go::Server(p) => {
            if let ServerPlace::Folder(path) = &p {
                let ctx = app.ctx.clone();
                app.remote_ui.navigate(&ctx, path.clone());
            }
            app.files.server_place = p;
        }
        Go::Local(p) => app.files.local_place = p,
    }
}

/// Segments du fil d'Ariane et leur destination.
fn crumbs(app: &App) -> (Vec<String>, Vec<Option<Go>>) {
    let lang = &app.lang;
    if app.files.server {
        let root = lang.t("files.server");
        if app.remote_ui.results.is_some() {
            return (vec![root, lang.t("files.results")], vec![Some(Go::Server(ServerPlace::Mine)), None]);
        }
        return match &app.files.server_place {
            ServerPlace::Mine => (vec![root, lang.t("web.my_lists")], vec![None, None]),
            ServerPlace::Recent => (vec![root, lang.t("files.recent")], vec![None, None]),
            ServerPlace::Shared => (vec![root, lang.t("files.shared")], vec![None, None]),
            ServerPlace::Examples => (vec![root, lang.t("files.examples")], vec![None, None]),
            ServerPlace::Folder(path) => {
                // Accès direct : les dossiers au-dessus du premier niveau du compte ne sont pas
                // montrés (même règle que la page web).
                let hidden = app.remote_ui.browse.base.split('/').filter(|s| !s.is_empty()).count().saturating_sub(1);
                let mut segs = vec![root];
                let mut gos = vec![Some(Go::Server(ServerPlace::Folder(String::new())))];
                let mut acc = String::new();
                for (i, seg) in path.split('/').filter(|s| !s.is_empty()).enumerate() {
                    acc = if acc.is_empty() { seg.to_string() } else { format!("{acc}/{seg}") };
                    if i < hidden {
                        continue;
                    }
                    segs.push(seg.to_string());
                    gos.push(Some(Go::Server(ServerPlace::Folder(acc.clone()))));
                }
                (segs, gos)
            }
        };
    }
    match &app.files.local_place {
        LocalPlace::Recent => (vec![lang.t("files.this_computer"), lang.t("files.recent")], vec![None, None]),
        LocalPlace::Examples => (vec![lang.t("files.this_computer"), lang.t("files.examples")], vec![None, None]),
        LocalPlace::Dir(d) => {
            let mut segs = Vec::new();
            let mut gos = Vec::new();
            let mut acc = PathBuf::new();
            for c in d.components() {
                acc.push(c.as_os_str());
                let label = c.as_os_str().to_string_lossy().trim_end_matches(['\\', '/']).to_string();
                if label.is_empty() {
                    continue;
                }
                segs.push(label);
                gos.push(Some(Go::Local(LocalPlace::Dir(acc.clone()))));
            }
            (segs, gos)
        }
    }
}

// ── Arbre ───────────────────────────────────────────────────────────────────

fn tree(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    if app.files.server {
        ex::tree_group(ui, &lang.t("files.quick"));
        let home = app.remote_ui.home.clone();
        let quick = [
            (ServerPlace::Mine, ph::HOUSE, "web.my_lists", Some(home.mine.len())),
            (ServerPlace::Recent, ph::CLOCK_COUNTER_CLOCKWISE, "files.recent", None),
            (ServerPlace::Shared, ph::USERS, "files.shared", Some(home.shared_with_me.len() + home.shared_by_me.len())),
            (ServerPlace::Examples, ph::CLIPBOARD_TEXT, "files.examples", None),
        ];
        for (place, icon, key, count) in quick {
            let label = lang.t(key);
            let mut row = TreeRow::leaf(icon, &label);
            row.active = app.files.server_place == place && app.remote_ui.results.is_none();
            row.count = count.filter(|n| *n > 0);
            if ex::tree_row(ui, &row).clicked {
                go(app, Go::Server(place));
            }
        }
        ex::tree_group(ui, &lang.t("files.server_folders"));
        if !app.files.tree.contains_key("") {
            request_tree(app, "");
        }
        server_tree(app, ui, "", 0);
        ui.add_space(tk::SPACE_3);
        let can_create = matches!(app.files.server_place, ServerPlace::Folder(_) | ServerPlace::Mine) && app.remote_ui.browse.can_create;
        if can_create && ui_kit::button_icon(ui, ph::FOLDER_PLUS, &lang.t("files.new_folder"), ButtonKind::Link).clicked() {
            app.files.new_folder = Some(String::new());
        }
        return;
    }
    ex::tree_group(ui, &lang.t("files.quick"));
    let mut quick: Vec<(LocalPlace, &str, String)> = vec![(LocalPlace::Recent, ph::CLOCK_COUNTER_CLOCKWISE, lang.t("files.recent")), (LocalPlace::Examples, ph::CLIPBOARD_TEXT, lang.t("files.examples"))];
    for (key, path) in explorer::quick_dirs() {
        let icon = if key == "files.desktop" { ph::DESKTOP } else { ph::FOLDER };
        quick.push((LocalPlace::Dir(path), icon, lang.t(key)));
    }
    for (place, icon, label) in quick {
        let mut row = TreeRow::leaf(icon, &label);
        row.active = app.files.local_place == place;
        if ex::tree_row(ui, &row).clicked {
            go(app, Go::Local(place));
        }
    }
    ex::tree_group(ui, &lang.t("files.favorites"));
    let favorites = app.settings.favorites.clone();
    let mut forget = None;
    for (i, f) in favorites.iter().enumerate() {
        if local_tree(app, ui, f, 0, true) {
            forget = Some(i);
        }
    }
    if let Some(i) = forget {
        app.settings.favorites.remove(i);
        app.save_settings();
    }
    if ui_kit::button_icon(ui, ph::PLUS, &lang.t("files.add_favorite"), ButtonKind::Link).clicked() {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            if !app.settings.favorites.contains(&dir) {
                app.settings.favorites.push(dir.clone());
                app.save_settings();
            }
            go(app, Go::Local(LocalPlace::Dir(dir)));
        }
    }
    ui.add_space(tk::SPACE_4);
    ui_kit::banner(ui, Tone::Info, &lang.t("files.no_server_title"), Some(&lang.t("files.no_server_text")));
}

/// Branche de l'arbre du serveur sous `parent` (sous-dossiers déjà lus).
fn server_tree(app: &mut App, ui: &mut egui::Ui, parent: &str, depth: usize) {
    let Some(children) = app.files.tree.get(parent).cloned() else {
        if depth == 0 {
            ui.spinner();
        }
        return;
    };
    for d in children.iter().filter(|e| e.is_dir) {
        let open = app.files.open.contains(&d.path);
        let mut row = TreeRow::folder(depth, &d.name, open);
        row.active = app.files.server_place == ServerPlace::Folder(d.path.clone()) && app.remote_ui.results.is_none();
        if row.active {
            row.icon = ph::FOLDER_OPEN;
        }
        let r = ex::tree_row(ui, &row);
        if r.toggled {
            if open {
                app.files.open.remove(&d.path);
            } else {
                app.files.open.insert(d.path.clone());
                if !app.files.tree.contains_key(&d.path) {
                    request_tree(app, &d.path);
                }
            }
        }
        if r.clicked {
            go(app, Go::Server(ServerPlace::Folder(d.path.clone())));
        }
        if app.files.open.contains(&d.path) {
            server_tree(app, ui, &d.path.clone(), depth + 1);
        }
    }
    // Modèles et listes du dossier, sous ses sous-dossiers : un clic les montre dans leur
    // dossier, choisis (aperçu : Ouvrir, Utiliser ce modèle, ses listes…).
    for f in children.iter().filter(|e| !e.is_dir) {
        let entry = explorer::remote(f);
        let key = entry.key();
        let row = TreeRow { depth, icon: entry.nature.icon(), icon_color: entry.nature.color(), label: &f.name, count: None, expanded: None, active: app.files.selected.as_deref() == Some(key.as_str()), locked: false };
        if ex::tree_row(ui, &row).clicked {
            if parent != "~" && !parent.is_empty() {
                go(app, Go::Server(ServerPlace::Folder(parent.to_string())));
            }
            app.files.select(Some(key));
        }
    }
}

/// Branche de l'arbre local ; renvoie `true` si l'utilisateur retire ce favori.
fn local_tree(app: &mut App, ui: &mut egui::Ui, dir: &std::path::Path, depth: usize, favorite: bool) -> bool {
    let open = app.files.local_open.contains(dir);
    let name = if depth == 0 { dir.display().to_string() } else { dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() };
    let mut row = TreeRow::folder(depth, &name, open);
    row.active = app.files.local_place == LocalPlace::Dir(dir.to_path_buf());
    let r = ex::tree_row(ui, &row);
    let mut forget = false;
    if favorite {
        r.response.context_menu(|ui| {
            if ui.button(app.lang.t("files.remove_favorite")).clicked() {
                forget = true;
                ui.close_menu();
            }
        });
    }
    if r.toggled {
        if open {
            app.files.local_open.remove(dir);
        } else {
            app.files.local_open.insert(dir.to_path_buf());
        }
    }
    if r.clicked {
        go(app, Go::Local(LocalPlace::Dir(dir.to_path_buf())));
    }
    if open {
        for sub in explorer::local_subdirs(dir) {
            local_tree(app, ui, &sub, depth + 1, false);
        }
    }
    forget
}

/// Lit les sous-dossiers d'un dossier du serveur pour l'arbre (en arrière-plan).
fn request_tree(app: &mut App, path: &str) {
    let Some(conn) = app.remote_ui.conn.clone() else { return };
    if app.files.tree_jobs.iter().any(|(p, _)| p == path) {
        return;
    }
    let (tx, rx) = channel();
    let (p, ctx) = (path.to_string(), app.ctx.clone());
    std::thread::spawn(move || {
        let _ = tx.send(conn.browse(&p));
        ctx.request_repaint();
    });
    app.files.tree_jobs.push((path.to_string(), rx));
}

// ── Tableau ─────────────────────────────────────────────────────────────────

fn table(app: &mut App, ui: &mut egui::Ui, entries: &[Entry]) {
    let lang = app.lang.clone();
    // Ligne de titre : nom de l'emplacement, nombre d'éléments (et droit), tri.
    let (segs, _) = crumbs(app);
    ui.horizontal(|ui| {
        ui.label(Text::Heading.rich(segs.last().cloned().unwrap_or_default()).color(tk::TEXT_PRIMARY));
        let mut info = if entries.len() == 1 { lang.t("files.count_one") } else { lang.tf("files.count", &[("n", &entries.len().to_string())]) };
        if app.files.server && matches!(app.files.server_place, ServerPlace::Folder(_)) && app.remote_ui.browse.can_create {
            info = format!("{info} · {}", lang.t("files.right_create"));
        }
        ui.label(Text::Caption.rich(info).color(tk::TEXT_SECONDARY));
        if (app.files.server && app.remote_ui.busy()) || app.files.listing.as_ref().is_some_and(|l| l.3.is_some()) {
            ui.spinner();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let labels: Vec<String> = Sort::ALL.iter().map(|s| lang.t(s.key())).collect();
            ui_kit::select(ui, "rcl_files_sort", &mut app.files.sort, &labels);
            ui.label(Text::Label.rich(lang.t("files.sort")).color(tk::TEXT_SECONDARY));
        });
    });
    if let Some((_, _, _, Some(err))) = &app.files.listing {
        if !app.files.server {
            ui_kit::banner(ui, Tone::Error, &lang.t("files.read_failed"), Some(err));
        }
    }
    ui.add_space(tk::SPACE_2);
    let columns = [Column { title: &lang.t("files.col_nature"), width: 96.0 }, Column { title: &lang.t("files.col_progress"), width: 110.0 }, Column { title: &lang.t("files.col_modified"), width: 76.0 }];
    let rows: Vec<TableRow> = entries.iter().map(|e| row(e, &lang)).collect();
    let selected = app.files.selected.as_ref().and_then(|k| entries.iter().position(|e| &e.key() == k));
    let mut action: Option<(usize, MenuAction)> = None;
    if entries.is_empty() {
        ui.label(Text::Body.rich(lang.t("files.empty")).color(tk::TEXT_MUTED));
    } else {
        let ev = ex::file_table(ui, "rcl_files", &lang.t("files.col_name"), &columns, &rows, selected, |ui, i| {
            if let Some(a) = menu(ui, &lang, &entries[i], app.files.local_place == LocalPlace::Recent && !app.files.server) {
                action = Some((i, a));
            }
        });
        if let Some(i) = ev.clicked {
            app.files.select(Some(entries[i].key()));
        }
        if let Some(i) = ev.opened {
            app.files.select(Some(entries[i].key()));
            app.open_entry(&entries[i]);
        }
    }
    ui.add_space(tk::SPACE_3);
    // Dépôt : serveur, import dans le dossier affiché ; local, ouvrir.
    let target_name = segs.last().cloned().unwrap_or_default();
    let can_import = app.files.server && matches!(app.files.server_place, ServerPlace::Folder(_) | ServerPlace::Mine);
    let text = if can_import { lang.tf("files.drop_server", &[("folder", &target_name)]) } else { lang.t("files.drop_local") };
    let dropped = ex::drop_strip(ui, &text, 64.0);
    if !dropped.is_empty() {
        if can_import {
            let ctx = ui.ctx().clone();
            app.remote_ui.upload(&ctx, dropped);
        } else {
            for f in dropped {
                app.open(&f);
            }
        }
    }
    if let Some((i, a)) = action {
        run_menu(app, &entries[i], a);
    }
}

/// Rangée du tableau pour un élément.
fn row(e: &Entry, lang: &crate::lang::Lang) -> TableRow {
    let nature = match e.nature.badge() {
        Some((key, kind)) => Cell::Badge(lang.t(key), kind),
        None => Cell::Text(lang.t("files.folder")),
    };
    let progress = match (e.progress, e.items) {
        (Some((done, total)), _) => Cell::Progress(done, total),
        (None, Some(n)) if n > 0 => Cell::Text(lang.tf("files.items", &[("n", &n.to_string())])),
        _ if e.is_dir() => Cell::Empty,
        _ => Cell::Text("—".into()),
    };
    let (mut sub, mut dimmed) = (e.sub.clone(), false);
    if let Target::Remote(r) = &e.target {
        if r.lists > 0 {
            sub = Some(lang.tf("lists.count", &[("n", &r.lists.to_string())]));
        }
        if r.finished {
            sub = Some(lang.t("lists.finished_badge"));
            dimmed = true;
        }
    }
    TableRow {
        icon: e.nature.icon(),
        icon_color: e.nature.color(),
        name: e.name.clone(),
        sub,
        cells: vec![nature, progress, Cell::Mono(explorer::date_label(e.modified))],
        dimmed,
        hover: None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuAction {
    Open,
    Remote(crate::ui::remote::EntryAction),
    ShowInFolder,
    /// Modèle : nouvelle liste (nom proposé).
    UseTemplate,
    /// Modèle du serveur : mes listes en cours créées depuis lui.
    TemplateLists,
    /// Ma liste du serveur : terminée (vrai) ou rouverte.
    Finish(bool),
    /// Nouvelle liste copiée de celle-ci (nom proposé, à changer tout de suite).
    Copy,
    ForgetRecent,
    AddFavorite,
}

/// Menu du clic droit : seulement les actions permises.
fn menu(ui: &mut egui::Ui, lang: &crate::lang::Lang, e: &Entry, recent: bool) -> Option<MenuAction> {
    use crate::ui::remote::EntryAction as A;
    let mut out = None;
    let mut item = |ui: &mut egui::Ui, key: &str, a: MenuAction| {
        if ui.button(lang.t(key)).clicked() {
            out = Some(a);
            ui.close_menu();
        }
    };
    item(ui, "web.menu_open", MenuAction::Open);
    if crate::ui::duplicate::can_copy(e) {
        item(ui, "dup.menu_copy", MenuAction::Copy);
    }
    match &e.target {
        Target::Remote(r) => {
            // Modèle : ses listes en cours ; ma liste : terminée / rouverte.
            if !r.is_dir && r.state == "start" {
                item(ui, "files.use_template", MenuAction::UseTemplate);
                item(ui, "lists.menu", MenuAction::TemplateLists);
            }
            // Seulement ses listes : un modèle n'est jamais « terminé ».
            if !r.is_dir && r.mine && r.state != "start" && !e.nature.is_template() {
                if r.finished {
                    item(ui, "lists.reopen", MenuAction::Finish(false));
                } else {
                    item(ui, "lists.finish", MenuAction::Finish(true));
                }
            }
            if r.can_rename {
                item(ui, "web.rename", MenuAction::Remote(A::Rename));
            }
            if r.can_leave {
                item(ui, "web.leave", MenuAction::Remote(A::Leave));
            }
            if r.can_remove {
                item(ui, "web.remove", MenuAction::Remote(A::Remove));
            }
        }
        Target::LocalFile(_) => {
            item(ui, "files.show_in_folder", MenuAction::ShowInFolder);
            if recent {
                item(ui, "home.forget", MenuAction::ForgetRecent);
            }
        }
        Target::LocalDir(_) => item(ui, "files.add_favorite", MenuAction::AddFavorite),
        Target::Example(_) => {}
    }
    out
}

fn run_menu(app: &mut App, e: &Entry, a: MenuAction) {
    match (a, &e.target) {
        (MenuAction::Open, _) => app.open_entry(e),
        (MenuAction::UseTemplate, _) => app.use_entry(e),
        (MenuAction::TemplateLists, Target::Remote(r)) => crate::ui::template_lists::open(app, r),
        (MenuAction::Finish(on), Target::Remote(r)) => crate::ui::template_lists::set_finished(app, &r.path, on),
        (MenuAction::Copy, _) => crate::ui::duplicate::start_entry(app, e),
        (MenuAction::Remote(act), Target::Remote(r)) => app.remote_ui.ask(act, r),
        (MenuAction::ShowInFolder, Target::LocalFile(p)) => {
            if let Some(dir) = p.parent() {
                ui_kit::open_path(&dir.display().to_string());
            }
        }
        (MenuAction::ForgetRecent, Target::LocalFile(p)) => {
            app.settings.recent.retain(|r| r != p);
            app.save_settings();
            app.files.refresh_local();
        }
        (MenuAction::AddFavorite, Target::LocalDir(p)) => {
            if !app.settings.favorites.contains(p) {
                app.settings.favorites.push(p.clone());
                app.save_settings();
            }
        }
        _ => {}
    }
}

// ── Aperçu ──────────────────────────────────────────────────────────────────

fn preview(app: &mut App, ui: &mut egui::Ui, entries: &[Entry]) {
    let lang = app.lang.clone();
    ui_kit::page_editor::panel_title(ui, &lang.t("files.preview"));
    let Some(e) = app.files.selected.as_ref().and_then(|k| entries.iter().find(|e| &e.key() == k)).cloned() else {
        ui.label(Text::Caption.rich(lang.t("files.preview_none")).color(tk::TEXT_MUTED));
        return;
    };
    load_preview(app, &e);
    if !e.is_dir() {
        ex::inset(ui, |ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 212.0), egui::Sense::hover());
            match &app.files.preview.1 {
                Preview::Ready { doc, .. } => {
                    let r = egui::Rect::from_center_size(rect.center(), egui::vec2(150.0, 212.0));
                    super::page::thumbnail(ui, doc, &app.settings.page, 0, r, &lang);
                }
                Preview::Loading => {
                    ui.put(egui::Rect::from_center_size(rect.center(), egui::vec2(24.0, 24.0)), egui::Spinner::new());
                }
                Preview::None => {}
            }
        });
    }
    ui.add_space(tk::SPACE_2);
    ui.add(egui::Label::new(Text::Heading.rich(&e.name).color(tk::TEXT_PRIMARY)).wrap());
    if let Some((key, kind)) = e.nature.badge() {
        ui_kit::badge(ui, &lang.t(key), kind);
    }
    ui.add_space(tk::SPACE_1);
    // Détails.
    if let Preview::Ready { doc, .. } = &app.files.preview.1 {
        let items = doc.item_indices().count();
        let sections = crate::editor::outline(doc).iter().filter(|o| !o.title.is_empty()).count();
        ex::detail_row(ui, &lang.t("files.content"), &lang.tf("files.content_value", &[("items", &items.to_string()), ("sections", &sections.to_string())]), false);
    }
    if let Some((done, total)) = e.progress {
        let pct = if total == 0 { 0 } else { done * 100 / total };
        ex::detail_row(ui, &lang.t("files.progress"), &format!("{pct} % · {done}/{total}"), false);
    }
    let place = match &e.target {
        Target::LocalFile(p) | Target::LocalDir(p) => p.parent().map(|d| d.display().to_string()).unwrap_or_default(),
        // Mes listes : leur espace, jamais le nom de fichier (identifiant caché).
        Target::Remote(r) if r.path.starts_with('~') => lang.t("web.my_lists"),
        Target::Remote(r) => r.path.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_else(|| r.path.clone()),
        Target::Example(_) => lang.t("files.examples"),
    };
    ex::detail_row(ui, &lang.t("files.location"), &place, true);
    ui.add_space(tk::SPACE_3);
    actions(app, ui, &e);
}

/// Actions de l'aperçu, selon la nature : une seule action orange.
fn actions(app: &mut App, ui: &mut egui::Ui, e: &Entry) {
    let lang = app.lang.clone();
    // Boutons pleine largeur du panneau.
    let full = |ui: &mut egui::Ui, icon: &str, label: &str, kind: ButtonKind, enabled: bool| -> bool {
        let w = ui.available_width();
        ui_kit::button_wide(ui, icon, label, kind, w, enabled).clicked()
    };
    if e.is_dir() {
        if full(ui, ph::FOLDER_OPEN, &lang.t("files.open_folder"), ButtonKind::Primary, true) {
            app.open_entry(e);
        }
        return;
    }
    if e.nature.is_template() {
        if full(ui, ph::COPY, &lang.t("files.use_template"), ButtonKind::Primary, true) {
            app.use_entry(e);
        }
        let reason = edit_refusal(app, e);
        let w = ui.available_width();
        let r = ui_kit::button_wide(ui, ph::PENCIL_SIMPLE, &lang.t("files.edit_template"), ButtonKind::Secondary, w, reason.is_none());
        if r.clicked() {
            app.edit_entry(e);
        }
        if let Some(reason) = reason {
            r.on_hover_text(reason);
        }
        ui.add_space(tk::SPACE_2);
        ui_kit::page_editor::keys_hint(ui, &lang.t("files.template_help"));
        return;
    }
    if full(ui, ph::LIST_CHECKS, &lang.t("home.open"), ButtonKind::Primary, true) {
        app.open_entry(e);
    }
    if let Target::LocalFile(p) = &e.target {
        let connected = app.remote_ui.conn.is_some();
        if full(ui, ph::CLOUD_ARROW_UP, &lang.t("files.send_server"), ButtonKind::Secondary, connected) {
            app.send_to_server(p.clone());
        }
        if !connected {
            ui_kit::page_editor::keys_hint(ui, &lang.t("files.send_server_help"));
        }
    }
}

/// Raison pour laquelle « Éditer le modèle » n'est pas possible (aucune : possible).
pub fn edit_refusal(app: &App, e: &Entry) -> Option<String> {
    match &e.target {
        Target::Example(_) => Some(app.lang.t("files.edit_example_refused")),
        Target::Remote(_) => match &app.files.preview.1 {
            Preview::Ready { data: Some(d), .. } if d.edit_template => None,
            Preview::Ready { .. } => Some(app.lang.t("files.edit_right_missing")),
            _ => Some(app.lang.t("files.loading")),
        },
        _ => None,
    }
}

/// Lit le document de l'élément choisi pour l'aperçu (une fois par élément).
fn load_preview(app: &mut App, e: &Entry) {
    let key = e.key();
    if app.files.preview.0 == key {
        return;
    }
    app.files.preview = (key.clone(), Preview::Loading);
    match &e.target {
        Target::LocalFile(p) => {
            let doc = std::fs::read(p).ok().map(|b| crate::markdown::parse(&String::from_utf8_lossy(&b)));
            app.files.preview.1 = doc.map(|doc| Preview::Ready { doc, data: None }).unwrap_or(Preview::None);
        }
        Target::Example(id) => {
            let code = crate::templates::lang_code(&app.lang.stem);
            let l = app.templates.iter().find(|t| &t.id == id).map(|t| t.best_language(&code)).unwrap_or(code);
            let doc = crate::templates::content(&app.work_dir, id, &l).map(|t| crate::markdown::parse(&t));
            app.files.preview.1 = doc.map(|doc| Preview::Ready { doc, data: None }).unwrap_or(Preview::None);
        }
        Target::Remote(r) if !r.is_dir => {
            let Some(conn) = app.remote_ui.conn.clone() else { return };
            let (tx, rx) = channel();
            let (path, ctx) = (r.path.clone(), app.ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(conn.list(&path));
                ctx.request_repaint();
            });
            app.files.preview_rx = Some((key, rx));
        }
        _ => app.files.preview.1 = Preview::None,
    }
}

// ── Réponses en arrière-plan ────────────────────────────────────────────────

fn poll(app: &mut App, _ctx: &egui::Context) {
    let mut done = Vec::new();
    for (k, (path, rx)) in app.files.tree_jobs.iter().enumerate() {
        if let Ok(r) = rx.try_recv() {
            done.push((k, path.clone(), r));
        }
    }
    for (k, path, r) in done.into_iter().rev() {
        app.files.tree_jobs.remove(k);
        match r {
            Ok(b) => {
                app.files.tree.insert(path, b.entries.into_iter().filter(|e| e.is_dir).collect());
            }
            Err(_) => {
                app.files.tree.insert(path, Vec::new());
            }
        }
    }
    if let Some((key, rx)) = &app.files.preview_rx {
        if let Ok(r) = rx.try_recv() {
            let key = key.clone();
            app.files.preview_rx = None;
            if app.files.preview.0 == key {
                app.files.preview.1 = match r {
                    Ok(data) => Preview::Ready { doc: crate::markdown::parse(&data.text), data: Some(data) },
                    Err(_) => Preview::None,
                };
            }
        }
    }
}

/// « Nouveau dossier » dans le dossier du serveur affiché.
fn new_folder_dialog(app: &mut App, ctx: &egui::Context) {
    let Some(mut name) = app.files.new_folder.clone() else { return };
    let lang = app.lang.clone();
    let mut open = true;
    let mut enter = false;
    let mut create = false;
    ui_kit::dialog(
        ctx,
        "rcl_new_folder",
        ph::FOLDER_PLUS,
        &lang.t("files.new_folder"),
        &mut open,
        |ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(320.0).char_limit(120).hint_text(lang.t("save_server.folder_name")));
            r.request_focus();
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                enter = true;
            }
        },
        |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui_kit::button_icon(ui, ph::FOLDER_PLUS, &lang.t("files.create"), ButtonKind::Primary).clicked() {
                    create = true;
                }
            });
        },
    );
    app.files.new_folder = if open { Some(name.clone()) } else { None };
    if (create || enter) && !name.trim().is_empty() {
        app.files.new_folder = None;
        let parent = app.remote_ui.browse.path.clone();
        app.remote_ui.create_folder(ctx, parent, name.trim().to_string());
        app.files.tree.clear();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn my_space_is_the_same_place_with_or_without_slash() {
        // Le serveur répond « ~/ » à une demande de « ~ » : même emplacement (sinon chargement sans fin).
        assert!(super::same_path("~/", "~"));
        assert!(super::same_path("Technique/Audits", "Technique/Audits/"));
        assert!(!super::same_path("~", "Technique"));
    }
}
