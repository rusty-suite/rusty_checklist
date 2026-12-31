//! Vue « papier » d'une checklist : une feuille continue, ou des pages au format choisi
//! (voir `layout`). Les tailles sont en points et mises à l'échelle du zoom : ce qui est
//! affiché correspond à ce qui sera imprimé (format, marges, retours à la ligne, sauts de
//! page).
//!
//! Trois usages de la même feuille (`PageMode`) :
//! - **Remplir** : cases et notes modifiables sur place, clic sur une ligne pour la choisir ;
//! - **Éditer** : poignée ⋮⋮ pour déplacer une ligne, texte de la ligne choisie modifiable
//!   sur place, barre « + » pour insérer dessous, lignes non imprimées estompées ;
//! - **Aperçu** (mode Texte) : lecture seule, la ligne du curseur est cadrée en orange et un
//!   clic renvoie la ligne touchée.
//!
//! Couleurs : celles de l'impression (jetons `paper`, `ink`…), pas celles du thème sombre.

use super::state_color;
use crate::editor::{self, LineType};
use crate::layout::{self, metrics as m, Block, ViewMode};
use crate::model::{Document, Item, ItemKind, LineKind, State};
use egui::{FontId, Pos2, Rect, Stroke, Vec2};
use rusty_ui::page_editor as pe;
use rusty_ui::{tokens as tk, Text};
use std::sync::Arc;

/// Échelle qui correspond à « 100 % » (pixels par point) : une page A4 de 430 px de large,
/// la taille de lecture confortable des maquettes de la suite.
pub const ACTUAL: f32 = 0.72;

/// Mode Éditer : espace ajouté sous la ligne choisie pour la barre « + » (points).
const INSERT_ROOM: f32 = 12.0;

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
    /// Galerie : vignettes en rangées (`per_row` par rangée), légende sous chacune.
    Images { images: Vec<crate::images::ImageRef>, indent: f32, per_row: usize },
}

/// Met en forme une ligne à l'échelle `s` (pixels par point) pour une largeur utile `w` (points).
pub fn lay(ctx: &egui::Context, kind: &LineKind, raw: &str, line: usize, w: f32, s: f32) -> Option<Laid> {
    lay_mode(ctx, kind, raw, line, w, s, false)
}

/// Comme [`lay`], pour l'impression (PDF, aperçu) : une case sans note prend toute la
/// largeur (à l'écran, la place de la note reste libre pour cliquer et en écrire une).
pub fn lay_printed(ctx: &egui::Context, kind: &LineKind, raw: &str, line: usize, w: f32, s: f32) -> Option<Laid> {
    lay_mode(ctx, kind, raw, line, w, s, true)
}

fn lay_mode(ctx: &egui::Context, kind: &LineKind, raw: &str, line: usize, w: f32, s: f32, printed: bool) -> Option<Laid> {
    let galley = |text: &str, style: Text, size: f32, color: egui::Color32, width: f32| -> Arc<egui::Galley> {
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
            let g = galley(text, style, size, tk::INK, w);
            Laid { line, height: space_before + px_to_pt(g.size().y) + m::SPACE_AFTER, keep_with_next: true, kind: Shape::Heading { galley: g, space_before } }
        }
        LineKind::Item(it) => {
            let indent = it.prefix.chars().take_while(|c| c.is_whitespace()).count() as f32 * 6.0;
            let after_box = w - indent - m::BOX - m::BOX_GAP;
            let (label_w, note_w) = match it.kind {
                ItemKind::Field => (after_box * 0.4, after_box * 0.6 - m::BOX_GAP),
                _ if printed && it.note.is_empty() => (after_box, 0.0),
                _ => (after_box * (1.0 - m::NOTE_SHARE) - m::BOX_GAP, after_box * m::NOTE_SHARE),
            };
            let state = it.kind.state(&it.note);
            let color = if matches!(state, State::Done | State::Cancel) && it.kind != ItemKind::Field { tk::INK_MUTED } else { tk::INK };
            let style = if it.kind == ItemKind::Field { Text::BodyStrong } else { Text::Body };
            let label = galley(&it.label, style, m::BODY, color, label_w);
            let images_field = matches!(it.input, crate::model::FieldInput::Images { .. });
            let note = (!it.note.is_empty() && !images_field).then(|| galley(&super::field_input::shown(ctx, it, line), Text::Body, m::SMALL, tk::INK_MUTED, note_w));
            let mut h = px_to_pt(label.size().y).max(note.as_ref().map_or(0.0, |n| px_to_pt(n.size().y))).max(m::BOX + 2.0);
            if let crate::model::FieldInput::Images { icons, .. } = it.input {
                h = h.max(field_images_height(&crate::images::of_field(&it.note), note_w, icons));
            }
            Laid { line, height: h + m::SPACE_AFTER, keep_with_next: false, kind: Shape::Item { item: it.clone(), label, note, indent } }
        }
        LineKind::Text | LineKind::TableRow | LineKind::Code => {
            if matches!(kind, LineKind::TableRow) && raw.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                return None;
            }
            // Commentaire seul (réglage du document…) : invisible, comme en Markdown.
            if matches!(kind, LineKind::Text) && crate::markdown::is_comment_line(raw) {
                return None;
            }
            let (style, size) = if matches!(kind, LineKind::Text) { (Text::Body, m::BODY) } else { (Text::MonoSmall, m::SMALL) };
            let g = galley(raw.trim_end(), style, size, tk::INK, w);
            Laid { line, height: px_to_pt(g.size().y) + m::SPACE_AFTER, keep_with_next: false, kind: Shape::Text(g) }
        }
        LineKind::Rule => Laid { line, height: 10.0, keep_with_next: false, kind: Shape::Rule },
        LineKind::Images { images, indent, .. } => {
            let indent = indent.chars().count() as f32 * 6.0;
            let per_row = (((w - indent + m::THUMB_GAP) / (m::THUMB_W + m::THUMB_GAP)).floor() as usize).max(1);
            let rows = images.len().div_ceil(per_row);
            let height = rows as f32 * (m::THUMB_H + m::CAPTION + m::THUMB_GAP) + m::SPACE_AFTER;
            Laid { line, height, keep_with_next: false, kind: Shape::Images { images: images.clone(), indent, per_row } }
        }
        LineKind::Blank => Laid { line, height: m::BLANK, keep_with_next: false, kind: Shape::Blank },
    };
    Some(laid)
}

/// Mesure les lignes en points (échelle 1) et les découpe en pages : (blocs, pages).
/// `printable` : seulement les lignes imprimées ; `paged` : découpage au format du papier.
/// Lignes montrées sur les feuilles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lines {
    /// Toutes (Éditer, Remplir sans aperçu d'impression).
    All,
    /// Celles qui seront imprimées (PDF, impression, miniatures).
    Printed,
    /// Aperçu d'impression en Remplir : les lignes imprimées et les choix pas encore
    /// répondus (sinon ils disparaissent et ne peuvent plus être remplis).
    PrintedFillable,
}

pub fn measure(ctx: &egui::Context, doc: &Document, setup: &layout::PageSetup, lines: Lines, paged: bool) -> (Vec<Block>, Vec<Vec<usize>>) {
    let (cw, ch) = setup.content_pt();
    let lines_kind = lines;
    let lines: Vec<usize> = match lines {
        Lines::All => (0..doc.lines.len()).collect(),
        Lines::Printed => crate::export::printable(doc),
        Lines::PrintedFillable => crate::export::printable_lines(doc, true),
    };
    let printed = lines_kind == Lines::Printed;
    let blocks: Vec<Block> = lines
        .iter()
        .filter_map(|&i| lay_mode(ctx, &doc.lines[i].kind, &doc.lines[i].raw, i, cw, 1.0, printed))
        .map(|l| {
            let level = match &doc.lines[l.line].kind {
                LineKind::Heading { level, .. } => Some(*level),
                _ => None,
            };
            Block { line: l.line, height: l.height, keep_with_next: l.keep_with_next, level }
        })
        .collect();
    let pages = if paged { layout::paginate(&blocks, ch, doc.keeps_sections()) } else { vec![(0..blocks.len()).collect()] };
    (blocks, pages)
}

/// Échelle qui fait tenir la feuille dans la largeur `avail` (pixels).
pub fn fit_scale(avail: f32, setup: &layout::PageSetup) -> f32 {
    ((avail - 2.0 * tk::PAGE_GAP - 14.0) / setup.page_pt().0).max(0.1)
}

/// Usage de la feuille.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageMode {
    Fill,
    Edit,
    Preview,
}

/// Réglages d'affichage d'une vue des feuilles.
pub struct PageOpts<'a> {
    pub mode: PageMode,
    pub view: ViewMode,
    pub setup: layout::PageSetup,
    /// Pixels par point.
    pub scale: f32,
    /// Recherche : lignes dont le texte contient ces mots surlignées.
    pub search: &'a str,
    /// Ligne cadrée en orange (curseur du mode Texte).
    pub cursor_line: Option<usize>,
    /// Faire défiler jusqu'à cette ligne, ou jusqu'à cette page.
    pub scroll_to_line: Option<usize>,
    pub scroll_to_page: Option<usize>,
    /// Identifiant de la vue (un défilement par document et par usage).
    pub id: egui::Id,
    /// Le verrou d'un mot de passe peut être écrit (liste de ce poste, pas d'un serveur).
    pub can_lock: bool,
}

/// Interaction permise en dessinant une ligne : aucune (aperçu, miniature) ou remplir.
#[derive(Clone, Copy, PartialEq)]
enum Interact {
    No,
    Fill { can_lock: bool },
}

/// Ce qui s'est passé dans la vue.
#[derive(Debug, Default)]
pub struct PageOutput {
    /// Ligne choisie (clic sur la ligne).
    pub select: Option<usize>,
    /// Clic hors de toute ligne (marges, entre les feuilles) : plus rien n'est choisi.
    pub deselect: bool,
    /// Cases, notes ou texte modifiés.
    pub edited: bool,
    /// Barre « + » : insérer sous cette ligne.
    pub insert_after: Option<usize>,
    /// Ligne déplacée à la poignée : (de, avant la ligne).
    pub moved: Option<(usize, usize)>,
    /// Page au centre de la vue, nombre de pages.
    pub current_page: usize,
    pub pages: usize,
    /// Première ligne visible (le plan surligne sa section).
    pub top_line: Option<usize>,
}

/// Glisser d'une ligne en cours (mode Éditer) : ligne prise.
#[derive(Clone, Copy)]
struct Drag(usize);

/// Saisie en cours sur la feuille (mode Éditer) : le texte tapé est gardé tel quel tant que
/// le champ a le focus (un espace final, retiré à l'écriture, ne disparaît pas pendant la frappe).
#[derive(Default)]
pub struct EditState {
    buffer: Option<(usize, String)>,
    /// Ligne dont le champ doit prendre le focus (ligne tout juste ajoutée).
    pub focus: Option<usize>,
}

impl EditState {
    pub fn clear(&mut self) {
        self.buffer = None;
    }
}

/// Affiche les feuilles du document. `selected` : ligne choisie.
pub fn view(ui: &mut egui::Ui, doc: &mut Document, selected: Option<usize>, opts: &PageOpts, lang: &crate::lang::Lang, edit: &mut EditState) -> PageOutput {
    let mut out = PageOutput::default();
    let s = opts.scale;
    let (pw, ph) = opts.setup.page_pt();
    let margin = opts.setup.margin_pt();
    let (cw, _) = opts.setup.content_pt();
    let printable = match opts.mode {
        PageMode::Fill if opts.setup.print_preview => Lines::PrintedFillable,
        PageMode::Fill | PageMode::Edit => Lines::All,
        PageMode::Preview => Lines::Printed,
    };
    let paged = opts.view == ViewMode::Paged || opts.mode == PageMode::Preview;
    let (mut blocks, mut pages) = measure(ui.ctx(), doc, &opts.setup, printable, paged);
    // Éditer : place pour la barre d'insertion sous la ligne choisie (rien ne la recouvre).
    if opts.mode == PageMode::Edit {
        if let Some(b) = blocks.iter_mut().find(|b| Some(b.line) == selected) {
            b.height += INSERT_ROOM;
            if paged {
                pages = layout::paginate(&blocks, opts.setup.content_pt().1, doc.keeps_sections());
            }
        }
    }
    let blocks = blocks;
    out.pages = pages.len();
    // Hauteur de chaque feuille et position de son haut (pixels, dans la zone défilante).
    let sheet_h: Vec<f32> = pages.iter().map(|p| if paged { ph } else { p.iter().map(|&b| blocks[b].height).sum::<f32>() + 2.0 * margin }).collect();
    let mut tops = Vec::with_capacity(pages.len());
    let mut y = tk::PAGE_GAP;
    for h in &sheet_h {
        tops.push(y);
        y += h * s + tk::PAGE_GAP;
    }
    // Ligne → (page, haut en points dans la page) : pour défiler jusqu'à une ligne.
    let line_pos = |line: usize| -> Option<f32> {
        for (pi, page) in pages.iter().enumerate() {
            let mut yy = 0.0;
            for &b in page {
                if blocks[b].line >= line {
                    return Some(tops[pi] + (margin + yy) * s);
                }
                yy += blocks[b].height;
            }
        }
        None
    };
    let avail = ui.available_size();
    let total = Vec2::new((pw * s + 2.0 * tk::PAGE_GAP).max(avail.x - 14.0), y);
    let mut area = egui::ScrollArea::both().id_salt(opts.id).auto_shrink([false, false]);
    if let Some(off) = opts.scroll_to_line.and_then(line_pos) {
        area = area.vertical_scroll_offset((off - tk::PAGE_GAP * 2.0).max(0.0));
    } else if let Some(t) = opts.scroll_to_page.and_then(|p| tops.get(p)) {
        area = area.vertical_scroll_offset((t - tk::PAGE_GAP).max(0.0));
    }
    let needle = opts.search.trim().to_lowercase();
    let drag_id = opts.id.with("drag");
    area.show_viewport(ui, |ui, viewport| {
        // Fond cliquable sous les lignes (elles sont posées par-dessus et gardent leurs clics) :
        // un clic dans une marge ou entre deux feuilles enlève la sélection.
        let (full, background) = ui.allocate_exact_size(total, egui::Sense::click());
        if background.clicked() {
            out.deselect = true;
        }
        let origin_all = full.min;
        let mut gaps: Vec<(f32, usize)> = Vec::new();
        let mut current = None;
        for (pi, page) in pages.iter().enumerate() {
            let top = tops[pi];
            let bottom = top + sheet_h[pi] * s;
            if current.is_none() && bottom > viewport.center().y {
                current = Some(pi);
            }
            if bottom < viewport.min.y || top > viewport.max.y {
                continue;
            }
            let left = (total.x - pw * s) / 2.0;
            let sheet = Rect::from_min_size(origin_all + Vec2::new(left, top), Vec2::new(pw, sheet_h[pi]) * s);
            pe::paper_sheet(ui.painter(), sheet);
            let origin = sheet.min + Vec2::splat(margin * s);
            let mut yy = 0.0;
            for &b in page {
                let line = blocks[b].line;
                let h = blocks[b].height;
                // Même mise en page que la mesure : en aperçu d'impression, une case sans note
                // prend toute la largeur ; dessinée en mise en page d'écran (plus étroite), son
                // texte passait sur plus de lignes que la hauteur mesurée et chevauchait la
                // ligne suivante.
                let laid = if printable == Lines::Printed { lay_printed(ui.ctx(), &doc.lines[line].kind, &doc.lines[line].raw, line, cw, s) } else { lay(ui.ctx(), &doc.lines[line].kind, &doc.lines[line].raw, line, cw, s) };
                let Some(laid) = laid else { continue };
                let top_left = origin + Vec2::new(0.0, yy * s);
                let room = if opts.mode == PageMode::Edit && Some(line) == selected { INSERT_ROOM } else { 0.0 };
                let line_rect = Rect::from_min_size(top_left, Vec2::new(cw * s, (h - room) * s));
                if out.top_line.is_none() && line_rect.bottom() > viewport.min.y + origin_all.y {
                    out.top_line = Some(line);
                }
                gaps.push((line_rect.top(), line));
                block(ui, doc, &laid, line_rect, selected, opts, &needle, lang, edit, &mut out, drag_id);
                yy += h;
            }
            if let Some(&(_, last)) = gaps.last() {
                gaps.push((origin.y + yy * s, last + 1));
            }
            if paged {
                let footer = lang.tf("view.page_of", &[("page", &(pi + 1).to_string()), ("total", &pages.len().to_string())]);
                ui.painter().text(Pos2::new(sheet.right() - margin * s, sheet.bottom() - margin * s * 0.5), egui::Align2::RIGHT_CENTER, footer, font(Text::Caption, m::SMALL * s), tk::INK_MUTED);
            }
        }
        out.current_page = current.unwrap_or(0);
        // Glisser une ligne : trait teal à l'endroit où elle tombera, appliqué au relâchement.
        if let Some(Drag(from)) = ui.ctx().data(|d| d.get_temp::<Drag>(drag_id)) {
            let pointer = ui.ctx().pointer_interact_pos();
            if let Some(p) = pointer {
                let target = gaps.iter().min_by(|a, b| (a.0 - p.y).abs().total_cmp(&(b.0 - p.y).abs())).copied();
                if let Some((gy, before)) = target {
                    let x0 = origin_all.x + (total.x - pw * s) / 2.0 + margin * s;
                    ui.painter().line_segment([Pos2::new(x0, gy), Pos2::new(x0 + cw * s, gy)], Stroke::new(2.0, tk::ACCENT_TEAL));
                    if ui.input(|i| i.pointer.any_released()) {
                        out.moved = Some((from, before));
                        ui.ctx().data_mut(|d| d.remove::<Drag>(drag_id));
                    }
                }
            }
            if !ui.input(|i| i.pointer.any_down()) {
                ui.ctx().data_mut(|d| d.remove::<Drag>(drag_id));
            }
        }
    });
    out
}

/// Dessine une ligne et gère ses interactions selon le mode.
#[allow(clippy::too_many_arguments)]
fn block(ui: &mut egui::Ui, doc: &mut Document, laid: &Laid, rect: Rect, selected: Option<usize>, opts: &PageOpts, needle: &str, lang: &crate::lang::Lang, edit: &mut EditState, out: &mut PageOutput, drag_id: egui::Id) {
    let line = laid.line;
    let s = opts.scale;
    let is_selected = selected == Some(line);
    // Toute la ligne réagit d'abord ; la case et la note, ajoutées ensuite, passent devant.
    let hit = ui.interact(rect, opts.id.with(("line", line)), egui::Sense::click());
    if hit.clicked() {
        out.select = Some(line);
    }
    let noprint = editor::view(doc, line).is_some_and(|v| v.noprint);
    let painter = ui.painter().clone();
    if opts.mode == PageMode::Edit {
        if is_selected {
            painter.rect_filled(rect.expand2(Vec2::new(6.0, 1.0)), 3.0, tk::PAPER_EDIT);
        } else if hit.hovered() {
            painter.rect_filled(rect.expand2(Vec2::new(6.0, 1.0)), 3.0, tk::PAPER_HOVER);
        }
        // Poignée dans la marge : glisser pour déplacer la ligne.
        let handle = pe::paper_handle(ui, opts.id.with(("handle", line)), Pos2::new(rect.left() - 14.0 * s.max(0.6), rect.top() + 7.0 * s), 12.0);
        if handle.drag_started() {
            ui.ctx().data_mut(|d| d.insert_temp(drag_id, Drag(line)));
            out.select = Some(line);
        }
    }
    if !needle.is_empty() && line_text(doc, line).to_lowercase().contains(needle) {
        painter.rect_filled(rect.expand2(Vec2::new(4.0, 0.0)), 2.0, tk::WARNING.gamma_multiply(0.25));
    }
    let mut p = painter.clone();
    if noprint && opts.mode == PageMode::Edit {
        p.set_opacity(0.55);
    }
    let editing_here = opts.mode == PageMode::Edit && is_selected && editor::view(doc, line).is_some_and(|v| v.ty.has_text() && v.ty != LineType::Raw);
    if !editing_here {
        let interact = if opts.mode == PageMode::Fill { Interact::Fill { can_lock: opts.can_lock } } else { Interact::No };
        if draw(ui, &p, rect.min, s, rect.width() / s, laid, lang, doc, interact) {
            out.edited = true;
        }
    } else if inline_edit(ui, doc, line, rect, s, lang, edit) {
        out.edited = true;
    }
    if is_selected && opts.mode != PageMode::Preview {
        pe::paper_selection(ui.painter(), rect, 6.0);
    }
    if opts.cursor_line == Some(line) {
        ui.painter().rect_stroke(rect.expand2(Vec2::new(6.0, 2.0)), 3.0, Stroke::new(1.5, tk::ACCENT_RUST), egui::StrokeKind::Outside);
    }
    if opts.mode == PageMode::Edit && is_selected {
        let y = rect.bottom() + INSERT_ROOM * s / 2.0;
        if pe::insert_bar(ui, opts.id.with(("insert", line)), rect.left(), rect.right() + 4.0, y).clicked() {
            out.insert_after = Some(line);
        }
        // Mention « en édition » dans le cadre, à droite (jamais sur la ligne du dessus).
        let tag = lang.t("editor.editing_tag");
        ui.painter().text(Pos2::new(rect.right(), rect.top() + 6.0 * s), egui::Align2::RIGHT_CENTER, tag, font(Text::LabelStrong, 7.0 * s.max(0.9)), tk::ACCENT_TEAL);
    }
}

/// Hauteur (points) des images d'un champ dans sa colonne de valeur (largeur `w`).
pub fn field_images_height(refs: &[crate::images::ImageRef], w: f32, icons: bool) -> f32 {
    if refs.is_empty() {
        return 0.0;
    }
    if icons {
        return refs.len() as f32 * m::SMALL * 1.5;
    }
    let per_row = (((w + m::THUMB_GAP) / (m::THUMB_W + m::THUMB_GAP)).floor() as usize).max(1);
    refs.len().div_ceil(per_row) as f32 * (m::THUMB_H + m::CAPTION + m::THUMB_GAP)
}

/// Images d'un champ dessinées dans sa colonne (`area` en pixels) : vignettes, ou icône et
/// nom (`icons`). `remove` : bouton « × » au survol (mode Remplir) ; renvoie l'image retirée.
fn draw_field_images(ui: &mut egui::Ui, painter: &egui::Painter, area: Rect, refs: &[crate::images::ImageRef], icons: bool, s: f32, remove: Option<(&crate::lang::Lang, egui::Id)>) -> Option<String> {
    let mut removed = None;
    let per_row = if icons { 1 } else { (((area.width() / s + m::THUMB_GAP) / (m::THUMB_W + m::THUMB_GAP)).floor() as usize).max(1) };
    for (k, im) in refs.iter().enumerate() {
        let cell = if icons {
            Rect::from_min_size(area.min + Vec2::new(0.0, k as f32 * m::SMALL * 1.5 * s), Vec2::new(area.width(), m::SMALL * 1.4 * s))
        } else {
            let (row, col) = (k / per_row, k % per_row);
            Rect::from_min_size(area.min + Vec2::new(col as f32 * (m::THUMB_W + m::THUMB_GAP) * s, row as f32 * (m::THUMB_H + m::CAPTION + m::THUMB_GAP) * s), Vec2::new(m::THUMB_W * s, m::THUMB_H * s))
        };
        if icons {
            let name = if im.alt.trim().is_empty() { im.src.rsplit('/').next().unwrap_or(&im.src).to_string() } else { im.alt.trim().to_string() };
            painter.text(cell.left_center(), egui::Align2::LEFT_CENTER, format!("{}  {name}", rusty_ui::icons::phosphor::IMAGE), font(Text::Body, m::SMALL * s), tk::INK);
        } else {
            draw_thumb(painter, cell, im, s);
        }
        if let Some((lang, id)) = remove {
            // Bouton montré quand le pointeur est SUR la vignette (sa position), pas quand la
            // vignette est « survolée » : sinon le bouton, une fois dessiné, prenait le survol,
            // la vignette ne l'était plus, le bouton disparaissait… et la croix clignotait.
            if ui.rect_contains_pointer(cell) {
                let b = Rect::from_min_size(Pos2::new(cell.right() - 14.0 * s.max(0.8), cell.top()), Vec2::splat(14.0 * s.max(0.8)));
                let r = ui.interact(b, id.with(("img_rm", k)), egui::Sense::click()).on_hover_text(lang.t("images.remove"));
                ui.painter().rect_filled(b, 3.0, if r.hovered() { tk::DANGER } else { tk::INK_MUTED });
                ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, "×", font(Text::LabelStrong, 9.0 * s.max(0.8)), tk::PAPER);
                if r.clicked() {
                    removed = Some(im.src.clone());
                }
            }
        }
    }
    removed
}

/// Vignette d'une image : ajustée dans sa case sans déformation, légende dessous ;
/// cadre et nom du fichier tant qu'elle se charge ou si elle est introuvable.
fn draw_thumb(painter: &egui::Painter, cell: Rect, im: &crate::images::ImageRef, s: f32) {
    let caption = if im.alt.trim().is_empty() { im.src.rsplit('/').next().unwrap_or(&im.src).to_string() } else { im.alt.trim().to_string() };
    match crate::image_store::look(painter.ctx(), &im.src) {
        crate::image_store::Look::Ready(tex, size) => {
            let k = (cell.width() / size.x).min(cell.height() / size.y);
            let r = Rect::from_center_size(cell.center(), size * k);
            painter.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), egui::Color32::WHITE);
        }
        look => {
            painter.rect_filled(cell, 3.0 * s, tk::PAPER_RULE.gamma_multiply(0.35));
            painter.rect_stroke(cell, 3.0 * s, Stroke::new(1.0, tk::PAPER_RULE), egui::StrokeKind::Inside);
            let mark = if matches!(look, crate::image_store::Look::Loading) { "…" } else { "?" };
            painter.text(cell.center(), egui::Align2::CENTER_CENTER, mark, font(Text::BodyStrong, 14.0 * s), tk::INK_MUTED);
        }
    }
    let at = Pos2::new(cell.center().x, cell.bottom() + m::CAPTION * s * 0.55);
    let max_chars = ((cell.width() / (4.6 * s)) as usize).max(6);
    let shown: String = if caption.chars().count() > max_chars { caption.chars().take(max_chars - 1).chain(std::iter::once('…')).collect() } else { caption };
    painter.text(at, egui::Align2::CENTER_CENTER, shown, font(Text::Caption, 7.5 * s), tk::INK_MUTED);
}

/// Texte d'une ligne (recherche).
fn line_text(doc: &Document, line: usize) -> String {
    match doc.lines.get(line).map(|l| &l.kind) {
        Some(LineKind::Heading { text, .. }) => text.clone(),
        Some(LineKind::Item(it)) => format!("{} {}", it.label, it.note),
        Some(_) => doc.lines[line].raw.clone(),
        None => String::new(),
    }
}

/// Texte de la ligne choisie modifié sur la feuille (mode Éditer).
fn inline_edit(ui: &mut egui::Ui, doc: &mut Document, line: usize, rect: Rect, s: f32, lang: &crate::lang::Lang, edit: &mut EditState) -> bool {
    let Some(v) = editor::view(doc, line) else { return false };
    let size = match v.ty {
        LineType::Title => m::TITLE,
        LineType::Section => m::HEADING_2,
        LineType::Subsection => m::HEADING_3,
        _ => m::BODY,
    };
    let style = if matches!(v.ty, LineType::Title | LineType::Section | LineType::Subsection) || v.ty.is_field() { Text::BodyStrong } else { Text::Body };
    let x = if matches!(v.ty, LineType::Task | LineType::Choice) { (m::BOX + m::BOX_GAP) * s } else { 0.0 };
    let mut text = match &edit.buffer {
        Some((l, b)) if *l == line => b.clone(),
        _ => v.text.clone(),
    };
    // Hauteur du texte, dans la hauteur de la ligne (rien ne déborde sur la suivante).
    let top = if matches!(v.ty, LineType::Title | LineType::Section | LineType::Subsection) { rect.height() - size * 1.3 * s - m::SPACE_AFTER * s } else { 0.0 };
    let field_rect = Rect::from_min_size(rect.min + Vec2::new(x, top.max(0.0)), Vec2::new(rect.width() * 0.62 - x, (size * 1.3 * s).min(rect.height())));
    if matches!(v.ty, LineType::Task | LineType::Choice) {
        let r = Rect::from_min_size(Pos2::new(rect.left(), rect.top() + s), Vec2::splat(m::BOX * s));
        let radius = if v.ty == LineType::Choice { m::BOX * s / 2.0 } else { 2.0 * s };
        ui.painter().rect_stroke(r, radius, Stroke::new(1.2, tk::INK_MUTED), egui::StrokeKind::Inside);
    }
    let id = egui::Id::new(("rcl_inline_edit", line));
    let r = ui.put(
        field_rect,
        egui::TextEdit::singleline(&mut text).id(id).font(font(style, size * s)).text_color(tk::INK).frame(false).margin(egui::Margin::ZERO).hint_text(lang.t("editor.text_hint")).char_limit(2000),
    );
    ui.painter().line_segment([Pos2::new(field_rect.left(), field_rect.bottom()), Pos2::new(field_rect.right(), field_rect.bottom())], Stroke::new(1.0, tk::ACCENT_TEAL));
    if edit.focus == Some(line) {
        r.request_focus();
        edit.focus = None;
    }
    if r.changed() {
        editor::set(doc, line, v.ty, &text, v.noprint);
        edit.buffer = Some((line, text));
        return true;
    }
    if r.lost_focus() {
        edit.buffer = None;
    }
    false
}

/// Dessine un bloc ; renvoie `true` si la checklist a été modifiée (case, note).
/// `interactive` faux : miniature ou aperçu, rien n'est cliquable.
#[allow(clippy::too_many_arguments)]
fn draw(ui: &mut egui::Ui, painter: &egui::Painter, top: Pos2, s: f32, w: f32, laid: &Laid, lang: &crate::lang::Lang, doc: &mut Document, interact: Interact) -> bool {
    let interactive = interact != Interact::No;
    match &laid.kind {
        Shape::Heading { galley, space_before } => {
            painter.galley(top + Vec2::new(0.0, space_before * s), galley.clone(), tk::INK);
            false
        }
        Shape::Text(g) => {
            painter.galley(top, g.clone(), tk::INK);
            false
        }
        Shape::Rule => {
            let y = top.y + 5.0 * s;
            painter.line_segment([Pos2::new(top.x, y), Pos2::new(top.x + w * s, y)], Stroke::new(1.0, tk::PAPER_RULE));
            false
        }
        Shape::Blank => false,
        Shape::Images { images, indent, per_row } => {
            for (k, im) in images.iter().enumerate() {
                let (row, col) = (k / per_row, k % per_row);
                let cell = Rect::from_min_size(
                    Pos2::new(top.x + (indent + col as f32 * (m::THUMB_W + m::THUMB_GAP)) * s, top.y + row as f32 * (m::THUMB_H + m::CAPTION + m::THUMB_GAP) * s),
                    Vec2::new(m::THUMB_W * s, m::THUMB_H * s),
                );
                draw_thumb(painter, cell, im, s);
            }
            false
        }
        Shape::Item { item, label, note, indent } => {
            let mut changed = false;
            let x0 = top.x + indent * s;
            let state = item.kind.state(&item.note);
            let line = laid.line;
            if item.kind != ItemKind::Field {
                // Case d'état : clic = état suivant, clic droit = choix.
                let r = Rect::from_min_size(Pos2::new(x0, top.y + 1.0 * s), Vec2::splat(m::BOX * s));
                let round = matches!(item.kind, ItemKind::Choice(_));
                let radius = if round { m::BOX * s / 2.0 } else { 2.0 * s };
                if state == State::Todo {
                    painter.rect_stroke(r, radius, Stroke::new(1.2 * s.max(0.8), tk::INK_MUTED), egui::StrokeKind::Inside);
                } else {
                    painter.rect_filled(r, radius, state_color(state));
                    let mark = match state {
                        State::Progress => "…",
                        State::Done | State::Ok => "✓",
                        _ => "✕",
                    };
                    painter.text(r.center(), egui::Align2::CENTER_CENTER, mark, font(Text::LabelStrong, m::SMALL * s), tk::PAPER);
                }
                if interactive {
                    let resp = ui.interact(r, ui.id().with(("page_box", line)), egui::Sense::click()).on_hover_text(lang.t(state.key())).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.clicked() {
                        doc.edit_item(line, |x| x.kind = x.kind.cycled());
                        changed = true;
                    }
                    resp.context_menu(|ui| {
                        for (kind, st) in super::screen::choices(item.kind) {
                            if ui.button(lang.t(st.key())).clicked() {
                                doc.edit_item(line, |x| x.kind = kind);
                                changed = true;
                                ui.close_menu();
                            }
                        }
                    });
                }
            }
            let label_x = x0 + if item.kind == ItemKind::Field { 0.0 } else { (m::BOX + m::BOX_GAP) * s };
            painter.galley(Pos2::new(label_x, top.y), label.clone(), tk::INK);
            // Note (ou valeur du champ) : colonne de droite, modifiable sur place.
            let after_box = w - indent - m::BOX - m::BOX_GAP;
            let note_w = if item.kind == ItemKind::Field { after_box * 0.6 - m::BOX_GAP } else { after_box * m::NOTE_SHARE };
            let note_x = top.x + (w - note_w) * s;
            let note_h = note.as_ref().map_or(m::BODY * 1.3, |n| n.size().y / s).max(m::BODY * 1.3);
            let mut note_rect = Rect::from_min_size(Pos2::new(note_x, top.y), Vec2::new(note_w * s, note_h * s));
            // Date, mot de passe : boutons au bout de la colonne de la valeur.
            let input = super::field_input::input_of(item);
            if let Interact::Fill { can_lock } = interact {
                if input != crate::model::FieldInput::Text {
                    // Boutons à la hauteur d'une ligne de la feuille.
                    let size = (m::BODY * 1.15 * s).max(12.0);
                    let tools_w = super::field_input::width(input, size, can_lock);
                    note_rect.max.x -= tools_w;
                    let tools_rect = Rect::from_min_size(Pos2::new(note_rect.right() + 2.0, top.y), Vec2::new(tools_w, size));
                    let t = ui.allocate_new_ui(egui::UiBuilder::new().max_rect(tools_rect).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                        super::field_input::tools(ui, lang, ("page_tools", line), item, line, size, can_lock)
                    }).inner;
                    if super::field_input::apply(doc, line, t) {
                        changed = true;
                    }
                }
            }
            // Champ « images à joindre » : vignettes dans la colonne de la valeur (pas de texte).
            if let crate::model::FieldInput::Images { icons, .. } = input {
                let refs = crate::images::of_field(&item.note);
                let area = Rect::from_min_size(note_rect.min, Vec2::new(note_rect.width(), field_images_height(&refs, note_w, icons) * s));
                if refs.is_empty() {
                    let y = note_rect.bottom() - 1.0;
                    painter.line_segment([Pos2::new(note_rect.left(), y), Pos2::new(note_rect.right(), y)], Stroke::new(0.8, tk::PAPER_RULE));
                }
                let remove = interactive.then(|| (lang, ui.id().with(("page_imgs", line))));
                if let Some(src) = draw_field_images(ui, painter, area, &refs, icons, s, remove) {
                    doc.edit_item(line, |x| x.note = super::field_input::without_image(&x.note, &src));
                    changed = true;
                }
                return changed;
            }
            if !interactive {
                match note {
                    Some(g) => painter.galley(note_rect.min, g.clone(), tk::ACCENT_TEAL.gamma_multiply(0.9)),
                    None if item.kind == ItemKind::Field => {
                        let y = note_rect.bottom() - 1.0;
                        painter.line_segment([Pos2::new(note_rect.left(), y), Pos2::new(note_rect.right(), y)], Stroke::new(0.8, tk::PAPER_RULE));
                    }
                    None => {}
                }
                return false;
            }
            let mut text = item.note.clone();
            let id = ui.id().with(("page_note", line));
            // Note écrite cliquée à l'image précédente : son champ est dessiné maintenant, et
            // ne reçoit le focus qu'une fois dessiné (voir plus bas). Donner le focus à un champ
            // pas encore dessiné fait planter l'accessibilité (AccessKit : « Focused id … is
            // not in the node list »), le programme se fermait.
            let open_key = egui::Id::new("rcl_page_note_open");
            let opening = ui.data(|d| d.get_temp::<egui::Id>(open_key)) == Some(id);
            let editing = ui.memory(|mem| mem.has_focus(id)) || opening;
            // Mot de passe verrouillé : affiché masqué, jamais en saisie.
            let locked = super::field_input::locked(item);
            if (editing || item.note.is_empty()) && !locked {
                // Champ discret sur la page (pointillé quand il est vide, comme à remplir à la main).
                let hint = if item.kind == ItemKind::Field { lang.t("list.field_hint") } else { lang.t("list.note_hint") };
                let edit = egui::TextEdit::singleline(&mut text)
                    .id(id)
                    .font(font(Text::Body, m::SMALL * s))
                    .text_color(tk::INK)
                    .frame(false)
                    .hint_text(egui::RichText::new(hint).color(tk::PAPER_HANDLE).size(m::SMALL * s))
                    .desired_width(note_w * s)
                    .char_limit(2000);
                let r = ui.put(note_rect, edit);
                if opening {
                    r.request_focus();
                    ui.data_mut(|d| d.remove::<egui::Id>(open_key));
                }
                // Clavier : Tab ou Entrée → note ou champ suivant ; Maj+Tab → précédent. Les
                // notes déjà écrites ne sont pas des champs dessinés (texte seul) : le Tab
                // habituel les sautait ; on ouvre directement celle visée (voir `opening`).
                if r.has_focus() || r.lost_focus() {
                    let (tab, back, enter) = ui.input_mut(|i| {
                        let back = i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab);
                        let tab = i.consume_key(egui::Modifiers::NONE, egui::Key::Tab);
                        (tab, back, i.key_pressed(egui::Key::Enter))
                    });
                    if let Some(target) = neighbour_item(doc, line, !back).filter(|_| tab || back || (enter && r.lost_focus())) {
                        ui.data_mut(|d| d.insert_temp(open_key, ui.id().with(("page_note", target))));
                        ui.ctx().request_repaint();
                    }
                }
                if !editing {
                    let y = note_rect.bottom() - 1.0;
                    painter.line_segment([Pos2::new(note_rect.left(), y), Pos2::new(note_rect.right(), y)], Stroke::new(0.8, tk::PAPER_RULE));
                }
            } else if let Some(g) = note {
                painter.galley(note_rect.min, g.clone(), tk::INK_MUTED);
                // Clic sur une note écrite : elle passe en modification.
                if !locked && ui.interact(note_rect, id.with("click"), egui::Sense::click()).clicked() {
                    ui.data_mut(|d| d.insert_temp(open_key, id));
                    ui.ctx().request_repaint();
                }
            }
            if text != item.note && !changed {
                doc.edit_item(line, |x| x.note = text);
                changed = true;
            }
            changed
        }
    }
}

/// Ligne de case ou de champ suivante (`forward`) ou précédente de `line` : cible du Tab.
fn neighbour_item(doc: &Document, line: usize, forward: bool) -> Option<usize> {
    let is_item = |i: &usize| matches!(doc.lines[*i].kind, LineKind::Item(_));
    if forward {
        (line + 1..doc.lines.len()).find(is_item)
    } else {
        (0..line).rev().find(is_item)
    }
}

/// Miniature d'une page (`page` à partir de 0) dans `rect` : rendu non interactif à petite
/// échelle (aperçu de l'explorateur, colonne « Pages »). Renvoie le nombre de pages.
pub fn thumbnail(ui: &mut egui::Ui, doc: &Document, setup: &layout::PageSetup, page: usize, rect: Rect, lang: &crate::lang::Lang) -> usize {
    let (pw, ph) = setup.page_pt();
    let s = (rect.width() / pw).min(rect.height() / ph);
    let sheet = Rect::from_center_size(rect.center(), Vec2::new(pw, ph) * s);
    pe::paper_sheet(ui.painter(), sheet);
    let (blocks, pages) = measure(ui.ctx(), doc, setup, Lines::Printed, true);
    let Some(blocks_of_page) = pages.get(page) else { return pages.len() };
    let (cw, _) = setup.content_pt();
    let margin = setup.margin_pt();
    let origin = sheet.min + Vec2::splat(margin * s);
    let painter = ui.painter_at(sheet);
    let mut copy = doc.clone();
    let mut y = 0.0;
    for &b in blocks_of_page {
        let line = blocks[b].line;
        // Hauteur du bloc mis en forme à cette échelle : en petit, egui arrondit les largeurs
        // des caractères et une ligne peut passer à la ligne plus tôt qu'en taille réelle (la
        // hauteur mesurée à l'échelle 1 ferait alors chevaucher la ligne suivante).
        let mut height = blocks[b].height;
        if let Some(laid) = lay_printed(ui.ctx(), &doc.lines[line].kind, &doc.lines[line].raw, line, cw, s) {
            draw(ui, &painter, origin + Vec2::new(0.0, y * s), s, cw, &laid, lang, &mut copy, Interact::No);
            height = height.max(laid.height);
        }
        y += height;
    }
    pages.len()
}
