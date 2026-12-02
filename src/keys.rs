//! Raccourcis clavier : une seule table, utilisée par la fenêtre d'aide F1 et par les
//! étiquettes affichées quand F1 est maintenue (voir `rusty_ui::help`). Les touches
//! elles-mêmes sont lues dans `App::shortcuts`.

pub const OPEN: &str = "Ctrl+O";
pub const SAVE: &str = "Ctrl+S";
pub const EXPORT: &str = "Ctrl+E";
pub const CLOSE: &str = "Ctrl+W";
pub const NEW_WINDOW: &str = "Ctrl+Shift+N";
pub const NEXT_TAB: &str = "Ctrl+Tab";

/// (touches, clé de texte de l'action).
pub const SHORTCUTS: &[(&str, &str)] = &[
    (OPEN, "toolbar.open"),
    (SAVE, "toolbar.save"),
    (EXPORT, "toolbar.export"),
    (CLOSE, "toolbar.close"),
    (NEW_WINDOW, "toolbar.new_window"),
    (NEXT_TAB, "keys.next_tab"),
];

/// Lignes de la fenêtre d'aide, traduites.
pub fn help_rows(lang: &crate::lang::Lang) -> Vec<(String, String)> {
    SHORTCUTS.iter().map(|(k, t)| (k.to_string(), lang.t(t))).collect()
}
