//! Page « Serveur » : démarrer / arrêter la vue web, réglages (dossier des listes, port,
//! noms), adresses et empreinte du certificat, comptes, groupes et droits par dossier.
//! Les comptes et les droits s'appliquent tout de suite au serveur en marche.

use crate::app::App;
use crate::server::accounts::{valid_name, Group, Right};
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text, Tone};

/// Saisies de la page (pas enregistrées).
#[derive(Default)]
pub struct ServerForm {
    pub new_name: String,
    pub new_password: String,
    pub new_admin: bool,
    pub selected: Option<String>,
    pub rule_folder: String,
    pub rule_right: usize,
    pub new_group: String,
    pub domains: Option<String>,
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    let running = app.server.is_some();
    ui.label(Text::Title.rich(lang.t("server.title")).color(tk::TEXT_PRIMARY));
    ui.label(Text::Body.rich(lang.t("server.intro")).color(tk::TEXT_SECONDARY));
    ui.add_space(tk::SPACE_3);

    network(app, ui);

    // ── État ──────────────────────────────────────────────────────────────────
    ui.label(Text::Overline.rich(lang.t("server.status")).color(tk::TEXT_SECONDARY));
    ui_kit::card(ui, |ui| {
        if let Some(server) = &app.server {
            ui_kit::banner(ui, Tone::Success, &lang.t("server.running"), Some(&lang.t("server.running_help")));
            for (i, url) in server.info.urls.iter().enumerate() {
                ui_kit::copy_value(ui, ("srv_url", i), url);
            }
            ui.label(Text::Label.rich(lang.t("server.fingerprint")).color(tk::TEXT_SECONDARY));
            ui_kit::copy_value(ui, "srv_fp", &server.info.fingerprint);
        } else {
            ui.label(Text::Body.rich(lang.t("server.stopped")).color(tk::TEXT_SECONDARY));
        }
        ui.add_space(tk::SPACE_2);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (label, kind) = if running { (lang.t("server.stop"), ButtonKind::Secondary) } else { (lang.t("server.start"), ButtonKind::Primary) };
            if ui_kit::button(ui, &label, kind).clicked() {
                if running {
                    app.stop_server();
                } else {
                    app.start_server();
                }
            }
        });
    });

    // ── Réglages (modifiables serveur arrêté) ─────────────────────────────────
    ui.add_space(tk::SPACE_3);
    ui.label(Text::Overline.rich(lang.t("server.settings")).color(tk::TEXT_SECONDARY));
    let mut changed = false;
    ui_kit::card(ui, |ui| {
        ui.add_enabled_ui(!running, |ui| {
            let s = &mut app.settings.server;
            ui.label(Text::Label.rich(lang.t("server.root")).color(tk::TEXT_SECONDARY));
            let mut root = s.root.display().to_string();
            match ui_kit::path_field(ui, "srv_root", &mut root, true) {
                ui_kit::PathAction::Browse => {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        s.root = dir;
                        changed = true;
                    }
                }
                _ if root != s.root.display().to_string() => {
                    s.root = root.into();
                    changed = true;
                }
                _ => {}
            }
            ui_kit::setting_row(ui, &lang.t("server.port"), None, |ui| {
                changed |= ui.add(egui::DragValue::new(&mut s.port).range(1024..=65535)).changed();
            });
            ui_kit::setting_row(ui, &lang.t("server.machine"), Some(&lang.t("server.machine_help")), |ui| {
                let mut name = s.machine_name.clone();
                let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(180.0).char_limit(63));
                if r.changed() {
                    s.machine_name = machine_input(&name);
                    changed = true;
                }
                // Tirets en bord de nom retirés seulement en quittant le champ (sinon « mon- »
                // perdrait son tiret avant qu'on tape la suite).
                if r.lost_focus() {
                    let clean = rusty_server::net::dns_label(&s.machine_name);
                    if !clean.is_empty() && clean != s.machine_name {
                        s.machine_name = clean;
                        changed = true;
                    }
                }
            });
            let domains = app.server_form.domains.get_or_insert_with(|| s.extra_names.join(", "));
            ui_kit::setting_row(ui, &lang.t("server.domains"), Some(&lang.t("server.domains_help")), |ui| {
                if ui.add(egui::TextEdit::singleline(domains).desired_width(240.0).hint_text("listes.exemple.ch")).changed() {
                    s.extra_names = domains.split([',', ' ']).map(str::trim).filter(|d| !d.is_empty()).map(str::to_lowercase).collect();
                    changed = true;
                }
            });
            if let Some(bad) = s.extra_names.iter().find(|n| !rusty_server::net::valid_host_name(n)) {
                ui_kit::banner(ui, Tone::Warning, &lang.tf("server.bad_domain", &[("name", bad)]), None);
            }
            ui_kit::setting_row(ui, &lang.t("server.announce"), Some(&lang.t("server.announce_help")), |ui| {
                let text = lang.t(if s.announce { "settings.on" } else { "settings.off" });
                changed |= ui_kit::slider2(ui, &mut s.announce, &text).changed();
            });
        });
    });
    if changed {
        app.save_settings();
    }

    accounts(app, ui);
}

/// Serveurs Rusty Checklist trouvés sur le réseau local : ouverture dans le navigateur, avec
/// l'empreinte annoncée pour vérifier le certificat présenté.
fn network(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    app.discovery.poll();
    if !app.discovery.done && !app.discovery.searching() {
        app.discovery.start(ui.ctx());
    }
    let own = app.server.as_ref().map(|s| s.info.fingerprint.clone());
    ui.label(Text::Overline.rich(lang.t("server.network")).color(tk::TEXT_SECONDARY));
    ui_kit::card(ui, |ui| {
        ui.label(Text::Body.rich(lang.t("server.network_help")).color(tk::TEXT_SECONDARY));
        ui.add_space(tk::SPACE_2);
        if let Some(e) = &app.discovery.error {
            ui_kit::banner(ui, Tone::Warning, &lang.t("server.network_failed"), Some(e));
        } else if app.discovery.found.is_empty() && app.discovery.done {
            ui.label(Text::Body.rich(lang.t("server.network_none")).color(tk::TEXT_SECONDARY));
        }
        for (i, remote) in app.discovery.found.iter().enumerate() {
            ui.add_space(tk::SPACE_1);
            ui.horizontal(|ui| {
                ui.label(Text::Label.rich(&remote.name).color(tk::TEXT_PRIMARY));
                if own.as_deref() == Some(remote.fingerprint.as_str()) {
                    ui.label(Text::Caption.rich(lang.t("server.network_self")).color(tk::ACCENT_TEAL_TEXT));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(url) = remote.urls.first() {
                        if ui_kit::button(ui, &lang.t("server.network_open"), ButtonKind::Secondary).clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                        }
                    }
                });
            });
            for (j, url) in remote.urls.iter().enumerate() {
                ui_kit::copy_value(ui, ("net_url", i * 100 + j), url);
            }
            if !remote.fingerprint.is_empty() {
                ui.label(Text::Caption.rich(lang.t("server.fingerprint")).color(tk::TEXT_SECONDARY));
                ui_kit::copy_value(ui, ("net_fp", i), &remote.fingerprint);
            }
        }
        ui.add_space(tk::SPACE_2);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if app.discovery.searching() {
                ui.spinner();
                ui.label(Text::Body.rich(lang.t("server.network_searching")).color(tk::TEXT_SECONDARY));
            } else if ui_kit::button(ui, &lang.t("server.network_refresh"), ButtonKind::Secondary).clicked() {
                app.discovery.start(ui.ctx());
            }
        });
    });
    ui.add_space(tk::SPACE_3);
}

/// Saisie du nom de machine : minuscules, chiffres et tirets (espace et `_` deviennent `-`),
/// sans retirer les tirets en bord pendant la frappe.
fn machine_input(text: &str) -> String {
    text.to_ascii_lowercase().chars().filter_map(|c| match c {
        'a'..='z' | '0'..='9' | '-' => Some(c),
        ' ' | '_' | '.' => Some('-'),
        _ => None,
    }).collect()
}

/// Comptes, groupes et droits par dossier.
fn accounts(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang.clone();
    ui.add_space(tk::SPACE_3);
    ui.label(Text::Overline.rich(lang.t("server.accounts")).color(tk::TEXT_SECONDARY));
    let right_labels: Vec<String> = Right::ALL.iter().map(|r| lang.t(r.key())).collect();
    let mut save = false;
    let mut error: Option<String> = None;
    {
        let Ok(mut acc) = app.accounts.write() else { return };
        let form = &mut app.server_form;
        ui_kit::card(ui, |ui| {
            if acc.accounts.is_empty() {
                ui_kit::banner(ui, Tone::Info, &lang.t("server.no_account"), None);
            }
            let mut delete = None;
            for a in &acc.accounts {
                ui.horizontal(|ui| {
                    let selected = form.selected.as_deref() == Some(a.name.as_str());
                    if ui.selectable_label(selected, Text::BodyStrong.rich(&a.name)).clicked() {
                        form.selected = if selected { None } else { Some(a.name.clone()) };
                    }
                    if a.admin {
                        ui.label(Text::Caption.rich(lang.t("server.admin")).color(tk::ACCENT_RUST));
                    }
                    let summary: Vec<String> = a.rights.iter().map(|(f, r)| format!("{} : {}", if f.is_empty() { "/" } else { f }, lang.t(r.key()))).collect();
                    ui.label(Text::Caption.rich(summary.join(" · ")).color(tk::TEXT_MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui_kit::icon_button(ui, ui_kit::icons::phosphor::TRASH, &lang.t("server.delete")).clicked() {
                            delete = Some(a.name.clone());
                        }
                    });
                });
            }
            if let Some(name) = delete {
                acc.accounts.retain(|a| a.name != name);
                save = true;
            }
            ui_kit::row_separator(ui);
            // Nouveau compte (ou nouveau mot de passe d'un compte existant).
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut form.new_name).desired_width(140.0).hint_text(lang.t("web.user")).char_limit(64));
                ui_kit::password_field(ui, &mut form.new_password, None, Some(&lang.t("web.password")));
                ui.checkbox(&mut form.new_admin, lang.t("server.admin"));
                if ui_kit::button(ui, &lang.t("server.add_account"), ButtonKind::Primary).clicked() {
                    match acc.set_password(form.new_name.trim(), &form.new_password) {
                        Ok(()) => {
                            if let Some(a) = acc.accounts.iter_mut().find(|a| a.name.eq_ignore_ascii_case(form.new_name.trim())) {
                                a.admin = form.new_admin;
                            }
                            form.new_name.clear();
                            form.new_password.clear();
                            save = true;
                        }
                        Err(e) => error = Some(lang.t(&format!("server.error_{e}"))),
                    }
                }
            });
            // Droits du compte choisi.
            if let Some(name) = form.selected.clone() {
                ui_kit::row_separator(ui);
                ui.label(Text::LabelStrong.rich(lang.tf("server.rights_of", &[("name", &name)])).color(tk::TEXT_PRIMARY));
                let groups: Vec<String> = acc.groups.iter().map(|g| g.name.clone()).collect();
                if let Some(a) = acc.accounts.iter_mut().find(|a| a.name == name) {
                    rules_editor(ui, &mut a.rights, form, &right_labels, &lang, &mut save);
                    if !groups.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(Text::Label.rich(lang.t("server.groups")).color(tk::TEXT_SECONDARY));
                            for g in &groups {
                                let mut member = a.groups.iter().any(|x| x == g);
                                if ui.checkbox(&mut member, g).changed() {
                                    if member {
                                        a.groups.push(g.clone());
                                    } else {
                                        a.groups.retain(|x| x != g);
                                    }
                                    save = true;
                                }
                            }
                        });
                    }
                }
            }
        });

        // ── Groupes ───────────────────────────────────────────────────────────
        ui.add_space(tk::SPACE_3);
        ui.label(Text::Overline.rich(lang.t("server.groups")).color(tk::TEXT_SECONDARY));
        ui_kit::card(ui, |ui| {
            let mut delete = None;
            for (i, g) in acc.groups.iter_mut().enumerate() {
                egui::CollapsingHeader::new(Text::BodyStrong.rich(&g.name)).id_salt(("grp", i)).show(ui, |ui| {
                    rules_editor(ui, &mut g.rights, form, &right_labels, &lang, &mut save);
                    if ui_kit::button(ui, &lang.t("server.delete"), ButtonKind::Quiet).clicked() {
                        delete = Some(i);
                    }
                });
            }
            if let Some(i) = delete {
                acc.groups.remove(i);
                save = true;
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut form.new_group).desired_width(160.0).hint_text(lang.t("server.group_name")).char_limit(64));
                if ui_kit::button(ui, &lang.t("server.add_group"), ButtonKind::Secondary).clicked() {
                    let name = form.new_group.trim().to_string();
                    if valid_name(&name) && !acc.groups.iter().any(|g| g.name.eq_ignore_ascii_case(&name)) {
                        acc.groups.push(Group { name, rights: Default::default() });
                        form.new_group.clear();
                        save = true;
                    } else {
                        error = Some(lang.t("server.error_name"));
                    }
                }
            });
        });
        if save {
            if let Err(e) = acc.save(&app.work_dir) {
                error = Some(e);
            }
        }
    }
    if let Some(e) = error {
        app.toasts.push(Tone::Error, lang.t("server.error"), e);
    }
}

/// Liste « dossier → droit » avec ajout et suppression.
fn rules_editor(ui: &mut egui::Ui, rights: &mut std::collections::BTreeMap<String, Right>, form: &mut ServerForm, labels: &[String], lang: &crate::lang::Lang, save: &mut bool) {
    let mut remove = None;
    for (folder, r) in rights.iter_mut() {
        ui.horizontal(|ui| {
            ui.label(Text::Mono.rich(if folder.is_empty() { "/".to_string() } else { folder.clone() }).color(tk::TEXT_PRIMARY));
            let mut idx = Right::ALL.iter().position(|x| x == r).unwrap_or(0);
            if ui_kit::select(ui, ("rule", folder.as_str()), &mut idx, labels) {
                *r = Right::ALL[idx];
                *save = true;
            }
            if ui_kit::icon_button(ui, ui_kit::icons::CLOSE, &lang.t("server.delete")).clicked() {
                remove = Some(folder.clone());
            }
        });
    }
    if let Some(f) = remove {
        rights.remove(&f);
        *save = true;
    }
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut form.rule_folder).desired_width(180.0).hint_text(lang.t("server.folder_hint")));
        ui_kit::select(ui, "rule_new", &mut form.rule_right, labels);
        if ui_kit::button(ui, &lang.t("server.add_rule"), ButtonKind::Secondary).clicked() {
            let folder = crate::server::accounts::norm_folder(&form.rule_folder);
            // Chemin de dossier sûr (ou racine) : le même contrôle que pour le navigateur.
            if folder.is_empty() || crate::server::store::segments(&folder).is_some() {
                rights.insert(folder, Right::ALL[form.rule_right.min(Right::ALL.len() - 1)]);
                form.rule_folder.clear();
                *save = true;
            }
        }
    });
}
