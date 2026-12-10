//! Mode « Texte » : le Markdown de la checklist, écrit directement, coloré aux couleurs de
//! la charte (titres orange, cases à la couleur de leur état, notes turquoise…), avec à côté
//! l'**aperçu de la page** mis à jour à chaque frappe : la ligne du curseur y est cadrée en
//! orange, et un clic dans l'aperçu place le curseur sur la ligne touchée.
//!
//! Le texte affiché est toujours celui qui sera enregistré (`markdown::write`) : chaque
//! frappe relit le document, et le passage entre les modes ne perd rien.

use super::page::{self, PageMode, PageOpts};
use super::state_color;
use crate::app::App;
use crate::highlight::{spans, Role};
use crate::markdown;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use rusty_ui::icons::phosphor as ph;
use rusty_ui::panes::{self, Side, Width};
use rusty_ui::{tokens as tk, Text};

/// Un élément insérable au curseur.
pub struct Snippet {
    pub key: &'static str,
    pub icon: &'static str,
    pub text: &'static str,
    /// À placer en début de ligne (nouvelle ligne si le curseur est au milieu d'une ligne).
    pub line_start: bool,
    /// Recul du curseur depuis la fin du texte inséré : là où l'on tape ensuite.
    pub back: usize,
}

pub const SNIPPETS: [Snippet; 9] = [
    Snippet { key: "insert.title", icon: ph::TEXT_H, text: "# ", line_start: true, back: 0 },
    Snippet { key: "insert.section", icon: ph::LIST, text: "## ", line_start: true, back: 0 },
    Snippet { key: "insert.task", icon: ph::CHECK_SQUARE, text: "- [ ] ", line_start: true, back: 0 },
    Snippet { key: "insert.choice_short", icon: ph::RADIO_BUTTON, text: "- ( ) ", line_start: true, back: 0 },
    // Champ : on tape d'abord son nom, devant les accolades.
    Snippet { key: "insert.field", icon: ph::TEXTBOX, text: "-  {}", line_start: true, back: 3 },
    Snippet { key: "insert.note", icon: ph::NOTE, text: " {}", line_start: false, back: 1 },
    Snippet { key: "insert.noprint", icon: ph::EYE_SLASH, text: " <!-- noprint -->", line_start: false, back: 0 },
    // Compter un choix dans l'avancement (` <!-- nocount -->` s'écrit à la main pour l'inverse).
    Snippet { key: "insert.count", icon: ph::PERCENT, text: " <!-- count -->", line_start: false, back: 0 },
    Snippet { key: "insert.rule", icon: ph::MINUS, text: "---", line_start: true, back: 0 },
];

/// Largeur de l'aperçu de la page.
const PREVIEW_WIDTH: f32 = 400.0;

pub fn show(app: &mut App, ui: &mut egui::Ui, now: f64) {
    let lang = app.lang.clone();
    let i = app.active;
    let id = egui::Id::new(("rcl_text", app.docs[i].id));
    // Aperçu à droite (si demandé) : la ligne du curseur est cadrée, un clic y place le curseur.
    if !app.settings.hide_text_preview {
        let cursor_line = app.text_cursor.map(|c| c.0);
        let mut clicked = None;
        panes::side_column(ui, "rcl_text_preview", Side::Right, Width::Fixed(PREVIEW_WIDTH), tk::BG_PANEL, |ui| {
            let fit = page::fit_scale(ui.available_width(), &app.settings.page);
            header(ui, &lang.t("text.preview"), "", &lang.tf("text.preview_info", &[("page", &(app.current_page + 1).to_string()), ("total", &app.page_count.max(1).to_string()), ("pct", &format!("{:.0}", fit / page::ACTUAL * 100.0))]));
            let opts = PageOpts {
                mode: PageMode::Preview,
                view: crate::layout::ViewMode::Paged,
                setup: app.settings.page,
                scale: fit,
                search: "",
                cursor_line,
                scroll_to_line: app.preview_follow.take(),
                scroll_to_page: None,
                id: egui::Id::new(("rcl_preview", app.docs[i].id)),
                can_lock: false,
            };
            let mut copy = app.docs[i].doc.clone();
            let out = page::view(ui, &mut copy, None, &opts, &lang, &mut app.edit_state);
            app.current_page = out.current_page;
            app.page_count = out.pages;
            clicked = out.select;
        });
        if let Some(line) = clicked {
            move_cursor_to_line(ui.ctx(), id, &markdown::write(&app.docs[i].doc).replace("\r\n", "\n"), line);
        }
    }
    let open = &mut app.docs[i];
    // Le champ travaille avec des fins de ligne `\n` ; celles du fichier sont remises à l'écriture.
    let newline = open.doc.newline.clone();
    let mut text = markdown::write(&open.doc).replace("\r\n", "\n");
    let file = open.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let eol = if newline == "\r\n" { "CRLF" } else { "LF" };
    let pos = app.text_cursor.map(|(l, c)| lang.tf("text.position", &[("line", &(l + 1).to_string()), ("col", &(c + 1).to_string())])).unwrap_or_default();
    header(ui, &lang.t("text.markdown"), &format!("{file} · UTF-8 · {eol}"), &pos);

    let font = Text::Mono.font();
    // Pas de retour à la ligne : une rangée = une ligne du fichier (numéros justes, comme un
    // éditeur de code ; la zone défile horizontalement).
    let mut layouter = |ui: &egui::Ui, text: &str, _wrap: f32| {
        let mut job = LayoutJob::default();
        for (range, role) in spans(text) {
            job.append(&text[range], 0.0, format(role, font.clone()));
        }
        job.wrap.max_width = f32::INFINITY;
        ui.fonts(|f| f.layout_job(job))
    };
    let mut changed = false;
    let mut cursor = None;
    egui::ScrollArea::both().id_salt(("rcl_text_scroll", open.id)).auto_shrink([false, false]).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            // Gouttière des numéros de ligne (le texte ne passe pas à la ligne : une rangée = une ligne).
            let rows = text.lines().count().max(1) + usize::from(text.ends_with('\n'));
            let row_h = ui.fonts(|f| f.row_height(&font));
            let (gutter, _) = ui.allocate_exact_size(egui::vec2(38.0, rows as f32 * row_h + 8.0), egui::Sense::hover());
            for r in 0..rows {
                let y = gutter.top() + 4.0 + r as f32 * row_h + row_h / 2.0;
                ui.painter().text(egui::pos2(gutter.right() - 8.0, y), egui::Align2::RIGHT_CENTER, (r + 1).to_string(), Text::MonoSmall.font(), tk::SLIDER_OFF);
            }
            let edit = egui::TextEdit::multiline(&mut text).id(id).code_editor().desired_width(f32::INFINITY).desired_rows(rows.max(24)).lock_focus(true).frame(false).layouter(&mut layouter);
            let output = edit.show(ui);
            changed = output.response.changed();
            if let Some(range) = output.cursor_range {
                cursor = Some(range.primary.ccursor.index);
            }
        });
    });
    // Insertion demandée par le panneau de droite (au curseur).
    if let Some(k) = app.text_insert.take() {
        if let Some(sn) = SNIPPETS.get(k) {
            insert_at_cursor(ui.ctx(), id, &mut text, sn);
            changed = true;
        }
    }
    if let Some(c) = cursor {
        let before: String = text.chars().take(c).collect();
        let line = before.matches('\n').count();
        let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count());
        if app.text_cursor.map(|t| t.0) != Some(line) {
            app.preview_follow = Some(line);
        }
        app.text_cursor = Some((line, col));
    }
    if changed {
        let source = if newline == "\r\n" { text.replace('\n', "\r\n") } else { text };
        open.doc = markdown::parse(&source);
        // Un texte d'une seule ligne ne dit rien de la fin de ligne : celle du fichier reste.
        open.doc.newline = newline;
        open.touch(now);
    }
}

/// En-tête de 32 d'un volet : titre en surtitre et fichier en mono à gauche, information en
/// mono à droite.
fn header(ui: &mut egui::Ui, title: &str, file: &str, info: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::hover());
    let p = ui.painter();
    let t = p.text(egui::pos2(rect.left() + tk::SPACE_3, rect.center().y), egui::Align2::LEFT_CENTER, title.to_uppercase(), Text::Overline.font(), tk::TEXT_SECONDARY);
    p.text(egui::pos2(t.right() + tk::SPACE_3, rect.center().y), egui::Align2::LEFT_CENTER, file, Text::MonoSmall.font(), tk::TEXT_MUTED);
    p.text(egui::pos2(rect.right() - tk::SPACE_3, rect.center().y), egui::Align2::RIGHT_CENTER, info, Text::MonoSmall.font(), tk::TEXT_MUTED);
    p.hline(rect.x_range(), rect.bottom(), egui::Stroke::new(1.0, tk::BORDER));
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

/// Insère un extrait au curseur (au début d'une nouvelle ligne si besoin), puis place le
/// curseur là où l'on tape ensuite.
fn insert_at_cursor(ctx: &egui::Context, id: egui::Id, text: &mut String, sn: &Snippet) {
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let chars = text.chars().count();
    let at = state.cursor.char_range().map(|r| r.primary.index.min(chars)).unwrap_or(chars);
    let byte = text.char_indices().nth(at).map(|(b, _)| b).unwrap_or(text.len());
    let mid_line = byte > 0 && !text[..byte].ends_with('\n');
    let piece = if sn.line_start && mid_line { format!("\n{}", sn.text) } else { sn.text.to_string() };
    text.insert_str(byte, &piece);
    let cursor = at + piece.chars().count() - sn.back;
    state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(cursor))));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

/// Place le curseur au début de la ligne `line` (clic dans l'aperçu).
fn move_cursor_to_line(ctx: &egui::Context, id: egui::Id, text: &str, line: usize) {
    let at: usize = text.split('\n').take(line).map(|l| l.chars().count() + 1).sum();
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(at.min(text.chars().count())))));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}
