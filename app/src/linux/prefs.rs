//! The Preferences dialog on Linux: the shared dialog's JSON rows, applied to
//! the Linux settings.

use super::settings;
use super::shortcut::{RecordingStartShortcut, ShortcutOptions};
use crate::app::App;
use serde_json::{json, Value};

const THEMES: [&str; 4] = ["Dark", "Light", "System", "Omarchy"];
const FORMATS: [(&str, &str); 7] = [
    ("The one used last", ""),
    ("PNG", "png"),
    ("JPEG", "jpg"),
    ("PDF", "pdf"),
    ("BMP", "bmp"),
    ("GIF", "gif"),
    ("WebP", "webp"),
];

fn check(label: &str, value: bool) -> Value {
    json!({"kind": "check", "label": label, "value": value})
}

fn choice(label: &str, choices: &[&str], value: usize) -> Value {
    json!({"kind": "choice", "label": label, "choices": choices, "value": value})
}

fn note(text: &str) -> Value {
    json!({"kind": "note", "text": text})
}

fn on(values: &[Value], i: usize) -> bool {
    values.get(i).and_then(Value::as_bool).unwrap_or(false)
}

fn index(values: &[Value], i: usize, max: usize) -> usize {
    (values.get(i).and_then(Value::as_u64).unwrap_or(0) as usize).min(max)
}

fn text(values: &[Value], i: usize) -> String {
    values.get(i).and_then(Value::as_str).unwrap_or("").trim().to_owned()
}

/// The dialog's JSON, opening on `tab`.
pub fn dialog(app: &App, tab: &str) -> String {
    let lang = jiffshot_i18n::language();
    let s = &app.settings;
    let current_theme = s
        .theme
        .as_deref()
        .unwrap_or(crate::settings::DEFAULT_THEME);
    let theme = THEMES.iter().position(|t| *t == current_theme).unwrap_or(2);
    let theme_labels: Vec<String> = THEMES
        .iter()
        .map(|name| jiffshot_i18n::theme_name(lang, name))
        .collect();
    let theme_refs: Vec<&str> = theme_labels.iter().map(String::as_str).collect();
    let format = FORMATS
        .iter()
        .position(|(_, ext)| *ext == s.export_format.as_deref().unwrap_or(""))
        .unwrap_or(0);
    let format_labels: Vec<&str> = FORMATS
        .iter()
        .map(|(label, ext)| if ext.is_empty() { jiffshot_i18n::t_for(lang, "prefs.format.last_used") } else { *label })
        .collect();
    let language_pref = jiffshot_i18n::LanguagePreference::parse(s.language.as_deref());
    let language_labels: Vec<String> = jiffshot_i18n::LanguagePreference::ALL
        .iter()
        .map(|&pref| jiffshot_i18n::language_preference_label(lang, pref))
        .collect();
    let language_refs: Vec<&str> = language_labels.iter().map(String::as_str).collect();
    let start: Vec<&str> = RecordingStartShortcut::ALL.iter().map(|c| c.label()).collect();
    let start_index = settings::global_recording_start().map_or(0, RecordingStartShortcut::index) as usize;
    json!({
        "tab": tab,
        "tabs": [
            {"id": "capture", "title": jiffshot_i18n::t_for(lang, "prefs.tab.capture"), "rows": [
                {"kind": "check", "id": "tray_icon", "label": jiffshot_i18n::t_for(lang, "prefs.row.tray_icon"), "value": settings::tray_enabled().unwrap_or(false)},
                {"kind": "check", "id": "copy_clipboard", "label": jiffshot_i18n::t_for(lang, "prefs.row.copy_clipboard_linux"), "value": settings::copy_capture_to_clipboard().unwrap_or(false)},
                {"kind": "check", "id": "dark_tray_icon", "label": jiffshot_i18n::t_for(lang, "prefs.row.dark_tray_icon"), "value": settings::dark_tray_icon().unwrap_or(false)},
                note(jiffshot_i18n::t_for(lang, "prefs.note.tray_restart")),
            ]},
            {"id": "editor", "title": jiffshot_i18n::t_for(lang, "prefs.tab.editor"), "rows": [
                {"kind": "choice", "id": "theme", "label": jiffshot_i18n::t_for(lang, "prefs.row.theme"), "choices": theme_refs, "value": theme},
                {"kind": "check", "id": "tool_labels", "label": jiffshot_i18n::t_for(lang, "prefs.row.tool_labels"), "value": s.layout.labels},
                {"kind": "check", "id": "side_bar", "label": jiffshot_i18n::t_for(lang, "prefs.row.side_bar"), "value": s.layout.side_bar},
                {"kind": "check", "id": "recent_tray", "label": jiffshot_i18n::t_for(lang, "prefs.row.recent_tray"), "value": s.layout.tray},
                {"kind": "choice", "id": "export_as", "label": jiffshot_i18n::t_for(lang, "prefs.row.export_as"), "choices": format_labels, "value": format},
                {"kind": "choice", "id": "language", "label": jiffshot_i18n::t_for(lang, "prefs.language.label"), "choices": language_refs, "value": language_pref.index()},
            ]},
            {"id": "library", "title": jiffshot_i18n::t_for(lang, "prefs.tab.library"), "rows": [
                {"kind": "folder", "id": "library_folder", "label": jiffshot_i18n::t_for(lang, "prefs.row.library_folder"), "value": app.library.root.display().to_string()},
                note(jiffshot_i18n::t_for(lang, "prefs.note.library_linux")),
            ]},
            {"id": "hotkeys", "title": jiffshot_i18n::t_for(lang, "prefs.tab.hotkeys"), "rows": [
                check("Enable global shortcuts (through the desktop portal)", settings::global_shortcuts_enabled().unwrap_or(false)),
                {"kind": "text", "label": "Preferred capture shortcut", "value": settings::global_capture_shortcut().unwrap_or_default()},
                check("Recording pause and stop shortcuts", settings::global_recording_shortcuts().unwrap_or(false)),
                choice("Recording start shortcut", &start, start_index),
                check("Capture preset shortcuts (Ctrl+Alt+1 to 9 for the first presets)", settings::global_preset_shortcuts().unwrap_or(false)),
                note("The desktop may ask you to confirm or change the keys; recording pause/stop shortcuts are also requested automatically while recording."),
            ]},
            {"id": "updates", "title": jiffshot_i18n::t_for(lang, "prefs.tab.updates"), "rows": [
                {"kind": "check", "id": "auto_update", "label": jiffshot_i18n::t_for(lang, "prefs.row.auto_update"), "value": s.updates.automatic},
                note(&jiffshot_i18n::tf("update.current", &[("version", env!("CARGO_PKG_VERSION"))])),
            ]},
        ],
    })
    .to_string()
}

/// Applies the dialog's values (`{"capture": [...], "editor": [...], …}`).
pub fn apply(app: &mut App, json: &str) {
    let Ok(Value::Object(tabs)) = serde_json::from_str::<Value>(json) else { return };
    let values = |id: &str| -> Vec<Value> { tabs.get(id).and_then(Value::as_array).cloned().unwrap_or_default() };
    let mut errors = Vec::new();
    crate::update_notice::apply_preference(app, values("updates").first().and_then(Value::as_bool));

    let capture = values("capture");
    if !capture.is_empty() {
        errors.extend(settings::set_tray_enabled(on(&capture, 0)).err());
        errors.extend(settings::set_copy_capture_to_clipboard(on(&capture, 1)).err());
        if let Some(dark) = capture.get(2).and_then(Value::as_bool) {
            errors.extend(settings::set_dark_tray_icon(dark).err());
        }
    }

    let editor = values("editor");
    if !editor.is_empty() {
        let theme = THEMES[index(&editor, 0, THEMES.len() - 1)];
        if app.settings.theme.as_deref() != Some(theme) {
            app.run(&format!("theme:{theme}"));
        }
        let (labels, side_bar, tray) = (on(&editor, 1), on(&editor, 2), on(&editor, 3));
        app.layout(|l| {
            l.labels = labels;
            l.side_bar = side_bar;
            l.tray = tray;
        });
        let format = FORMATS[index(&editor, 4, FORMATS.len() - 1)].1;
        if app.settings.export_format.as_deref().unwrap_or("") != format {
            app.run(&format!("export-format:{format}"));
        }
        if let Some(lang_idx) = editor.get(5).and_then(Value::as_u64) {
            let pref = jiffshot_i18n::LanguagePreference::from_index(lang_idx as usize);
            let current = jiffshot_i18n::LanguagePreference::parse(app.settings.language.as_deref());
            if pref != current {
                app.run(&format!("language:{}", pref.as_config_str()));
            }
        }
    }

    let folder = text(&values("library"), 0);
    if !folder.is_empty() && std::path::Path::new(&folder) != app.library.root {
        app.run(&format!("library-folder:{folder}"));
    }

    let hotkeys = values("hotkeys");
    if !hotkeys.is_empty() {
        let result = if on(&hotkeys, 0) {
            let start = RecordingStartShortcut::ALL[index(&hotkeys, 3, RecordingStartShortcut::ALL.len() - 1)];
            let options = ShortcutOptions { recording_controls: on(&hotkeys, 2), recording_start: start, preset_hotkeys: on(&hotkeys, 4) };
            settings::set_global_shortcuts(&text(&hotkeys, 1), options).map(|_| ())
        } else {
            settings::disable_global_shortcuts()
        };
        errors.extend(result.err());
    }

    match errors.first() {
        Some(error) => app.set_status(format!("Could not apply all Preferences: {error}")),
        None => app.set_status("Preferences saved"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_list_includes_omarchy_and_indexes_cleanly() {
        assert_eq!(THEMES, ["Dark", "Light", "System", "Omarchy"]);
        assert_eq!(THEMES[index(&[json!(3)], 0, THEMES.len() - 1)], "Omarchy");
        assert_eq!(THEMES[index(&[json!(99)], 0, THEMES.len() - 1)], "Omarchy");
    }
}
