//! Mise en page « papier » : formats, orientation, marges, tailles de texte en points, et
//! découpage en pages. Module sans interface : les hauteurs des blocs sont mesurées par
//! l'affichage (`ui::page`) avec les vraies polices, puis découpées ici. Le futur export PDF
//! utilisera les mêmes valeurs, pour que l'écran montre ce qui sera imprimé.
//!
//! Unités : le **point** typographique (1/72 de pouce), comme le PDF.

use serde::{Deserialize, Serialize};

/// Millimètres → points.
pub fn mm_to_pt(mm: f32) -> f32 {
    mm * 72.0 / 25.4
}

/// Mode d'affichage d'une checklist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewMode {
    /// Liste à l'écran (largeur de la fenêtre), sans papier.
    Screen,
    /// Une seule feuille continue de la largeur du papier.
    Continuous,
    /// Pages séparées au format du papier, centrées (vue par défaut).
    #[default]
    Paged,
}

impl ViewMode {
    pub const ALL: [ViewMode; 3] = [ViewMode::Screen, ViewMode::Continuous, ViewMode::Paged];

    pub fn key(self) -> &'static str {
        match self {
            ViewMode::Screen => "view.screen",
            ViewMode::Continuous => "view.continuous",
            ViewMode::Paged => "view.paged",
        }
    }
}

/// Formats de papier courants (portrait, en points).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Paper {
    #[default]
    A4,
    A5,
    A3,
    Letter,
    Legal,
}

impl Paper {
    pub const ALL: [Paper; 5] = [Paper::A4, Paper::A5, Paper::A3, Paper::Letter, Paper::Legal];

    /// Largeur et hauteur en portrait (points).
    pub fn size_pt(self) -> (f32, f32) {
        match self {
            Paper::A4 => (mm_to_pt(210.0), mm_to_pt(297.0)),
            Paper::A5 => (mm_to_pt(148.0), mm_to_pt(210.0)),
            Paper::A3 => (mm_to_pt(297.0), mm_to_pt(420.0)),
            Paper::Letter => (612.0, 792.0),
            Paper::Legal => (612.0, 1008.0),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Paper::A4 => "A4",
            Paper::A5 => "A5",
            Paper::A3 => "A3",
            Paper::Letter => "Letter",
            Paper::Legal => "Legal",
        }
    }
}

/// Réglages de page (gardés dans les réglages du programme).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageSetup {
    #[serde(default)]
    pub paper: Paper,
    #[serde(default)]
    pub landscape: bool,
    /// Marge sur les quatre côtés, en millimètres.
    #[serde(default = "default_margin")]
    pub margin_mm: f32,
    /// Aperçu d'impression : seulement les lignes imprimées (sans `noprint` ni choix vides).
    #[serde(default)]
    pub print_preview: bool,
    /// Impression, PDF et exports : valeurs des mots de passe remplacées par des points.
    #[serde(default)]
    pub hide_passwords: bool,
}

fn default_margin() -> f32 {
    18.0
}

impl Default for PageSetup {
    fn default() -> Self {
        Self { paper: Paper::A4, landscape: false, margin_mm: default_margin(), print_preview: false, hide_passwords: false }
    }
}

impl PageSetup {
    /// Taille de la feuille (orientation comprise), en points.
    pub fn page_pt(&self) -> (f32, f32) {
        let (w, h) = self.paper.size_pt();
        if self.landscape {
            (h, w)
        } else {
            (w, h)
        }
    }

    pub fn margin_pt(&self) -> f32 {
        mm_to_pt(self.margin_mm.clamp(0.0, 60.0))
    }

    /// Zone de texte (feuille moins les marges), en points.
    pub fn content_pt(&self) -> (f32, f32) {
        let (w, h) = self.page_pt();
        let m = self.margin_pt();
        ((w - 2.0 * m).max(72.0), (h - 2.0 * m).max(72.0))
    }
}

/// Tailles de texte et espacements, en points (valeurs d'un document imprimé lisible).
pub mod metrics {
    pub const TITLE: f32 = 18.0;
    pub const HEADING_2: f32 = 14.0;
    pub const HEADING_3: f32 = 12.0;
    pub const BODY: f32 = 10.5;
    pub const SMALL: f32 = 9.0;
    /// Galerie d'images : hauteur d'une vignette, largeur (rapport 4:3), légende, écart (points).
    pub const THUMB_H: f32 = 72.0;
    pub const THUMB_W: f32 = 96.0;
    pub const CAPTION: f32 = 11.0;
    pub const THUMB_GAP: f32 = 8.0;
    /// Espace avant un titre de niveau 1-2, de niveau 3 et plus.
    pub const SPACE_BEFORE_MAJOR: f32 = 12.0;
    pub const SPACE_BEFORE_MINOR: f32 = 7.0;
    /// Espace sous chaque bloc.
    pub const SPACE_AFTER: f32 = 3.0;
    /// Case d'état et écart avec le texte.
    pub const BOX: f32 = 11.0;
    pub const BOX_GAP: f32 = 6.0;
    /// Part de la largeur réservée à la note d'une case.
    pub const NOTE_SHARE: f32 = 0.36;
    /// Hauteur d'une ligne vide.
    pub const BLANK: f32 = 5.0;
}

/// Un bloc mesuré : une ligne du fichier et sa hauteur (espacements compris).
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub line: usize,
    pub height: f32,
    /// Titre : ne pas le laisser seul en bas de page, il passe avec le bloc suivant.
    pub keep_with_next: bool,
    /// Niveau du titre (1 à 6) : début d'une section, pour « ne pas couper les sections ».
    pub level: Option<u8>,
}

/// Hauteur de la section qui commence au bloc `i` (un titre) : jusqu'au prochain titre de
/// même niveau ou plus haut (ses sous-sections comprises).
fn section_height(blocks: &[Block], i: usize) -> f32 {
    let Some(level) = blocks[i].level else { return blocks[i].height };
    let end = blocks[i + 1..].iter().position(|b| b.level.is_some_and(|l| l <= level)).map_or(blocks.len(), |k| i + 1 + k);
    blocks[i..end].iter().map(|b| b.height).sum()
}

/// Découpe les blocs en pages de `content_height` points. Un titre n'est jamais laissé seul
/// en bas de page ; un bloc plus haut qu'une page occupe une page à lui seul.
/// `keep_sections` : une section qui tient sur une page mais pas dans la place restante
/// commence sur la page suivante (sinon, trop haute, elle est coupée comme d'habitude ; ses
/// sous-sections essaient à leur tour de rester entières).
pub fn paginate(blocks: &[Block], content_height: f32, keep_sections: bool) -> Vec<Vec<usize>> {
    let mut pages: Vec<Vec<usize>> = vec![Vec::new()];
    let mut used = 0.0;
    for (i, b) in blocks.iter().enumerate() {
        let mut needed = if b.keep_with_next { b.height + blocks.get(i + 1).map_or(0.0, |n| n.height) } else { b.height };
        if keep_sections && b.level.is_some() {
            let whole = section_height(blocks, i);
            if whole <= content_height {
                needed = needed.max(whole);
            }
        }
        let page_empty = pages.last().is_some_and(|p| p.is_empty());
        if !page_empty && used + needed > content_height {
            pages.push(Vec::new());
            used = 0.0;
        }
        pages.last_mut().unwrap().push(i);
        used += b.height;
    }
    if pages.len() > 1 && pages.last().is_some_and(|p| p.is_empty()) {
        pages.pop();
    }
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(h: f32, keep: bool) -> Block {
        Block { line: 0, height: h, keep_with_next: keep, level: None }
    }

    fn heading(h: f32, level: u8) -> Block {
        Block { line: 0, height: h, keep_with_next: true, level: Some(level) }
    }

    #[test]
    fn sections_are_kept_whole_when_they_fit() {
        // Section A (10 + 3×20 = 70) puis section B (10 + 3×20 = 70) sur des pages de 100.
        let mut blocks = vec![heading(10.0, 2), block(20.0, false), block(20.0, false), block(20.0, false)];
        blocks.extend([heading(10.0, 2), block(20.0, false), block(20.0, false), block(20.0, false)]);
        // Sans le réglage : B est coupée (titre + 1 ligne en bas de la page 1).
        assert_eq!(paginate(&blocks, 100.0, false), vec![vec![0, 1, 2, 3, 4, 5], vec![6, 7]]);
        // Avec : B commence sur la page 2.
        assert_eq!(paginate(&blocks, 100.0, true), vec![vec![0, 1, 2, 3], vec![4, 5, 6, 7]]);
        // Section trop haute pour une page : coupée comme d'habitude.
        let tall = vec![block(50.0, false), heading(10.0, 2), block(40.0, false), block(40.0, false), block(40.0, false)];
        assert_eq!(paginate(&tall, 100.0, true), paginate(&tall, 100.0, false));
        // Sous-section : reste entière même si la section entière est trop haute.
        let nested = vec![heading(10.0, 2), block(40.0, false), block(30.0, false), heading(10.0, 3), block(20.0, false), block(20.0, false)];
        assert_eq!(paginate(&nested, 100.0, true), vec![vec![0, 1, 2], vec![3, 4, 5]]);
    }

    #[test]
    fn paper_sizes_and_margins() {
        let a4 = PageSetup::default();
        let (w, h) = a4.page_pt();
        assert!((w - 595.28).abs() < 0.1 && (h - 841.89).abs() < 0.1);
        let landscape = PageSetup { landscape: true, ..a4 };
        assert_eq!(landscape.page_pt(), (h, w));
        let (cw, _) = a4.content_pt();
        assert!((cw - (w - 2.0 * mm_to_pt(18.0))).abs() < 0.01);
        assert_eq!(Paper::Letter.size_pt(), (612.0, 792.0));
    }

    #[test]
    fn blocks_fill_pages_in_order() {
        let blocks = vec![block(40.0, false); 10];
        let pages = paginate(&blocks, 100.0, false);
        assert_eq!(pages, vec![vec![0, 1], vec![2, 3], vec![4, 5], vec![6, 7], vec![8, 9]]);
        assert_eq!(paginate(&[], 100.0, false), vec![Vec::<usize>::new()]);
    }

    #[test]
    fn heading_is_never_left_alone_at_the_bottom() {
        // 80 pt utilisés ; titre (15) + bloc suivant (30) ne tiennent pas : le titre passe.
        let blocks = vec![block(40.0, false), block(40.0, false), block(15.0, true), block(30.0, false)];
        assert_eq!(paginate(&blocks, 100.0, false), vec![vec![0, 1], vec![2, 3]]);
    }

    #[test]
    fn oversized_block_gets_its_own_page() {
        let blocks = vec![block(20.0, false), block(250.0, false), block(20.0, false)];
        assert_eq!(paginate(&blocks, 100.0, false), vec![vec![0], vec![1], vec![2]]);
    }
}
