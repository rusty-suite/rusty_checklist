//! Description d'images par un petit modèle LOCAL (BLIP « image captioning large »,
//! quantifié, sur le processeur ; voir `llm_model::VISION`). Rien ne part sur Internet.
//!
//! Le modèle décrit en anglais, en une phrase courte (« a man standing next to an electrical
//! panel »). La traduction dans la langue de l'interface est faite ensuite par le modèle de
//! rédaction s'il est installé (`translation_prompt`) ; sinon la phrase anglaise est gardée.

use candle_core::{Device, Tensor};
use candle_transformers::generation::LogitsProcessor;
use candle_transformers::models::{blip, quantized_blip};
use std::path::Path;

/// Côté de l'image donnée au modèle (pixels).
const SIDE: u32 = 384;
/// Jetons de début et de fin de la description (vocabulaire BERT du modèle).
const BOS: u32 = 30522;
const SEP: u32 = 102;
/// Longueur maximale d'une description (jetons).
const MAX_TOKENS: usize = 40;

pub struct Vision {
    model: quantized_blip::BlipForConditionalGeneration,
    tokenizer: tokenizers::Tokenizer,
    device: Device,
}

impl Vision {
    /// Ouvre le modèle installé dans `dir` (voir `llm_model::VISION`).
    pub fn load(dir: &Path) -> Result<Vision, String> {
        let device = Device::Cpu;
        let vb = quantized_blip::VarBuilder::from_gguf(dir.join("model.gguf"), &device).map_err(|e| e.to_string())?;
        let model = quantized_blip::BlipForConditionalGeneration::new(&blip::Config::image_captioning_large(), vb).map_err(|e| e.to_string())?;
        let tokenizer = tokenizers::Tokenizer::from_file(dir.join("tokenizer.json")).map_err(|e| e.to_string())?;
        Ok(Vision { model, tokenizer, device })
    }

    /// Décrit l'image (octets PNG, JPEG, GIF ou WebP) en une phrase anglaise.
    pub fn describe(&mut self, image: &[u8]) -> Result<String, String> {
        let err = |e: candle_core::Error| e.to_string();
        let pixels = pixels(image)?;
        let input = Tensor::from_vec(pixels, (3, SIDE as usize, SIDE as usize), &self.device).map_err(err)?.unsqueeze(0).map_err(err)?;
        let embeds = input.apply(self.model.vision_model()).map_err(err)?;
        self.model.reset_kv_cache();
        // Peu de hasard : une description sobre, la même pour la même image.
        let mut sampler = LogitsProcessor::new(1337, None, None);
        let mut tokens = vec![BOS];
        for index in 0..MAX_TOKENS {
            let context = if index > 0 { 1 } else { tokens.len() };
            let start = tokens.len().saturating_sub(context);
            let ids = Tensor::new(&tokens[start..], &self.device).map_err(err)?.unsqueeze(0).map_err(err)?;
            let logits = self.model.text_decoder().forward(&ids, &embeds).map_err(err)?.squeeze(0).map_err(err)?;
            let last = logits.get(logits.dim(0).map_err(err)? - 1).map_err(err)?;
            let next = sampler.sample(&last).map_err(err)?;
            if next == SEP {
                break;
            }
            tokens.push(next);
        }
        let text = self.tokenizer.decode(&tokens[1..], true).map_err(|e| e.to_string())?;
        Ok(clean(&text))
    }
}

/// Image redimensionnée et normalisée comme à l'entraînement du modèle (canaux, puis lignes).
fn pixels(image: &[u8]) -> Result<Vec<f32>, String> {
    let img = image::load_from_memory(image).map_err(|e| e.to_string())?.resize_exact(SIDE, SIDE, image::imageops::FilterType::Triangle).to_rgb8();
    const MEAN: [f32; 3] = [0.481_454_66, 0.457_827_5, 0.408_210_73];
    const STD: [f32; 3] = [0.268_629_54, 0.261_302_58, 0.275_777_1];
    let n = (SIDE * SIDE) as usize;
    let mut out = vec![0f32; 3 * n];
    for (i, p) in img.pixels().enumerate() {
        for c in 0..3 {
            out[c * n + i] = (p[c] as f32 / 255.0 - MEAN[c]) / STD[c];
        }
    }
    Ok(out)
}

/// Phrase nettoyée : sans espaces en trop, avec une majuscule.
fn clean(text: &str) -> String {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut c = t.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// Messages (système, utilisateur) pour traduire une description par le modèle de
/// rédaction ; `language` : nom de la langue (« français »…).
pub fn translation_prompt(caption: &str, language: &str) -> (String, String) {
    (
        format!("Tu traduis en {language} une courte description d'image. Réponds seulement par la traduction, en une phrase, sans guillemets ni commentaire."),
        caption.to_string(),
    )
}

/// Traduction rendue par le modèle, nettoyée (première ligne, sans guillemets) ; `None` si
/// elle est vide ou anormalement longue (on garde alors l'anglais).
pub fn clean_translation(answer: &str, caption: &str) -> Option<String> {
    let line = answer.lines().map(str::trim).find(|l| !l.is_empty())?.trim_matches(['"', '«', '»', ' ']).to_string();
    (line.chars().count() <= caption.chars().count() * 3 + 40 && !line.is_empty()).then(|| clean(&line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caption_and_translation_are_cleaned() {
        assert_eq!(clean("  a man   standing "), "A man standing");
        assert_eq!(clean_translation("« Un homme debout »\nVoilà", "a man standing").as_deref(), Some("Un homme debout"));
        assert_eq!(clean_translation("", "x"), None);
        assert_eq!(clean_translation(&"mot ".repeat(200), "a cat"), None, "réponse anormale : on garde l'anglais");
        let (sys, user) = translation_prompt("a cat", "français");
        assert!(sys.contains("français") && user == "a cat");
        // Image minuscule : préparée à la taille du modèle.
        let mut png = Vec::new();
        image::RgbImage::from_pixel(4, 4, image::Rgb([255, 0, 0])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        assert_eq!(pixels(&png).unwrap().len(), 3 * 384 * 384);
    }

    /// Essai réel : `RC_MODEL_DATA` (le modèle de description y est téléchargé s'il manque).
    #[test]
    #[ignore]
    fn real_vision_model_describes_an_image() {
        let data = std::path::PathBuf::from(std::env::var("RC_MODEL_DATA").expect("RC_MODEL_DATA"));
        if !crate::llm_model::VISION.installed(&data) {
            crate::llm_model::download_model(&crate::llm_model::VISION, &data, &|_, _| {}, &|| false).expect("téléchargement");
        }
        let mut v = Vision::load(&crate::llm_model::VISION.dir(&data)).expect("chargement");
        let image = std::fs::read(std::env::var("RC_TEST_IMAGE").expect("RC_TEST_IMAGE")).unwrap();
        let start = std::time::Instant::now();
        let caption = v.describe(&image).expect("description");
        eprintln!("{:?} : {caption}", start.elapsed());
        assert!(!caption.is_empty());
    }
}
