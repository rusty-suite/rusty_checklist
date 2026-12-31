//! Page « Administration » : gérer le serveur connecté depuis le client, avec un compte
//! administrateur — comptes (création, renommage, mot de passe, administrateur, suppression), groupes
//! (création, renommage, membres, suppression), droits par dossier des comptes et des
//! groupes, et nouveaux dossiers dans l'arborescence partagée.
//!
//! Tout passe par l'API du serveur (`/api/admin`), qui applique les mêmes opérations que sa
//! page web « Administration » : le client ne touche jamais aux fichiers du serveur, et le
//! web et le client restent pareils. Les appels tournent dans un fil séparé.

use crate::app::App;
use crate::protocol::{AdminOp, AdminReply, AdminRules, AdminView};
use crate::remote::{Connection, RemoteError};
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text, Tone};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

/// Réponse d'un appel : vue relue, ou réponse à une opération.
enum Reply {
    View(Result<AdminView, RemoteError>),
    Op(Result<AdminReply, RemoteError>),
}

/// Ajout de droits en cours de saisie, par éditeur (compte ou groupe).
#[derive(Default, Clone)]
struct RuleInput {
    folder: usize,
    rights: Vec<String>,
}

#[derive(Default)]
pub struct AdminUi {
    view: Option<AdminView>,
    task: Option<Receiver<Reply>>,
    error: Option<String>,
    /// Connexion pour laquelle la vue a été lue (serveur + compte) : relue si elle change.
    loaded_for: String,
    new_name: String,
    new_password: String,
    new_admin: bool,
    new_group: String,
    /// Nouveau dossier : parent choisi (indice dans `folders`, 0 = racine) et nom.
    dir_parent: usize,
    dir_name: String,
    passwords: HashMap<String, String>,
    renames: HashMap<String, String>,
    rules: HashMap<String, RuleInput>,
    /// Suppression demandée (compte ou groupe) : à confirmer d'un second clic.
    confirm_delete: Option<String>,
}

impl AdminUi {
    fn busy(&self) -> bool {
        self.task.is_some()
    }

    fn fetch(&mut self, ctx: &egui::Context, conn: Arc<Connection>) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Reply::View(conn.admin_view()));
            ctx.request_repaint();
        });
        self.task = Some(rx);
    }

    fn apply(&mut self, ctx: &egui::Context, conn: Arc<Connection>, op: AdminOp) {
        if self.busy() {
            return;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Reply::Op(conn.admin(&op)));
            ctx.request_repaint();
        });
        self.task = Some(rx);
        self.error = None;
    }
}

/// Message clair pour un code d'erreur du serveur.
fn error_text(lang: &crate::lang::Lang, code: &str, min: usize) -> String {
    match code {
        "password" => lang.t("admin.err_password").replace("{n}", &min.to_string()),
        "name" | "exists" | "unknown" | "self" | "last_admin" | "right" | "folder" => lang.t(&format!("admin.err_{code}")),
        other => other.to_string(),
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    let Some(conn) = app.remote_ui.conn.clone() else { return };
    let a = &mut app.admin_ui;

    // Réponses des appels en cours.
    if let Some(reply) = a.task.as_ref().and_then(|rx| rx.try_recv().ok()) {
        a.task = None;
        let min = a.view.as_ref().map_or(10, |v| v.min_password);
        match reply {
            Reply::View(Ok(v)) => a.view = Some(v),
            Reply::Op(Ok(AdminReply { error: None, view })) => {
                if let Some(v) = view {
                    a.view = Some(v);
                }
                app.toasts.push(Tone::Success, lang.t("admin.saved"), String::new());
            }
            Reply::Op(Ok(AdminReply { error: Some(code), .. })) => a.error = Some(error_text(&lang, &code, min)),
            Reply::View(Err(e)) | Reply::Op(Err(e)) => a.error = Some(crate::ui::remote::error_text(&lang, &e)),
        }
    }
    let key = format!("{}|{}", conn.base, conn.user);
    if a.loaded_for != key && !a.busy() {
        *a = AdminUi { loaded_for: key, ..Default::default() };
        a.fetch(ui.ctx(), conn.clone());
    }

    ui.horizontal_wrapped(|ui| {
        ui.label(Text::Title.rich(lang.t("admin.title")).color(tk::TEXT_PRIMARY));
        ui.add_space(tk::SPACE_2);
        if a.busy() {
            ui.spinner();
        } else if ui_kit::button(ui, &lang.t("remote.refresh"), ButtonKind::Secondary).clicked() {
            a.fetch(ui.ctx(), conn.clone());
        }
    });
    ui.label(Text::Body.rich(lang.t("admin.intro")).color(tk::TEXT_SECONDARY));
    ui.add_space(tk::SPACE_2);
    if let Some(e) = a.error.clone() {
        ui_kit::banner(ui, Tone::Error, &e, None);
    }
    let Some(view) = a.view.clone() else { return };
    let mut op: Option<AdminOp> = None;

    accounts(ui, &lang, a, &view, &conn.user, &mut op);
    groups(ui, &lang, a, &view, &mut op);
    folders(ui, &lang, a, &view, &mut op);
    assistant_model(ui, &lang, &view, &mut op);

    if let Some(op) = op {
        a.apply(ui.ctx(), conn, op);
    }
}

/// Modèle de l'assistant sur le serveur (pour la page web) : état, téléchargement,
/// suppression. Même opération que la page web d'administration.
fn assistant_model(ui: &mut egui::Ui, lang: &crate::lang::Lang, view: &AdminView, op: &mut Option<AdminOp>) {
    let Some(m) = &view.assistant else { return };
    ui.add_space(tk::SPACE_3);
    ui.label(Text::Overline.rich(lang.t("admin.model_title")).color(tk::TEXT_SECONDARY));
    ui_kit::card(ui, |ui| {
        ui.label(Text::Caption.rich(lang.t("admin.model_help")).color(tk::TEXT_MUTED));
        let mb = format!("{:.0}", m.size as f64 / 1_048_576.0);
        match (m.downloading, m.installed) {
            (Some((done, total)), _) => {
                ui.label(Text::Body.rich(lang.tf("admin.model_downloading", &[("pct", &(done * 100 / total.max(1)).to_string())])));
                ui.add(egui::ProgressBar::new(done as f32 / total.max(1) as f32));
            }
            (None, true) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(Text::Body.rich(lang.t("admin.model_installed")).color(tk::SUCCESS));
                    if ui_kit::button(ui, &lang.t("admin.model_remove"), ButtonKind::Destructive).clicked() {
                        *op = Some(AdminOp::AssistantModel { install: false });
                    }
                });
            }
            (None, false) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(Text::Body.rich(lang.tf("admin.model_missing", &[("mb", &mb)])));
                    if ui_kit::button(ui, &lang.tf("admin.model_download", &[("mb", &mb)]), ButtonKind::Primary).clicked() {
                        *op = Some(AdminOp::AssistantModel { install: true });
                    }
                });
            }
        }
        if !m.error.is_empty() {
            ui.label(Text::Caption.rich(&m.error).color(tk::DANGER));
        }
        // « Calcul de l'IA » du serveur : processeur, carte graphique ou automatique.
        ui.separator();
        ui.label(Text::LabelStrong.rich(lang.t("ai.compute_title")).color(tk::TEXT_PRIMARY));
        ui.horizontal_wrapped(|ui| {
            use crate::protocol::Compute;
            for (c, key, help) in [(Compute::Auto, "ai.compute_auto", "ai.compute_auto_help"), (Compute::Cpu, "ai.compute_cpu", "ai.compute_cpu_help"), (Compute::Gpu, "ai.compute_gpu", "ai.compute_gpu_help")] {
                if ui.radio(m.compute == c, lang.t(key)).on_hover_text(lang.t(help)).clicked() && m.compute != c {
                    *op = Some(AdminOp::AssistantCompute { compute: c });
                }
            }
        });
        if m.devices.is_empty() {
            ui.label(Text::Caption.rich(lang.t("ai.compute_no_card")).color(tk::TEXT_MUTED));
        }
        for (name, integrated) in &m.devices {
            let kind = lang.t(if *integrated { "ai.compute_integrated" } else { "ai.compute_dedicated" });
            ui.label(Text::Caption.rich(format!("{name} — {kind}")).color(tk::TEXT_SECONDARY));
        }
        if !m.place.is_empty() {
            let text = if m.place == "cpu" { lang.t("ai.compute_ran_cpu") } else { lang.tf("ai.compute_ran_gpu", &[("name", &m.place)]) };
            ui.label(Text::Caption.rich(text).color(tk::TEXT_MUTED));
        }
    });
}

fn accounts(ui: &mut egui::Ui, lang: &crate::lang::Lang, a: &mut AdminUi, view: &AdminView, me: &str, op: &mut Option<AdminOp>) {
    ui.add_space(tk::SPACE_3);
    ui.label(Text::Overline.rich(lang.t("admin.accounts")).color(tk::TEXT_SECONDARY));
    for acc in &view.accounts {
        ui_kit::card(ui, |ui| {
            // Nom sur sa ligne, réglages du compte sur la suivante (jamais l'un sur l'autre).
            ui.horizontal_wrapped(|ui| {
                ui.label(Text::LabelStrong.rich(&acc.name).color(tk::TEXT_PRIMARY));
                if acc.name.eq_ignore_ascii_case(me) {
                    ui.label(Text::Caption.rich(lang.t("admin.you")).color(tk::ACCENT_TEAL_TEXT));
                }
            });
            ui.horizontal_wrapped(|ui| {
                let mut admin = acc.admin;
                if ui.checkbox(&mut admin, lang.t("admin.is_admin")).changed() {
                    *op = Some(AdminOp::SetAdmin { name: acc.name.clone(), admin });
                }
                // Droit « Assistant depuis le web » (serveur qui a l'assistant ; un
                // administrateur l'a toujours).
                if view.assistant.is_some() {
                    let mut on = acc.assistant || acc.admin;
                    let changed = ui.add_enabled(!acc.admin, egui::Checkbox::new(&mut on, lang.t("admin.assistant_right"))).on_hover_text(lang.t("admin.assistant_right_help")).changed();
                    if changed {
                        *op = Some(AdminOp::SetAssistant { name: acc.name.clone(), assistant: on });
                    }
                }
                delete_button(ui, lang, a, &format!("a:{}", acc.name), || AdminOp::DeleteAccount { name: acc.name.clone() }, op);
            });
            ui.horizontal_wrapped(|ui| {
                // Renommer : droits, groupes, listes partagées et espace personnel suivent.
                let new = a.renames.entry(format!("a:{}", acc.name)).or_default();
                ui.add(egui::TextEdit::singleline(new).desired_width(160.0).char_limit(64).hint_text(lang.t("admin.new_name")));
                if ui_kit::button(ui, &lang.t("admin.rename"), ButtonKind::Secondary).clicked() && !new.trim().is_empty() {
                    *op = Some(AdminOp::RenameAccount { name: acc.name.clone(), new_name: std::mem::take(new).trim().to_string() });
                }
            });
            ui.horizontal_wrapped(|ui| {
                let pw = a.passwords.entry(acc.name.clone()).or_default();
                ui_kit::password_field(ui, pw, None, Some(&lang.t("admin.new_password")));
                if ui_kit::button(ui, &lang.t("admin.change_password"), ButtonKind::Secondary).clicked() && !pw.is_empty() {
                    *op = Some(AdminOp::SetPassword { name: acc.name.clone(), password: std::mem::take(pw) });
                }
            });
            if !view.groups.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(Text::Label.rich(lang.t("admin.member_of")).color(tk::TEXT_SECONDARY));
                    for g in &view.groups {
                        let mut member = acc.groups.iter().any(|n| n.eq_ignore_ascii_case(&g.name));
                        if ui.checkbox(&mut member, &g.name).changed() {
                            *op = Some(AdminOp::SetMember { account: acc.name.clone(), group: g.name.clone(), member });
                        }
                    }
                });
            }
            if acc.admin {
                ui.label(Text::Caption.rich(lang.t("admin.admin_all")).color(tk::TEXT_MUTED));
            } else {
                rules_editor(ui, lang, a, view, false, &acc.name, &acc.rights, op);
            }
        });
        ui.add_space(tk::SPACE_1);
    }
    // Nouveau compte.
    ui_kit::card(ui, |ui| {
        ui.label(Text::LabelStrong.rich(lang.t("admin.new_account")).color(tk::TEXT_PRIMARY));
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut a.new_name).desired_width(160.0).char_limit(64).hint_text(lang.t("admin.name")));
            ui_kit::password_field(ui, &mut a.new_password, None, Some(&lang.t("admin.password_hint").replace("{n}", &view.min_password.to_string())));
            ui.checkbox(&mut a.new_admin, lang.t("admin.is_admin"));
            if ui_kit::button(ui, &lang.t("admin.create"), ButtonKind::Primary).clicked() && !a.new_name.trim().is_empty() {
                *op = Some(AdminOp::CreateAccount { name: a.new_name.trim().to_string(), password: std::mem::take(&mut a.new_password), admin: a.new_admin });
                a.new_name.clear();
                a.new_admin = false;
            }
        });
    });
}

fn groups(ui: &mut egui::Ui, lang: &crate::lang::Lang, a: &mut AdminUi, view: &AdminView, op: &mut Option<AdminOp>) {
    ui.add_space(tk::SPACE_3);
    ui.label(Text::Overline.rich(lang.t("admin.groups")).color(tk::TEXT_SECONDARY));
    for g in &view.groups {
        ui_kit::card(ui, |ui| {
            // Nom du groupe sur sa ligne, renommer / supprimer sur la suivante.
            ui.horizontal_wrapped(|ui| {
                ui.label(Text::LabelStrong.rich(&g.name).color(tk::TEXT_PRIMARY));
                let members = view.accounts.iter().filter(|acc| acc.groups.iter().any(|n| n.eq_ignore_ascii_case(&g.name))).count();
                ui.label(Text::Caption.rich(lang.t("admin.members").replace("{n}", &members.to_string())).color(tk::TEXT_MUTED));
            });
            ui.horizontal_wrapped(|ui| {
                let new = a.renames.entry(format!("g:{}", g.name)).or_default();
                ui.add(egui::TextEdit::singleline(new).desired_width(140.0).char_limit(64).hint_text(lang.t("admin.new_name")));
                if ui_kit::button(ui, &lang.t("admin.rename"), ButtonKind::Secondary).clicked() && !new.trim().is_empty() {
                    *op = Some(AdminOp::RenameGroup { name: g.name.clone(), new_name: std::mem::take(new).trim().to_string() });
                }
                delete_button(ui, lang, a, &format!("g:{}", g.name), || AdminOp::DeleteGroup { name: g.name.clone() }, op);
            });
            rules_editor(ui, lang, a, view, true, &g.name, &g.rights, op);
        });
        ui.add_space(tk::SPACE_1);
    }
    ui_kit::card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::TextEdit::singleline(&mut a.new_group).desired_width(180.0).char_limit(64).hint_text(lang.t("admin.new_group")));
            if ui_kit::button(ui, &lang.t("admin.create"), ButtonKind::Secondary).clicked() && !a.new_group.trim().is_empty() {
                *op = Some(AdminOp::CreateGroup { name: std::mem::take(&mut a.new_group).trim().to_string() });
            }
        });
    });
}

fn folders(ui: &mut egui::Ui, lang: &crate::lang::Lang, a: &mut AdminUi, view: &AdminView, op: &mut Option<AdminOp>) {
    ui.add_space(tk::SPACE_3);
    ui.label(Text::Overline.rich(lang.t("admin.folders")).color(tk::TEXT_SECONDARY));
    ui_kit::card(ui, |ui| {
        ui.label(Text::Caption.rich(lang.t("admin.folders_help")).color(tk::TEXT_SECONDARY));
        let labels = folder_labels(lang, view);
        ui.horizontal_wrapped(|ui| {
            ui.label(Text::Label.rich(lang.t("admin.parent")).color(tk::TEXT_SECONDARY));
            a.dir_parent = a.dir_parent.min(labels.len().saturating_sub(1));
            ui_kit::select(ui, "admin_dir_parent", &mut a.dir_parent, &labels);
            ui.add(egui::TextEdit::singleline(&mut a.dir_name).desired_width(180.0).char_limit(120).hint_text(lang.t("admin.folder_name")));
            if ui_kit::button(ui, &lang.t("admin.create_folder"), ButtonKind::Secondary).clicked() && !a.dir_name.trim().is_empty() {
                let parent = folder_at(view, a.dir_parent);
                *op = Some(AdminOp::Mkdir { parent, name: std::mem::take(&mut a.dir_name).trim().to_string() });
            }
        });
    });
}

/// Choix de dossier : racine, puis l'arborescence du serveur.
fn folder_labels(lang: &crate::lang::Lang, view: &AdminView) -> Vec<String> {
    std::iter::once(lang.t("admin.root")).chain(view.folders.iter().cloned()).collect()
}

fn folder_at(view: &AdminView, i: usize) -> String {
    if i == 0 {
        String::new()
    } else {
        view.folders.get(i - 1).cloned().unwrap_or_default()
    }
}

/// Droits par dossier d'un compte ou d'un groupe : liste (retirer), puis ajout (dossier,
/// droits cochés). Les droits donnés à un dossier valent pour tout ce qu'il contient.
fn rules_editor(ui: &mut egui::Ui, lang: &crate::lang::Lang, a: &mut AdminUi, view: &AdminView, group: bool, subject: &str, rules: &AdminRules, op: &mut Option<AdminOp>) {
    let right_label = |r: &str| lang.t(&format!("right.{r}"));
    for (folder, rights) in rules {
        ui.horizontal_wrapped(|ui| {
            let place = if folder.is_empty() { lang.t("admin.root") } else { folder.clone() };
            ui.label(Text::Label.rich(place).color(tk::TEXT_PRIMARY));
            ui.label(Text::Body.rich(rights.iter().map(|r| right_label(r)).collect::<Vec<_>>().join(", ")).color(tk::TEXT_SECONDARY));
            if ui_kit::button(ui, &lang.t("admin.remove"), ButtonKind::Quiet).clicked() {
                *op = Some(AdminOp::SetRights { group, subject: subject.to_string(), folder: folder.clone(), rights: Vec::new() });
            }
        });
    }
    let key = format!("{}:{subject}", if group { "g" } else { "a" });
    let input = a.rules.entry(key).or_default();
    let labels = folder_labels(lang, view);
    ui.horizontal_wrapped(|ui| {
        ui.label(Text::Label.rich(lang.t("admin.add_rights")).color(tk::TEXT_SECONDARY));
        input.folder = input.folder.min(labels.len().saturating_sub(1));
        ui_kit::select(ui, ("admin_rule", subject, group), &mut input.folder, &labels);
        for r in &view.rights {
            let mut on = input.rights.contains(r);
            if ui.checkbox(&mut on, right_label(r)).on_hover_text(lang.t(&format!("right.{r}_help"))).changed() {
                input.rights.retain(|x| x != r);
                if on {
                    input.rights.push(r.clone());
                }
            }
        }
        if ui_kit::button(ui, &lang.t("admin.give"), ButtonKind::Secondary).clicked() && !input.rights.is_empty() {
            let folder = folder_at(view, input.folder);
            // Droits déjà donnés sur ce dossier gardés : on ajoute.
            let mut rights = rules.get(&folder).cloned().unwrap_or_default();
            for r in std::mem::take(&mut input.rights) {
                if !rights.contains(&r) {
                    rights.push(r);
                }
            }
            *op = Some(AdminOp::SetRights { group, subject: subject.to_string(), folder, rights });
        }
    });
}

/// Bouton « Supprimer » en deux temps (le second clic confirme).
fn delete_button(ui: &mut egui::Ui, lang: &crate::lang::Lang, a: &mut AdminUi, id: &str, make: impl FnOnce() -> AdminOp, op: &mut Option<AdminOp>) {
    if a.confirm_delete.as_deref() == Some(id) {
        if ui_kit::button(ui, &lang.t("admin.cancel"), ButtonKind::Quiet).clicked() {
            a.confirm_delete = None;
        }
        if ui_kit::button(ui, &lang.t("admin.confirm_delete"), ButtonKind::Primary).clicked() {
            a.confirm_delete = None;
            *op = Some(make());
        }
    } else if ui_kit::button(ui, &lang.t("admin.delete"), ButtonKind::Quiet).clicked() {
        a.confirm_delete = Some(id.to_string());
    }
}
