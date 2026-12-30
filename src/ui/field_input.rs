//! Saisie des champs typés (date, mot de passe), commune à la feuille, au panneau Remplir
//! et à la vue écran : boutons à droite de la valeur.
//!
//! - Date : bouton calendrier du kit (`rusty_ui::calendar_button`), date `jj.mm.aaaa`.
//! - Mot de passe : lisible par défaut ; l'œil le cache à l'écran (pour cette séance, par
//!   ligne) ; « Générer » (aléatoire du système, voir `crate::password`), « Copier », et le
//!   verrou : verrouillé, la valeur ne se modifie plus et ne se régénère plus, pour conserver
//!   celui qui a été créé. Le verrou est écrit dans le fichier (`<!-- password locked -->`) :
//!   liste de ce poste, ou sa propre liste du serveur (le texte entier y est envoyé).
//! - Images à joindre : bouton « + » (explorateur, une ou plusieurs) ; les images sont
//!   copiées dans le dossier `.images` de la liste et écrites dans la valeur du champ.
//! - Impression, PDF, exports : mots de passe masqués si le réglage le demande
//!   (`mask_passwords`).

use crate::lang::Lang;
use crate::model::{FieldInput, Item, ItemKind};
use rusty_ui::icons::phosphor as ph;
use rusty_ui::{self as ui_kit, tokens as tk};


/// Ce que les boutons ont changé.
#[derive(Debug, Default, PartialEq)]
pub struct Tools {
    /// Nouvelle valeur (date choisie, mot de passe généré).
    pub value: Option<String>,
    /// Verrou demandé (mot de passe).
    pub lock: Option<bool>,
}

/// Type de saisie d'un élément (`Text` pour une case ou un champ texte).
pub fn input_of(it: &Item) -> FieldInput {
    if it.kind == ItemKind::Field {
        it.input
    } else {
        FieldInput::Text
    }
}

/// Valeur verrouillée : ni saisie ni régénération.
pub fn locked(it: &Item) -> bool {
    matches!(input_of(it), FieldInput::Password { locked: true, .. })
}

/// Onglet affiché (identifiant), posé à chaque image par la section Checklist : l'état
/// « caché » d'un mot de passe est propre à un onglet et à une ligne.
pub fn set_current_doc(ctx: &egui::Context, doc: u64) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("rcl_pw_doc"), doc));
}

fn hidden_key(ctx: &egui::Context, line: usize) -> egui::Id {
    let doc: u64 = ctx.data(|d| d.get_temp(egui::Id::new("rcl_pw_doc"))).unwrap_or(0);
    egui::Id::new(("rcl_pw_hidden", doc, line))
}

/// Le mot de passe de la ligne `line` est-il caché à l'écran (œil) ? Lisible par défaut.
pub fn is_hidden(ctx: &egui::Context, line: usize) -> bool {
    ctx.data(|d| d.get_temp(hidden_key(ctx, line))).unwrap_or(false)
}

fn set_hidden(ctx: &egui::Context, line: usize, hidden: bool) {
    let key = hidden_key(ctx, line);
    ctx.data_mut(|d| d.insert_temp(key, hidden));
}

/// Valeur à afficher hors saisie : un mot de passe caché (œil) est masqué.
pub fn shown(ctx: &egui::Context, it: &Item, line: usize) -> String {
    match input_of(it) {
        FieldInput::Password { .. } if is_hidden(ctx, line) => crate::password::masked(&it.note),
        // Images : leurs noms (la feuille dessine les vignettes à part).
        FieldInput::Images { .. } => image_names(&it.note),
        _ => it.note.clone(),
    }
}

/// Copie du document pour l'impression et les exports : valeurs des mots de passe remplacées
/// par des points (réglage « Masquer les mots de passe à l'impression »).
pub fn mask_passwords(doc: &crate::model::Document) -> crate::model::Document {
    let mut out = doc.clone();
    for i in out.item_indices().collect::<Vec<_>>() {
        let masked = out.item(i).is_some_and(|it| matches!(input_of(it), FieldInput::Password { .. }) && !it.note.is_empty());
        if masked {
            out.edit_item(i, |x| x.note = crate::password::masked(&x.note));
        }
    }
    out
}

/// Largeur des boutons de `input` pour des boutons de côté `size`.
pub fn width(input: FieldInput, size: f32, can_lock: bool) -> f32 {
    let gap = 2.0;
    match input {
        FieldInput::Text => 0.0,
        FieldInput::Date => size + gap,
        FieldInput::Password { .. } => (size + gap) * if can_lock { 4.0 } else { 3.0 },
        FieldInput::Images { .. } => size + gap,
    }
}

/// Boutons du champ `it` (rangée horizontale, de côté `size`). `can_lock` : le verrou peut
/// être écrit (liste de ce poste).
pub fn tools(ui: &mut egui::Ui, lang: &Lang, id_salt: impl std::hash::Hash, it: &Item, line: usize, size: f32, can_lock: bool) -> Tools {
    let mut out = Tools::default();
    ui.spacing_mut().item_spacing.x = 2.0;
    match input_of(it) {
        FieldInput::Text => {}
        FieldInput::Images { .. } => {
            // Dossier `.images` à côté de la liste, ou serveur de la liste.
            let base = crate::image_store::current_base(ui.ctx());
            if mini_button(ui, ph::IMAGE, &lang.t("images.field_add"), size, base.is_some(), None).clicked() {
                out.value = add_images(ui.ctx(), lang, it);
            }
        }
        FieldInput::Date => {
            let mut value = it.note.clone();
            if ui_kit::calendar_button(ui, id_salt, &mut value, size) {
                out.value = Some(value);
            }
        }
        FieldInput::Password { locked, gen } => {
            // Œil : cacher (ou montrer) le mot de passe à l'écran.
            let hidden = is_hidden(ui.ctx(), line);
            let (eye, tip) = if hidden { (ph::EYE, "field.show") } else { (ph::EYE_SLASH, "field.hide") };
            if mini_button(ui, eye, &lang.t(tip), size, !it.note.is_empty(), None).clicked() {
                set_hidden(ui.ctx(), line, !hidden);
            }
            if mini_button(ui, ph::ARROWS_CLOCKWISE, &lang.t("field.generate"), size, !locked, None).clicked() {
                // Selon les réglages du champ (rouage du mode Éditer).
                out.value = crate::password::generate_with(gen);
            }
            if mini_button(ui, ph::COPY, &lang.t("field.copy"), size, !it.note.is_empty(), None).clicked() {
                ui.ctx().copy_text(it.note.clone());
            }
            if can_lock {
                // Verrou fermé en couleur : on voit d'un coup d'œil que la valeur est gardée.
                let (glyph, tip, color) = if locked { (ph::LOCK_SIMPLE, "field.unlock", Some(tk::ACCENT_RUST)) } else { (ph::LOCK_SIMPLE_OPEN, "field.lock", None) };
                if mini_button(ui, glyph, &lang.t(tip), size, true, color).clicked() {
                    out.lock = Some(!locked);
                }
            }
        }
    }
    out
}

/// Choisit des images, les copie avec la liste et renvoie la nouvelle valeur du champ ;
/// décrites tout de suite par l'IA si le champ le demande (`describe`). Une erreur est
/// montrée en notification (jamais en silence).
fn add_images(ctx: &egui::Context, lang: &Lang, it: &Item) -> Option<String> {
    let base = crate::image_store::current_base(ctx)?;
    let files = rfd::FileDialog::new().add_filter(lang.t("images.filter"), &crate::app::IMAGE_EXTENSIONS).pick_files().unwrap_or_default();
    if files.is_empty() {
        return None;
    }
    match crate::image_store::import(&base, &files) {
        Ok(new) => {
            if matches!(it.input, FieldInput::Images { describe: true, .. }) {
                for n in &new {
                    describe_or_offer(ctx, &n.src);
                }
            }
            Some(with_images(&it.note, &new))
        }
        Err(e) => {
            super::image_describe::report_error(ctx, e);
            None
        }
    }
}

/// Décrit l'image par l'IA, ou propose d'installer le modèle de description s'il manque.
fn describe_or_offer(ctx: &egui::Context, src: &str) {
    if super::image_describe::status(ctx).installed {
        super::image_describe::request(ctx, current_doc(ctx), src);
    } else {
        super::image_describe::offer_install(ctx, true);
    }
}

fn current_doc(ctx: &egui::Context) -> u64 {
    ctx.data(|d| d.get_temp(egui::Id::new("rcl_pw_doc"))).unwrap_or(0)
}

/// Nom montré d'une image : sa légende (nom du fichier d'origine, ou description par
/// l'IA), sinon le nom du fichier.
pub fn image_label(i: &crate::images::ImageRef) -> String {
    if i.alt.trim().is_empty() { i.src.rsplit('/').next().unwrap_or(&i.src).to_string() } else { i.alt.trim().to_string() }
}

/// Champ « images à joindre » à l'écran et dans le panneau Remplir : pour chaque image, sa
/// vignette, son nom (ou sa description), « Décrire avec l'IA » et « Retirer » ; puis
/// « Ajouter ». Renvoie la nouvelle valeur du champ si elle change.
pub fn images_box(ui: &mut egui::Ui, lang: &Lang, it: &Item, editable: bool) -> Option<String> {
    let ctx = ui.ctx().clone();
    let doc = current_doc(&ctx);
    let refs = crate::images::of_field(&it.note);
    let mut out = None;
    ui.vertical(|ui| {
        if refs.is_empty() {
            ui.label(rusty_ui::Text::Caption.rich(lang.t("images.none")).color(tk::TEXT_MUTED));
        }
        for r in &refs {
            ui.horizontal(|ui| {
                thumbnail(ui, &r.src, 48.0);
                let busy = super::image_describe::pending(doc, &r.src);
                if editable {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if mini_button(ui, ph::X, &lang.t("images.remove"), tk::ICON_BUTTON, true, None).clicked() {
                            out = Some(without_image(&it.note, &r.src));
                        }
                        if mini_button(ui, ph::SPARKLE, &lang.t("images.describe"), tk::ICON_BUTTON, !busy, None).clicked() {
                            describe_or_offer(&ctx, &r.src);
                        }
                        label(ui, lang, r, busy);
                    });
                } else {
                    label(ui, lang, r, busy);
                }
            });
        }
        let can_add = editable && crate::image_store::current_base(&ctx).is_some();
        if can_add && ui.button(format!("{} {}", ph::IMAGE, lang.t("images.field_add"))).clicked() {
            if let Some(v) = add_images(&ctx, lang, it) {
                out = Some(v);
            }
        }
    });
    out
}

fn label(ui: &mut egui::Ui, lang: &Lang, r: &crate::images::ImageRef, busy: bool) {
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        if busy {
            ui.spinner();
            ui.label(rusty_ui::Text::Caption.rich(lang.t("images.describing")).color(tk::TEXT_MUTED));
        } else {
            ui.add(egui::Label::new(rusty_ui::Text::Body.rich(image_label(r))).wrap());
        }
    });
}

/// Vignette d'une image (chargée en tâche de fond), de côté `side`.
fn thumbnail(ui: &mut egui::Ui, src: &str, side: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::hover());
    match crate::image_store::look(ui.ctx(), src) {
        crate::image_store::Look::Ready(tex, size) => {
            let scale = (side / size.x).min(side / size.y);
            let r = egui::Rect::from_center_size(rect.center(), size * scale);
            ui.painter().image(tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        crate::image_store::Look::Loading => {
            ui.painter().rect_filled(rect, 3.0, tk::BG_RAISED);
        }
        crate::image_store::Look::Missing => {
            ui.painter().rect_filled(rect, 3.0, tk::BG_RAISED);
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, ph::IMAGE_BROKEN, rusty_ui::icons::font(side * 0.45), tk::TEXT_MUTED);
        }
    }
}

/// Noms lisibles des images d'un champ (légende, sinon nom du fichier).
pub fn image_names(note: &str) -> String {
    crate::images::of_field(note).iter().map(image_label).collect::<Vec<_>>().join(", ")
}

/// Valeur d'un champ images après l'ajout de `new` (une image déjà présente n'est pas doublée).
pub fn with_images(note: &str, new: &[crate::images::ImageRef]) -> String {
    let mut all = crate::images::of_field(note);
    for n in new {
        if !all.iter().any(|a| a.src == n.src) {
            all.push(n.clone());
        }
    }
    crate::images::line("", &all, false)
}

/// Valeur d'un champ images sans l'image `src`.
pub fn without_image(note: &str, src: &str) -> String {
    let rest: Vec<_> = crate::images::of_field(note).into_iter().filter(|i| i.src != src).collect();
    if rest.is_empty() { String::new() } else { crate::images::line("", &rest, false) }
}

/// Bouton icône exactement de côté `size` (la feuille a des lignes plus basses que les
/// boutons du kit) : fond au survol, grisé si inactif, bulle d'aide.
fn mini_button(ui: &mut egui::Ui, icon: &str, tip: &str, size: f32, enabled: bool, color: Option<egui::Color32>) -> egui::Response {
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(egui::Vec2::splat(size), sense);
    if enabled && r.hovered() {
        ui.painter().rect_filled(rect, 3.0, tk::BG_RAISED);
    }
    let base = color.unwrap_or(if r.hovered() { tk::ACCENT_TEAL_TEXT } else { tk::TEXT_SECONDARY });
    let c = if enabled { base } else { base.gamma_multiply(0.35) };
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icon, rusty_ui::icons::font(size * 0.7), c);
    r.on_hover_text(tip)
}

/// Applique `t` à la ligne `line` ; renvoie `true` si le document a changé.
pub fn apply(doc: &mut crate::model::Document, line: usize, t: Tools) -> bool {
    let mut changed = false;
    if let Some(v) = t.value {
        doc.edit_item(line, |x| x.note = v);
        changed = true;
    }
    if let Some(l) = t.lock {
        // Le verrou change, les réglages de génération restent.
        doc.edit_item(line, |x| {
            if let FieldInput::Password { gen, .. } = x.input {
                x.input = FieldInput::Password { locked: l, gen };
            }
        });
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printing_masks_password_values_only() {
        let doc = crate::markdown::parse("- Wi-Fi {Kp7#mWq2} <!-- password locked -->\n- Client {Exemple SA}\n- Vide {} <!-- password -->\n");
        let out = crate::markdown::write(&mask_passwords(&doc));
        assert!(!out.contains("Kp7#mWq2") && out.contains("<!-- password locked -->"), "{out}");
        assert!(out.contains("- Client {Exemple SA}") && out.contains("- Vide {} <!-- password -->"), "{out}");
    }

    #[test]
    fn a_lock_change_needs_the_whole_text() {
        let a = crate::markdown::parse("- Wi-Fi {x} <!-- password -->\n- [ ] t\n");
        let mut b = a.clone();
        b.edit_item(1, |it| it.kind = crate::model::ItemKind::Task(crate::model::TaskStatus::Done));
        assert!(!crate::remote::inputs_changed(&a, &b), "une case seule : instructions habituelles");
        b.edit_item(0, |it| it.input = FieldInput::Password { locked: true, gen: crate::model::PwGen::default() });
        assert!(crate::remote::inputs_changed(&a, &b));
    }
}
