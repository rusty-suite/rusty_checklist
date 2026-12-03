//! Mode « Texte » : le Markdown de la checklist, écrit directement, coloré aux couleurs de
//! la charte Rusty Suite (titres orange, cases à la couleur de leur état, notes turquoise…).
//! Boutons pour insérer les éléments du format à l'endroit du curseur.
//!
//! Le texte affiché est toujours celui qui sera enregistré (`markdown::write`) : chaque
//! frappe relit le document, et le passage entre les modes ne perd rien.

use super::state_color;
use crate::app::App;
use crate::highlight::{spans, Role};
use crate::markdown;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use rusty_ui::{self as ui_kit, tokens as tk, ButtonKind, Text};

/// Éléments insérables : (clé de langue, texte, en début de ligne ?, recul du curseur
/// depuis la fin du texte inséré : là où l'on tape ensuite).
const SNIPPETS: [(&str, &str, bool, usize); 7] = [
    ("editor.type_title", "# ", true, 0),
    ("editor.type_section", "## ", true, 0),
    ("editor.type_task", "- [ ] ", true, 0),
    ("editor.type_choice", "- ( ) ", true, 0),
    // Champ : on tape d'abord son nom, devant les accolades.
    ("editor.type_field", "-  {}", true, 3),
    ("editor.snippet_note", " {}", false, 1),
    ("editor.snippet_noprint", " <!-- noprint -->", false, 0),
];

pub fn show(app: &mut App, ui: &mut egui::Ui, now: f64) {
    let lang = app.lang.clone();
    let Some(open) = app.docs.get_mut(app.active) else { return };
    let id = egui::Id::new(("rcl_text", open.path.as_os_str()));
    // Le champ travaille avec des fins de ligne `\n` ; celles du fichier sont remises à l'écriture.
    let newline = open.doc.newline.clone();
    let mut text = markdown::write(&open.doc).replace("\r\n", "\n");
    let mut insert: Option<(&str, bool, usize)> = None;

    ui.label(Text::Body.rich(lang.t("editor.text_help")).color(tk::TEXT_SECONDARY));
    ui.add_space(tk::SPACE_2);
    ui.horizontal_wrapped(|ui| {
        for (key, snippet, line_start, back) in SNIPPETS {
            if ui_kit::button(ui, &lang.t(key), ButtonKind::Secondary).on_hover_text(snippet.trim()).clicked() {
                insert = Some((snippet, line_start, back));
            }
        }
    });
    ui.add_space(tk::SPACE_2);

    let font = Text::Mono.font();
    let mut layouter = |ui: &egui::Ui, text: &str, wrap: f32| {
        let mut job = LayoutJob::default();
        for (range, role) in spans(text) {
            job.append(&text[range], 0.0, format(role, font.clone()));
        }
        job.wrap.max_width = wrap;
        ui.fonts(|f| f.layout_job(job))
    };
    let edit = egui::TextEdit::multiline(&mut text)
        .id(id)
        .code_editor()
        .desired_width(f32::INFINITY)
        .desired_rows(24)
        .lock_focus(true)
        .layouter(&mut layouter);
    let frame = egui::Frame::new().fill(tk::BG_INPUT).stroke(egui::Stroke::new(1.0, tk::BORDER)).corner_radius(ui_kit::theme::radius(tk::RADIUS_LG)).inner_margin(ui_kit::theme::margin(tk::SPACE_3));
    let mut changed = frame.show(ui, |ui| ui.add(edit).changed()).inner;

    if let Some((snippet, line_start, back)) = insert {
        insert_at_cursor(ui.ctx(), id, &mut text, snippet, line_start, back);
        changed = true;
    }
    if changed {
        let source = if newline == "\r\n" { text.replace('\n', "\r\n") } else { text };
        open.doc = markdown::parse(&source);
        // Un texte d'une seule ligne ne dit rien de la fin de ligne : celle du fichier reste.
        open.doc.newline = newline;
        open.touch(now);
    }
}

/// Couleur et style d'un rôle (charte Rusty Suite, thème sombre).
fn format(role: Role, font: egui::FontId) -> TextFormat {
    let (color, italics) = match role {
        Role::Plain => (tk::TEXT_SECONDARY, false),
        Role::HeadingMark => (tk::ACCENT_RUST_ACTIVE, false),
        Role::Heading => (tk::ACCENT_RUST, false),
        Role::Bullet => (tk::TEXT_MUTED, false),
        Role::Box(state) => (state_color(state), false),
        Role::Label => (tk::TEXT_PRIMARY, false),
        Role::Note => (tk::ACCENT_TEAL_TEXT, false),
        Role::NoPrint => (tk::TEXT_MUTED, true),
        Role::Code => (tk::PROGRESS, false),
        Role::Table => (tk::TEXT_SECONDARY, false),
        Role::Rule => (tk::BORDER_STRONG, false),
    };
    TextFormat { font_id: font, color, italics, ..Default::default() }
}

/// Insère `snippet` au curseur (au début d'une nouvelle ligne si `line_start` et que le
/// curseur est au milieu d'une ligne), puis place le curseur `back` caractères avant sa fin.
fn insert_at_cursor(ctx: &egui::Context, id: egui::Id, text: &mut String, snippet: &str, line_start: bool, back: usize) {
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let chars = text.chars().count();
    let at = state.cursor.char_range().map(|r| r.primary.index.min(chars)).unwrap_or(chars);
    let byte = text.char_indices().nth(at).map(|(b, _)| b).unwrap_or(text.len());
    let mid_line = byte > 0 && !text[..byte].ends_with('\n');
    let piece = if line_start && mid_line { format!("\n{snippet}") } else { snippet.to_string() };
    text.insert_str(byte, &piece);
    let cursor = at + piece.chars().count() - back;
    state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(cursor))));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}
