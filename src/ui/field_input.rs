//! Saisie des champs typés (date, mot de passe), commune à la feuille, au panneau Remplir
//! et à la vue écran : boutons à droite de la valeur.
//!
//! - Date : bouton calendrier du kit (`rusty_ui::calendar_button`), date `jj.mm.aaaa`.
//! - Mot de passe : « Générer » (aléatoire du système, voir `crate::password`), « Copier »,
//!   et le verrou : verrouillé, la valeur ne se modifie plus et ne se régénère plus, pour
//!   conserver celui qui a été créé. Le verrou est écrit dans le fichier
//!   (`<!-- password locked -->`) : seulement pour une liste de ce poste (une liste d'un
//!   serveur ne reçoit que des cases et des valeurs).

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
    input_of(it) == FieldInput::Password { locked: true }
}

/// Valeur à afficher hors saisie : masquée pour un mot de passe.
pub fn shown(it: &Item) -> String {
    match input_of(it) {
        FieldInput::Password { .. } => crate::password::masked(&it.note),
        _ => it.note.clone(),
    }
}

/// Largeur des boutons de `input` pour des boutons de côté `size`.
pub fn width(input: FieldInput, size: f32, can_lock: bool) -> f32 {
    let gap = 2.0;
    match input {
        FieldInput::Text => 0.0,
        FieldInput::Date => size + gap,
        FieldInput::Password { .. } => (size + gap) * if can_lock { 3.0 } else { 2.0 },
    }
}

/// Boutons du champ `it` (rangée horizontale, de côté `size`). `can_lock` : le verrou peut
/// être écrit (liste de ce poste).
pub fn tools(ui: &mut egui::Ui, lang: &Lang, id_salt: impl std::hash::Hash, it: &Item, size: f32, can_lock: bool) -> Tools {
    let mut out = Tools::default();
    ui.spacing_mut().item_spacing.x = 2.0;
    match input_of(it) {
        FieldInput::Text => {}
        FieldInput::Date => {
            let mut value = it.note.clone();
            if ui_kit::calendar_button(ui, id_salt, &mut value, size) {
                out.value = Some(value);
            }
        }
        FieldInput::Password { locked } => {
            if mini_button(ui, ph::ARROWS_CLOCKWISE, &lang.t("field.generate"), size, !locked, None).clicked() {
                out.value = crate::password::generate(crate::password::DEFAULT_LEN);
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
        doc.edit_item(line, |x| x.input = FieldInput::Password { locked: l });
        changed = true;
    }
    changed
}
