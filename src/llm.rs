//! Moteur du modèle de langage local (candle, pur Rust, sur le processeur) : Qwen2.5
//! Instruct quantifié (GGUF) et son découpeur de texte. Chargé une fois, gardé ouvert.
//!
//! La rédaction est faite mot à mot dans une tâche de fond (voir `ui::assistant`) : chaque
//! morceau est rendu à l'interface au fil de l'eau, et la personne peut arrêter.

use candle_core::quantized::gguf_file;
use candle_core::{Device, Tensor};
use candle_transformers::generation::{LogitsProcessor, Sampling};
use candle_transformers::models::quantized_qwen2::ModelWeights;
use std::path::Path;

/// Longueur maximale d'une réponse (jetons) : une checklist tient largement dedans.
pub const MAX_TOKENS: usize = 900;

pub struct Llm {
    model: ModelWeights,
    tokenizer: tokenizers::Tokenizer,
    device: Device,
    /// Jetons de fin (`<|im_end|>`, `<|endoftext|>`).
    stops: Vec<u32>,
}

impl Llm {
    /// Ouvre le modèle installé dans `dir` (voir `llm_model`).
    pub fn load(dir: &Path) -> Result<Llm, String> {
        let device = Device::Cpu;
        let path = dir.join("model.gguf");
        let mut f = std::fs::File::open(&path).map_err(|e| format!("{} : {e}", path.display()))?;
        let content = gguf_file::Content::read(&mut f).map_err(|e| e.to_string())?;
        let model = ModelWeights::from_gguf(content, &mut f, &device).map_err(|e| e.to_string())?;
        let tokenizer = tokenizers::Tokenizer::from_file(dir.join("tokenizer.json")).map_err(|e| e.to_string())?;
        let stops = ["<|im_end|>", "<|endoftext|>"].iter().filter_map(|t| tokenizer.token_to_id(t)).collect();
        Ok(Llm { model, tokenizer, device, stops })
    }

    /// Rédige la réponse à `(system, user)` ; `on_text(texte jusqu'ici)` est appelé à chaque
    /// morceau et renvoie `false` pour arrêter. Renvoie le texte complet.
    pub fn generate(&mut self, system: &str, user: &str, on_text: &mut dyn FnMut(&str) -> bool) -> Result<String, String> {
        // Modèle de conversation de Qwen2.5 (ChatML).
        let prompt = format!("<|im_start|>system\n{system}<|im_end|>\n<|im_start|>user\n{user}<|im_end|>\n<|im_start|>assistant\n");
        let tokens = self.tokenizer.encode(prompt, true).map_err(|e| e.to_string())?.get_ids().to_vec();
        // Peu de hasard : une checklist doit être nette, pas originale.
        let mut sampler = LogitsProcessor::from_sampling(42, Sampling::TopP { p: 0.9, temperature: 0.3 });
        let err = |e: candle_core::Error| e.to_string();
        let input = Tensor::new(tokens.as_slice(), &self.device).map_err(err)?.unsqueeze(0).map_err(err)?;
        let mut logits = self.model.forward(&input, 0).map_err(err)?.squeeze(0).map_err(err)?;
        let mut out: Vec<u32> = Vec::new();
        let mut text = String::new();
        for step in 0..MAX_TOKENS {
            // Pénalité de répétition sur les derniers jetons : évite les listes qui bouclent.
            let recent = &out[out.len().saturating_sub(64)..];
            let adjusted = if recent.is_empty() { logits.clone() } else { candle_transformers::utils::apply_repeat_penalty(&logits, 1.1, recent).map_err(err)? };
            let next = sampler.sample(&adjusted).map_err(err)?;
            if self.stops.contains(&next) {
                break;
            }
            out.push(next);
            text = self.tokenizer.decode(&out, true).map_err(|e| e.to_string())?;
            if !on_text(&text) {
                break;
            }
            let input = Tensor::new(&[next], &self.device).map_err(err)?.unsqueeze(0).map_err(err)?;
            logits = self.model.forward(&input, tokens.len() + step).map_err(err)?.squeeze(0).map_err(err)?;
        }
        Ok(text)
    }
}
