//! Export PDF identique à la vue « Pages » : même format, mêmes marges, mêmes retours à la
//! ligne et sauts de page. Le texte est placé caractère par caractère aux positions calculées
//! par la mise en page de l'écran (à l'échelle 1, l'unité est le point, celle du PDF), avec
//! les mêmes polices intégrées au fichier : le PDF ne peut pas différer de l'aperçu.
//!
//! PDF 1.4 écrit directement : polices TrueType complètes (Type0 / Identity-H, avec table
//! ToUnicode pour la recherche et le copier-coller), contenus compressés, cases et coches
//! dessinées en vectoriel.

use crate::layout::{metrics as m, PageSetup};
use crate::model::{Document, ItemKind, State};
use crate::ui::page::{lay_printed, measure, Laid, Lines, Shape};
use egui::Color32;
use std::collections::BTreeMap;
#[cfg(test)]
use std::collections::BTreeSet;
use std::fmt::Write as _;

/// Polices intégrées : (nom de famille egui, fichier TrueType).
const FONTS: &[(&str, &[u8])] = &[
    ("inter-400", include_bytes!("../assets/fonts/Inter-Regular.ttf")),
    ("inter-500", include_bytes!("../assets/fonts/Inter-Medium.ttf")),
    ("inter-600", include_bytes!("../assets/fonts/Inter-SemiBold.ttf")),
    ("inter-700", include_bytes!("../assets/fonts/Inter-Bold.ttf")),
    ("jetbrains-mono", include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")),
];

/// Police PDF d'une famille egui (repli sur Inter normal, comme l'interface).
fn font_index(family: &egui::FontFamily) -> usize {
    let name = match family {
        egui::FontFamily::Name(n) => n.to_string(),
        egui::FontFamily::Monospace => "jetbrains-mono".into(),
        egui::FontFamily::Proportional => "inter-400".into(),
    };
    FONTS.iter().position(|(n, _)| *n == name).unwrap_or(0)
}

fn rgb(c: Color32) -> String {
    format!("{:.3} {:.3} {:.3}", c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0)
}

/// Contenu d'une page et polices utilisées (police → glyphe → caractère).
struct PageOut {
    ops: String,
}

struct Writer {
    used: Vec<BTreeMap<u16, char>>,
    faces: Vec<ttf_parser::Face<'static>>,
    /// Origine des images jointes (dossier de la liste ou serveur) ; `None` : aucune image.
    origin: Option<crate::image_store::Base>,
    /// Images intégrées (une fois chacune) : chemin dans la liste → objet prêt.
    images: Vec<(String, PdfImage)>,
    /// Mise en forme du texte (noms d'images d'un champ en mode « icônes »).
    ctx: egui::Context,
}

/// Image prête pour le PDF : un flux (JPEG tel quel, sinon pixels compressés) et, pour la
/// transparence, un masque.
struct PdfImage {
    w: u32,
    h: u32,
    /// Dictionnaire et données du flux principal.
    dict: String,
    data: Vec<u8>,
    /// Masque de transparence (pixels en niveaux de gris compressés).
    alpha: Option<Vec<u8>>,
}

/// Plus grand côté d'une image recompressée (PNG, GIF, WebP) : assez fin pour l'impression
/// d'une vignette, sans PDF démesuré. Un JPEG est repris tel quel.
const PDF_IMAGE_MAX: u32 = 1600;

impl PdfImage {
    fn from_bytes(raw: &[u8]) -> Option<PdfImage> {
        let fmt = crate::images::Format::sniff(raw)?;
        let img = image::load_from_memory(raw).ok()?;
        // JPEG en couleurs ou en gris : repris tel quel (léger, pas de perte de plus).
        if fmt == crate::images::Format::Jpeg {
            let space = match img.color() {
                image::ColorType::L8 => Some("/DeviceGray"),
                image::ColorType::Rgb8 => Some("/DeviceRGB"),
                _ => None,
            };
            if let Some(space) = space {
                let dict = format!("/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {space} /BitsPerComponent 8 /Filter /DCTDecode", img.width(), img.height());
                return Some(PdfImage { w: img.width(), h: img.height(), dict, data: raw.to_vec(), alpha: None });
            }
        }
        let img = if img.width() > PDF_IMAGE_MAX || img.height() > PDF_IMAGE_MAX { img.thumbnail(PDF_IMAGE_MAX, PDF_IMAGE_MAX) } else { img };
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        let mut a = Vec::with_capacity((w * h) as usize);
        for p in rgba.pixels() {
            rgb.extend_from_slice(&p.0[..3]);
            a.push(p.0[3]);
        }
        let alpha = a.iter().any(|v| *v != 255).then(|| deflate(&a));
        let dict = format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode");
        Some(PdfImage { w, h, dict, data: deflate(&rgb), alpha })
    }
}

impl Writer {
    fn new(ctx: &egui::Context) -> Self {
        let faces = FONTS.iter().map(|(_, b)| ttf_parser::Face::parse(b, 0).expect("police intégrée valide")).collect();
        Self { used: vec![BTreeMap::new(); FONTS.len()], faces, origin: None, images: Vec::new(), ctx: ctx.clone() }
    }

    /// Numéro (`/Im<n>`) de l'image `src` de la liste, intégrée au premier usage ; `None`
    /// si elle est introuvable ou illisible.
    fn image(&mut self, src: &str) -> Option<(usize, u32, u32)> {
        if let Some(i) = self.images.iter().position(|(s, _)| s == src) {
            let im = &self.images[i].1;
            return Some((i, im.w, im.h));
        }
        let raw = crate::image_store::bytes(self.origin.as_ref()?, src)?;
        let im = PdfImage::from_bytes(&raw)?;
        let (w, h) = (im.w, im.h);
        self.images.push((src.to_string(), im));
        Some((self.images.len() - 1, w, h))
    }

    /// Écrit le texte d'un bloc mis en forme (`galley` à l'échelle 1) à `(x, y)` en points
    /// depuis le coin haut-gauche de la page de hauteur `page_h`.
    fn galley(&mut self, out: &mut String, galley: &egui::Galley, x: f32, y: f32, page_h: f32) {
        for row in &galley.rows {
            for g in &row.glyphs {
                if g.chr.is_whitespace() {
                    continue;
                }
                let section = &galley.job.sections[g.section_index as usize];
                let f = font_index(&section.format.font_id.family);
                let Some(gid) = self.faces[f].glyph_index(g.chr) else { continue };
                self.used[f].insert(gid.0, g.chr);
                // `g.pos` : ligne de base **par rapport au bloc** (egui 0.31), décalage de sa
                // ligne compris. Y ajouter `row.rect.min` le comptait deux fois : la deuxième
                // ligne d'un libellé passait sur la ligne suivante.
                let px = x + g.pos.x;
                let py = page_h - (y + g.pos.y);
                let _ = writeln!(out, "BT {} rg /F{f} {:.2} Tf 1 0 0 1 {:.2} {:.2} Tm <{:04X}> Tj ET", rgb(section.format.color), section.format.font_id.size, px, py, gid.0);
            }
        }
    }
}

/// Construit le PDF de la checklist (lignes imprimées, au format choisi).
/// `origin` : d'où viennent les images jointes (dossier de la liste ou serveur ; `None` : aucune).
pub fn render(ctx: &egui::Context, doc: &Document, setup: &PageSetup, title: &str, footer: &dyn Fn(usize, usize) -> String, origin: Option<crate::image_store::Base>) -> Vec<u8> {
    // L'œil des mots de passe ne vaut que pour l'écran : le PDF suit seulement le réglage
    // « Masquer les mots de passe à l'impression » (appliqué par l'appelant). Onglet fictif :
    // aucun mot de passe caché ici ; la section Checklist remet le vrai à l'image suivante.
    crate::ui::field_input::set_current_doc(ctx, u64::MAX);
    let (pw, ph) = setup.page_pt();
    let margin = setup.margin_pt();
    let (cw, _) = setup.content_pt();
    let (blocks, pages) = measure(ctx, doc, setup, Lines::Printed, true);
    let mut w = Writer::new(ctx);
    w.origin = origin;
    let mut outs = Vec::new();
    let total = pages.len();
    for (n, page) in pages.iter().enumerate() {
        let mut ops = String::new();
        let mut y = margin;
        for &b in page {
            let line = blocks[b].line;
            if let Some(laid) = lay_printed(ctx, &doc.lines[line].kind, &doc.lines[line].raw, line, cw, 1.0) {
                draw(&mut w, &mut ops, &laid, margin, y, cw, ph);
            }
            y += blocks[b].height;
        }
        // Pied de page : numéro de page, centré dans la marge du bas.
        let text = footer(n + 1, total);
        let job = egui::text::LayoutJob::simple_singleline(text, egui::FontId::new(m::SMALL, rusty_ui::Text::Caption.font().family), Color32::from_rgb(0x6b, 0x72, 0x80));
        let g = ctx.fonts(|f| f.layout_job(job));
        w.galley(&mut ops, &g, (pw - g.size().x) / 2.0, ph - margin * 0.5 - g.size().y / 2.0, ph);
        outs.push(PageOut { ops });
    }
    assemble(&w, &outs, (pw, ph), title)
}

/// Dessine un bloc (texte, case, note, filet) dans le flux de la page.
fn draw(w: &mut Writer, ops: &mut String, laid: &Laid, x: f32, y: f32, width: f32, ph: f32) {
    match &laid.kind {
        Shape::Heading { galley, space_before } => w.galley(ops, galley, x, y + space_before, ph),
        Shape::Text(g) => w.galley(ops, g, x, y, ph),
        Shape::Rule => {
            let yy = ph - (y + 5.0);
            let _ = writeln!(ops, "0.85 0.87 0.89 RG 0.75 w {x:.2} {yy:.2} m {:.2} {yy:.2} l S", x + width);
        }
        Shape::Blank => {}
        // Galerie : chaque image ajustée dans sa case sans déformation (cadre si introuvable).
        Shape::Images { images, indent, per_row } => {
            for (k, im) in images.iter().enumerate() {
                let (row, col) = (k / per_row, k % per_row);
                let (cx, cy) = (x + indent + col as f32 * (m::THUMB_W + m::THUMB_GAP), y + row as f32 * (m::THUMB_H + m::CAPTION + m::THUMB_GAP));
                match w.image(&im.src) {
                    Some((n, iw, ih)) => {
                        let k = (m::THUMB_W / iw as f32).min(m::THUMB_H / ih as f32);
                        let (dw, dh) = (iw as f32 * k, ih as f32 * k);
                        let (dx, dy) = (cx + (m::THUMB_W - dw) / 2.0, ph - cy - m::THUMB_H + (m::THUMB_H - dh) / 2.0);
                        let _ = writeln!(ops, "q {dw:.2} 0 0 {dh:.2} {dx:.2} {dy:.2} cm /Im{n} Do Q");
                    }
                    None => {
                        let _ = writeln!(ops, "0.85 0.87 0.89 RG 0.75 w {cx:.2} {:.2} {:.2} {:.2} re S", ph - cy - m::THUMB_H, m::THUMB_W, m::THUMB_H);
                    }
                }
            }
        }
        Shape::Item { item, label, note, indent } => {
            let x0 = x + indent;
            let state = item.kind.state(&item.note);
            if item.kind != ItemKind::Field {
                let (bx, by) = (x0, ph - (y + 1.0 + m::BOX));
                let color = crate::ui::state_color(state);
                if state == State::Todo {
                    let _ = writeln!(ops, "0.42 0.45 0.50 RG 0.9 w {bx:.2} {by:.2} {b:.2} {b:.2} re S", b = m::BOX);
                } else {
                    let _ = writeln!(ops, "{} rg {bx:.2} {by:.2} {b:.2} {b:.2} re f", rgb(color), b = m::BOX);
                    // Marque blanche vectorielle : coche, croix ou points.
                    let (cx, cy, r) = (bx + m::BOX / 2.0, by + m::BOX / 2.0, m::BOX * 0.3);
                    let path = match state {
                        State::Done | State::Ok => format!("{:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l S", cx - r, cy, cx - r * 0.25, cy - r * 0.8, cx + r, cy + r * 0.8),
                        State::Progress => format!("{:.2} {:.2} m {:.2} {:.2} l S", cx - r, cy, cx + r, cy),
                        _ => format!("{:.2} {:.2} m {:.2} {:.2} l S {:.2} {:.2} m {:.2} {:.2} l S", cx - r, cy - r, cx + r, cy + r, cx - r, cy + r, cx + r, cy - r),
                    };
                    let _ = writeln!(ops, "1 1 1 RG 1.4 w 1 J 1 j {path}");
                }
            }
            let label_x = x0 + if item.kind == ItemKind::Field { 0.0 } else { m::BOX + m::BOX_GAP };
            w.galley(ops, label, label_x, y, ph);
            let after_box = width - indent - m::BOX - m::BOX_GAP;
            let note_w = if item.kind == ItemKind::Field { after_box * 0.6 - m::BOX_GAP } else { after_box * m::NOTE_SHARE };
            let note_x = x + width - note_w;
            // Champ « images à joindre » : vignettes (ou noms) dans la colonne de la valeur.
            if let crate::model::FieldInput::Images { icons, .. } = item.input {
                let refs = crate::images::of_field(&item.note);
                if !refs.is_empty() {
                    if icons {
                        // Noms seulement : la valeur texte (galerie hors du PDF).
                        let names = crate::ui::field_input::image_names(&item.note);
                        let job = egui::text::LayoutJob::simple(names, egui::FontId::new(m::SMALL, rusty_ui::Text::Body.font().family), Color32::from_rgb(0x6b, 0x72, 0x80), note_w);
                        let g = w.ctx.fonts(|f| f.layout_job(job));
                        w.galley(ops, &g, note_x, y, ph);
                    } else {
                        let per_row = (((note_w + m::THUMB_GAP) / (m::THUMB_W + m::THUMB_GAP)).floor() as usize).max(1);
                        for (k, im) in refs.iter().enumerate() {
                            let (cx, cy) = (note_x + (k % per_row) as f32 * (m::THUMB_W + m::THUMB_GAP), y + (k / per_row) as f32 * (m::THUMB_H + m::CAPTION + m::THUMB_GAP));
                            if let Some((n, iw, ih)) = w.image(&im.src) {
                                let k = (m::THUMB_W / iw as f32).min(m::THUMB_H / ih as f32);
                                let (dw, dh) = (iw as f32 * k, ih as f32 * k);
                                let (dx, dy) = (cx + (m::THUMB_W - dw) / 2.0, ph - cy - m::THUMB_H + (m::THUMB_H - dh) / 2.0);
                                let _ = writeln!(ops, "q {dw:.2} 0 0 {dh:.2} {dx:.2} {dy:.2} cm /Im{n} Do Q");
                            }
                        }
                    }
                    return;
                }
            }
            match note {
                Some(g) => w.galley(ops, g, note_x, y, ph),
                // Champ vide : ligne pointillée à remplir à la main.
                None if item.kind == ItemKind::Field => {
                    let yy = ph - (y + m::BODY * 1.3);
                    let _ = writeln!(ops, "0.6 0.62 0.66 RG 0.6 w [1 2] 0 d {note_x:.2} {yy:.2} m {:.2} {yy:.2} l S [] 0 d", note_x + note_w);
                }
                None => {}
            }
        }
    }
}

/// Compresse un flux (zlib, filtre FlateDecode).
fn deflate(data: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(data, 6)
}

/// Assemble le fichier PDF : objets, polices, pages, table des positions.
fn assemble(w: &Writer, pages: &[PageOut], (pw, ph): (f32, f32), title: &str) -> Vec<u8> {
    let mut objects: Vec<Vec<u8>> = Vec::new();
    // Réserve un numéro d'objet (1-based) et renvoie-le.
    let reserve = |objects: &mut Vec<Vec<u8>>| {
        objects.push(Vec::new());
        objects.len()
    };
    let catalog = reserve(&mut objects);
    let pages_obj = reserve(&mut objects);
    let info = reserve(&mut objects);

    // Polices utilisées.
    let mut font_refs = String::new();
    for (f, used) in w.used.iter().enumerate() {
        if used.is_empty() {
            continue;
        }
        let face = &w.faces[f];
        let upm = face.units_per_em() as f32;
        let scale = |v: f32| (v * 1000.0 / upm).round() as i32;
        let file = reserve(&mut objects);
        let data = FONTS[f].1;
        let packed = deflate(data);
        let mut obj = format!("<< /Length {} /Length1 {} /Filter /FlateDecode >>\nstream\n", packed.len(), data.len()).into_bytes();
        obj.extend_from_slice(&packed);
        obj.extend_from_slice(b"\nendstream");
        objects[file - 1] = obj;
        let name = format!("RCL{}{}", (b'A' + f as u8) as char, FONTS[f].0.replace('-', ""));
        let bbox = face.global_bounding_box();
        let descriptor = reserve(&mut objects);
        objects[descriptor - 1] = format!(
            "<< /Type /FontDescriptor /FontName /{name} /Flags 32 /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile2 {file} 0 R >>",
            scale(bbox.x_min as f32), scale(bbox.y_min as f32), scale(bbox.x_max as f32), scale(bbox.y_max as f32),
            scale(face.ascender() as f32), scale(face.descender() as f32), scale(face.capital_height().unwrap_or(700) as f32)
        )
        .into_bytes();
        let widths: String = used.keys().map(|gid| format!("{gid} [{}]", scale(face.glyph_hor_advance(ttf_parser::GlyphId(*gid)).unwrap_or(0) as f32))).collect::<Vec<_>>().join(" ");
        let cid = reserve(&mut objects);
        objects[cid - 1] = format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {descriptor} 0 R /CIDToGIDMap /Identity /W [{widths}] >>"
        )
        .into_bytes();
        // ToUnicode : recherche et copier-coller du texte.
        let mut cmap = String::from("/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def /CMapName /Adobe-Identity-UCS def /CMapType 2 def 1 begincodespacerange <0000> <FFFF> endcodespacerange\n");
        let entries: Vec<(&u16, &char)> = used.iter().collect();
        for chunk in entries.chunks(100) {
            let _ = writeln!(cmap, "{} beginbfchar", chunk.len());
            for (gid, ch) in chunk {
                let mut buf = [0u16; 2];
                let hex: String = ch.encode_utf16(&mut buf).iter().map(|u| format!("{u:04X}")).collect();
                let _ = writeln!(cmap, "<{gid:04X}> <{hex}>");
            }
            cmap.push_str("endbfchar\n");
        }
        cmap.push_str("endcmap CMapName currentdict /CMap defineresource pop end end");
        let tounicode = reserve(&mut objects);
        objects[tounicode - 1] = stream(cmap.as_bytes());
        let font = reserve(&mut objects);
        objects[font - 1] = format!("<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H /DescendantFonts [{cid} 0 R] /ToUnicode {tounicode} 0 R >>").into_bytes();
        let _ = write!(font_refs, "/F{f} {font} 0 R ");
    }

    // Images intégrées (une fois chacune, partagées par toutes les pages).
    let mut image_refs = String::new();
    for (n, (_, im)) in w.images.iter().enumerate() {
        let smask = im.alpha.as_ref().map(|a| {
            let o = reserve(&mut objects);
            let mut obj = format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n", im.w, im.h, a.len()).into_bytes();
            obj.extend_from_slice(a);
            obj.extend_from_slice(b"\nendstream");
            objects[o - 1] = obj;
            o
        });
        let o = reserve(&mut objects);
        let mask = smask.map(|s| format!(" /SMask {s} 0 R")).unwrap_or_default();
        let mut obj = format!("<< {}{mask} /Length {} >>\nstream\n", im.dict, im.data.len()).into_bytes();
        obj.extend_from_slice(&im.data);
        obj.extend_from_slice(b"\nendstream");
        objects[o - 1] = obj;
        let _ = write!(image_refs, "/Im{n} {o} 0 R ");
    }
    let xobjects = if image_refs.is_empty() { String::new() } else { format!(" /XObject << {image_refs}>>") };
    let mut kids = Vec::new();
    for p in pages {
        let content = reserve(&mut objects);
        objects[content - 1] = stream(p.ops.as_bytes());
        let page = reserve(&mut objects);
        objects[page - 1] = format!("<< /Type /Page /Parent {pages_obj} 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /Font << {font_refs}>>{xobjects} >> /Contents {content} 0 R >>").into_bytes();
        kids.push(format!("{page} 0 R"));
    }
    objects[catalog - 1] = format!("<< /Type /Catalog /Pages {pages_obj} 0 R >>").into_bytes();
    objects[pages_obj - 1] = format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), kids.len()).into_bytes();
    objects[info - 1] = format!("<< /Title {} /Producer (Rusty Checklist) >>", pdf_text(title)).into_bytes();

    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(obj);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for o in offsets {
        let _ = writeln!(table, "{o:010} 00000 n ");
    }
    let _ = write!(table, "trailer\n<< /Size {} /Root {catalog} 0 R /Info {info} 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1);
    out.extend_from_slice(table.as_bytes());
    out
}

/// Flux compressé.
fn stream(data: &[u8]) -> Vec<u8> {
    let packed = deflate(data);
    let mut obj = format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", packed.len()).into_bytes();
    obj.extend_from_slice(&packed);
    obj.extend_from_slice(b"\nendstream");
    obj
}

/// Texte PDF en UTF-16 (titre du document, accents compris).
fn pdf_text(s: &str) -> String {
    let hex: String = s.encode_utf16().map(|u| format!("{u:04X}")).collect();
    format!("<FEFF{hex}>")
}

/// Polices utilisées par une checklist (pour les tests).
#[cfg(test)]
fn used_fonts(w: &Writer) -> BTreeSet<usize> {
    w.used.iter().enumerate().filter(|(_, u)| !u.is_empty()).map(|(i, _)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Contexte egui avec les polices de la charte (comme dans le programme).
    fn ctx() -> egui::Context {
        let ctx = egui::Context::default();
        rusty_ui::install(&ctx);
        // Une image vide initialise les polices.
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        ctx
    }

    #[test]
    fn pdf_has_one_page_per_layout_page_and_searchable_text() {
        let ctx = ctx();
        let mut text = String::from("# Liste de contrôle\n\n## Section\n\n");
        for i in 0..120 {
            text.push_str(&format!("- [Validé] Élément numéro {i} avec un texte assez long pour la ligne {{note {i}}}\n"));
        }
        let doc = crate::markdown::parse(&text);
        let setup = PageSetup::default();
        let (_, pages) = measure(&ctx, &doc, &setup, Lines::Printed, true);
        let pdf = render(&ctx, &doc, &setup, "Liste de contrôle", &|p, t| format!("Page {p} / {t}"), None);
        let s = String::from_utf8_lossy(&pdf);
        assert!(s.starts_with("%PDF-1.4") && s.trim_end().ends_with("%%EOF"));
        assert!(pages.len() > 1);
        assert_eq!(s.matches("/Type /Page ").count(), pages.len());
        assert!(s.contains("/ToUnicode") && s.contains("/FontFile2"));
    }

    /// Vraie checklist (RCL_SAMPLE) exportée dans RCL_PDF_OUT, pour la relire avec un autre outil.
    #[test]
    fn real_checklist_to_pdf() {
        let (Ok(src), Ok(out)) = (std::env::var("RCL_SAMPLE"), std::env::var("RCL_PDF_OUT")) else { return };
        let doc = crate::markdown::parse(&std::fs::read_to_string(src).unwrap());
        let pdf = render(&ctx(), &doc, &PageSetup::default(), "Échantillon", &|p, t| format!("Page {p} / {t}"), None);
        std::fs::write(out, pdf).unwrap();
    }

    /// Un libellé sur deux lignes reste dans la hauteur de son bloc (la deuxième ligne
    /// passait sur la case suivante : décalage de ligne compté deux fois).
    #[test]
    fn wrapped_label_stays_inside_its_block() {
        let ctx = ctx();
        let doc = crate::markdown::parse("- [ ] Configurer la sauvegarde automatique du profil utilisateur vers le serveur de fichiers chaque soir à 22 h, puis vérifier la restauration complète
");
        let setup = PageSetup::default();
        let laid = lay_printed(&ctx, &doc.lines[0].kind, &doc.lines[0].raw, 0, setup.content_pt().0, 1.0).unwrap();
        let Shape::Item { label, .. } = &laid.kind else { panic!("case attendue") };
        assert!(label.rows.len() >= 2, "le libellé doit passer à la ligne");
        let (top, page_h) = (100.0, 842.0);
        let mut w = Writer::new(&ctx);
        let mut ops = String::new();
        draw(&mut w, &mut ops, &laid, 50.0, top, setup.content_pt().0, page_h);
        // Ligne de base de chaque caractère (opérateur Tm), ramenée au haut de la page.
        for y in ops.lines().filter_map(|l| l.split(" Tm").next()?.split_whitespace().last()?.parse::<f32>().ok()) {
            let from_top = page_h - y;
            assert!(from_top > top && from_top <= top + laid.height, "texte hors de son bloc : {from_top} (bloc {top} + {})", laid.height);
        }
    }

    #[test]
    fn fonts_used_follow_the_text_styles() {
        let ctx = ctx();
        let doc = crate::markdown::parse("# Titre\n- [ ] tâche\n");
        let setup = PageSetup::default();
        let mut w = Writer::new(&ctx);
        let mut ops = String::new();
        let (blocks, pages) = measure(&ctx, &doc, &setup, Lines::Printed, true);
        for &b in &pages[0] {
            let line = blocks[b].line;
            let laid = lay_printed(&ctx, &doc.lines[line].kind, &doc.lines[line].raw, line, setup.content_pt().0, 1.0).unwrap();
            draw(&mut w, &mut ops, &laid, 50.0, 50.0, 400.0, 842.0);
        }
        // Titre (gras) et texte normal : au moins deux polices, case dessinée.
        assert!(used_fonts(&w).len() >= 2, "{:?}", used_fonts(&w));
        assert!(ops.contains(" re S"));
    }

    #[test]
    fn printed_images_are_embedded_once_and_noprint_images_are_left_out() {
        let dir = std::env::temp_dir().join(format!("rcl_pdf_img_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(40, 30, image::Rgba([10, 120, 200, 128])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let mut jpg = Vec::new();
        image::RgbImage::from_pixel(32, 32, image::Rgb([200, 50, 50])).write_to(&mut std::io::Cursor::new(&mut jpg), image::ImageFormat::Jpeg).unwrap();
        std::fs::write(dir.join("a.png"), &png).unwrap();
        std::fs::write(dir.join("b.jpg"), &jpg).unwrap();
        let mut hidden = Vec::new();
        image::RgbaImage::from_pixel(7, 7, image::Rgba([0, 0, 0, 255])).write_to(&mut std::io::Cursor::new(&mut hidden), image::ImageFormat::Png).unwrap();
        std::fs::write(dir.join("c.png"), &hidden).unwrap();
        let refs = crate::image_store::import(&crate::image_store::Base::Local(dir.clone()), &[dir.join("a.png"), dir.join("b.jpg"), dir.join("c.png")]).unwrap();
        let (a, b, c) = (&refs[0].src, &refs[1].src, &refs[2].src);
        let text = format!("# Images\n![A]({a}) ![A encore]({a})\n![B]({b})\n![Cachée]({c}) <!-- noprint -->\n");
        let doc = crate::markdown::parse(&text);
        let pdf = render(&ctx(), &doc, &PageSetup::default(), "Images", &|p, t| format!("{p}/{t}"), Some(crate::image_store::Base::Local(dir.clone())));
        let s = String::from_utf8_lossy(&pdf);
        assert_eq!(s.matches("/Width 40 /Height 30 /ColorSpace /DeviceRGB").count(), 1, "PNG intégré une seule fois (son masque à part)");
        assert!(s.contains("/SMask"), "transparence du PNG gardée");
        assert!(s.contains("/DCTDecode"), "JPEG repris tel quel");
        assert!(!s.contains("/Width 7 /Height 7"), "image « noprint » absente du PDF");
        let _ = std::fs::remove_dir_all(&dir);
    }

}
