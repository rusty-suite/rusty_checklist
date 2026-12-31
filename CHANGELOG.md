# Changelog



Toutes les modifications notables de ce projet sont documentées ici.



Le format suit [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/)

et le projet respecte le [Versionnage sémantique](https://semver.org/lang/fr/) :

`MAJEUR.MINEUR.CORRECTIF`, tags Git `vX.Y.Z` identiques à la version de `Cargo.toml`.



## [Non publié]

### Ajouté
- Certificat d'un serveur changé (serveur réinstallé) : ancienne et nouvelle empreinte montrées, case « je suis sûr » puis « Faire confiance au nouveau certificat et se connecter » ; rien n'est envoyé avant l'accord.
- Liste des serveurs mémorisés dans la page de connexion : se connecter à l'un d'eux ou le retirer (identifiants et certificat oubliés, confirmation en deux clics).

## [0.31.0] - 2026-12-31

### Ajouté
- Assistant beaucoup plus rapide : nouveau moteur llama.cpp (même modèle, rien à retélécharger) ; une liste en une quinzaine de secondes au lieu d'une minute et demie sur le processeur.
- Carte graphique utilisable par l'IA (Vulkan : NVIDIA, AMD, Intel) : réglage « Calcul de l'IA » dans la section IA (Automatique, Processeur seulement, Carte graphique), cartes détectées et endroit de la dernière rédaction. Automatique : carte dédiée s'il y en a une, sinon le processeur.
- Poste sans Vulkan (pas de pilote graphique) : le programme démarre et l'IA tourne sur le processeur avec l'ancien moteur.
- Bouton « Corriger l'orthographe » dans la conversation : l'IA corrige l'orthographe, la grammaire et la ponctuation de toute la liste (titres, lignes, notes, valeurs), sans rien changer d'autre ; les cases cochées le restent ; proposition à appliquer ou refuser.
- Administration : réglage « Calcul de l'IA » du serveur, ses cartes graphiques et l'endroit de la dernière rédaction.

### Modifié
- Le programme Windows n'a plus besoin des bibliothèques Visual C++ (runtime lié dans l'exe).

## [0.30.2] - 2026-12-31

### Corrigé
- La croix « Retirer cette image » d'une image jointe clignotait quand la souris était dessus.
- Chaque onglet est indépendant : ouvrir la conversation avec l'assistant, choisir un profil, le mode (Remplir, Éditer, Texte), le zoom ou une recherche ne change plus les autres onglets.

## [0.30.1] - 2026-12-30

### Corrigé
- Joindre une photo à une liste d'un serveur échouait (« connexion abandonnée », erreur 10053) : l'envoi entier devait tenir en 15 secondes. Les images sont maintenant envoyées par morceaux, chacun dans le délai, avec reprise automatique après une coupure.

### Ajouté
- Envoi des images en tâche de fond (la fenêtre ne se fige plus) : progression, « Annuler » (l'envoi en cours est effacé sur le serveur), fichier introuvable au moment de son tour signalé et sauté sans bloquer les autres.
- Serveur plus ancien (sans envoi par morceaux) : envoi en une fois avec un délai allongé.

## [0.30.0] - 2026-12-30

### Ajouté
- Champ « images à joindre » à l'écran et dans le panneau Remplir : vignette et nom de chaque image (ou sa description), « Décrire avec l'IA », « Retirer », « Ajouter ».
- Description des images par une IA locale (BLIP, ≈ 259 Mo, téléchargé une fois avec accord, vérifié) ; traduite dans la langue de l'interface si le modèle de rédaction est installé. Automatique si le champ le demande (`describe`). Sans le modèle, son installation est proposée. Carte « Description des images » dans la section IA.

### Corrigé
- Ajouter une image dans un champ « images à joindre » ne faisait rien en vue Écran (bouton inactif, vignettes vides) : l'origine des images est maintenant connue de toutes les vues.
- Une image refusée (format, taille, droits) est signalée par une notification au lieu d'être ignorée en silence.

## [0.29.0] - 2026-12-25

### Ajouté
- Assistant en conversation dans la checklist (colonne à droite, tous les modes) : nouvelle liste ou modification de la liste ouverte, demande affinée message après message.
- Propositions montrées en différence (lignes ajoutées, retirées), appliquées seulement sur « Appliquer » ; « Revenir en arrière » ou Annuler (Ctrl+Z) défait une proposition appliquée.
- Section « IA » : état de l'assistant du serveur connecté (modèle installé, droit du compte).
- Administration : droit « Assistant depuis le web » par compte, modèle de l'assistant du serveur (télécharger, supprimer).

### Modifié
- Une modification garde l'état des cases et la valeur des champs inchangés.
- L'assistant (consignes, vérification, modèle) est dans la bibliothèque commune, partagé avec le serveur.

## [0.28.0] - 2026-12-24

### Ajouté
- Assistant de rédaction : un modèle de langage local (Qwen2.5 1,5B Instruct, sur le processeur, rien n'est envoyé sur Internet) rédige une nouvelle checklist ou des lignes à ajouter, à partir d'une demande en langage courant ; proposition vérifiée et appliquée seulement après accord.
- Modèle téléchargé à la demande (≈ 1,1 Go, accord demandé, empreinte vérifiée), supprimable dans la section « IA ».
- Section « IA » : modèle local (état, téléchargement, suppression), modèle du serveur, profils d'écriture.
- Profils d'écriture multiples, à noms uniques (renommer, dupliquer, supprimer), sur ce poste ou dans son compte serveur (privés : aucun autre compte n'y accède), copiés ou déplacés de l'un à l'autre ; profil par défaut ; choix du profil dans l'assistant. L'ancien profil unique des réglages devient « Mon profil ».
- Variables de balises (`@task`, `@choice`, `@field.date`, `@field.images`…, une par sorte d'élément) dans l'éditeur de profils : colorées, autocomplétion après `@`, description au survol, liste complète ; leur syntaxe est donnée au modèle.

## [0.27.0] - 2026-12-24

### Ajouté
- Images jointes : images fixes (`![légende](.images/…)`, logo, schéma) en galerie de vignettes, ajoutées par le bouton « Image » du mode Éditer ou par dépôt de fichiers sur la feuille ; une ou plusieurs à la fois.
- Champ « images à joindre » (`<!-- images -->`, nouveau type de ligne) : la personne qui remplit ajoute ses images (bouton ou dépôt) et les retire (« × ») ; option `icons` (noms au lieu des vignettes) ; option `describe` lue (description automatique à venir avec le modèle d'images).
- Images rangées dans le dossier caché `.images` à côté des listes, un fichier par contenu (une même image gardée une fois) ; formats PNG, JPEG, GIF, WebP (SVG refusé), 10 Mo au plus.
- Listes d'un serveur : images envoyées au serveur et téléchargées une fois (cache) ; « Vider le cache des images » dans les réglages.
- PDF : images intégrées (JPEG repris tel quel, autres formats réduits avec leur transparence), une seule fois chacune ; `<!-- noprint -->` les laisse hors de l'impression.
- Référence de chaque élément d'une checklist (rôle, comportement, options, syntaxe) : `docs/ELEMENTS.md`.

### Modifié
- Un clic hors de toute ligne (marges, entre deux feuilles) enlève la sélection de la ligne choisie.

### Corrigé
- Un paragraphe marqué `<!-- noprint -->` était imprimé quand même.
- Aperçu du mode Texte (et aperçus d'impression) : des lignes se chevauchaient. Une case sans note était mesurée à la largeur de l'impression mais dessinée à la largeur de l'écran, plus étroite : son texte, sur plus de lignes, débordait sur la ligne suivante.

## [0.26.4] - 2026-12-14

### Modifié
- Kit Rusty Suite v0.26.0.

## [0.26.3] - 2026-12-11

### Corrigé
- Un modèle du serveur passe de nouveau en mode **Éditer** ou **Texte** depuis le curseur « Mode » (et Ctrl+2 / Ctrl+3) quand le compte a le droit « Modifier les modèles » : le modèle lui-même est alors modifié et envoyé sur « Enregistrer ». En Remplir, écrire crée toujours sa copie. Sans ce droit, une info-bulle explique pourquoi le mode reste sur Remplir.

## [0.26.2] - 2026-12-10

### Corrigé
- Ouvrir un modèle du serveur affiche de nouveau **le modèle**. En mode normal, écrire dedans crée une nouvelle copie, où tout est enregistré ; le modèle ne change pas (la version 0.26.1 ouvrait directement une nouvelle liste).
- Un modèle ne peut pas être marqué comme terminé (menu du clic droit limité à ses propres listes).
- Survol de l'onglet d'une liste du serveur : seulement le nom choisi, jamais le nom de fichier ; emplacement « Mes listes » dans l'aperçu.

## [0.26.1] - 2026-12-10

### Corrigé
- Modèle et liste sont maintenant strictement séparés : ouvrir un modèle du serveur demande toujours ce qu'on veut en faire (« Utiliser » crée une nouvelle liste nommée, « Éditer » ouvre le modèle avec le droit), comme pour un modèle de ce poste. Un modèle ouvert est en lecture seule et ne se transforme plus en liste quand on coche une case : la fenêtre « Utiliser ce modèle » s'ouvre à la place.

## [0.26.0] - 2026-12-10

### Ajouté
- **Fenêtre Imprimer** (Ctrl+P, bouton Imprimer) : aperçu des pages tel qu'imprimé, choix de l'imprimante — celles du poste, ou celles **partagées par le serveur** connecté (serveur v0.14) —, papier et orientation, nombre de copies, mots de passe masqués ou non. Le document est envoyé **directement** à l'imprimante avec son papier et son orientation (le lecteur PDF du système n'impose plus ses réglages) ; « Ouvrir le PDF » reste proposé.
- **Avancement** : les choix `( )` ne comptent plus par défaut ; marque `<!-- count -->` en fin de ligne pour compter un choix, `<!-- nocount -->` pour ne pas compter une tâche ; réglage « Compter dans l'avancement » de la ligne sélectionnée (mode Éditer) et bouton « Compté » du mode Texte. Les filtres par état montrent toujours toutes les cases.
- **Contrôle de version avec le serveur** (standard de compatibilité Rusty Suite) : la version du serveur est lue à la connexion ; une fonction que le serveur ne connaît pas affiche un message clair qui dit quoi mettre à jour (le serveur ou le programme), au lieu d'une erreur.
- **Export** : le nom proposé est le premier titre de la liste, sans les caractères refusés par Windows.

### Corrigé
- **PDF et impression** : un libellé sur deux lignes passait sur la ligne suivante (texte superposé) ; une case sans note utilise maintenant toute la largeur de la ligne.
- **Serveur, arborescence** : les modèles d'un dossier apparaissent sous le dossier déroulé.

## [0.25.1] - 2026-12-10

### Corrigé
- **Ouvrir un modèle dans un dossier du serveur** montrait une de mes listes au lieu du modèle : le modèle s'ouvre maintenant lui-même ; sa première modification crée une nouvelle liste (nom demandé). « Utiliser ce modèle », « Mes listes de ce modèle… » et « Éditer » restent au clic droit et dans l'aperçu.

## [0.25.0] - 2026-12-09

### Ajouté
- **Génération des mots de passe réglable par champ** : rouage « Génération du mot de passe » en mode Éditer (modèle, structure). Par défaut, 2 mots inventés prononçables avec un chiffre collé à la fin de chaque mot, séparés par « - » (`tavimo4-rebuko7`) ; au choix : mots ou caractères, nombre / longueur, séparateur (tiret, espace, tiret bas, point, aucun), chiffres, symboles, majuscules ; exemple et solidité affichés. Réglages écrits dans la marque du champ (`<!-- password words=3 sep=space -->`).

### Modifié
- Structure de sa liste du serveur : plus de boutons, le **curseur Mode** (Éditer, Texte) suffit ; enregistrement comme partout (bouton, Ctrl+S, automatique), annuler / rétablir ; revenir à Remplir avec des changements non enregistrés demande « Enregistrer » ou « Abandonner ».

### Corrigé
- **Changements de structure perdus** sur une liste du serveur : après une case remplie, le serveur refusait l'enregistrement (texte de base périmé) ; la base est maintenant relue au moment d'enregistrer.

## [0.24.0] - 2026-12-09

### Ajouté
- Serveur : clic droit sur un modèle **« Mes listes de ce modèle… »** (listes en cours seulement, ouvrir ou « Nouvelle liste ») ; le modèle montre « N en cours ».
- Clic droit sur une de mes listes du serveur : **« Marquer comme terminée » / « Rouvrir »** ; dans « Mes listes », les terminées sont atténuées et rangées à la fin.

### Modifié
- Ouvrir un modèle dans un dossier du serveur ouvre le modèle (Utiliser / Éditer), plus sa liste ; **« Utiliser » crée une nouvelle liste à chaque fois** (serveur v0.12.0 ou plus récent).

## [0.23.0] - 2026-12-09

### Ajouté
- Modification de la structure : bouton **« Annuler »** à côté de « Enregistrer et terminer » (la liste revient à la version du serveur).
- Feuille : **Tab ou Entrée** passe à la note ou au champ suivant, **Maj+Tab** au précédent (les notes déjà écrites comprises).

## [0.22.3] - 2026-12-09

### Modifié
- « Modifier la structure » et « Enregistrer et terminer » : simple **bouton dans la barre d'outils**, plus de bandeau.

### Corrigé
- Changement de structure refusé par le serveur : le message explique la cause (serveur Rusty Checklist Server antérieur à 0.10.0 à mettre à jour, ou liste partagée) au lieu de « ce changement n'est pas permis pour votre compte ».

## [0.22.2] - 2026-12-09

### Corrigé
- **Choix « ( ) » invisibles en remplissant** quand « Aperçu d'impression » est activé : les choix pas encore répondus (non imprimés) disparaissaient et ne pouvaient plus être remplis. Ils restent affichés en mode Remplir ; l'impression et le PDF ne changent pas.

## [0.22.1] - 2026-12-09

### Ajouté
- Champ Mot de passe : **œil** pour cacher le mot de passe à l'écran (lisible par défaut) ; réglage **« Masquer les mots de passe à l'impression »** (Paramètres) pour l'impression, le PDF et les exports.

### Corrigé
- **Verrou** des mots de passe absent sur une liste du serveur : il est maintenant proposé sur sa propre liste (non partagée), le texte entier part au serveur (v0.10.0 ou plus récent).

## [0.22.0] - 2026-12-09

### Ajouté
- **Modifier la structure d'une liste déjà remplie** sur le serveur (sa propre liste, non partagée) : bandeau « Modifier la structure », puis le mode Éditer (par exemple un champ texte qui devient un champ Date) ; les valeurs saisies restent ; « Enregistrer et terminer » envoie la nouvelle structure (serveur v0.10.0 ou plus récent). Une liste de ce poste se modifie déjà avec le mode Éditer.
- **Exporter ▾ « Modèle vide (.md) »** : la liste enregistrée comme modèle, cases, notes et valeurs effacées (un mot de passe verrouillé reste).

## [0.21.1] - 2026-12-09

### Ajouté
- Dupliquer / copier une liste : **« Garder les commentaires »** (notes des cases et valeurs des champs), séparé de « Garder les réponses » (états des cases) ; les deux désactivés : une liste vierge (un mot de passe verrouillé reste).
- Écran de connexion au serveur : bouton **« Arrêter »** après 3 secondes, pour travailler sur ce poste sans attendre.

### Modifié
- Démarrage : **vérification des mises à jour d'abord** (fenêtre proposée si une version existe), connexion automatique au serveur ensuite.
- **Sans réseau** (câble débranché, Wi-Fi coupé) : « Pas de réseau » tout de suite, aucune recherche de serveur ; même message pour « Se connecter ».

### Corrigé
- **Plantage en cliquant dans une note déjà écrite** (souvent sur une liste copiée, dont les notes sont remplies) : avec l'accessibilité de Windows active, le programme se fermait (« Focused id … is not in the node list »).
- **Plantage en fermant un onglet** (le dernier, ou un onglet à droite de l'onglet actif) : le programme se fermait (« index out of bounds »).

## [0.21.0] - 2026-12-09

### Ajouté
- **Vue web déjà connectée** : « Ouvrir le site » et, sur l'onglet d'une liste du serveur, « Ouvrir dans le navigateur » ouvrent la page connectée au même compte, sans redemander le mot de passe (ticket à usage unique ; serveur v0.9.0 ou plus récent).
- **Dupliquer une liste** : clic droit sur un onglet « Dupliquer… », clic droit sur une liste dans Fichiers « Copier vers une nouvelle liste… » : nouvelle liste au nom proposé « Nom (copie) », sélectionné pour être changé tout de suite (par exemple le nom d'un autre client) ; réponses remises à vide sauf « Garder les réponses ». Locale à côté de l'original, brouillon, ou dans « Mes listes » sur le serveur.
- **Champ Date** : bouton calendrier (kit v0.20.0) sur la feuille, dans le panneau et dans la vue écran ; date `jj.mm.aaaa`.
- **Champ Mot de passe** : « Générer » (aléatoire du système, 16 caractères, sans caractères ambigus), « Copier », masqué hors saisie ; **verrou** pour conserver le mot de passe créé (plus modifiable ni régénéré). Une nouvelle liste (modèle utilisé, liste dupliquée, « Tout remettre à vide ») efface un mot de passe non verrouillé et garde un mot de passe verrouillé.
- **Sections entières sur une page** : bouton dans la barre d'outils, écrit `<!-- keep-sections -->` en tête du fichier ; une section qui tient sur une page n'est plus coupée entre deux pages (feuilles, impression, PDF).

### Modifié
- Utiliser un modèle propose toujours le nom de la copie (« Modèle – date », « (2) » si ce nom existe déjà), sélectionné pour être changé, même avec « Ne plus demander » ; la copie prend ce nom comme titre : plusieurs copies du même modèle ouvertes ensemble restent distinctes dans les onglets.
- Lignes faites d'un seul commentaire HTML (`<!-- … -->`) : ni affichées ni imprimées, comme en Markdown.
- Kit Rusty Suite v0.20.0.

### Corrigé
- Fermer le dernier onglet : le bouton « Fermer » reste à sa place (grisé) au lieu de disparaître, rien ne glisse sous la souris.

## [0.20.0] - 2026-12-07

### Ajouté
- **Profils de serveurs** : plusieurs serveurs mémorisés (« Rester connecté »), sondés en arrière-plan (pastille verte joignable, rouge injoignable). Au démarrage, connexion au dernier serveur utilisé s'il répond, sinon au premier profil joignable ; sans serveur, l'explorateur passe en local.
- **Voyant de connexion** dans la barre d'outils, à gauche de « Nouvelle fenêtre » : vert connecté, rouge non connecté ; au survol, le profil utilisé ; au clic, les profils pour changer de serveur, se déconnecter ou gérer les serveurs.

## [0.19.1] - 2026-12-06

### Corrigé
- Fichiers, côté serveur : « Mes listes » se chargeait sans fin (le serveur écrit son espace personnel « ~/ », la page le redemandait sans arrêt) ; même correction dans les fenêtres Enregistrer et Importer.

## [0.19.0] - 2026-12-06

### Ajouté
- **Fichiers** : un seul explorateur pour ce poste et pour le serveur (sélecteur Local ⇄ Serveur, fil d'Ariane, accès rapide, dossiers favoris, arbre du serveur) ; tableau avec nature (Modèle, Ma copie, Partagée, Brouillon, Markdown), progression et date ; aperçu de la première page et une seule action principale (Utiliser ce modèle, Ouvrir, Ouvrir le dossier) ; dépôt de fichiers pour importer (serveur) ou ouvrir (local).
- **Checklist** : éditeur de pages comme Rusty PDF. Onglets avec la nature et un point « modifié », annuler / rétablir, mode Remplir · Éditer · Texte, vue, zoom (Ctrl + molette, Ctrl+0), format du papier, recherche (Ctrl+F), colonne Plan / Pages avec la progression de chaque section, panneau de droite selon le mode.
- Mode **Éditer** sur la page : ligne choisie modifiable sur place, poignées pour déplacer une ligne ou une section entière, barre « + » pour insérer dessous, propriétés de la ligne (type, imprimer), dupliquer, supprimer ; mode **Texte** avec l'aperçu de la page à côté (ligne du curseur cadrée, clic dans l'aperçu pour aller à la ligne).
- Fenêtres **Enregistrer** (sur ce poste ou sur le serveur, avec la nature de la liste), **Importer** en trois étapes (fichiers, destination, vérification des noms en double) et **Ouvrir un modèle** (Utiliser ou Éditer, avec la raison quand Éditer n'est pas permis ; « Ne plus demander »).
- Modèles du serveur : « Utiliser » crée sa copie, « Éditer le modèle » (droit « Modifier les modèles ») l'enregistre sans jamais écraser une version plus récente ; bandeau d'avertissement pendant l'édition d'un modèle d'origine.
- Barre d'outils : Exporter ▾ (PDF, HTML, Markdown) et Imprimer ; barre d'état : serveur connecté et heure du dernier enregistrement ; raccourcis Ctrl+1 / 2 / 3, Ctrl+N, Ctrl+I, Ctrl+P, Ctrl+Z / Y, Ctrl+Maj+L.

### Modifié
- **Nouvelle interface** (charte Rusty Suite, section 12) : quatre sections, **Fichiers**, **Checklist**, **Serveurs** et **Administration** ; le menu est réduit dans l'éditeur, et cet état est mémorisé par section.
- Page Serveurs : connexion, comptes mémorisés et notifications ; les listes du serveur se parcourent dans Fichiers.

## [0.18.0] - 2026-12-06

### Ajouté
- Connecté à un serveur, l'accueil des Listes montre d'abord ses dossiers (fil d'Ariane, dossier parent, sous-dossiers et checklists) pour choisir la liste à ouvrir ; la création passe sur une seule ligne.

### Modifié
- Page Serveur : les dossiers passent avant « Mes checklists ».

## [0.17.0] - 2026-12-06

### Modifié
- Composants du kit v0.16.0 : cloche de notifications (pastille rouge, oscillation de 5 s) et bouton « Envoyer des modèles… » qui s'allume dès qu'un fichier est glissé sur la fenêtre.

### Corrigé
- Textes et boutons qui se chevauchaient (carte « Connecté à … », administration, fichiers récents, modèles, cloche), quelle que soit la langue : le texte passe à la ligne ou laisse la place aux boutons.

### Ajouté
- Enregistrer sur le serveur : **créer un dossier** depuis l'explorateur intégré (là où l'on peut créer : son espace, ou droit « Créer »), puis y enregistrer directement.

## [0.16.0] - 2026-12-06

### Ajouté
- **Cloche de notifications** dans le client (mêmes notifications que la vue web, serveur 0.5 ou plus) : nombre de non lues sur la cloche et dans le menu « Serveurs », nouvelle notification annoncée (la cloche s'anime 5 s), liste, « Tout marquer comme lu » (aussi au clic droit).

## [0.15.2] - 2026-12-06

### Corrigé
- **Connexion impossible avec la double authentification** : le client demande maintenant le code à 6 chiffres de l'application d'authentification après le mot de passe (code faux : nouvel essai ; « Rester connecté » mémorise le mot de passe, le code reste demandé).

## [0.15.1] - 2026-12-05

### Modifié
- Éditeur : plus de place pour la checklist. Brouillon non encore envoyé : le bouton « Enregistrer » de la barre d'outils devient « Enregistrer sur le serveur » et une petite étiquette « Brouillon » remplace le grand bandeau ; la barre de progression n'est plus affichée en mode Éditer / Texte.

## [0.15.0] - 2026-12-05

### Modifié
- **Connecté à un serveur, les checklists s'enregistrent uniquement sur lui** : plus d'explorateur de fichiers du système ; une nouvelle checklist est un brouillon interne, puis « Enregistrer » (Ctrl+S) ouvre un explorateur intégré qui ne montre que Mes listes et les dossiers où l'on a un droit, « Enregistrer ici » seulement où l'on peut créer. Pour une copie sur son poste : Exporter.

### Ajouté
- Accès direct (serveur 0.4 ou plus) : la page Serveurs ne montre que les dossiers où l'on a un droit, en premier niveau, sans les dossiers parents ; droit « Masqué » dans la page Administration.

## [0.14.1] - 2026-12-04

### Corrigé
- Lignes à choix écrites en oui / non (`(Oui)`, `(Non)`, `(x)`, `(Yes)`, `(Ja)`…) : lues comme des cases à choix cochables (OK / Pas OK / vide) au lieu de texte.

## [0.14.0] - 2026-12-04



### Corrigé

- Linux : le logo du programme s'affiche dans le dock et la barre des tâches (identifiant d'application = lanceur du paquet .deb).



### Ajouté

- **Mode service** (standard Rusty Suite) : page Serveur, panneau « Mode service » pour installer le serveur en service (démarre avec l'ordinateur, redémarre seul après une panne, sans fenêtre), le redémarrer ou le retirer, avec son état (en marche depuis…, adresses). Droits d'administration demandés au système (UAC, `pkexec`). Lancement sans fenêtre : `--serve --data <dossier>`.



- **Importer des modèles par glisser-déposer** dans la vue web : sur une page de dossier où l'on peut créer, déposer un ou plusieurs fichiers Markdown les importe comme modèles (ou comme listes de son espace), avec le bilan des fichiers importés et refusés.

- Client : page **Administration** (compte administrateur d'un serveur `rusty_checklist_server` 0.2 ou plus ; renommer un compte : 0.3 ou plus) : comptes (création, renommage, mot de passe, rôle, suppression), groupes, membres, droits par dossier, nouveaux dossiers, par l'API du serveur (mêmes opérations que sa page web).

- Client : **« Rester connecté »** : le mot de passe est gardé chiffré pour le compte de l'utilisateur sur ce poste (Windows : DPAPI ; Linux : clé hors du dossier de données) et le programme se reconnecte seul au démarrage (empreinte du serveur déjà confirmée exigée) ; « Oublier cette connexion » ; mot de passe mémorisé refusé : oublié et redemandé.

- Client : **animation d'ouverture** à la connexion (logo au centre de la fenêtre, puis réussite ou échec).

- Client : **« Envoyer des modèles… »** et glisser-déposer de fichiers Markdown sur la fenêtre (page Serveurs) : ils vont dans le dossier affiché du serveur, selon les droits.



### Modifié

- **Le serveur devient un programme séparé, `rusty_checklist_server`** (pages Serveur et Comptes, mode service, vue web retirées du client). Il reprend au premier démarrage comptes, droits, partages, certificat et réglages de ce programme. Un ancien service installé par ce programme s'arrête en l'expliquant dans le journal : installer `rusty_checklist_server` puis retirer l'ancien service.

- Kit Rusty Suite v0.14.0 (secrets chiffrés ; mise à jour Linux par le paquet .deb).

- Kit Rusty Suite v0.12.1.

- Structure : bibliothèque commune `checklist_core` (modèle, Markdown, protocole, export, recherche, écriture sûre), première étape de la séparation en client (`rusty_checklist`) et serveur (`rusty_checklist_server`).



## [0.13.0] - 2026-12-04



### Ajouté

- Serveur : remplir un modèle crée une **checklist de travail sous son propre nom** (nom du modèle et date du jour), et la page **propose aussitôt de la renommer** pour la retrouver ; le modèle ne change pas.

- Les checklists de travail indiquent **« Créée depuis le modèle … »** dans les listes (web et client) et sur leur page ; les badges « Modèle » et « En cours » restent affichés.

- **Menu du clic droit** sur les listes (web et client) : ouvrir, ouvrir dans un nouvel onglet, exporter, renommer, se retirer du partage, supprimer, **selon les droits** du compte ; les actions sensibles ouvrent leur confirmation.

- **Se retirer d'un partage** (liste partagée avec des personnes choisies) avec **double validation** (case « Je confirme » puis bouton) ; le partage reste restreint, il ne s'ouvre jamais à tout le dossier. Un accès donné par un groupe est signalé (il se retire par la personne qui a partagé).

- Client lourd : à la première réponse dans un modèle, une fenêtre propose de nommer la checklist de travail ; l'onglet porte son nom, et l'en-tête dit si l'on remplit un **modèle** ou **sa checklist de travail**.



## [0.12.0] - 2026-12-03



### Ajouté

- **Plusieurs droits sur un même dossier** (ex. Utiliser + Collaborer) ; les droits **s'additionnent** : ceux du compte, de ses groupes et des dossiers parents. N'importe quel droit permet de voir le dossier ; Gérer comprend tous les autres.

- **Recherche** de checklists par mots, tolérante aux fautes de frappe (majuscules et accents ignorés) : champ dans l'en-tête du site, page de résultats, et sur la page Serveurs du programme. Seules les listes visibles par le compte sont trouvées.

- Page Serveurs du programme : bouton **Ouvrir le site** (le même serveur dans le navigateur).



### Modifié

- Éditeur des droits : une pastille retirable par droit, ajout toujours possible et sans limite (tous les dossiers, ou « Autre dossier… »), le dossier choisi reste sélectionné pour l'ajout suivant.

- Les droits existants sont convertis automatiquement : un ancien niveau devient ce droit et ceux en dessous (rien ne change pour les comptes).



### Corrigé

- Au-delà de quelques droits sur un compte ou un groupe, la ligne d'ajout disparaissait.

- Un dossier sans accès n'est jamais montré, même si un droit vise un sous-dossier qui n'existe plus.

- Vue web : boutons « Exporter… » et « Renommer » mal formatés.



## [0.11.0] - 2026-12-03



### Ajouté

- Page **Comptes** à part (comptes, groupes, droits), avec l'espace personnel de chaque compte (nombre de listes, ouvrir le dossier).

- **Suppression d'un compte** : ses listes partagées sont transmises à la première personne invitée (sinon un membre d'un groupe invité) ; son espace personnel peut être exporté puis supprimé ; un mot aléatoire est à recopier pour valider.

- Vue web : **renommer** sa liste ou une liste partagée ; **propriétaire** affiché ; **supprimer** (deux temps, vers la corbeille du serveur) sa liste, une liste partagée, un modèle ou un dossier selon les droits.

- Vue web : **créateur de modèles** (« Nouveau modèle » ouvre l'éditeur, boutons d'insertion) ; **importer** un modèle ou sa liste (.md) ; **exporter** en Markdown ou en rapport HTML (à imprimer ou enregistrer en PDF).

- Vue web : **logo** (en-tête, connexion, icône d'onglet) et animation d'ouverture.

- Serveur : **fichiers déplacés sur le disque** (hors du programme), les chemins des droits, des partages, de l'historique et des listes personnelles suivent seuls.



### Modifié

- « Inviter… » : choix des personnes et groupes dans une liste avec recherche.

- « Mes listes » montre toutes ses listes, en cours ou partagées par soi, puis celles où l'on est invité.

- « Qui a accès » ne montre plus un administrateur qui n'a accès que par son rôle.



## [0.10.0] - 2026-12-03



### Ajouté

- **Mes partages** (accueil web et page Serveurs du programme) : « On m'a invité » (avec qui m'a invité) et « J'ai invité » (avec qui).



### Corrigé

- Une liste supprimée, ou dont l'accès a été retiré, n'apparaît plus nulle part (accueil, dossiers, résumé, programme) ; les partages de fichiers supprimés hors du programme sont oubliés au démarrage du serveur.

- Programme : un onglet d'une liste du serveur se ferme avec un message si l'accès est retiré ou la liste supprimée ; la page Serveurs se relit seule.

- Récents : les fichiers supprimés ou déplacés sont retirés de la liste.



## [0.9.0] - 2026-12-03



### Ajouté

- **Client lourd** : page « Serveurs » pour se connecter à un serveur Rusty Checklist (trouvé sur le réseau ou adresse saisie). L'empreinte du certificat est montrée et confirmée au premier contact, puis exigée à chaque connexion (une empreinte différente est refusée). On y voit « Mes checklists » et les dossiers, et une liste s'ouvre dans un onglet : chaque modification part au serveur sous forme d'instruction (droits, historique, protection des conflits), et les changements des autres sont relus régulièrement.

- Vue web : **éditeur des modèles** (Markdown coloré) pour le droit « Modifier les modèles », enregistré seulement si personne n'a changé le modèle entre-temps.



### Modifié

- **Plus simple pour l'utilisateur** : chaque checklist est « À commencer », « En cours » (sa liste) ou « Partagée ». Ouvrir une checklist et cocher une case commence sa liste ; un seul bouton **« Inviter… »** pour la remplir à plusieurs (choix des personnes et groupes, qui a accès, retirer). Accueil « Mes checklists » puis « Commencer une checklist ».

- **Une seule liste par modèle et par personne**, rangée sous un identifiant caché : plus de copies « visite (2) » ; ouvrir un modèle déjà commencé rouvre sa liste, avec « Voir le modèle ».



### Supprimé

- Boutons « Utiliser ce modèle », « Créer une liste partagée », « Partager ma liste » et « Changer le partage » (remplacés par le fonctionnement ci-dessus et « Inviter… »).



## [0.8.0] - 2026-12-03



### Ajouté

- Page Serveur : gestion complète des **comptes et groupes**. Chaque compte a ses droits propres (dossier → droit), ses groupes (cases à cocher), son mot de passe, et un résumé des **droits effectifs** avec leur provenance (droit propre, groupe, administrateur). Chaque groupe se renomme, a ses droits et ses **membres** gérés de son côté.

- Vue web : **partager avec des personnes choisies** (comptes et groupes) en créant une liste partagée ou en partageant sa liste ; seules elles, la personne qui l'a partagée et les administrateurs la voient et la remplissent. « Partagée avec : … » sur la liste, partage modifiable par qui l'a partagée ou un gestionnaire, section « Partagées avec moi » sur l'accueil.

- Vue web : panneau **« Qui a accès »** sur chaque liste partagée (compte, peut voir ou remplir, provenance : nommé, groupe, droit sur le dossier, administrateur) et bouton **Retirer** pour qui règle le partage ; une liste partagée avec tout le dossier devient alors partagée avec les personnes qui la remplissaient, sauf celle retirée.

- Choix du dossier d'un droit dans la **liste des dossiers disponibles** du serveur (dossiers montés, sous-dossiers et dossiers virtuels, racine comprise) au lieu de le taper.



### Corrigé

- Fenêtre Paramètres coupée sur un petit écran : son contenu défile, titre et boutons restent visibles (kit Rusty Suite v0.10.1).



## [0.7.0] - 2026-12-03



### Ajouté

- Serveur : option « Démarrer à l'ouverture du programme » (fenêtre principale seulement), réglable à tout moment dans la page Serveur.



## [0.6.0] - 2026-12-03



### Ajouté

- Vue web : **Partager ma liste** depuis sa copie personnelle : elle est déplacée dans le dossier choisi (droit « Créer ») comme liste partagée, remplie à plusieurs.

- Vue web : **historique** des listes partagées (qui a changé quelle ligne, avant → après, à quelle heure), mis à jour en direct.

- Vue web : **hors connexion**, les modifications restent gardées sur le poste (« N en attente ») et partent dans l'ordre au retour de la connexion, même après avoir fermé la page.

- Serveur : **protection des conflits**, le premier arrivé gagne. Chaque modification porte la valeur vue avant ; si quelqu'un a changé la ligne entre-temps, elle est refusée et la page montre qui est passé avant et sa valeur. Un renvoi (après une coupure) est sans effet.

- Vue web : indicateur d'enregistrement (« Enregistrement… », « Enregistré · heure », « Non enregistré ») et raison en clair quand un enregistrement échoue (fichier utilisé par un autre programme, écriture refusée, liste supprimée ou changée, disque plein, session expirée, droit manquant).



### Modifié

- Les **modèles ne sont plus jamais modifiés** depuis le web : les remplir crée toujours la copie personnelle, même avec « Modifier les modèles ».

- **Partager** un modèle crée une nouvelle liste partagée (nom choisi) à côté du modèle, au lieu de transformer le modèle lui-même.

- Le bandeau d'état remplace l'icône ⚠ sans explication.



### Corrigé

- Enregistrement fiable : un fichier verrouillé un instant (synchronisation OneDrive, antivirus) est réessayé côté serveur et côté page ; une note en cours de frappe est envoyée en quittant le champ ou la page.



## [0.5.0] - 2026-12-03



### Ajouté

- **Mode Texte** (sélecteur Remplir / Éditer / Texte) : le Markdown de la checklist écrit directement, coloré aux couleurs de la charte (titres, cases à la couleur de leur état, notes, lignes non imprimées, code), avec des boutons pour insérer titre, section, tâche, OK / Pas OK, champ, note ou « non imprimée » au curseur.

- Serveur : **droits** Lire, Utiliser, Collaborer, Créer, Modifier les modèles, Gérer (chacun comprend les précédents), avec une légende dans la page Serveur.

- Serveur : **modèles et listes partagées**. Utiliser un modèle en fait une copie personnelle (l'original ne change pas) ; une liste partagée se remplit à plusieurs, en direct ; partager une liste ou en refaire un modèle demande « Modifier les modèles ».

- Serveur : un modèle se remplit directement ; la première modification crée automatiquement la copie personnelle, où tout est ensuite enregistré automatiquement (l'original ne change pas).

- Serveur : **espace personnel** pour chaque compte (« Mes listes » sur le web), invisible des autres.

- Serveur : **plusieurs dossiers partagés** (ou lecteurs entiers), chacun placé où l'on veut dans l'arborescence vue par les utilisateurs (dossiers virtuels), par glisser-déposer depuis l'Explorateur, avec un aperçu.

- Vue web : dossiers et listes en cartes distinctes (icônes, badges Modèle / Liste partagée / Ma copie), fil d'Ariane.



### Modifié

- Connexion web reconnue des gestionnaires de mots de passe (champs « username » et « password », autocomplete, étiquettes liées ; le nom reste rempli après un échec).

- Les anciens droits (Remplir, Modifier) et l'ancien dossier unique sont repris automatiquement.



### Corrigé

- Page Serveur : nom de machine, le tiret « - » peut de nouveau être tapé.

- Page Serveur : contenu dans une colonne de largeur lisible.

- Tests réseau limités à ce poste : plus de fenêtre du pare-feu pendant la compilation.



## [0.4.0] - 2026-12-03



### Ajouté

- **Mode Éditer** (sélecteur Remplir / Éditer en haut de chaque liste) : une rangée par ligne pour choisir son type (titre, section, sous-section, tâche, OK / Pas OK, champ de texte, paragraphe, séparateur, ligne vide), taper son texte, la déplacer, ajouter une ligne dessous, la supprimer ou la retirer du rapport. Les cases déjà remplies gardent leur état ; tableaux et blocs de code restent modifiables en Markdown.

- **Nouvelle checklist** vierge (accueil et bouton + des onglets), ouverte directement en mode Éditer.



### Modifié

- Onglets façon navigateur, comme dans Rusty PDF : toujours visibles, onglet actif bordé, × ou clic du milieu pour fermer, clic droit pour une nouvelle fenêtre, bouton + (nouvelle checklist, ouvrir, modèle).

- La vue **Pages** (feuilles centrées au format du papier) devient la vue par défaut, aussi pour les réglages existants.

- Récents : un clic sur le nom du fichier (ou son dossier) l'ouvre.



## [0.3.0] - 2026-12-02



### Ajouté

- Vue « papier » : **page continue**, ou **pages** au format choisi (A4, A5, A3, Letter, Legal ; portrait ou paysage ; marges réglables). Tailles en points, retours à la ligne et sauts de page fidèles à l'impression ; un titre n'est jamais laissé seul en bas de page. Cases et notes modifiables directement sur la page.

- **Export PDF** identique à la vue « Pages » (mêmes positions, mêmes polices intégrées), texte cherchable et copiable, numéros de page.

- Aperçu d'impression (option) : seulement les lignes imprimées.

- Plusieurs fenêtres : « Nouvelle fenêtre » (Ctrl+Shift+N), et clic droit sur un onglet « Ouvrir dans une nouvelle fenêtre ».

- Paramètres : affichage, format du papier, orientation, marges, aperçu d'impression.

- **Mode serveur** (page « Serveur ») : un dossier de checklists partagé par une vue web HTTPS, avec comptes, groupes et droits par dossier (lecture, remplissage, modification, gestion).

- Vue web : accueil avec les récents, dossiers selon les droits, liste modifiable (états, notes), vue résumé, création de dossiers et de listes, modifications des autres affichées en direct.

- Adresses par nom `.local`, adresse IP ou nom de domaine interne / public ; certificat auto-signé et empreinte à vérifier.

- Découverte : le serveur s'annonce sur le réseau local ; les autres postes le trouvent dans la page « Serveur » et l'ouvrent dans le navigateur.

- Sécurité de la vue web : jeton anti-CSRF, cookies stricts, politique de contenu sans script en ligne, échappement, chemins vérifiés, blocage après des connexions ratées.



### Corrigé

- Nom de fichier saisi sans extension (création depuis un modèle, export) : l'extension est ajoutée.



## [0.2.0] - 2026-12-02



### Ajouté

- Modèles d'exemple (nouvelle section « Modèles ») : mise en service d'un poste de travail, audit de sécurité informatique, départ d'un collaborateur, en français, anglais, allemand et italien. La langue de l'interface est proposée (repli sur l'anglais) ; « Toutes les langues » les montre toutes.

- « Créer une checklist » : copie du modèle sous le nom choisi, puis ouverture ; le modèle n'est jamais modifié.

- Les modèles sont relus depuis le dépôt quand l'ordinateur est en ligne (nouveaux modèles et langues sans nouvelle version) ; une copie intégrée sert hors ligne. Tout ce qui est téléchargé est vérifié (identifiants et langues sûrs, tailles bornées).

- Accueil : bouton « Partir d'un modèle ».



## [0.1.0] - 2026-12-02



### Ajouté

- Première version : lecture et écriture des checklists Markdown (format de `checklist.html`), fichier réécrit à l'identique hors des lignes modifiées.

- Cases à 4 états, choix OK / Pas OK, notes, champs ; clic pour changer d'état, clic droit pour en choisir un.

- Progression globale et par section, filtres par état, onglets, récents, glisser-déposer, « Ouvrir avec ».

- Enregistrement automatique avec détection des modifications faites par un autre programme (relire ou écraser).

- Rapport HTML (texte échappé, aucun script, lignes `noprint` et choix vides retirés) et export Markdown.

- Touche F1, signature du programme et export du journal (kit Rusty Suite v0.9.0) ; 7 langues.

