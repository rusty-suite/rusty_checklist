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

- Plusieurs checklists ouvertes (onglets façon navigateur), glisser-déposer, « Ouvrir avec », récents.
- **Éditeur** : mode Éditer pour composer une checklist ligne par ligne (titres, tâches, choix
  OK / Pas OK, champs, paragraphes, séparateurs), nouvelle checklist vierge.
- Un clic sur une case fait tourner son état ; clic droit pour choisir un état.
- Progression globale (barre par état) et par section ; filtres par état.
- Enregistrement automatique ; un fichier modifié par un autre programme n'est jamais
  écrasé sans question (relire ou écraser).
- Pages centrées au format du papier (A4, Letter…) par défaut, page continue ou vue écran ;
  fidèles à l'impression.
- Export PDF identique à la vue « Pages », rapport HTML et export Markdown.
- Plusieurs fenêtres.
- Touche F1 (aide clavier), signature du programme et export du journal dans À propos.
- Modèles d'exemple en 4 langues (dossier `templates/` de ce dépôt, relus au démarrage) : la langue de l'interface est proposée.

## Mode serveur

La page **Serveur** partage un dossier de checklists sur le réseau, par une vue web en HTTPS :

- **Comptes** (mot de passe Argon2id, 10 caractères au moins) et **groupes** ; **droits par
  dossier** : lecture, remplissage, modification (créer des dossiers et des listes) ou gestion.
  Le dossier le plus précis l'emporte ; un administrateur a tous les droits.
- Vue web : accueil (récents), arborescence selon les droits, liste détaillée modifiable
  (états, notes) et vue résumé de l'avancement. Les modifications des autres s'affichent en direct.
- Adresses : `https://<machine>.local:8445/`, adresses IP du poste et noms de domaine internes
  ou publics (couverts par le certificat).
- Certificat auto-signé créé une fois ; son **empreinte** s'affiche pour la vérifier dans le
  navigateur.
- **Découverte** : le serveur s'annonce sur le réseau local (mDNS, `_rusty-checklist._tcp`) ;
  la page Serveur des autres postes le trouve et l'ouvre dans le navigateur.
- Sécurité : jeton anti-CSRF, cookies `Secure` / `HttpOnly` / `SameSite=Strict`, politique de
  contenu stricte (aucun script en ligne), texte toujours échappé, chemins vérifiés (pas de
  sortie du dossier, pas de liens symboliques), blocage après des essais de connexion ratés.

Suite prévue (cahier des charges) : types de champs (date avec
calendrier, heure, nombre…), variables, exports DOCX / CSV, édition à distance dans le client.

## Données

Portable : réglages, journal, comptes et certificat du serveur dans `rusty_checklist-data`
à côté de l'exécutable.

## Licence

GPL-3.0-or-later
