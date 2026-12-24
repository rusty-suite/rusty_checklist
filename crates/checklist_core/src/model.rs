//! Modèle d'une checklist : une suite de lignes, dans l'ordre du fichier.
//!
//! Chaque ligne garde son texte d'origine (`raw`) : ce qui n'est pas une case, une note
//! ou un champ est réécrit **à l'identique** à l'enregistrement. Seules les lignes de
//! tâche, de choix et de champ sont régénérées, et seulement si elles ont changé
//! (voir `markdown::write`). Le fichier reste donc lisible et modifiable à la main.

/// État d'une tâche : `[ ]` → `[En cours]` → `[Validé]` → `[Annulé]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TaskStatus {
    Todo,
    Progress,
    Done,
    Cancel,
}

/// État d'un choix : `( )` → `(OK)` → `(Pas OK)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChoiceStatus {
    Todo,
    Ok,
    Nok,
}

/// Ce que porte une ligne de liste.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Task(TaskStatus),
    Choice(ChoiceStatus),
    /// Zone de texte seule (« - Client {} ») : pas de case, seulement la note.
    Field,
}

/// Ce qu'on saisit dans un champ (`ItemKind::Field`) : texte libre, date (calendrier) ou
/// mot de passe (généré selon `gen`, masquable ; `locked` : verrouillé, on ne le régénère
/// plus).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FieldInput {
    #[default]
    Text,
    Date,
    Password { locked: bool, gen: PwGen },
    /// Images à joindre par la personne qui remplit (`<!-- images -->`) : écrites dans la
    /// note (`{![](.images/a.jpg) ![](.images/b.jpg)}`). `icons` : icône et nom au lieu des
    /// vignettes ; `describe` : description automatique proposée (modèle d'images local).
    Images { icons: bool, describe: bool },
}

impl FieldInput {
    /// Mot de passe vide, non verrouillé, génération par défaut.
    pub fn password() -> Self {
        FieldInput::Password { locked: false, gen: PwGen::default() }
    }
}

/// Forme des mots de passe générés pour un champ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PwKind {
    /// Mots inventés prononçables (« tavimo4-rebuko7 »).
    Words,
    /// Caractères au hasard (« Kp7#mWq2!xRt9Hz4 »).
    Chars,
}

/// Réglages de génération d'un champ mot de passe, écrits dans sa marque
/// (`<!-- password words=3 sep=space upper -->`) ; par défaut : 2 mots, un chiffre collé à la
/// fin de chaque mot, séparés par « - ».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PwGen {
    pub kind: PwKind,
    /// Nombre de mots (1 à 8) ou de caractères (8 à 64).
    pub count: u8,
    /// Séparateur des mots : `-`, ` `, `_`, `.` ou `\0` (aucun).
    pub sep: char,
    pub digits: bool,
    pub symbols: bool,
    pub upper: bool,
}

impl Default for PwGen {
    fn default() -> Self {
        Self { kind: PwKind::Words, count: 2, sep: '-', digits: true, symbols: false, upper: false }
    }
}

impl PwGen {
    /// Réglages par défaut d'un mode (nombre adapté : 2 mots, 16 caractères).
    pub fn of_kind(kind: PwKind) -> Self {
        match kind {
            PwKind::Words => Self::default(),
            PwKind::Chars => Self { kind, count: 16, sep: '\0', digits: true, symbols: true, upper: true },
        }
    }

    /// Bornes du nombre selon le mode.
    pub fn count_range(self) -> std::ops::RangeInclusive<u8> {
        match self.kind {
            PwKind::Words => 1..=8,
            PwKind::Chars => 8..=64,
        }
    }
}

/// Ligne avec une case ou un champ.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Début de la ligne gardé tel quel : indentation et puce (`  - `) ou titre (`### `).
    pub prefix: String,
    pub kind: ItemKind,
    /// Texte affiché (Markdown en ligne : gras, italique, liens, code).
    pub label: String,
    /// Note entre `{ }` en fin de ligne (texte du champ pour un `Field`).
    pub note: String,
    /// `<!-- noprint -->` : la ligne n'est pas imprimée ni exportée dans le rapport.
    pub noprint: bool,
    /// Type de saisie d'un champ (`<!-- date -->`, `<!-- password -->`…) ; `Text` ailleurs.
    pub input: FieldInput,
    /// Compté dans l'avancement : `<!-- count -->` (oui), `<!-- nocount -->` (non), `None` :
    /// la règle par défaut ([`Item::counts`]).
    pub count: Option<bool>,
}

impl Item {
    /// La ligne compte-t-elle dans l'avancement ? Par défaut, oui pour une tâche ou un champ,
    /// non pour un choix `( )` (une question OK / Pas OK n'est pas du travail à faire) ; la
    /// marque de la ligne l'emporte.
    pub fn counts(&self) -> bool {
        self.count.unwrap_or(!matches!(self.kind, ItemKind::Choice(_)))
    }
}

/// Une ligne du fichier.
#[derive(Clone, Debug, PartialEq)]
pub enum LineKind {
    /// Titre `#` à `######` (niveau 1 à 6).
    Heading { level: u8, text: String, noprint: bool },
    Item(Item),
    /// Ligne de tableau `| a | b |`.
    TableRow,
    /// Ligne d'un bloc de code ``` (ou la clôture elle-même) : jamais interprétée.
    Code,
    /// Séparateur `---`.
    Rule,
    /// Ligne faite seulement d'images (`![légende](.images/….jpg)`, une ou plusieurs) ;
    /// `noprint` : visibles à l'écran mais ni imprimées ni dans le PDF. Voir `images`.
    Images { images: Vec<crate::images::ImageRef>, noprint: bool, indent: String },
    /// Ligne vide.
    Blank,
    /// Tout le reste (paragraphe, liste sans case…).
    Text,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Texte d'origine (sans fin de ligne).
    pub raw: String,
    pub kind: LineKind,
    /// La ligne a été modifiée depuis la lecture : elle sera réécrite.
    pub changed: bool,
}

/// Une checklist ouverte.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub lines: Vec<Line>,
    /// Fin de ligne du fichier d'origine (`\n` ou `\r\n`), gardée à l'enregistrement.
    pub newline: String,
    /// Le fichier se terminait par une fin de ligne.
    pub trailing_newline: bool,
}

impl Document {
    /// Réglage `<!-- keep-sections -->` présent dans l'en-tête du fichier (lignes du début
    /// faites de commentaires ou vides) : les sections ne sont pas coupées entre deux pages
    /// quand elles tiennent sur une page.
    pub fn keeps_sections(&self) -> bool {
        self.lines
            .iter()
            .take_while(|l| matches!(l.kind, LineKind::Blank) || crate::markdown::is_comment_line(&l.raw))
            .any(|l| l.raw.trim() == crate::markdown::KEEP_SECTIONS)
    }

    /// Titre : premier titre de niveau 1, sinon `None`.
    pub fn title(&self) -> Option<&str> {
        self.lines.iter().find_map(|l| match &l.kind {
            LineKind::Heading { level: 1, text, .. } => Some(text.as_str()),
            _ => None,
        })
    }

    /// Premier titre de la liste, quel que soit son niveau (nom proposé à l'export).
    pub fn first_heading(&self) -> Option<&str> {
        self.lines.iter().find_map(|l| match &l.kind {
            LineKind::Heading { text, .. } if !text.trim().is_empty() => Some(text.as_str()),
            _ => None,
        })
    }

    /// Nom de fichier d'export : le premier titre, valable sous Windows ; `fallback` sinon.
    pub fn export_name(&self, fallback: &str) -> String {
        crate::fsio::windows_file_name(self.first_heading().unwrap_or(fallback), fallback)
    }

    /// Index des lignes de case ou de champ.
    pub fn item_indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.lines.iter().enumerate().filter(|(_, l)| matches!(l.kind, LineKind::Item(_))).map(|(i, _)| i)
    }

    #[cfg_attr(not(test), allow(dead_code))] // accès en lecture (tests, intégrations futures)
    pub fn item(&self, index: usize) -> Option<&Item> {
        match self.lines.get(index).map(|l| &l.kind) {
            Some(LineKind::Item(it)) => Some(it),
            _ => None,
        }
    }

    /// Modifie une case ou un champ ; la ligne sera réécrite.
    pub fn edit_item(&mut self, index: usize, f: impl FnOnce(&mut Item)) {
        if let Some(line) = self.lines.get_mut(index) {
            if let LineKind::Item(it) = &mut line.kind {
                f(it);
                line.changed = true;
            }
        }
    }

    /// Remet toutes les cases à vide et efface les notes (pas les champs). Un mot de passe
    /// non verrouillé est effacé aussi (chaque nouvelle liste génère le sien) ; verrouillé,
    /// il est conservé.
    pub fn reset(&mut self) {
        for i in self.item_indices().collect::<Vec<_>>() {
            self.edit_item(i, |it| match &mut it.kind {
                ItemKind::Task(s) => {
                    *s = TaskStatus::Todo;
                    it.note.clear();
                }
                ItemKind::Choice(s) => {
                    *s = ChoiceStatus::Todo;
                    it.note.clear();
                }
                ItemKind::Field if matches!(it.input, FieldInput::Password { locked: false, .. }) => it.note.clear(),
                ItemKind::Field => {}
            });
        }
    }
}

impl TaskStatus {
    pub const ALL: [TaskStatus; 4] = [TaskStatus::Todo, TaskStatus::Progress, TaskStatus::Done, TaskStatus::Cancel];

    /// État suivant (clic sur la case).
    pub fn next(self) -> Self {
        match self {
            TaskStatus::Todo => TaskStatus::Progress,
            TaskStatus::Progress => TaskStatus::Done,
            TaskStatus::Done => TaskStatus::Cancel,
            TaskStatus::Cancel => TaskStatus::Todo,
        }
    }
}

impl ChoiceStatus {
    pub const ALL: [ChoiceStatus; 3] = [ChoiceStatus::Todo, ChoiceStatus::Ok, ChoiceStatus::Nok];

    pub fn next(self) -> Self {
        match self {
            ChoiceStatus::Todo => ChoiceStatus::Ok,
            ChoiceStatus::Ok => ChoiceStatus::Nok,
            ChoiceStatus::Nok => ChoiceStatus::Todo,
        }
    }
}

/// Filtre d'affichage et compteur : un état, quel que soit le type de case.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum State {
    Todo,
    Progress,
    Done,
    Cancel,
    Ok,
    Nok,
}

impl State {
    pub const ALL: [State; 6] = [State::Todo, State::Progress, State::Done, State::Cancel, State::Ok, State::Nok];

    /// Clé de texte (`state.<nom>`).
    pub fn key(self) -> &'static str {
        match self {
            State::Todo => "state.todo",
            State::Progress => "state.progress",
            State::Done => "state.done",
            State::Cancel => "state.cancel",
            State::Ok => "state.ok",
            State::Nok => "state.nok",
        }
    }
}

impl ItemKind {
    /// État affiché (un champ compte comme « vide » tant qu'il n'est pas rempli).
    pub fn state(self, note: &str) -> State {
        match self {
            ItemKind::Task(TaskStatus::Todo) | ItemKind::Choice(ChoiceStatus::Todo) => State::Todo,
            ItemKind::Task(TaskStatus::Progress) => State::Progress,
            ItemKind::Task(TaskStatus::Done) => State::Done,
            ItemKind::Task(TaskStatus::Cancel) => State::Cancel,
            ItemKind::Choice(ChoiceStatus::Ok) => State::Ok,
            ItemKind::Choice(ChoiceStatus::Nok) => State::Nok,
            ItemKind::Field if note.trim().is_empty() => State::Todo,
            ItemKind::Field => State::Done,
        }
    }

    /// État suivant après un clic (un champ n'a pas de case).
    pub fn cycled(self) -> Self {
        match self {
            ItemKind::Task(s) => ItemKind::Task(s.next()),
            ItemKind::Choice(s) => ItemKind::Choice(s.next()),
            ItemKind::Field => ItemKind::Field,
        }
    }
}
