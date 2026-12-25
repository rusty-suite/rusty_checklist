# Rusty Checklist

Remplissez des checklists Markdown : cases à états, choix OK / Pas OK, notes, champs,
progression et rapports. Le fichier `.md` reste la source : il est lu et réécrit tel quel,
lisible dans n'importe quel éditeur et facile à versionner.

Programme de la suite **Rusty Suite** (interface commune, 7 langues, mise à jour vérifiée
et signée, portable).

## Format

Référence complète de chaque élément (rôle, comportement, options, syntaxe) : **[docs/ELEMENTS.md](docs/ELEMENTS.md)**, à tenir à jour avec chaque nouvel élément. Résumé :

| Écrit dans le fichier | Affiché |
|---|---|
| `- [ ] texte {note}` | tâche vide, avec une note |
| `[En cours]` `[Validé]` `[Annulé]` | états d'une tâche (lus aussi : `[x]` `[~]` `[-]`) |
| `- ( ) texte` | choix ; `(OK)` `(Pas OK)` |
| `- Client {}` ou `### Client {}` | zone de texte seule |
| `<!-- noprint -->` en fin de ligne | ligne (ou section d'un titre) absente du rapport |
| `<!-- count -->` / `<!-- nocount -->` en fin de ligne | compter la ligne dans l'avancement, ou non (par défaut : tâches et champs oui, choix `( )` non) |

Les blocs de code et le code en ligne ne sont jamais interprétés.

## Fonctionnalités

- Plusieurs checklists ouvertes (onglets façon navigateur), glisser-déposer, « Ouvrir avec », récents.
- **Éditeur** : mode Éditer pour composer une checklist ligne par ligne (titres, tâches, choix
  OK / Pas OK, champs, paragraphes, séparateurs), mode Texte pour écrire le Markdown coloré
  aux couleurs de la charte, nouvelle checklist vierge.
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

## Assistant de rédaction (modèle local)

Bouton « Assistant » (étincelle) : une **conversation** s'ouvre à droite de la checklist. On
demande une nouvelle liste (« visite technique d'un local électrique, avec photos du
tableau ») ou une modification de la liste ouverte (« ajoute une section sécurité »,
« retire les photos »). Un petit modèle de langage qui tourne **seulement sur ce poste**
(Qwen2.5 1,5B Instruct, licence Apache 2.0) rédige au format des checklists
(`docs/ELEMENTS.md`). Rien n'est envoyé sur Internet.

- **Il propose, vous décidez** : chaque proposition est montrée en différence (lignes
  ajoutées en vert, retirées barrées) avec « Appliquer » / « Refuser ». Rien n'est jamais
  appliqué tout seul.
- **Retour en arrière** : une proposition appliquée se défait par « Revenir en arrière » ou
  par Annuler (Ctrl+Z) : l'application est une seule étape de l'historique.
- **Affiner** : tant qu'une proposition attend, le message suivant la reprend (« plus
  court », « mets la date en haut »). Les cases déjà cochées et les champs déjà remplis
  gardent leur valeur.
- Modèle téléchargé une fois, avec accord (≈ 1,1 Go), vérifié par son empreinte avant usage ;
  supprimable dans la section « IA ».
- **Profils d'écriture** (section « IA ») : expliquer comment on veut ses listes (ton, niveau
  de détail, sections habituelles), sur ce poste ou dans son compte serveur ; l'assistant
  suit le profil choisi.
- Le programme utilise toujours son modèle local : le serveur n'est pas chargé. Sur la page
  web, le serveur peut rédiger pour les comptes qui ont le droit « Assistant depuis le web ».

## Mode serveur

La page **Serveur** partage des dossiers de checklists sur le réseau, par une vue web en HTTPS :

- **Dossiers partagés** : un ou plusieurs dossiers (ou lecteurs entiers), chacun placé où l'on
  veut dans l'arborescence vue par les utilisateurs (« Technique/Audits » → `E:\`), par
  glisser-déposer, avec un aperçu.
- **Modèles et listes partagées** : un fichier est un modèle (l'utiliser en fait une copie
  personnelle, l'original ne change pas) ou une liste partagée (remplie à plusieurs, en direct).
- **Espace personnel** par compte : les copies des modèles utilisés (« Mes listes »).
- **Comptes** (mot de passe Argon2id, 10 caractères au moins) et **groupes** ; **droits par
  dossier**, chacun comprenant les précédents :

  | Droit | Permet |
  |---|---|
  | Lire | voir les modèles et les listes |
  | Utiliser | partir d'un modèle (copie personnelle) |
  | Collaborer | remplir les listes partagées |
  | Créer | créer dossiers, listes et modèles |
  | Modifier les modèles | changer les modèles d'origine, les partager ou en refaire des modèles |
  | Gérer | tout |

  Le dossier le plus précis l'emporte ; un administrateur a tous les droits.
- Vue web : accueil (mes listes, récentes), dossiers et listes en cartes, liste détaillée
  modifiable selon les droits, vue résumé. Connexion reconnue des gestionnaires de mots de passe.
- Adresses : `https://<machine>.local:8445/`, adresses IP du poste et noms de domaine internes
  ou publics (couverts par le certificat).
- Certificat auto-signé créé une fois ; son **empreinte** s'affiche pour la vérifier dans le
  navigateur.
- **Découverte** : le serveur s'annonce sur le réseau local (mDNS, `_rusty-checklist._tcp`) ;
  la page Serveur des autres postes le trouve et l'ouvre dans le navigateur.
- Sécurité : jeton anti-CSRF, cookies `Secure` / `HttpOnly` / `SameSite=Strict`, politique de
  contenu stricte (aucun script en ligne), texte toujours échappé, chemins vérifiés (pas de
  sortie du dossier, pas de liens symboliques), blocage après des essais de connexion ratés.

## Client : listes d'un serveur

La page **Serveurs** du programme se connecte à un serveur Rusty Checklist (trouvé sur le
réseau local ou adresse saisie). Au premier contact, l'empreinte du certificat est montrée
pour être comparée avec celle de la page Serveur, puis elle est exigée à chaque connexion.
On y retrouve « Mes checklists » et les dossiers ; une liste s'ouvre dans un onglet, et
chaque case cochée part au serveur sous forme d'instruction (droits, historique, conflits :
le premier arrivé gagne). Le programme n'écrit jamais lui-même dans les fichiers du serveur.

Suite prévue (cahier des charges) : types de champs (date avec
calendrier, heure, nombre…), variables, exports DOCX / CSV, édition à distance dans le client.

## Données

Portable : réglages, journal, comptes et certificat du serveur dans `rusty_checklist-data`
à côté de l'exécutable.

## Licence

GPL-3.0-or-later
