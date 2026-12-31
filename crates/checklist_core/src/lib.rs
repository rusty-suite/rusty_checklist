//! Bibliothèque commune de Rusty Checklist : ce que le client (`rusty_checklist`) et le
//! serveur (`rusty_checklist_server`) partagent, sans interface :
//!
//! - [`model`] et [`markdown`] : une checklist et sa lecture / écriture en Markdown ;
//! - [`protocol`] : messages échangés entre le serveur et le client ;
//! - [`export`], [`stats`], [`search`], [`highlight`] : rapports, progression, recherche
//!   tolérante aux fautes, coloration du Markdown ;
//! - [`images`] : images jointes (format, noms par contenu, images plus utilisées) ;
//! - [`fsio`] : écriture sûre des fichiers ;
//! - [`tag_vars`], [`line_diff`] : variables de balises des profils d'écriture, différences
//!   ligne à ligne (propositions de l'assistant) ;
//! - [`assistant`], [`llm`], [`llm_model`] (fonction `assistant`) : assistant de rédaction
//!   (consignes, vérification, modèle local), le même dans le programme et le serveur ;
//! - [`vision`] (fonction `assistant`) : description d'images par un modèle local ;
//! - [`connection`] : connexion HTTPS au serveur (empreinte épinglée), pour le client
//!   lourd et les tests de bout en bout du serveur.
//!
//! Un seul endroit pour ces règles : le client et le serveur lisent et écrivent les listes
//! de la même façon.

#[cfg(feature = "assistant")]
pub mod assistant;
#[cfg(feature = "assistant")]
pub mod engine;
pub mod connection;
pub mod export;
pub mod fsio;
pub mod highlight;
pub mod images;
pub mod line_diff;
#[cfg(feature = "assistant")]
pub mod llm;
#[cfg(feature = "assistant")]
pub mod llm_model;
pub mod markdown;
pub mod model;
pub mod profile_names;
pub mod protocol;
pub mod search;
pub mod stats;
pub mod tag_vars;
#[cfg(feature = "assistant")]
pub mod vision;
