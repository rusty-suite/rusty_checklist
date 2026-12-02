# Rusty Checklist

Remplissez des checklists Markdown : cases à états, choix OK / Pas OK, notes, champs,
progression et rapports. Le fichier `.md` reste la source : il est lu et réécrit tel quel,
lisible dans n'importe quel éditeur et facile à versionner.

Programme de la suite **Rusty Suite** (interface commune, 7 langues, mise à jour vérifiée
et signée, portable).

## Format

| Écrit dans le fichier | Affiché |
|---|---|
| `- [ ] texte {note}` | tâche vide, avec une note |
| `[En cours]` `[Validé]` `[Annulé]` | états d'une tâche (lus aussi : `[x]` `[~]` `[-]`) |
| `- ( ) texte` | choix ; `(OK)` `(Pas OK)` |
| `- Client {}` ou `### Client {}` | zone de texte seule |
| `<!-- noprint -->` en fin de ligne | ligne (ou section d'un titre) absente du rapport |

Les blocs de code et le code en ligne ne sont jamais interprétés.

## Fonctionnalités

- Plusieurs checklists ouvertes (onglets), glisser-déposer, « Ouvrir avec », récents.
- Un clic sur une case fait tourner son état ; clic droit pour choisir un état.
- Progression globale (barre par état) et par section ; filtres par état.
- Enregistrement automatique ; un fichier modifié par un autre programme n'est jamais
  écrasé sans question (relire ou écraser).
- Vue écran, page continue ou pages au format du papier (A4, Letter…), fidèles à l'impression.
- Export PDF identique à la vue « Pages », rapport HTML et export Markdown.
- Plusieurs fenêtres.
- Touche F1 (aide clavier), signature du programme et export du journal dans À propos.
- Modèles d'exemple en 4 langues (dossier `templates/` de ce dépôt, relus au démarrage) : la langue de l'interface est proposée.

Suite prévue (cahier des charges) : modèles et éditeur, types de champs (date avec
calendrier, heure, nombre…), variables, exports PDF / DOCX / CSV, mode serveur avec vues
web, comptes et travail à plusieurs.

## Données

Portable : réglages et journal dans `rusty_checklist-data` à côté de l'exécutable.

## Licence

GPL-3.0-or-later
