//! Bibliothèque commune de Rusty Checklist : ce que le client (`rusty_checklist`) et le
//! serveur (`rusty_checklist_server`) partagent, sans interface :
//!
//! - [`model`] et [`markdown`] : une checklist et sa lecture / écriture en Markdown ;
//! - [`protocol`] : messages échangés entre le serveur et le client ;
//! - [`export`], [`stats`], [`search`], [`highlight`] : rapports, progression, recherche
//!   tolérante aux fautes, coloration du Markdown ;
//! - [`images`] : images jointes (format, noms par contenu, images plus utilisées) ;
//! - [`fsio`] : écriture sûre des fichiers ;
//! - [`connection`] : connexion HTTPS au serveur (empreinte épinglée), pour le client
//!   lourd et les tests de bout en bout du serveur.
//!
//! Un seul endroit pour ces règles : le client et le serveur lisent et écrivent les listes
//! de la même façon.

pub mod connection;
pub mod export;
pub mod fsio;
pub mod highlight;
pub mod images;
pub mod markdown;
pub mod model;
pub mod profile_names;
pub mod protocol;
pub mod search;
pub mod stats;
