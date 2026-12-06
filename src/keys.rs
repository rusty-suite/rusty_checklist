//! Raccourcis clavier : une seule table, utilisée par la fenêtre d'aide F1 et par les
//! étiquettes affichées quand F1 est maintenue (voir `rusty_ui::help`). Les touches
//! elles-mêmes sont lues dans `App::shortcuts` (et sur la feuille, `ui::checklist`).

pub const OPEN: &str = "Ctrl+O";
pub const NEW_LIST: &str = "Ctrl+N";
pub const IMPORT: &str = "Ctrl+I";
pub const SAVE: &str = "Ctrl+S";
pub const EXPORT: &str = "Ctrl+E";
pub const PRINT: &str = "Ctrl+P";
pub const CLOSE: &str = "Ctrl+W";
pub const NEW_WINDOW: &str = "Ctrl+Shift+N";
pub const NEXT_TAB: &str = "Ctrl+Tab";
pub const UNDO: &str = "Ctrl+Z";
pub const REDO: &str = "Ctrl+Y";
pub const MODE_FILL: &str = "Ctrl+1";
pub const MODE_EDIT: &str = "Ctrl+2";
pub const MODE_TEXT: &str = "Ctrl+3";
pub const SEARCH: &str = "Ctrl+F";
pub const ZOOM: &str = "Ctrl+molette / Ctrl+0";
pub const SOURCE: &str = "Ctrl+Shift+L";

/// (touches, clé de texte de l'action).
pub const SHORTCUTS: &[(&str, &str)] = &[
    (OPEN, "toolbar.open"),
    (NEW_LIST, "files.new_list"),
    (IMPORT, "files.import"),
    (SAVE, "toolbar.save"),
    (EXPORT, "toolbar.export"),
    (PRINT, "toolbar.print"),
    (CLOSE, "toolbar.close"),
    (NEW_WINDOW, "toolbar.new_window"),
    (NEXT_TAB, "keys.next_tab"),
    (UNDO, "tools.undo"),
    (REDO, "tools.redo"),
    (MODE_FILL, "editor.mode_fill"),
    (MODE_EDIT, "editor.mode_edit"),
    (MODE_TEXT, "editor.mode_text"),
    (SEARCH, "tools.search_hint"),
    (ZOOM, "keys.zoom"),
    (SOURCE, "keys.source"),
];

/// Lignes de la fenêtre d'aide, traduites.
pub fn help_rows(lang: &crate::lang::Lang) -> Vec<(String, String)> {
    SHORTCUTS.iter().map(|(k, t)| (k.to_string(), lang.t(t))).collect()
}
