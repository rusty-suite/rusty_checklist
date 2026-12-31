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
mod profiles;
mod discovery;
mod document;
mod editor;
mod explorer;
mod history;
pub use checklist_core::{assistant, engine, line_diff, llm, llm_model, tag_vars, vision};
pub use checklist_core::highlight;
pub use checklist_core::export;
pub use checklist_core::images;
mod image_store;
mod keys;
mod password;
mod lang;
mod nature;
mod layout;
pub use checklist_core::markdown;
pub use checklist_core::model;
pub use checklist_core::profile_names;
mod pdf;
pub use checklist_core::protocol;
mod remote;
pub use checklist_core::search;
pub use checklist_core::stats;
mod templates;
mod ui;

use rusty_core::{instance, journal, settings, update};

fn main() -> eframe::Result<()> {
    // Agent utilisateur des connexions au serveur (bibliothèque commune).
    checklist_core::connection::set_user_agent(&app::user_agent());
    // Ancien mode service (versions ≤ 0.13, serveur intégré) : le serveur est maintenant le
    // programme `rusty_checklist_server`. Un service encore installé ne doit jamais ouvrir de
    // fenêtre : on s'arrête en l'expliquant dans le journal.
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if let Some(data) = rusty_server::service::serve_args(&raw) {
        let work_dir = data.unwrap_or_else(|| rusty_core::paths::data_dir(app::APP_ID));
        let _ = std::fs::create_dir_all(&work_dir);
        journal::init(app::APP_ID, app::VERSION, &work_dir);
        log::error!("Le serveur n'est plus dans ce programme : installez rusty_checklist_server (il reprend comptes, droits et certificat), puis retirez ce service.");
        std::process::exit(2);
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
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, lang, work_dir, settings, args_rx, rolled_back, args)))),
    )
}
