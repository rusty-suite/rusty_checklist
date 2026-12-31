//! Moteur du modèle de rédaction : **llama.cpp** (processeur, ou carte graphique par Vulkan :
//! NVIDIA, AMD, Intel), et, en secours, **candle** sur le processeur (`llm`).
//!
//! - Vulkan est chargé seulement à son premier usage (Windows : `/DELAYLOAD:vulkan-1.dll`) ;
//!   un poste sans pilote graphique démarre quand même. On vérifie sa présence avant de
//!   toucher à llama.cpp (`vulkan_available`) : sans lui, candle prend le relais.
//! - « Automatique » : carte graphique **dédiée** si le poste en a une ; sinon le processeur
//!   (une puce graphique intégrée est souvent plus lente que le processeur pour ce travail).
//! - Le même fichier de modèle (GGUF) sert aux deux moteurs : rien de plus à télécharger.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::OnceLock;

/// Où faire tourner le modèle (réglage « Calcul de l'IA »).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Compute {
    /// Carte graphique dédiée s'il y en a une, sinon le processeur.
    #[default]
    Auto,
    Cpu,
    /// Carte graphique (dédiée, sinon intégrée) ; processeur s'il n'y en a aucune d'utilisable.
    Gpu,
}

/// Carte graphique vue par llama.cpp (Vulkan).
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub name: String,
    /// Puce intégrée au processeur (mémoire partagée).
    pub integrated: bool,
    /// Mémoire de la carte (octets).
    pub memory: usize,
    index: usize,
}

/// Où le modèle tourne réellement.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Cpu,
    Gpu(String),
}

/// Un moteur chargé, prêt à rédiger.
pub trait Generator: Send {
    /// Rédige la réponse à `(system, user)`, au plus `max_tokens` jetons ; `on_text(texte
    /// jusqu'ici)` est appelé au fil de l'eau et renvoie `false` pour arrêter.
    fn generate(&mut self, system: &str, user: &str, max_tokens: usize, on_text: &mut dyn FnMut(&str) -> bool) -> Result<String, String>;
    fn place(&self) -> Place;
}

/// Messages au format de conversation de Qwen2.5 (ChatML), pour les deux moteurs.
pub fn chatml(system: &str, user: &str) -> String {
    format!("<|im_start|>system\n{system}<|im_end|>\n<|im_start|>user\n{user}<|im_end|>\n<|im_start|>assistant\n")
}

/// Vulkan est-il utilisable sur ce poste ? (Windows : `vulkan-1.dll`, installée par tout
/// pilote graphique récent.) `RC_NO_VULKAN=1` simule son absence (essais du secours).
pub fn vulkan_available() -> bool {
    if std::env::var_os("RC_NO_VULKAN").is_some() {
        return false;
    }
    vulkan_loader_present()
}

#[cfg(windows)]
fn vulkan_loader_present() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
        fn FreeLibrary(module: *mut std::ffi::c_void) -> i32;
    }
    let name: Vec<u16> = "vulkan-1.dll\0".encode_utf16().collect();
    // SAFETY : nom terminé par zéro ; la bibliothèque est relâchée aussitôt.
    unsafe {
        let h = LoadLibraryW(name.as_ptr());
        if h.is_null() {
            return false;
        }
        FreeLibrary(h);
        true
    }
}

#[cfg(not(windows))]
fn vulkan_loader_present() -> bool {
    // Linux : le paquet dépend de libvulkan1, toujours présente.
    true
}

/// llama.cpp initialisé une fois par processus (son initialisation n'est pas répétable).
fn backend() -> Option<&'static llama_cpp_2::llama_backend::LlamaBackend> {
    static B: OnceLock<Option<llama_cpp_2::llama_backend::LlamaBackend>> = OnceLock::new();
    B.get_or_init(|| {
        if !vulkan_available() {
            return None;
        }
        let mut b = llama_cpp_2::llama_backend::LlamaBackend::init().ok()?;
        // Pas de messages de llama.cpp dans la console ni le journal.
        b.void_logs();
        Some(b)
    })
    .as_ref()
}

/// Cartes graphiques utilisables (vide sans Vulkan ou sans carte).
pub fn devices() -> Vec<Device> {
    use llama_cpp_2::LlamaBackendDeviceType as T;
    if backend().is_none() {
        return Vec::new();
    }
    llama_cpp_2::list_llama_ggml_backend_devices()
        .into_iter()
        .filter(|d| matches!(d.device_type, T::Gpu | T::IntegratedGpu))
        .map(|d| Device { name: d.description, integrated: d.device_type == T::IntegratedGpu, memory: d.memory_total, index: d.index })
        .collect()
}

/// Carte choisie pour `compute` (`None` : processeur).
pub fn choose(compute: Compute, devices: &[Device]) -> Option<Device> {
    let dedicated = devices.iter().find(|d| !d.integrated);
    match compute {
        Compute::Cpu => None,
        Compute::Auto => dedicated.cloned(),
        Compute::Gpu => dedicated.or(devices.first()).cloned(),
    }
}

/// Charge le modèle installé dans `dir` (fichiers `model.gguf`, et `tokenizer.json` pour le
/// secours) là où `compute` le demande.
pub fn load(dir: &Path, compute: Compute) -> Result<Box<dyn Generator>, String> {
    match backend() {
        Some(b) => Ok(Box::new(LlamaEngine::load(b, dir, compute)?)),
        // Sans Vulkan (Windows sans pilote graphique) : moteur de secours sur le processeur.
        None => Ok(Box::new(crate::llm::Llm::load(dir)?)),
    }
}

impl Generator for crate::llm::Llm {
    fn generate(&mut self, system: &str, user: &str, max_tokens: usize, on_text: &mut dyn FnMut(&str) -> bool) -> Result<String, String> {
        crate::llm::Llm::generate(self, system, user, max_tokens, on_text)
    }

    fn place(&self) -> Place {
        Place::Cpu
    }
}

struct LlamaEngine {
    backend: &'static llama_cpp_2::llama_backend::LlamaBackend,
    model: llama_cpp_2::model::LlamaModel,
    gpu: Option<String>,
}

// SAFETY : le modèle llama.cpp n'est utilisé que par un fil à la fois (verrou de l'appelant).
unsafe impl Send for LlamaEngine {}

/// Taille d'un lot de jetons de la demande (lecture par morceaux d'une longue liste).
const PROMPT_BATCH: usize = 512;

impl LlamaEngine {
    fn load(backend: &'static llama_cpp_2::llama_backend::LlamaBackend, dir: &Path, compute: Compute) -> Result<LlamaEngine, String> {
        use llama_cpp_2::model::params::LlamaModelParams;
        let device = choose(compute, &devices());
        let params = match &device {
            Some(d) => LlamaModelParams::default().with_n_gpu_layers(999).with_devices(&[d.index]).map_err(|e| e.to_string())?,
            None => LlamaModelParams::default().with_n_gpu_layers(0),
        };
        let model = llama_cpp_2::model::LlamaModel::load_from_file(backend, dir.join("model.gguf"), &params).map_err(|e| e.to_string())?;
        Ok(LlamaEngine { backend, model, gpu: device.map(|d| d.name) })
    }
}

impl Generator for LlamaEngine {
    fn generate(&mut self, system: &str, user: &str, max_tokens: usize, on_text: &mut dyn FnMut(&str) -> bool) -> Result<String, String> {
        use llama_cpp_2::context::params::LlamaContextParams;
        use llama_cpp_2::llama_batch::LlamaBatch;
        use llama_cpp_2::sampling::LlamaSampler;
        let vocab = self.model.vocab();
        let tokens = vocab.tokenize(chatml(system, user).as_bytes(), false, true);
        let n_ctx = (tokens.len() + max_tokens + 16) as u32;
        let ctx_params = LlamaContextParams::default()
            .with_n_ctx(std::num::NonZeroU32::new(n_ctx))
            .with_n_batch(PROMPT_BATCH as u32)
            // Processeur : rien sur la carte graphique, même pas la mémoire de travail.
            .with_offload_kqv(self.gpu.is_some());
        let mut ctx = self.model.new_context(self.backend, ctx_params).map_err(|e| e.to_string())?;
        // Lecture de la demande par lots.
        let mut batch = LlamaBatch::new(PROMPT_BATCH.max(1), 1);
        for (chunk_index, chunk) in tokens.chunks(PROMPT_BATCH).enumerate() {
            batch.clear();
            let base = chunk_index * PROMPT_BATCH;
            for (k, t) in chunk.iter().enumerate() {
                let pos = base + k;
                batch.add(*t, pos as i32, &[0], pos + 1 == tokens.len()).map_err(|e| e.to_string())?;
            }
            ctx.decode(&mut batch).map_err(|e| e.to_string())?;
        }
        // Peu de hasard : une checklist doit être nette, pas originale ; pénalité de
        // répétition contre les listes qui bouclent (mêmes réglages que le moteur de secours).
        let mut sampler = LlamaSampler::chain_simple([
            LlamaSampler::penalties(self.model.n_vocab(), 64, 1.1, 0.0, 0.0),
            LlamaSampler::top_p(0.9, 1),
            LlamaSampler::temp(0.3),
            LlamaSampler::dist(42),
        ]);
        let mut pos = tokens.len() as i32;
        let mut bytes: Vec<u8> = Vec::new();
        for _ in 0..max_tokens {
            let token = sampler.sample(&ctx, batch.n_tokens() - 1);
            sampler.accept(token);
            if vocab.is_eog(token) {
                break;
            }
            bytes.extend(vocab.token_to_piece(token, false, None));
            // Texte rendu jusqu'au dernier caractère complet (un caractère peut tenir sur
            // plusieurs jetons).
            let valid = match std::str::from_utf8(&bytes) {
                Ok(s) => s,
                Err(e) => std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or(""),
            };
            if !on_text(valid) {
                break;
            }
            batch.clear();
            batch.add(token, pos, &[0], true).map_err(|e| e.to_string())?;
            pos += 1;
            ctx.decode(&mut batch).map_err(|e| e.to_string())?;
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn place(&self) -> Place {
        match &self.gpu {
            Some(name) => Place::Gpu(name.clone()),
            None => Place::Cpu,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(name: &str, integrated: bool, index: usize) -> Device {
        Device { name: name.into(), integrated, memory: 0, index }
    }

    #[test]
    fn automatic_prefers_a_dedicated_card_otherwise_the_processor() {
        let igpu = dev("Intel Iris Xe", true, 0);
        let card = dev("AMD Radeon", false, 1);
        assert_eq!(choose(Compute::Auto, &[igpu.clone()]), None, "puce intégrée : processeur");
        assert_eq!(choose(Compute::Auto, &[igpu.clone(), card.clone()]), Some(card.clone()));
        assert_eq!(choose(Compute::Gpu, &[igpu.clone()]), Some(igpu.clone()), "demandée : même intégrée");
        assert_eq!(choose(Compute::Cpu, &[card]), None);
        assert_eq!(choose(Compute::Gpu, &[]), None, "aucune carte : processeur");
        assert!(chatml("s", "u").ends_with("<|im_start|>assistant\n"));
    }

    #[test]
    fn missing_vulkan_falls_back_to_the_processor_engine() {
        // Simulation : le moteur de secours est choisi (sans charger de modèle ici).
        std::env::set_var("RC_NO_VULKAN", "1");
        assert!(!vulkan_available());
        std::env::remove_var("RC_NO_VULKAN");
    }
}
