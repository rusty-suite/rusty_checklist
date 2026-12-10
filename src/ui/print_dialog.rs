//! Fenêtre « Imprimer » : aperçu des pages (tel qu'imprimé), choix de l'imprimante — du
//! poste, ou partagée par le serveur connecté —, papier et orientation, nombre de copies.
//!
//! Le PDF est celui de l'export ; il est envoyé **directement** à l'imprimante avec son
//! papier et son orientation (`rusty_core::print`), au lieu d'être ouvert dans le lecteur
//! du système, qui imposait ses propres réglages. « Ouvrir le PDF » reste proposé.

use super::page;
use crate::app::App;
use crate::layout::Paper;
use crate::protocol::ServerPrinter;
use crate::remote::{Connection, RemoteError};
use rusty_core::print::{Printer, PrintJob, MAX_COPIES};
use rusty_ui::icons::phosphor as ph;
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text, Tone};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

/// Largeur de l'aperçu de la page dans la fenêtre.
const PREVIEW_W: f32 = 300.0;
const PREVIEW_H: f32 = 380.0;

/// Où envoyer le document.
#[derive(Clone, Debug, PartialEq)]
enum Dest {
    Local(String),
    Server(String),
    /// Ancien comportement : le PDF ouvert dans le lecteur du système.
    Pdf,
}

/// Fenêtre ouverte.
pub struct Window {
    page: usize,
    dest: Option<Dest>,
    copies: u32,
}

/// État de ce module dans l'application.
#[derive(Default)]
pub struct State {
    pub window: Option<Window>,
    /// Imprimantes du poste (lues en arrière-plan : `lpstat` peut être lent).
    local: Option<Vec<Printer>>,
    local_rx: Option<Receiver<Vec<Printer>>>,
    /// Imprimantes du serveur connecté : (connexion, liste).
    server: Option<Result<Vec<ServerPrinter>, RemoteError>>,
    server_rx: Option<Receiver<Result<Vec<ServerPrinter>, RemoteError>>>,
    server_conn: Option<Arc<Connection>>,
    /// Impression en cours : résultat (texte d'erreur déjà traduit).
    job_rx: Option<Receiver<Result<(), String>>>,
}

/// Connexion à utiliser pour les imprimantes du serveur : celle de la liste ouverte (liste du
/// serveur), sinon celle de la vue Serveur.
fn connection(app: &App) -> Option<Arc<Connection>> {
    app.current().and_then(|d| d.remote.as_ref().map(|r| r.conn.clone())).or_else(|| app.remote_ui.conn.clone())
}

/// Ouvre la fenêtre et lit les imprimantes (poste et serveur) en arrière-plan.
pub fn open(app: &mut App) {
    if app.current().is_none() {
        return;
    }
    let ctx = app.ctx.clone();
    if app.print.local.is_none() && app.print.local_rx.is_none() {
        let (tx, rx) = channel();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(rusty_core::print::printers());
            c.request_repaint();
        });
        app.print.local_rx = Some(rx);
    }
    // Imprimantes du serveur : relues à chaque ouverture (l'administrateur peut en changer).
    app.print.server = None;
    app.print.server_conn = connection(app);
    if let Some(conn) = app.print.server_conn.clone() {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(conn.printers());
            ctx.request_repaint();
        });
        app.print.server_rx = Some(rx);
    }
    app.print.window = Some(Window { page: 0, dest: None, copies: 1 });
}

/// Destinations proposées : imprimantes du poste (par défaut en premier), du serveur, PDF.
fn destinations(state: &State) -> Vec<Dest> {
    let mut v: Vec<Dest> = state.local.iter().flatten().map(|p| Dest::Local(p.name.clone())).collect();
    if let Some(Ok(list)) = &state.server {
        v.extend(list.iter().map(|p| Dest::Server(p.name.clone())));
    }
    v.push(Dest::Pdf);
    v
}

fn dest_label(lang: &crate::lang::Lang, state: &State, d: &Dest) -> String {
    match d {
        Dest::Local(n) if state.local.iter().flatten().any(|p| &p.name == n && p.default) => lang.tf("print.default_printer", &[("name", n)]),
        Dest::Local(n) => n.clone(),
        Dest::Server(n) => lang.tf("print.server_printer", &[("name", n)]),
        Dest::Pdf => lang.t("print.open_pdf"),
    }
}

/// Fenêtre et résultats (à chaque image).
pub fn show(app: &mut App, ctx: &egui::Context) {
    let lang = app.lang.clone();
    // Réponses des fils d'arrière-plan.
    if let Some(v) = app.print.local_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
        app.print.local = Some(v);
        app.print.local_rx = None;
    }
    if let Some(v) = app.print.server_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
        app.print.server = Some(v);
        app.print.server_rx = None;
    }
    if let Some(r) = app.print.job_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
        app.print.job_rx = None;
        match r {
            Ok(()) => {
                app.toasts.push(Tone::Success, lang.t("print.sent"), String::new());
            }
            Err(e) => {
                app.toasts.push(Tone::Error, lang.t("print.failed"), e);
            }
        }
    }
    if app.print.window.is_none() {
        return;
    }
    let Some(doc) = app.current().map(|d| d.doc.clone()) else {
        app.print.window = None;
        return;
    };
    let dests = destinations(&app.print);
    // Choix par défaut : l'imprimante par défaut du poste, sinon la première trouvée.
    {
        let w = app.print.window.as_mut().unwrap();
        if w.dest.as_ref().is_none_or(|d| !dests.contains(d)) && app.print.local.is_some() {
            w.dest = dests.first().cloned();
        }
    }
    let busy = app.print.job_rx.is_some();
    let loading = app.print.local.is_none();
    let mut open = true;
    let mut go = false;
    let mut settings_changed = false;
    let setup_before = app.settings.page;
    let (state, settings, window) = (&app.print, &mut app.settings, app.print.window.as_ref().map(|w| (w.page, w.dest.clone(), w.copies)));
    let Some((mut page_i, mut dest, mut copies)) = window else { return };
    ui_kit::dialog(
        ctx,
        "rcl_print",
        ph::PRINTER,
        &lang.t("print.title"),
        &mut open,
        |ui| {
            ui.horizontal_top(|ui| {
                // ── Aperçu (lignes imprimées seulement, comme le PDF) ──
                ui.vertical(|ui| {
                    // Feuille entière dans PREVIEW_W × PREVIEW_H, proportions gardées.
                    let (pw, ph_) = settings.page.page_pt();
                    let s = (PREVIEW_W / pw).min(PREVIEW_H / ph_);
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(PREVIEW_W, PREVIEW_H), egui::Sense::hover());
                    let sheet = egui::Rect::from_center_size(rect.center(), egui::vec2(pw * s, ph_ * s));
                    let total = page::thumbnail(ui, &doc, &settings.page, page_i, sheet, &lang).max(1);
                    page_i = page_i.min(total - 1);
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(page_i > 0, |ui| {
                            if ui_kit::icon_button(ui, ph::CARET_LEFT, &lang.t("print.previous")).clicked() {
                                page_i -= 1;
                            }
                        });
                        ui.label(Text::Mono.rich(lang.tf("view.page_of", &[("page", &(page_i + 1).to_string()), ("total", &total.to_string())])).color(tk::TEXT_SECONDARY));
                        ui.add_enabled_ui(page_i + 1 < total, |ui| {
                            if ui_kit::icon_button(ui, ph::CARET_RIGHT, &lang.t("print.next")).clicked() {
                                page_i += 1;
                            }
                        });
                    });
                });
                ui.add_space(tk::SPACE_3);
                // ── Réglages ──
                ui.vertical(|ui| {
                    ui.set_width(340.0);
                    // Imprimante : libellé au-dessus (les noms d'imprimante sont souvent longs).
                    ui.label(Text::Label.rich(lang.t("print.printer")).color(tk::TEXT_SECONDARY));
                    if loading {
                        ui.spinner();
                    } else {
                        let labels: Vec<String> = dests.iter().map(|d| dest_label(&lang, state, d)).collect();
                        let mut i = dest.as_ref().and_then(|d| dests.iter().position(|x| x == d)).unwrap_or(0);
                        if ui_kit::select(ui, "rcl_print_dest", &mut i, &labels) {
                            dest = dests.get(i).cloned();
                        }
                    }
                    ui.add_space(tk::SPACE_1);
                    // Serveur connecté mais sans imprimante partagée (ou trop ancien) : dit pourquoi.
                    match &state.server {
                        Some(Err(e)) => {
                            ui.label(Text::Caption.rich(crate::ui::remote::error_text(&lang, e)).color(tk::TEXT_MUTED));
                        }
                        Some(Ok(v)) if v.is_empty() => {
                            ui.label(Text::Caption.rich(lang.t("print.server_none")).color(tk::TEXT_MUTED));
                        }
                        _ => {}
                    }
                    if state.local.as_ref().is_some_and(|v| v.is_empty()) {
                        ui.label(Text::Caption.rich(lang.t("print.no_local")).color(tk::TEXT_MUTED));
                    }
                    ui_kit::row_separator(ui);
                    ui_kit::setting_row(ui, &lang.t("print.paper"), None, |ui| {
                        let choices: Vec<(Paper, bool)> = Paper::ALL.iter().flat_map(|p| [(*p, false), (*p, true)]).collect();
                        let labels: Vec<String> = choices.iter().map(|(p, land)| lang.tf(if *land { "tools.paper_landscape" } else { "tools.paper_portrait" }, &[("paper", p.label())])).collect();
                        let mut pi = choices.iter().position(|(p, l)| *p == settings.page.paper && *l == settings.page.landscape).unwrap_or(0);
                        if ui_kit::select(ui, "rcl_print_paper", &mut pi, &labels) {
                            settings.page.paper = choices[pi].0;
                            settings.page.landscape = choices[pi].1;
                        }
                    });
                    ui_kit::row_separator(ui);
                    ui.add_enabled_ui(dest != Some(Dest::Pdf), |ui| {
                        ui_kit::setting_row(ui, &lang.t("print.copies"), None, |ui| {
                            ui.add(egui::DragValue::new(&mut copies).range(1..=MAX_COPIES));
                        });
                    });
                    ui_kit::row_separator(ui);
                    ui_kit::setting_row(ui, &lang.t("view.hide_passwords"), None, |ui| {
                        let label = lang.t(if settings.page.hide_passwords { "panel.yes" } else { "panel.no" });
                        ui_kit::slider2(ui, &mut settings.page.hide_passwords, &label);
                    });
                });
            });
        },
        |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(!busy && !loading, |ui| {
                    if ui_kit::button_icon(ui, ph::PRINTER, &lang.t("print.print"), ButtonKind::Primary).clicked() {
                        go = true;
                    }
                });
                if busy {
                    ui.spinner();
                    ui.label(Text::Caption.rich(lang.t("print.sending")).color(tk::TEXT_SECONDARY));
                }
            });
        },
    );
    if app.settings.page != setup_before {
        settings_changed = true;
    }
    if let Some(w) = app.print.window.as_mut() {
        (w.page, w.dest, w.copies) = (page_i, dest.clone(), copies);
    }
    if settings_changed {
        app.save_settings();
    }
    if !open {
        app.print.window = None;
        return;
    }
    if go {
        start(app, ctx, dest.unwrap_or(Dest::Pdf), copies);
    }
}

/// Lance l'impression : le PDF est fait ici (il faut le contexte egui), l'envoi en arrière-plan.
fn start(app: &mut App, ctx: &egui::Context, dest: Dest, copies: u32) {
    let Some((pdf, title)) = app.print_pdf(ctx) else { return };
    if dest == Dest::Pdf {
        app.print.window = None;
        app.open_pdf(&pdf, &title);
        return;
    }
    let (tx, rx) = channel();
    let lang = app.lang.clone();
    let conn = app.print.server_conn.clone();
    let c = ctx.clone();
    std::thread::spawn(move || {
        let job = PrintJob { title: title.clone(), copies, output: None };
        let r = match dest {
            Dest::Local(name) => rusty_core::print::print_pdf(&name, &pdf, &job),
            Dest::Server(name) => match conn {
                Some(conn) => conn.print(&name, &title, copies, &pdf).map_err(|e| crate::ui::remote::error_text(&lang, &e)),
                None => Err(lang.t("remote.err_session")),
            },
            Dest::Pdf => Ok(()),
        };
        let _ = tx.send(r);
        c.request_repaint();
    });
    app.print.job_rx = Some(rx);
    app.print.window = None;
}
