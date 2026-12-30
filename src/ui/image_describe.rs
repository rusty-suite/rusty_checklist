//! Description des images d'un champ « images à joindre » par l'IA locale (voir
//! `crate::vision`) : file de demandes traitée une à une en tâche de fond, résultat écrit
//! comme légende de l'image dans la valeur du champ (`![description](.images/…)`).
//!
//! Les vues (feuille, écran, panneau Remplir) n'ont pas accès au programme : elles
//! échangent avec lui par les données temporaires d'egui (état du modèle, demande
//! d'installation, erreurs à montrer), relues à chaque image par `App::update`.

use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock};

/// État du modèle de description, donné aux vues à chaque image.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    pub installed: bool,
    /// Téléchargement en cours : (reçus, total).
    pub downloading: Option<(u64, u64)>,
}

/// Une description terminée.
pub struct Done {
    pub doc: u64,
    pub src: String,
    pub text: Result<String, String>,
}

struct Job {
    doc: u64,
    src: String,
    base: crate::image_store::Base,
    data_dir: std::path::PathBuf,
    /// Langue de la traduction (`None` : anglais, gardé tel quel).
    language: Option<&'static str>,
}

struct Hub {
    jobs: Sender<(Job, egui::Context)>,
    done: Mutex<Receiver<Done>>,
    /// Images en cours de description (affichage « description… »).
    pending: Mutex<HashSet<(u64, String)>>,
}

fn hub() -> &'static Hub {
    static H: OnceLock<Hub> = OnceLock::new();
    H.get_or_init(|| {
        let (jobs, rx) = channel::<(Job, egui::Context)>();
        let (done_tx, done) = channel();
        // Un seul travailleur : le modèle tient en mémoire une fois, les images passent à tour
        // de rôle.
        std::thread::spawn(move || {
            let mut vision: Option<crate::vision::Vision> = None;
            for (job, ctx) in rx {
                let text = describe(&mut vision, &job);
                let _ = done_tx.send(Done { doc: job.doc, src: job.src, text });
                ctx.request_repaint();
            }
        });
        Hub { jobs, done: Mutex::new(done), pending: Mutex::new(HashSet::new()) }
    })
}

fn describe(vision: &mut Option<crate::vision::Vision>, job: &Job) -> Result<String, String> {
    if vision.is_none() {
        *vision = Some(crate::vision::Vision::load(&crate::llm_model::VISION.dir(&job.data_dir))?);
    }
    let bytes = crate::image_store::bytes(&job.base, &job.src).ok_or("image introuvable")?;
    let caption = vision.as_mut().expect("modèle chargé").describe(&bytes)?;
    // Traduction par le modèle de rédaction, s'il est installé ; sinon l'anglais reste.
    let Some(language) = job.language.filter(|_| crate::llm_model::installed(&job.data_dir)) else { return Ok(caption) };
    let (system, user) = crate::vision::translation_prompt(&caption, language);
    let mut guard = crate::ui::assistant::engine().lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        match crate::llm::Llm::load(&crate::llm_model::dir(&job.data_dir)) {
            Ok(m) => *guard = Some(m),
            Err(_) => return Ok(caption),
        }
    }
    let answer = guard.as_mut().expect("modèle chargé").generate(&system, &user, 80, &mut |_| true).unwrap_or_default();
    Ok(crate::vision::clean_translation(&answer, &caption).unwrap_or(caption))
}

/// Nom de la langue de traduction pour le fichier de langue `stem` (`FR_fr`, `CH_de`…) ;
/// `None` pour l'anglais.
pub fn language_of(stem: &str) -> Option<&'static str> {
    let code = stem.rsplit('_').next().unwrap_or(stem).split('.').next().unwrap_or("").to_ascii_lowercase();
    match code.as_str() {
        "fr" => Some("français"),
        "de" => Some("allemand"),
        "it" => Some("italien"),
        _ => None,
    }
}

/// Demande la description de l'image `src` de la liste `doc`.
pub fn request(ctx: &egui::Context, doc: u64, src: &str) {
    let Some(base) = crate::image_store::current_base(ctx) else { return };
    let Some((data_dir, language)) = ctx.data(|d| d.get_temp::<(std::path::PathBuf, Option<&'static str>)>(egui::Id::new("rcl_describe_env"))) else { return };
    let h = hub();
    if !h.pending.lock().unwrap_or_else(|e| e.into_inner()).insert((doc, src.to_string())) {
        return;
    }
    let _ = h.jobs.send((Job { doc, src: src.to_string(), base, data_dir, language }, ctx.clone()));
}

/// L'image est-elle en cours de description ?
pub fn pending(doc: u64, src: &str) -> bool {
    hub().pending.lock().unwrap_or_else(|e| e.into_inner()).contains(&(doc, src.to_string()))
}

/// Descriptions terminées depuis le dernier appel.
pub fn finished() -> Vec<Done> {
    let h = hub();
    let done: Vec<Done> = h.done.lock().unwrap_or_else(|e| e.into_inner()).try_iter().collect();
    let mut pending = h.pending.lock().unwrap_or_else(|e| e.into_inner());
    for d in &done {
        pending.remove(&(d.doc, d.src.clone()));
    }
    done
}

// ─── Échanges avec le programme (données temporaires) ───────────────────────

/// Donne aux vues l'état du modèle et ce qu'il faut pour décrire (dossier de données,
/// langue de traduction). Appelé à chaque image par le programme.
pub fn set_env(ctx: &egui::Context, status: Status, data_dir: &std::path::Path, language: Option<&'static str>) {
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::new("rcl_describe_status"), status);
        d.insert_temp(egui::Id::new("rcl_describe_env"), (data_dir.to_path_buf(), language));
    });
}

pub fn status(ctx: &egui::Context) -> Status {
    ctx.data(|d| d.get_temp(egui::Id::new("rcl_describe_status"))).unwrap_or_default()
}

/// La personne a choisi d'installer le modèle de description (bouton d'une vue).
pub fn ask_install(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("rcl_describe_install"), true));
}

pub fn take_install_request(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new("rcl_describe_install"))).unwrap_or(false)
}

/// Une vue propose l'installation (description demandée sans modèle) ; montrée jusqu'à
/// l'installation ou au refus.
pub fn offer_install(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("rcl_describe_offer"), on));
}

pub fn install_offered(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(egui::Id::new("rcl_describe_offer"))).unwrap_or(false)
}

/// Erreur à montrer (ajout d'images refusé…) : le programme la montre en notification.
pub fn report_error(ctx: &egui::Context, message: String) {
    ctx.data_mut(|d| {
        let mut list: Vec<String> = d.get_temp(egui::Id::new("rcl_field_errors")).unwrap_or_default();
        list.push(message);
        d.insert_temp(egui::Id::new("rcl_field_errors"), list);
    });
}

pub fn take_errors(ctx: &egui::Context) -> Vec<String> {
    ctx.data_mut(|d| d.remove_temp::<Vec<String>>(egui::Id::new("rcl_field_errors"))).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn translation_language_follows_the_interface() {
        assert_eq!(super::language_of("FR_fr"), Some("français"));
        assert_eq!(super::language_of("CH_de"), Some("allemand"));
        assert_eq!(super::language_of("CH_it"), Some("italien"));
        assert_eq!(super::language_of("EN_en.default"), None);
    }
}
