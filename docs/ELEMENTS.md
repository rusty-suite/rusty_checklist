# Éléments d'une checklist — référence

Liste de **tous** les éléments qu'une checklist Rusty Checklist peut contenir : à quoi ils
servent, comment ils se comportent, leurs options et leur syntaxe exacte dans le fichier
Markdown. C'est la référence des personnes qui écrivent des listes, de l'assistant (modèle
local) et des développeurs.

**Règle de maintenance** : tout nouvel élément, état, marque ou option est ajouté ICI dans la
même modification que le code (`crates/checklist_core/src/markdown.rs`, `images.rs`), avec un
exemple. Le tableau d'en-tête de `markdown.rs` et le README renvoient à ce fichier.

Principes communs :
- le fichier reste du **Markdown lisible partout** : les réglages sont des commentaires
  `<!-- … -->` en fin de ligne, invisibles dans un lecteur Markdown ordinaire ;
- un fichier relu puis réenregistré sans modification est **réécrit à l'identique** ;
- les **marques de fin de ligne** se cumulent, dans n'importe quel ordre, après le texte ;
- les blocs de code ```` ``` ```` et le code en ligne `` `…` `` ne sont **jamais** interprétés.

---

## 1. Titres

| | |
|---|---|
| **Sert à** | Titre du document (`#`), sections (`##`), sous-sections (`###` à `######`). |
| **Syntaxe** | `# Titre`, `## Section`, `### Sous-section` |
| **Comportement** | Le premier `#` est le titre de la liste (nom proposé à l'export). Chaque section a sa propre progression. Un titre reste collé au bloc qui le suit (pas seul en bas de page). |
| **Options** | `<!-- noprint -->` : le titre **et toute sa section** ne sont pas imprimés. |

```markdown
# Visite technique — Bâtiment A
## Local électrique
```

## 2. Tâche

| | |
|---|---|
| **Sert à** | Une action à faire, avec un état d'avancement. |
| **Syntaxe** | `- [ ] texte` (puce `-` ou `*`, indentation libre pour les sous-tâches) |
| **États** | `[ ]` à faire · `[En cours]` · `[Validé]` · `[Annulé]` (écrits toujours ainsi) |
| **Lu aussi** | `[x]` `[Fait]` → Validé · `[~]` → En cours · `[-]` → Annulé · `[Vide]` → à faire (sans accents ni casse) |
| **Comportement** | Un clic fait tourner l'état ; clic droit : choisir l'état. Comptée dans l'avancement. |
| **Options** | note `{…}` (§ 5), `<!-- noprint -->`, `<!-- nocount -->` (ne pas la compter). |

```markdown
- [ ] Couper l'alimentation générale
- [Validé] Contrôler le différentiel {déclenche à 28 mA}
  - [En cours] Remplacer le fusible F3
```

## 3. Choix (OK / Pas OK)

| | |
|---|---|
| **Sert à** | Une vérification à réponse oui / non (conforme ou non). |
| **Syntaxe** | `- ( ) texte` |
| **États** | `( )` sans réponse · `(OK)` · `(Pas OK)` (écrits toujours ainsi) |
| **Lu aussi** | OK : `(x)` `(Oui)` `(Yes)` `(Ja)` `(Sì)` `(O)` `(Y)` · Pas OK : `(KO)` `(Non)` `(No)` `(Nein)` `(N)` `(NOK)` `(Not OK)` |
| **Comportement** | Un clic : sans réponse → OK → Pas OK → sans réponse. **Pas compté** dans l'avancement par défaut. Dans l'aperçu d'impression du mode Remplir, un choix encore sans réponse reste visible pour pouvoir être rempli. |
| **Options** | note `{…}` (souvent la raison d'un Pas OK), `<!-- noprint -->`, `<!-- count -->` (le compter). |

```markdown
- (OK) Extincteur présent et plombé
- (Pas OK) Porte coupe-feu {ne se ferme pas seule}
```

## 4. Champ (zone à remplir)

| | |
|---|---|
| **Sert à** | Une valeur à saisir : nom du client, date, numéro, mot de passe… |
| **Syntaxe** | `- Libellé {valeur}` ou `### Libellé {valeur}` (champ en forme de titre). Vide : `{}` |
| **Comportement** | Pas de case : le libellé à gauche, la valeur à droite. Compté dans l'avancement (rempli = fait). |
| **Types** (marque en fin de ligne) | aucun → **texte** · `<!-- date -->` → **date** (calendrier) · `<!-- password … -->` → **mot de passe** (§ 4.1) · `<!-- images … -->` → **images à joindre** (§ 7.2) |
| **Options** | `<!-- noprint -->`, `<!-- nocount -->` |

```markdown
- Client {Dupont SA}
- Date de la visite {} <!-- date -->
### Technicien {}
```

### 4.1 Mot de passe

`- Wi-Fi invités {} <!-- password -->` : un bouton génère un mot de passe ; il peut être
masqué à l'écran. Options dans la même marque (seulement si elles diffèrent du défaut) :

| Option | Effet | Défaut |
|---|---|---|
| `locked` | verrouillé : plus régénérable | non |
| `words=N` (1–8) | N mots inventés prononçables | 2 mots |
| `chars=N` (8–64) | N caractères au hasard (au lieu de mots) | — |
| `sep=space` / `underscore` / `dot` / `none` | séparateur des mots (défaut `-`) | `-` |
| `digits` / `nodigits` | chiffre collé à chaque mot | oui |
| `symbols` / `nosymbols` | symboles | non |
| `upper` / `noupper` | majuscules | non |

```markdown
- Mot de passe admin {} <!-- password chars=20 symbols -->
- Code d'accès {tavimo4-rebuko7} <!-- password locked -->
```

## 5. Note

| | |
|---|---|
| **Sert à** | Un commentaire court sur une tâche ou un choix (constat, raison, mesure). |
| **Syntaxe** | `{texte}` en fin de ligne d'une tâche ou d'un choix |
| **Comportement** | Une seule ligne ; une fin de ligne y devient ` / `, et `}` devient `)` à l'écriture. Ancienne forme `  > Note : …` sous la tâche : reprise puis réécrite en `{ }`. |

## 6. Texte, tableau, séparateur, code, commentaire

| Élément | Syntaxe | Comportement |
|---|---|---|
| Paragraphe | toute autre ligne (`**gras**`, `*italique*`, `[lien](…)`, `` `code` ``) | affiché tel quel ; `<!-- noprint -->` possible |
| Tableau | lignes `\| a \| b \|` | affiché en texte fixe ; la ligne `\|---\|` n'est pas montrée |
| Séparateur | `---` (ou `***`) | filet horizontal |
| Bloc de code | entre ```` ``` ```` | jamais interprété (exemples de syntaxe) |
| Commentaire | ligne seule `<!-- … -->` | ni affiché ni imprimé |

## 7. Images

Fichiers rangés dans le dossier caché **`.images`** à côté de la liste, **un fichier par
contenu** (nom = empreinte) : une même image n'est gardée qu'une fois par dossier. Formats :
PNG, JPEG, GIF, WebP (le SVG est refusé : il peut contenir du script) ; 10 Mo au plus.

### 7.1 Image fixe (logo, schéma)

| | |
|---|---|
| **Sert à** | Une image posée par l'auteur du modèle : logo, plan, schéma de montage. |
| **Syntaxe** | `![légende](.images/<nom>)` seule sur sa ligne ; plusieurs séparées par des espaces |
| **Comportement** | Vignettes en rangées (galerie), légende dessous ; des lignes d'images qui se suivent forment une galerie. Indentée sous une tâche : lui appartient. |
| **Options** | `<!-- noprint -->` : visible à l'écran, ni imprimée ni dans le PDF. |
| **Ajout** | mode Éditer : bouton « Image » (une ou plusieurs) ou dépôt des fichiers sur la feuille. |

```markdown
![Logo de l'entreprise](.images/3f9ac2e1b07d4a55000a1b2c.png)
  ![Avant](.images/a1….jpg) ![Après](.images/b2….jpg) <!-- noprint -->
```

### 7.2 Champ « images à joindre » *(en cours de développement)*

| | |
|---|---|
| **Sert à** | Des photos que la personne qui **remplit** la liste ajoute (constat, preuve). |
| **Syntaxe** | `- Libellé {} <!-- images -->` ; les images choisies sont écrites dans les accolades : `- Photos {![](.images/a.jpg) ![](.images/b.jpg)} <!-- images -->` |
| **Comportement** | En mode Remplir : bouton « Ajouter » (explorateur) ou dépôt ; une ou plusieurs ; retrait par image. |
| **Options** (dans la marque) | `icons` : icône et nom de fichier au lieu des vignettes · `describe` : description automatique proposée si le modèle d'images est installé (demande de téléchargement sinon) · `<!-- noprint -->` en plus : pas imprimées |

## 8. Réglages du document

| Réglage | Syntaxe | Effet |
|---|---|---|
| Sections entières | `<!-- keep-sections -->` seul sur une ligne, en tête du fichier | une section n'est pas coupée entre deux pages quand elle tient sur une page |

## 9. Marques de fin de ligne — résumé

| Marque | S'applique à | Effet |
|---|---|---|
| `<!-- noprint -->` | toute ligne, titre (= sa section), images | absent de l'impression, du PDF et du rapport |
| `<!-- count -->` / `<!-- nocount -->` | tâche, choix, champ | compter dans l'avancement, ou non |
| `<!-- date -->` | champ | saisie par calendrier |
| `<!-- password [options] -->` | champ | mot de passe généré (§ 4.1) |
| `<!-- images [icons] [describe] -->` | champ | images à joindre (§ 7.2) |

## 9 bis. Variables de balises (profils d'écriture)

Chaque élément a une variable, utilisée dans les profils d'écriture de l'assistant
(`src/tag_vars.rs`, même liste ; description dans les 7 langues, clés `tags.*`) :
`@title` `@section` `@subsection` `@task` `@choice` `@field` `@field.date`
`@field.password` `@field.images` `@note` `@image` `@text` `@rule` `@noprint` `@count`
`@nocount` `@keep_sections`. Un nouvel élément reçoit sa variable dans la même modification.

## 10. Exemple complet

```markdown
<!-- keep-sections -->
# Visite technique — Bâtiment A
![Logo](.images/3f9ac2e1b07d4a55000a1b2c.png)

- Client {}
- Date {} <!-- date -->

## Local électrique
- [ ] Couper l'alimentation générale
- ( ) Différentiel 30 mA fonctionnel
- ( ) Extincteur présent <!-- count -->
- Photos du tableau {} <!-- images describe -->

## Notes internes <!-- noprint -->
- Code du local {} <!-- password locked -->
```
