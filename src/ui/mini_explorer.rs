//! Mini-explorateur des fenêtres « Enregistrer » et « Importer » (charte 12, section 5) :
//! choisir un **dossier** sur ce poste ou sur le serveur. Les documents déjà présents sont
//! montrés estompés pour se repérer ; « Nouveau dossier ici » là où l'on peut créer.
//!
//! Sur le serveur, seuls les dossiers où le compte a un droit apparaissent (règles de
//! l'accès direct, appliquées par le serveur) ; on n'enregistre que là où l'on peut créer.

use crate::protocol::Browse;
use crate::remote::{Connection, RemoteError};
use rusty_ui::explorer::{self as ex, Cell, Column, TableRow, TreeRow};
use rusty_ui::icons::phosphor as ph;
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

pub struct MiniExplorer {
    /// Source : serveur (sinon ce poste).
    pub server: bool,
    pub browse: Browse,
    pub local_dir: PathBuf,
    task: Option<Receiver<Result<Browse, RemoteError>>>,
    pub error: Option<String>,
    /// Nom du dossier à créer (champ ouvert).
    new_dir: Option<String>,
}

impl MiniExplorer {
    /// Serveur : commence dans « Mes listes » ; local : dans `local_dir`.
    pub fn new(ctx: &egui::Context, conn: Option<Arc<Connection>>, server: bool, local_dir: PathBuf) -> Self {
        let mut m = Self { server: server && conn.is_some(), browse: Browse { path: "~".into(), can_create: true, ..Default::default() }, local_dir, task: None, error: None, new_dir: None };
        if let Some(c) = conn {
            m.navigate(ctx, c, "~".into());
        }
        m
    }

    pub fn busy(&self) -> bool {
        self.task.is_some()
    }

    /// Le dossier choisi accepte un nouvel élément.
    pub fn can_create(&self) -> bool {
        if self.server {
            self.browse.can_create && !self.busy()
        } else {
            self.local_dir.is_dir()
        }
    }

    /// Dossier choisi, dans l'espace personnel du serveur (`~…`) ?
    pub fn in_my_space(&self) -> bool {
        self.server && self.browse.path.starts_with('~')
    }

    /// Nom du dossier choisi (légende « Droit dans … »).
    pub fn folder_name(&self, lang: &crate::lang::Lang) -> String {
        if self.server {
            match self.browse.path.trim_end_matches('/') {
                "~" => lang.t("web.my_lists"),
                "" => lang.t("files.server"),
                p => p.rsplit('/').next().unwrap_or(p).to_string(),
            }
        } else {
            self.local_dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| self.local_dir.display().to_string())
        }
    }

    pub fn navigate(&mut self, ctx: &egui::Context, conn: Arc<Connection>, path: String) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(conn.browse(&path));
            ctx.request_repaint();
        });
        self.task = Some(rx);
        self.error = None;
    }

    fn poll(&mut self, lang: &crate::lang::Lang) {
        if let Some(r) = self.task.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.task = None;
            match r {
                Ok(b) => self.browse = b,
                Err(e) => self.error = Some(crate::ui::remote::error_text(lang, &e)),
            }
        }
    }

    /// Barre de la source (sélecteur si `switch`) et fil d'Ariane, puis arbre et contenu.
    pub fn show(&mut self, ui: &mut egui::Ui, conn: Option<Arc<Connection>>, lang: &crate::lang::Lang, switch: bool, height: f32) {
        self.poll(lang);
        let ctx = ui.ctx().clone();
        egui::Frame::new().fill(tk::BG_WINDOW).stroke(egui::Stroke::new(1.0, tk::BORDER)).corner_radius(ui_kit::theme::radius(tk::RADIUS_LG)).inner_margin(ui_kit::theme::margin_xy(tk::SPACE_3, tk::SPACE_2)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if switch {
                    let mut server = self.server;
                    if ex::source_switch(ui, &mut server, conn.is_some(), &lang.t("files.local"), &lang.t("files.server")) {
                        self.server = server;
                    }
                    rusty_ui::panes::group_separator(ui);
                }
                if let Some(target) = self.crumbs(ui, lang) {
                    self.go(&ctx, conn.clone(), target);
                }
                if self.busy() {
                    ui.spinner();
                }
            });
        });
        ui.add_space(tk::SPACE_2);
        let mut target: Option<Place> = None;
        egui::Frame::new().stroke(egui::Stroke::new(1.0, tk::BORDER)).corner_radius(ui_kit::theme::radius(tk::RADIUS_LG)).show(ui, |ui| {
            ui.set_height(height);
            ui.horizontal_top(|ui| {
                // Emplacements rapides (une colonne : rangées l'une sous l'autre).
                ui.allocate_ui_with_layout(egui::vec2(200.0, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                    egui::Frame::new().fill(tk::BG_WINDOW).inner_margin(ui_kit::theme::margin(tk::SPACE_2)).show(ui, |ui| {
                        ui.set_min_size(egui::vec2(184.0, height - 16.0));
                        egui::ScrollArea::vertical().id_salt("rcl_mini_quick").show(ui, |ui| {
                            for (place, icon, label) in self.quick(lang) {
                                let mut row = TreeRow::leaf(icon, &label);
                                row.active = self.is_at(&place);
                                if ex::tree_row(ui, &row).clicked {
                                    target = Some(place);
                                }
                            }
                        });
                    });
                });
                // Contenu du dossier : sous-dossiers (cliquables) et documents (estompés).
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical().id_salt("rcl_mini_list").max_height(height - 40.0).auto_shrink([false, false]).show(ui, |ui| {
                        let (rows, dirs) = self.rows(lang);
                        if rows.is_empty() {
                            ui.label(Text::Caption.rich(lang.t("save_server.no_folder")).color(tk::TEXT_MUTED));
                        } else {
                            let ev = ex::file_table(ui, "rcl_mini", &lang.t("files.col_name"), &[Column { title: "", width: 0.0 }], &rows, None, |_, _| {});
                            if let Some(i) = ev.clicked.or(ev.opened) {
                                if let Some(Some(p)) = dirs.get(i) {
                                    target = Some(p.clone());
                                }
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        if self.can_create() {
                            match &mut self.new_dir {
                                None => {
                                    if ui_kit::button_icon(ui, ph::FOLDER_PLUS, &lang.t("files.new_folder_here"), ButtonKind::Quiet).clicked() {
                                        self.new_dir = Some(String::new());
                                    }
                                }
                                Some(name) => {
                                    let r = ui.add(egui::TextEdit::singleline(name).desired_width(200.0).char_limit(120).hint_text(lang.t("save_server.folder_name")));
                                    let ok = !name.trim().is_empty();
                                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    if (ui_kit::button(ui, &lang.t("files.create"), ButtonKind::Secondary).clicked() || enter) && ok {
                                        let name = name.trim().to_string();
                                        self.new_dir = None;
                                        self.make_dir(&ctx, conn.clone(), &name, lang);
                                    }
                                }
                            }
                        }
                        if !self.server && ui_kit::button_icon(ui, ph::FOLDER_OPEN, &lang.t("files.browse"), ButtonKind::Quiet).clicked() {
                            if let Some(d) = rfd::FileDialog::new().set_directory(&self.local_dir).pick_folder() {
                                self.local_dir = d;
                            }
                        }
                    });
                });
            });
        });
        if let Some(p) = target {
            self.go(&ctx, conn, p);
        }
    }

    fn quick(&self, lang: &crate::lang::Lang) -> Vec<(Place, &'static str, String)> {
        if self.server {
            return vec![(Place::Server("~".into()), ph::HOUSE, lang.t("web.my_lists")), (Place::Server(String::new()), ph::CLOUD, lang.t("files.server_folders"))];
        }
        let mut v: Vec<(Place, &'static str, String)> = crate::explorer::quick_dirs().into_iter().map(|(k, p)| (Place::Local(p), if k == "files.desktop" { ph::DESKTOP } else { ph::FOLDER }, lang.t(k))).collect();
        if let Some(parent) = self.local_dir.parent() {
            v.insert(0, (Place::Local(parent.to_path_buf()), ph::ARROW_BEND_LEFT_UP, lang.t("remote.parent")));
        }
        v
    }

    fn is_at(&self, p: &Place) -> bool {
        match p {
            Place::Server(path) => self.server && crate::ui::files::same_path(&self.browse.path, path),
            Place::Local(d) => !self.server && self.local_dir == *d,
        }
    }

    /// Rangées : sous-dossiers d'abord (avec leur destination), documents estompés ensuite.
    fn rows(&self, lang: &crate::lang::Lang) -> (Vec<TableRow>, Vec<Option<Place>>) {
        let mut rows = Vec::new();
        let mut dirs = Vec::new();
        let folder = |name: String| TableRow { icon: ph::FOLDER, icon_color: tk::ACCENT_RUST, name, sub: None, cells: vec![Cell::Empty], dimmed: false, hover: None };
        let file = |name: String| TableRow { icon: ph::LIST_CHECKS, icon_color: tk::TEXT_MUTED, name, sub: None, cells: vec![Cell::Empty], dimmed: true, hover: None };
        if self.server {
            for e in self.browse.entries.iter().filter(|e| e.is_dir) {
                rows.push(folder(e.name.clone()));
                dirs.push(Some(Place::Server(e.path.clone())));
            }
            for e in self.browse.entries.iter().filter(|e| !e.is_dir) {
                rows.push(file(e.name.clone()));
                dirs.push(None);
            }
        } else {
            for d in crate::explorer::local_subdirs(&self.local_dir) {
                rows.push(folder(d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
                dirs.push(Some(Place::Local(d)));
            }
            let mut files: Vec<String> = std::fs::read_dir(&self.local_dir)
                .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| crate::explorer::is_markdown(p)).filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).collect())
                .unwrap_or_default();
            files.sort();
            for f in files {
                rows.push(file(f));
                dirs.push(None);
            }
        }
        let _ = lang;
        (rows, dirs)
    }

    /// Fil d'Ariane ; renvoie la destination cliquée.
    fn crumbs(&self, ui: &mut egui::Ui, lang: &crate::lang::Lang) -> Option<Place> {
        let mut segs: Vec<String> = Vec::new();
        let mut places: Vec<Place> = Vec::new();
        if self.server {
            if self.browse.path.starts_with('~') {
                segs.push(lang.t("web.my_lists"));
                places.push(Place::Server("~".into()));
                let mut acc = String::from("~");
                for seg in self.browse.path.trim_start_matches('~').split('/').filter(|s| !s.is_empty()) {
                    acc = format!("{acc}/{seg}");
                    segs.push(seg.to_string());
                    places.push(Place::Server(acc.clone()));
                }
            } else {
                segs.push(lang.t("files.server"));
                places.push(Place::Server(String::new()));
                let hidden = self.browse.base.split('/').filter(|s| !s.is_empty()).count().saturating_sub(1);
                let mut acc = String::new();
                for (i, seg) in self.browse.path.split('/').filter(|s| !s.is_empty()).enumerate() {
                    acc = if acc.is_empty() { seg.to_string() } else { format!("{acc}/{seg}") };
                    if i >= hidden {
                        segs.push(seg.to_string());
                        places.push(Place::Server(acc.clone()));
                    }
                }
            }
        } else {
            let mut acc = PathBuf::new();
            for c in self.local_dir.components() {
                acc.push(c.as_os_str());
                let label = c.as_os_str().to_string_lossy().trim_end_matches(['\\', '/']).to_string();
                if !label.is_empty() {
                    segs.push(label);
                    places.push(Place::Local(acc.clone()));
                }
            }
        }
        let refs: Vec<&str> = segs.iter().map(String::as_str).collect();
        ex::breadcrumb(ui, &refs, !self.server).and_then(|i| places.get(i).cloned())
    }

    fn go(&mut self, ctx: &egui::Context, conn: Option<Arc<Connection>>, p: Place) {
        match p {
            Place::Server(path) => {
                if let Some(c) = conn {
                    self.navigate(ctx, c, path);
                }
            }
            Place::Local(d) => self.local_dir = d,
        }
    }

    fn make_dir(&mut self, ctx: &egui::Context, conn: Option<Arc<Connection>>, name: &str, lang: &crate::lang::Lang) {
        if self.server {
            let Some(c) = conn else { return };
            let (parent, name) = (self.browse.path.clone(), name.to_string());
            let (tx, rx) = channel();
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(c.create_folder(&parent, &name).and_then(|path| c.browse(&path)));
                ctx2.request_repaint();
            });
            self.task = Some(rx);
        } else {
            match safe_dir_name(name) {
                Some(n) => {
                    let d = self.local_dir.join(n);
                    match std::fs::create_dir(&d) {
                        Ok(()) => self.local_dir = d,
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
                None => self.error = Some(lang.t("files.bad_name")),
            }
        }
    }

    /// Dossier local choisi.
    pub fn local(&self) -> &Path {
        &self.local_dir
    }
}

/// Destination d'un clic.
#[derive(Clone, Debug, PartialEq)]
enum Place {
    Server(String),
    Local(PathBuf),
}

/// Nom de dossier sûr : pas de séparateur ni de nom réservé (`.`, `..`).
fn safe_dir_name(name: &str) -> Option<&str> {
    let n = name.trim();
    (!n.is_empty() && n != "." && n != ".." && !n.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])).then_some(n)
}

#[cfg(test)]
mod tests {
    #[test]
    fn folder_names_cannot_escape() {
        assert_eq!(super::safe_dir_name(" Audits "), Some("Audits"));
        for bad in ["", "..", "a/b", "a\\b", "c:", "x?"] {
            assert_eq!(super::safe_dir_name(bad), None, "{bad}");
        }
    }
}
