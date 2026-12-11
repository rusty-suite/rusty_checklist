//! Client lourd : listes ouvertes depuis un serveur (synchronisation par instructions).
//! La connexion elle-même (certificat épinglé, appels HTTP) est dans la bibliothèque
//! commune (`checklist_core::connection`), partagée avec les tests du serveur.

pub use checklist_core::connection::*;
use crate::protocol::ListData;
use std::sync::Arc;

// ─── Listes ouvertes depuis un serveur ───────────────────────────────────────

/// Lien entre un onglet et une liste du serveur.
#[derive(Clone, Debug)]
pub struct RemoteLink {
    pub conn: Arc<Connection>,
    /// Chemin d'adresse de la liste (change quand un modèle devient sa liste : `~/…`).
    pub path: String,
    /// Dernier état confirmé par le serveur : la base des instructions (valeurs vues avant).
    pub synced: crate::model::Document,
    pub version: u64,
    /// Changer les cases (liste partagée, sa liste, ou modèle dont la copie se crée).
    pub can_fill: bool,
    /// Nom affiché (onglet) : celui de la checklist de travail, ou du modèle.
    pub name: String,
    /// Modèle : la première modification crée une nouvelle copie, où va la suite ; le modèle
    /// lui-même ne change jamais.
    pub is_template: bool,
    /// Checklist de travail du compte (son espace personnel).
    pub mine: bool,
    /// Le compte peut modifier ce modèle (droit « Modifier les modèles »).
    pub can_edit_template: bool,
    /// Modèle ouvert pour être **édité** (structure et textes) : « Enregistrer » envoie le
    /// texte entier au serveur, qui refuse s'il a changé entre-temps (`base`).
    pub editing_template: bool,
    /// Texte du serveur à la lecture (base de l'enregistrement d'un modèle édité).
    pub base: String,
    /// Sa propre liste, non partagée : sa structure peut changer (serveur 0.10 ou plus).
    pub can_edit_structure: bool,
    /// Structure de sa liste en modification : comme un modèle édité, le texte entier part
    /// au serveur sur « Enregistrer » ; `finish_after_save` : revenir à « Remplir » ensuite.
    pub editing_structure: bool,
    pub finish_after_save: bool,
}

impl RemoteLink {
    pub fn new(conn: Arc<Connection>, data: &ListData) -> Self {
        let is_template = data.copy && !data.fill && !data.mine && !data.shared;
        Self {
            conn,
            path: data.path.clone(),
            synced: crate::markdown::parse(&data.text),
            version: data.version,
            // Modèle : écrire dedans crée sa copie (le serveur l'indique par `moved`), où va la suite.
            can_fill: data.fill || data.copy,
            name: data.name.clone(),
            is_template,
            mine: data.mine,
            can_edit_template: data.edit_template,
            editing_template: false,
            base: data.text.clone(),
            can_edit_structure: data.mine && !data.shared && data.fill,
            editing_structure: false,
            finish_after_save: false,
        }
    }

    /// Le texte entier est en modification (modèle édité, ou structure de sa liste) : il part
    /// en une fois sur « Enregistrer », jamais case par case.
    pub fn editing_text(&self) -> bool {
        self.editing_template || self.editing_structure
    }

    /// Le texte entier peut passer en modification depuis le curseur « Mode » : sa propre
    /// liste (structure), ou un modèle que le compte a le droit de modifier.
    pub fn can_edit_text(&self) -> bool {
        self.can_edit_structure || self.template_editable()
    }

    /// Modèle que le compte peut éditer (droit « Modifier les modèles ») : ouvert en
    /// Remplir, il passe aussi en Éditer / Texte, où il est modifié lui-même.
    pub fn template_editable(&self) -> bool {
        self.can_edit_template && (self.is_template || self.editing_template)
    }

    /// Ouvre ou ferme la modification du texte entier (modèle ou structure de sa liste).
    pub fn set_editing_text(&mut self, on: bool) {
        if self.template_editable() {
            self.editing_template = on;
        } else {
            self.editing_structure = on;
        }
    }
}

/// Le type de saisie d'un champ a changé (verrou d'un mot de passe…) : ce n'est ni une
/// case ni une valeur, le serveur doit recevoir le texte entier.
pub fn inputs_changed(synced: &crate::model::Document, doc: &crate::model::Document) -> bool {
    use crate::model::LineKind;
    synced.lines.len() != doc.lines.len()
        || synced.lines.iter().zip(&doc.lines).any(|(a, b)| match (&a.kind, &b.kind) {
            (LineKind::Item(x), LineKind::Item(y)) => x.input != y.input,
            _ => false,
        })
}

/// Une instruction : la ligne, la nouvelle valeur et la valeur vue avant.
#[derive(Clone, Debug, PartialEq)]
pub struct Op {
    pub line: usize,
    pub state: Option<String>,
    pub note: Option<String>,
    pub expect_state: Option<String>,
    pub expect_note: Option<String>,
}

/// Instructions qui mènent de `synced` (confirmé par le serveur) à `doc` (modifié ici).
pub fn diff(synced: &crate::model::Document, doc: &crate::model::Document) -> Vec<Op> {
    use crate::protocol::state_name;
    let mut ops = Vec::new();
    for i in doc.item_indices() {
        let (Some(new), Some(old)) = (doc.item(i), synced.item(i)) else { continue };
        if std::mem::discriminant(&new.kind) != std::mem::discriminant(&old.kind) {
            continue;
        }
        let state_changed = new.kind != old.kind;
        let note_changed = new.note != old.note;
        if !state_changed && !note_changed {
            continue;
        }
        let (ns, os) = (state_name(new.kind.state(&new.note)), state_name(old.kind.state(&old.note)));
        ops.push(Op {
            line: i,
            state: state_changed.then(|| ns.to_string()),
            note: note_changed.then(|| new.note.clone()),
            expect_state: state_changed.then(|| os.to_string()),
            expect_note: note_changed.then(|| old.note.clone()),
        });
    }
    ops
}

/// Résultat d'un envoi d'instructions.
#[derive(Debug)]
pub struct SyncResult {
    /// Chemin de la liste après l'envoi (sa liste, si un modèle vient d'être commencé).
    pub path: String,
    /// Nom de la checklist de travail créée par cet envoi (modèle commencé).
    pub moved_name: Option<String>,
    /// Valeurs acceptées par le serveur : (ligne, état, note).
    pub applied: Vec<(usize, String, String)>,
    /// Conflits : (ligne, état actuel, note actuelle, qui est passé avant).
    pub conflicts: Vec<(usize, String, String, String)>,
    /// Échec qui a arrêté l'envoi (les instructions suivantes repartiront plus tard).
    pub error: Option<RemoteError>,
}

/// Envoie les instructions dans l'ordre (appel bloquant, hors du fil de l'interface).
pub fn sync(conn: &Connection, path: &str, ops: &[Op]) -> SyncResult {
    let mut out = SyncResult { path: path.to_string(), moved_name: None, applied: Vec::new(), conflicts: Vec::new(), error: None };
    for op in ops {
        match conn.edit(&out.path, op.line, op.state.as_deref(), op.note.as_deref(), op.expect_state.as_deref(), op.expect_note.as_deref()) {
            Ok(reply) => {
                if let Some(moved) = reply.moved {
                    out.path = moved;
                    out.moved_name = reply.moved_name.or(out.moved_name.take());
                }
                out.applied.push((reply.line, reply.state, reply.note));
            }
            Err(RemoteError::Refused(r)) if r.error == "conflict" => {
                out.conflicts.push((op.line, r.state.unwrap_or_default(), r.note.unwrap_or_default(), r.by.unwrap_or_default()));
            }
            Err(e) => {
                out.error = Some(e);
                break;
            }
        }
    }
    out
}

/// Pose sur une ligne l'état et la note reçus du serveur.
pub fn set_line(doc: &mut crate::model::Document, line: usize, state: &str, note: &str) {
    let Some(kind) = doc.item(line).map(|it| it.kind) else { return };
    let new_kind = crate::protocol::parse_state(kind, state).unwrap_or(kind);
    doc.edit_item(line, |it| {
        it.kind = new_kind;
        it.note = note.to_string();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_become_instructions_with_the_value_seen_before() {
        let synced = crate::markdown::parse("# T\n- [ ] a\n- ( ) b {x}\n- Champ {}\n");
        let mut doc = synced.clone();
        set_line(&mut doc, 1, "done", "");
        doc.edit_item(2, |it| it.note = "y".into());
        doc.edit_item(3, |it| it.note = "ACME".into());
        let ops = diff(&synced, &doc);
        assert_eq!(ops.len(), 3);
        assert_eq!((ops[0].state.as_deref(), ops[0].expect_state.as_deref(), ops[0].note.as_deref()), (Some("done"), Some("todo"), None));
        assert_eq!((ops[1].note.as_deref(), ops[1].expect_note.as_deref(), ops[1].state.as_deref()), (Some("y"), Some("x"), None));
        assert_eq!(ops[2].line, 3);
        assert!(diff(&synced, &synced).is_empty());
    }

    #[test]
    fn addresses_are_normalized() {
        assert_eq!(normalize("poste.local:8445/"), "https://poste.local:8445");
        assert_eq!(normalize("http://10.0.0.5:8445"), "https://10.0.0.5:8445");
        assert_eq!(normalize(" https://Liste.Exemple.ch:8445 "), "https://Liste.Exemple.ch:8445");
        assert_eq!(host_key("https://Liste.Exemple.ch:8445"), "liste.exemple.ch:8445");
        assert_eq!(fingerprint(b"abc").len(), 95);
    }
}
