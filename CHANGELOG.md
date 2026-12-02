# Changelog

Toutes les modifications notables de ce projet sont documentées ici.

Le format suit [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/)
et le projet respecte le [Versionnage sémantique](https://semver.org/lang/fr/) :
`MAJEUR.MINEUR.CORRECTIF`, tags Git `vX.Y.Z` identiques à la version de `Cargo.toml`.

## [Non publié]

## [0.1.0] - 2026-12-02

### Ajouté
- Première version : lecture et écriture des checklists Markdown (format de `checklist.html`), fichier réécrit à l'identique hors des lignes modifiées.
- Cases à 4 états, choix OK / Pas OK, notes, champs ; clic pour changer d'état, clic droit pour en choisir un.
- Progression globale et par section, filtres par état, onglets, récents, glisser-déposer, « Ouvrir avec ».
- Enregistrement automatique avec détection des modifications faites par un autre programme (relire ou écraser).
- Rapport HTML (texte échappé, aucun script, lignes `noprint` et choix vides retirés) et export Markdown.
- Touche F1, signature du programme et export du journal (kit Rusty Suite v0.9.0) ; 7 langues.
