#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// =============================================================================
// Rusty Checklist : point d'entrée
//
// Checklists Markdown (format de `checklist.html`) : statuts, notes, champs, filtres,
// progression, rapports. Avant l'interface : dossier de données portable, journal,
// réglages, contrôle de la dernière mise à jour (retour arrière automatique) et
// instance unique (un second lancement transmet ses fichiers à la fenêtre ouverte).
// =============================================================================

mod app;
mod document;
mod editor;
pub use checklist_core::highlight;
pub use checklist_core::export;
mod keys;
mod lang;
mod layout;
pub use checklist_core::markdown;
pub use checklist_core::model;
mod pdf;
pub use checklist_core::protocol;
mod remote;
pub use checklist_core::search;
mod serve;
mod server;
pub use checklist_core::stats;
mod templates;
mod ui;

use rusty_core::{instance, journal, settings, update};

fn main() -> eframe::Result<()> {
    // Agent utilisateur des connexions au serveur (bibliothèque commune).
    checklist_core::connection::set_user_agent(&app::user_agent());
    // Mode service : serveur sans fenêtre, dossier de données imposé par le service.
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if let Some(data) = rusty_server::service::serve_args(&raw) {
        let work_dir = data.unwrap_or_else(|| rusty_core::paths::data_dir(app::APP_ID));
        let _ = std::fs::create_dir_all(&work_dir);
        journal::init(app::APP_ID, app::VERSION, &work_dir);
        rusty_core::lang::install_local(lang::PACKS, &work_dir, app::VERSION);
        if let Err(e) = serve::run(work_dir) {
            log::error!("Serveur en service : démarrage impossible : {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let work_dir = rusty_core::paths::data_dir(app::APP_ID);
    journal::init(app::APP_ID, app::VERSION, &work_dir);
    rusty_core::lang::install_local(lang::PACKS, &work_dir, app::VERSION);

    let settings: app::Settings = settings::load(&work_dir);
    let rolled_back = match update::startup(&work_dir, app::VERSION) {
        update::Startup::Relaunched => return Ok(()),
        update::Startup::RolledBack(v) => Some(v),
        update::Startup::Normal => None,
    };
    // Fichiers passés en argument (« Ouvrir avec », glisser sur l'exécutable).
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Fenêtre supplémentaire (« Nouvelle fenêtre ») : indépendante de l'instance unique,
    // qui reste la fenêtre principale et reçoit les fichiers ouverts depuis l'explorateur.
    let new_window = args.iter().any(|a| a == app::NEW_WINDOW_ARG);
    args.retain(|a| a != app::NEW_WINDOW_ARG);
    let args_rx = if new_window {
        std::sync::mpsc::channel().1
    } else {
        match instance::start(app::APP_ID, &args) {
            instance::Instance::Primary(rx) => rx,
            instance::Instance::Secondary => return Ok(()),
        }
    };
    update::mark_healthy_later(work_dir.clone());

    let lang = lang::load(&work_dir, &settings.common.language);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            // Linux (Wayland) : identifiant = nom du lanceur du paquet (.desktop), pour que le dock et la barre des tâches affichent le logo du programme.
            .with_app_id("rusty_checklist")
            .with_inner_size([1100.0, 680.0])
            .with_min_inner_size([760.0, 480.0])
            .with_title(app::APP_NAME)
            .with_drag_and_drop(true)
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/img/logo-app-256.png")).unwrap_or_default()),
        // Centrée : la fenêtre reste au-dessus de la barre des tâches sur un écran 1080p à 150 %.
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        app::APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, lang, work_dir, settings, args_rx, rolled_back, args, !new_window)))),
    )
}
