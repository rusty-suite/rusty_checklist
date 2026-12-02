//! Vue « papier » d'une checklist : une feuille continue, ou des pages au format choisi
//! (voir `layout`). Les tailles sont en points et mises à l'échelle de l'écran : ce qui est
//! affiché correspond à ce qui sera imprimé (format, marges, retours à la ligne, sauts de
//! page). Les cases et les notes restent modifiables directement sur la page.
//!
//! Couleurs : celles de l'impression (texte foncé sur papier blanc), pas celles du thème
//! sombre de l'interface, puisque la page montre le résultat imprimé.

use super::state_color;
use crate::app::App;
use crate::layout::{self, metrics as m, Block, ViewMode};
use crate::model::{Item, ItemKind, LineKind, State};
use egui::{Color32, FontId, Pos2, Rect, Stroke, Vec2};
use rusty_ui::Text;
use std::sync::Arc;

const PAPER: Color32 = Color32::WHITE;
const INK: Color32 = Color32::from_rgb(0x1d, 0x23, 0x30);
const INK_MUTED: Color32 = Color32::from_rgb(0x6b, 0x72, 0x80);
const RULE: Color32 = Color32::from_rgb(0xd9, 0xdd, 0xe4);
/// Écart entre deux pages à l'écran (pixels).
const PAGE_GAP: f32 = 18.0;

/// Police du texte de la page, à la taille voulue (points × échelle).
fn font(style: Text, size: f32) -> FontId {
    FontId { size, family: style.font().family }
}

/// Un bloc mis en forme à une échelle donnée (partagé avec l'export PDF : à l'échelle 1,
/// les positions des caractères sont en points).
pub struct Laid {
    pub line: usize,
    /// Hauteur en points (espacements compris).
    pub height: f32,
    pub keep_with_next: bool,
    pub kind: Shape,
}

pub enum Shape {
    Heading { galley: Arc<egui::Galley>, space_before: f32 },
    Item { item: Item, label: Arc<egui::Galley>, note: Option<Arc<egui::Galley>>, indent: f32 },
    Text(Arc<egui::Galley>),
    Rule,
    Blank,
}

/// Met en forme une ligne à l'échelle `s` (pixels par point) pour une largeur utile `w` (points).
pub fn lay(ctx: &egui::Context, kind: &LineKind, raw: &str, line: usize, w: f32, s: f32) -> Option<Laid> {
    let galley = |text: &str, style: Text, size: f32, color: Color32, width: f32| -> Arc<egui::Galley> {
        let mut job = super::inline(text, style, color);
        for section in &mut job.sections {
            section.format.font_id.size = size * s;
        }
        job.wrap.max_width = width * s;
        ctx.fonts(|f| f.layout_job(job))
    };
    let px_to_pt = |px: f32| px / s;
    let laid = match kind {
        LineKind::Heading { level, text, .. } => {
            let (style, size) = match level {
                1 => (Text::Title, m::TITLE),
                2 => (Text::Heading, m::HEADING_2),
                _ => (Text::BodyStrong, m::HEADING_3),
            };
            let space_before = if *level <= 2 { m::SPACE_BEFORE_MAJOR } else { m::SPACE_BEFORE_MINOR };
            let g = galley(text, style, size, INK, w);
            Laid { line, height: space_before + px_to_pt(g.size().y) + m::SPACE_AFTER, keep_with_next: true, kind: Shape::Heading { galley: g, space_before } }
        }
        LineKind::Item(it) => {
            let indent = it.prefix.chars().take_while(|c| c.is_whitespace()).count() as f32 * 6.0;
            let after_box = w - indent - m::BOX - m::BOX_GAP;
            let (label_w, note_w) = match it.kind {
                ItemKind::Field => (after_box * 0.4, after_box * 0.6 - m::BOX_GAP),
                _ => (after_box * (1.0 - m::NOTE_SHARE) - m::BOX_GAP, after_box * m::NOTE_SHARE),
            };
            let state = it.kind.state(&it.note);
            let color = if matches!(state, State::Done | State::Cancel) && it.kind != ItemKind::Field { INK_MUTED } else { INK };
            let style = if it.kind == ItemKind::Field { Text::BodyStrong } else { Text::Body };
            let label = galley(&it.label, style, m::BODY, color, label_w);
            let note = (!it.note.is_empty()).then(|| galley(&it.note, Text::Body, m::SMALL, INK_MUTED, note_w));
            let h = px_to_pt(label.size().y).max(note.as_ref().map_or(0.0, |n| px_to_pt(n.size().y))).max(m::BOX + 2.0);
            Laid { line, height: h + m::SPACE_AFTER, keep_with_next: false, kind: Shape::Item { item: it.clone(), label, note, indent } }
        }
        LineKind::Text | LineKind::TableRow | LineKind::Code => {
            if matches!(kind, LineKind::TableRow) && raw.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                return None;
            }
            let (style, size) = if matches!(kind, LineKind::Text) { (Text::Body, m::BODY) } else { (Text::MonoSmall, m::SMALL) };
            let g = galley(raw.trim_end(), style, size, INK, w);
            Laid { line, height: px_to_pt(g.size().y) + m::SPACE_AFTER, keep_with_next: false, kind: Shape::Text(g) }
        }
        LineKind::Rule => Laid { line, height: 10.0, keep_with_next: false, kind: Shape::Rule },
        LineKind::Blank => Laid { line, height: m::BLANK, keep_with_next: false, kind: Shape::Blank },
    };
    Some(laid)
}

/// Mesure les lignes en points (échelle 1) et les découpe en pages : (blocs, pages).
/// `printable` : seulement les lignes imprimées ; `paged` : découpage au format du papier.
pub fn measure(ctx: &egui::Context, doc: &crate::model::Document, setup: &layout::PageSetup, printable: bool, paged: bool) -> (Vec<Block>, Vec<Vec<usize>>) {
    let (cw, ch) = setup.content_pt();
    let lines: Vec<usize> = if printable { crate::export::printable(doc) } else { (0..doc.lines.len()).collect() };
    let blocks: Vec<Block> = lines
        .iter()
        .filter_map(|&i| lay(ctx, &doc.lines[i].kind, &doc.lines[i].raw, i, cw, 1.0))
        .map(|l| Block { line: l.line, height: l.height, keep_with_next: l.keep_with_next })
        .collect();
    let pages = if paged { layout::paginate(&blocks, ch) } else { vec![(0..blocks.len()).collect()] };
    (blocks, pages)
}

/// Affiche la checklist active en pages (ou en feuille continue).
pub fn show(app: &mut App, ui: &mut egui::Ui, now: f64) {
    let setup = app.settings.page;
    let mode = app.settings.view;
    let lang = app.lang.clone();
    let Some(open) = app.docs.get_mut(app.active) else { return };
    let (pw, ph) = setup.page_pt();
    let margin = setup.margin_pt();
    let (cw, _) = setup.content_pt();
    // Échelle : la feuille tient dans la largeur disponible (au plus 1,6 × la taille réelle).
    let s = ((ui.available_width() - 2.0 * PAGE_GAP) / pw).clamp(0.35, 1.6);
    let (blocks, pages) = measure(ui.ctx(), &open.doc, &setup, setup.print_preview, mode == ViewMode::Paged);
    let total_pages = pages.len();
    let mut edited = false;
    for (page_no, page) in pages.iter().enumerate() {
        let content_h = page.iter().map(|&b| blocks[b].height).sum::<f32>();
        let sheet_h = if mode == ViewMode::Paged { ph } else { content_h + 2.0 * margin };
        let size = Vec2::new(pw * s, sheet_h * s);
        ui.add_space(PAGE_GAP / 2.0);
        let (sheet, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), size.y), egui::Sense::hover());
        let sheet = Rect::from_center_size(sheet.center(), size);
        let painter = ui.painter_at(sheet.expand(8.0));
        painter.rect_filled(sheet.translate(Vec2::new(2.0, 3.0)), 2.0, Color32::from_black_alpha(90));
        painter.rect_filled(sheet, 2.0, PAPER);
        let origin = sheet.min + Vec2::splat(margin * s);
        let mut y = 0.0;
        for &b in page {
            let line = blocks[b].line;
            // Mise en forme à l'échelle de l'écran pour le dessin (mêmes largeurs en points).
            let Some(laid) = lay(ui.ctx(), &open.doc.lines[line].kind, &open.doc.lines[line].raw, line, cw, s) else { continue };
            let top = origin + Vec2::new(0.0, y * s);
            if draw(ui, &painter, top, s, cw, &laid, &lang, &mut open.doc) {
                edited = true;
            }
            y += blocks[b].height;
        }
        if mode == ViewMode::Paged {
            let footer = lang.tf("view.page_of", &[("page", &(page_no + 1).to_string()), ("total", &total_pages.to_string())]);
            painter.text(Pos2::new(sheet.center().x, sheet.bottom() - margin * s * 0.5), egui::Align2::CENTER_CENTER, footer, font(Text::Caption, m::SMALL * s), INK_MUTED);
        }
    }
    ui.add_space(PAGE_GAP);
    if edited {
        open.touch(now);
    }
}

/// Dessine un bloc ; renvoie `true` si la checklist a été modifiée (case, note).
#[allow(clippy::too_many_arguments)]
fn draw(ui: &mut egui::Ui, painter: &egui::Painter, top: Pos2, s: f32, w: f32, laid: &Laid, lang: &crate::lang::Lang, doc: &mut crate::model::Document) -> bool {
    match &laid.kind {
        Shape::Heading { galley, space_before } => {
            painter.galley(top + Vec2::new(0.0, space_before * s), galley.clone(), INK);
            false
        }
        Shape::Text(g) => {
            painter.galley(top, g.clone(), INK);
            false
        }
        Shape::Rule => {
            let y = top.y + 5.0 * s;
            painter.line_segment([Pos2::new(top.x, y), Pos2::new(top.x + w * s, y)], Stroke::new(1.0, RULE));
            false
        }
        Shape::Blank => false,
        Shape::Item { item, label, note, indent } => {
            let mut changed = false;
            let x0 = top.x + indent * s;
            let state = item.kind.state(&item.note);
            let line = laid.line;
            if item.kind != ItemKind::Field {
                // Case d'état : clic = état suivant, clic droit = choix.
                let r = Rect::from_min_size(Pos2::new(x0, top.y + 1.0 * s), Vec2::splat(m::BOX * s));
                let resp = ui.interact(r, ui.id().with(("page_box", line)), egui::Sense::click()).on_hover_text(lang.t(state.key()));
                let round = matches!(item.kind, ItemKind::Choice(_));
                let radius = if round { m::BOX * s / 2.0 } else { 2.0 * s };
                if state == State::Todo {
                    painter.rect_stroke(r, radius, Stroke::new(1.2 * s.max(0.8), INK_MUTED), egui::StrokeKind::Inside);
                } else {
                    painter.rect_filled(r, radius, state_color(state));
                    let mark = match state {
                        State::Progress => "…",
                        State::Done | State::Ok => "✓",
                        _ => "✕",
                    };
                    painter.text(r.center(), egui::Align2::CENTER_CENTER, mark, font(Text::LabelStrong, m::SMALL * s), Color32::WHITE);
                }
                if resp.clicked() {
                    doc.edit_item(line, |x| x.kind = x.kind.cycled());
                    changed = true;
                }
            }
            let label_x = x0 + if item.kind == ItemKind::Field { 0.0 } else { (m::BOX + m::BOX_GAP) * s };
            painter.galley(Pos2::new(label_x, top.y), label.clone(), INK);
            // Note (ou valeur du champ) : colonne de droite, modifiable sur place.
            let after_box = w - indent - m::BOX - m::BOX_GAP;
            let note_w = if item.kind == ItemKind::Field { after_box * 0.6 - m::BOX_GAP } else { after_box * m::NOTE_SHARE };
            let note_x = top.x + (w - note_w) * s;
            let note_h = note.as_ref().map_or(m::BODY * 1.3, |n| n.size().y / s).max(m::BODY * 1.3);
            let note_rect = Rect::from_min_size(Pos2::new(note_x, top.y), Vec2::new(note_w * s, note_h * s));
            let mut text = item.note.clone();
            let id = ui.id().with(("page_note", line));
            let editing = ui.memory(|mem| mem.has_focus(id));
            if editing || item.note.is_empty() {
                // Champ discret sur la page (pointillé quand il est vide, comme à remplir à la main).
                let hint = if item.kind == ItemKind::Field { lang.t("list.field_hint") } else { lang.t("list.note_hint") };
                let edit = egui::TextEdit::singleline(&mut text)
                    .id(id)
                    .font(font(Text::Body, m::SMALL * s))
                    .text_color(INK)
                    .frame(false)
                    .hint_text(egui::RichText::new(hint).color(Color32::from_rgb(0xb0, 0xb6, 0xc0)).size(m::SMALL * s))
                    .desired_width(note_w * s)
                    .char_limit(2000);
                ui.put(note_rect, edit);
                if !editing {
                    let y = note_rect.bottom() - 1.0;
                    painter.line_segment([Pos2::new(note_rect.left(), y), Pos2::new(note_rect.right(), y)], Stroke::new(0.8, RULE));
                }
            } else if let Some(g) = note {
                painter.galley(note_rect.min, g.clone(), INK_MUTED);
                // Clic sur une note écrite : elle passe en modification.
                if ui.interact(note_rect, id.with("click"), egui::Sense::click()).clicked() {
                    ui.memory_mut(|mem| mem.request_focus(id));
                }
            }
            if text != item.note {
                doc.edit_item(line, |x| x.note = text);
                changed = true;
            }
            changed
        }
    }
}
