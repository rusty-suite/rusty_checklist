//! Mode serveur : les listes d'un dossier partagées par une vue web (HTTPS), avec comptes,
//! droits par dossier, vue détaillée modifiable, vue résumé et travail à plusieurs.
//!
//! - [`accounts`] : comptes, groupes, droits par dossier ;
//! - [`store`] : dossier des listes, chemins vérifiés, modifications sous verrou ;
//! - [`web`] : routes, pages et événements en direct ;
//! - démarrage / arrêt : [`Server`].

pub mod accounts;
pub mod store;
