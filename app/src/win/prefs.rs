//! The one Preferences dialog: Capture, Editor, Library, Share and Hotkeys
//! tabs. Each tab is a list of rows, as in the Capture window's panels
//! (`jiffshot_workflow::panel::Row`); the dialog sends back one value per
//! row and tab, and this module applies them: the capture side's tabs
//! through `jiffshot_workflow::prefs`, the editor's through its own actions.

use crate::app::App;
use jiffshot_i18n::{LanguagePreference, language as active_language};
use jiffshot_workflow::panel::{check_row, choice, folder, note, on, string, Row};
use jiffshot_workflow::{capture, prefs};
#[cfg(target_os = "macos")]
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
#[cfg(target_os = "macos")]
use std::path::PathBuf;

pub const THEMES: [&str; 3] = ["Dark", "Light", "System"];
#[cfg(windows)]
pub(crate) const TASKBAR_OPTION: &str = "Show Capture and Editor separately in the taskbar";
/// Export formats: label key, extension ("" for the one used last).
const FORMATS: [(&str, &str); 7] =
    [("prefs.format.last_used", ""), ("PNG", "png"), ("JPEG", "jpg"), ("PDF", "pdf"), ("BMP", "bmp"), ("GIF", "gif"), ("WebP", "webp")];

#[derive(Serialize)]
struct Tab {
    id: &'static str,
    title: String,
    rows: Vec<Row>,
}

#[derive(Serialize)]
struct Dialog {
    /// The tab to open on.
    tab: String,
    tabs: Vec<Tab>,
    #[cfg(any(windows, target_os = "macos"))]
    startup_initial: bool,
    #[cfg(target_os = "macos")]
    share_initial: ShareSnapshot,
}

#[cfg(target_os = "macos")]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct ShareSnapshot {
    programs: Vec<(String, PathBuf)>,
}

#[cfg(target_os = "macos")]
impl ShareSnapshot {
    fn from_app(app: &App) -> Self {
        Self { programs: app.settings.programs.clone() }
    }
}

/// The dialog's JSON, opening on `tab`.
pub fn dialog(app: &App, tab: &str) -> String {
    let lang = active_language();
    let capture_settings = jiffshot_workflow::settings_snapshot();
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
    let format = FORMATS.iter().position(|(_, ext)| *ext == s.export_format.as_deref().unwrap_or("")).unwrap_or(0);
    let format_labels: Vec<&str> = FORMATS
        .iter()
        .map(|(label, ext)| if ext.is_empty() { jiffshot_i18n::t_for(lang, label) } else { *label })
        .collect();
    let language_pref = LanguagePreference::parse(s.language.as_deref());
    let language_labels: Vec<String> = LanguagePreference::ALL
        .iter()
        .map(|&pref| jiffshot_i18n::language_preference_label(lang, pref))
        .collect();
    let language_refs: Vec<&str> = language_labels.iter().map(String::as_str).collect();
    let mut share = Vec::new();
    if s.programs.is_empty() {
        share.push(note(jiffshot_i18n::t_for(lang, "prefs.note.share_empty")));
    } else {
        share.push(note(jiffshot_i18n::t_for(lang, "prefs.note.share_list")));
        share.extend(s.programs.iter().map(|(name, _)| check_row(name, true)));
    }
    let startup = capture::startup_status();
    let mut capture_rows = prefs::capture(&capture_settings, startup.requested);
    if let Some(detail) = &startup.detail {
        capture_rows.push(note(detail.clone()));
    }
    let editor_rows = vec![
        choice(jiffshot_i18n::t_for(lang, "prefs.row.theme"), &theme_refs, theme).with_id("theme"),
        check_row(jiffshot_i18n::t_for(lang, "prefs.row.tool_labels"), s.layout.labels).with_id("tool_labels"),
        check_row(jiffshot_i18n::t_for(lang, "prefs.row.side_bar"), s.layout.side_bar).with_id("side_bar"),
        check_row(jiffshot_i18n::t_for(lang, "prefs.row.recent_tray"), s.layout.tray).with_id("recent_tray"),
        choice(jiffshot_i18n::t_for(lang, "prefs.row.export_as"), &format_labels, format).with_id("export_as"),
        #[cfg(windows)]
        check_row(jiffshot_i18n::t_for(lang, "prefs.row.taskbar"), s.separate_taskbar_windows).with_id("taskbar"),
        choice(jiffshot_i18n::t_for(lang, "prefs.language.label"), &language_refs, language_pref.index()).with_id("language"),
    ];
    #[allow(unused_mut)]
    let mut tabs = vec![
        Tab { id: "capture", title: jiffshot_i18n::t_for(lang, "prefs.tab.capture").to_owned(), rows: capture_rows },
        Tab { id: "editor", title: jiffshot_i18n::t_for(lang, "prefs.tab.editor").to_owned(), rows: editor_rows },
        Tab {
            id: "library",
            title: jiffshot_i18n::t_for(lang, "prefs.tab.library").to_owned(),
            rows: vec![
                folder(jiffshot_i18n::t_for(lang, "prefs.row.library_folder"), app.library.root.display().to_string()).with_id("library_folder"),
                note(jiffshot_i18n::t_for(lang, "prefs.note.library")),
            ],
        },
        Tab { id: "share", title: jiffshot_i18n::t_for(lang, "prefs.tab.share").to_owned(), rows: share },
        Tab { id: "hotkeys", title: jiffshot_i18n::t_for(lang, "prefs.tab.hotkeys").to_owned(), rows: prefs::hotkeys(&capture_settings, &crate::capture_window::capture_key()) },
    ];
    // Only the portable build updates itself.
    #[cfg(windows)]
    if crate::portable_update::is_portable() {
        tabs.push(Tab {
            id: "updates",
            title: jiffshot_i18n::t_for(lang, "prefs.tab.updates").to_owned(),
            rows: vec![
                check_row(jiffshot_i18n::t_for(lang, "prefs.row.auto_update"), s.updates.automatic).with_id("auto_update"),
                note(jiffshot_i18n::tf("prefs.note.updates", &[("version", env!("CARGO_PKG_VERSION"))])),
            ],
        });
    }
    let dialog = Dialog {
        tab: tab.to_owned(),
        #[cfg(any(windows, target_os = "macos"))]
        startup_initial: startup.requested,
        #[cfg(target_os = "macos")]
        share_initial: ShareSnapshot::from_app(app),
        tabs,
    };
    serde_json::to_string(&dialog).unwrap_or_default()
}

/// Applies the dialog's values (`{"capture": [...], "editor": [...], …}`).
pub fn apply(app: &mut App, json: &str) {
    let Ok(Value::Object(tabs)) = serde_json::from_str::<Value>(json) else { return };
    let values = |id: &str| -> Vec<Value> { tabs.get(id).and_then(Value::as_array).cloned().unwrap_or_default() };
    let share = values("share");
    #[cfg(target_os = "macos")]
    if !apply_share(app, &share, tabs.get("_share_initial")) {
        return;
    }
    #[cfg(target_os = "macos")]
    if let Err(error) = jiffshot_capture::config::try_validate() {
        app.set_status(format!("Could not apply Preferences: {error}"));
        return;
    }
    #[cfg(any(windows, target_os = "macos"))]
    let startup_initial = tabs.get("_startup_initial").and_then(Value::as_bool).unwrap_or_else(capture::runs_at_startup);
    #[cfg(target_os = "macos")]
    if !apply_editor(app, &values("editor"), &values("library")) {
        return;
    }
    apply_capture(&values("capture"), &values("hotkeys"), startup_initial, app);
    #[cfg(windows)]
    apply_editor(app, &values("editor"), &values("library"));
    #[cfg(windows)]
    apply_share(app, &share);
    #[cfg(windows)]
    apply_updates(app, &values("updates"));
}

/// The Updates tab (portable Windows build): automatic checks on or off.
#[cfg(windows)]
fn apply_updates(app: &mut App, updates: &[Value]) {
    let Some(automatic) = updates.first().and_then(Value::as_bool) else { return };
    if automatic == app.settings.updates.automatic {
        return;
    }
    app.settings.updates.automatic = automatic;
    if let Err(error) = app.settings.try_save() {
        let message = format!("The update setting applies only for this session: {error}");
        app.set_status(&message);
        app.toast("Could not save the update setting", &message, true);
    }
}

fn apply_capture(values: &[Value], hotkeys: &[Value], startup_initial: bool, app: &mut App) {
    #[cfg(target_os = "macos")]
    {
        if !values.is_empty() || !hotkeys.is_empty() {
            crate::capture_window::apply_preferences(values.to_vec(), hotkeys.to_vec(), startup_initial);
        }
        let _ = app;
    }
    #[cfg(windows)]
    {
        let mut s = jiffshot_workflow::settings_snapshot();
        if !values.is_empty() {
            if let Some(on) = prefs::apply_capture(&mut s, values, startup_initial) {
                capture::set_run_at_startup(on);
            }
            capture::apply(s.clone());
        }
        if !hotkeys.is_empty() {
            match prefs::apply_hotkeys(&mut s, hotkeys) {
                Ok(()) => capture::set_hotkeys(s),
                Err(problem) => app.toast("Hotkeys not changed", &problem, true),
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn apply_editor(app: &mut App, editor: &[Value], library: &[Value]) -> bool {
    let mut updated = app.settings.clone();
    let mut changes = serde_json::Map::new();
    if !editor.is_empty() {
        let theme = THEMES[(editor[0].as_u64().unwrap_or(0) as usize).min(2)];
        if updated.theme.as_deref().unwrap_or(crate::settings::DEFAULT_THEME) != theme {
            updated.theme = Some(theme.to_owned());
            changes.insert("theme".into(), Value::String(theme.to_owned()));
        }
        updated.layout.labels = on(editor, 1);
        updated.layout.side_bar = on(editor, 2);
        updated.layout.tray = on(editor, 3);
        let format = FORMATS[(editor.get(4).and_then(Value::as_u64).unwrap_or(0) as usize).min(FORMATS.len() - 1)].1;
        updated.export_format = (!format.is_empty()).then(|| format.to_owned());
        if let Some(lang_idx) = editor.get(5).and_then(Value::as_u64) {
            let pref = LanguagePreference::from_index(lang_idx as usize);
            let current = LanguagePreference::parse(updated.language.as_deref());
            if pref != current {
                updated.language = Some(pref.as_config_str().to_owned());
                changes.insert("language".into(), Value::String(pref.as_config_str().to_owned()));
            }
        }
        if updated.layout.labels != app.settings.layout.labels
            || updated.layout.side_bar != app.settings.layout.side_bar
            || updated.layout.tray != app.settings.layout.tray
            || updated.export_format != app.settings.export_format
        {
            match serde_json::to_value(&updated) {
                Ok(value) => { changes.insert("editor".into(), value); }
                Err(error) => {
                    app.set_status(format!("Could not save Editor preferences: {error}"));
                    return false;
                }
            }
        }
    }
    let folder = string(library, 0);
    let new_library = (!folder.is_empty() && std::path::Path::new(&folder) != app.library.root).then(|| PathBuf::from(&folder));
    if let Some(root) = &new_library {
        updated.library = Some(root.clone());
        changes.insert("library".into(), Value::String(folder.clone()));
    }
    if changes.is_empty() {
        return true;
    }
    if let Err(error) = jiffshot_capture::config::try_set_values(changes) {
        app.set_status(format!("Could not save Editor preferences: {error}"));
        return false;
    }
    let language_changed = updated.language != app.settings.language;
    app.settings = updated;
    if language_changed {
        if let Some(code) = app.settings.language.clone() {
            app.apply_language_live(&code);
        }
    }
    if let Some(root) = new_library {
        app.library = jiffshot_capture::library::Library::new(root);
        app.refresh_library();
        app.set_status(format!("Library: {folder}"));
    }
    true
}

#[cfg(windows)]
fn apply_editor(app: &mut App, editor: &[Value], library: &[Value]) {
    if !editor.is_empty() {
        let theme = THEMES[(editor[0].as_u64().unwrap_or(0) as usize).min(2)];
        if app.settings.theme.as_deref().unwrap_or(crate::settings::DEFAULT_THEME) != theme {
            app.run(&format!("theme:{theme}"));
        }
        let (labels, side_bar, tray) = (on(editor, 1), on(editor, 2), on(editor, 3));
        app.layout(|l| {
            l.labels = labels;
            l.side_bar = side_bar;
            l.tray = tray;
        });
        let format = FORMATS[(editor.get(4).and_then(Value::as_u64).unwrap_or(0) as usize).min(FORMATS.len() - 1)].1;
        if app.settings.export_format.as_deref().unwrap_or("") != format {
            app.run(&format!("export-format:{format}"));
        }
        if let Some(value) = editor.get(5) {
            match value.as_bool() {
                Some(separate) if separate != app.settings.separate_taskbar_windows => {
                    match crate::capture_window::set_separate_taskbar_windows(separate) {
                        Ok(()) => {
                            app.settings.separate_taskbar_windows = separate;
                            if let Err(error) = app.settings.try_save() {
                                let message = format!("The taskbar setting applies only for this session: {error}");
                                app.set_status(&message);
                                app.toast("Could not save taskbar setting", &message, true);
                            }
                        }
                        Err(error) => {
                            app.set_status(format!("Could not change taskbar grouping: {error}"));
                            app.toast("Could not change taskbar grouping", &error, true);
                        }
                    }
                }
                None => {
                    let error = "The taskbar preference is invalid; reopen Preferences.";
                    app.set_status(error);
                    app.toast("Could not change taskbar grouping", error, true);
                }
                _ => {}
            }
        }
        if let Some(lang_idx) = editor.get(6).and_then(Value::as_u64) {
            let pref = LanguagePreference::from_index(lang_idx as usize);
            let current = LanguagePreference::parse(app.settings.language.as_deref());
            if pref != current {
                app.run(&format!("language:{}", pref.as_config_str()));
            }
        }
    }
    let folder = string(library, 0);
    if !folder.is_empty() && std::path::Path::new(&folder) != app.library.root {
        app.run(&format!("library-folder:{folder}"));
    }
}

#[cfg(target_os = "macos")]
fn share_changes(initial: &ShareSnapshot, current: &ShareSnapshot, share: &[Value]) -> Result<Option<Vec<String>>, &'static str> {
    const INVALID: &str = "the Share preferences are invalid; reopen Preferences";
    if share.len() != 1 + initial.programs.len() || !share[1..].iter().all(Value::is_boolean) {
        return Err(INVALID);
    }
    let removed: Vec<String> = initial.programs.iter().enumerate()
        .filter(|(index, _)| share[1 + index] == Value::Bool(false))
        .map(|(_, (name, _))| name.clone())
        .collect();
    if removed.is_empty() {
        return Ok(None);
    }
    if initial != current {
        return Err("Share destinations changed while Preferences was open; reopen Preferences");
    }
    Ok(Some(removed))
}

#[cfg(target_os = "macos")]
fn apply_share(app: &mut App, share: &[Value], initial: Option<&Value>) -> bool {
    if share.is_empty() {
        return true;
    }
    let initial = initial.and_then(|value| serde_json::from_value::<ShareSnapshot>(value.clone()).ok());
    let changes = match initial {
        Some(initial) => share_changes(&initial, &ShareSnapshot::from_app(app), share),
        None => Err("the Share preferences are missing their original destinations; reopen Preferences"),
    };
    match changes {
        Ok(Some(removed)) => app.save_share_preferences(&removed),
        Ok(None) => true,
        Err(error) => {
            app.set_status(format!("Could not save Share preferences: {error}"));
            false
        }
    }
}

#[cfg(windows)]
fn apply_share(app: &mut App, share: &[Value]) -> bool {
    if share.is_empty() {
        return true;
    }
    // The first row is the programs note, followed by one check per program.
    let removed: Vec<String> =
        app.settings.programs.iter().enumerate().filter(|(i, _)| share.get(1 + i).is_some_and(|v| v == &Value::Bool(false))).map(|(_, (n, _))| n.clone()).collect();
    for name in removed {
        app.run(&format!("program-remove:{name}"));
    }
    true
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use serde_json::json;

    fn snapshot() -> ShareSnapshot {
        ShareSnapshot {
            programs: vec![("First".into(), "/first.app".into()), ("Second".into(), "/second.app".into())],
        }
    }

    #[test]
    fn share_changes_are_bound_to_the_dialogs_original_destinations() {
        let initial = snapshot();
        let unchanged = vec![Value::Null, json!(true), json!(true)];
        let mut current = initial.clone();
        current.programs.remove(0);
        current.programs.push(("New".into(), "/new.app".into()));
        assert_eq!(share_changes(&initial, &current, &unchanged), Ok(None));

        let mut remove_first = unchanged.clone();
        remove_first[1] = json!(false);
        assert_eq!(share_changes(&initial, &initial, &remove_first), Ok(Some(vec!["First".into()])));
        assert!(share_changes(&initial, &current, &remove_first).is_err());
        current = initial.clone();
        current.programs[0].1 = "/replacement.app".into();
        assert!(share_changes(&initial, &current, &remove_first).is_err());
        assert!(share_changes(&initial, &current, &remove_first).is_err());
    }

    #[test]
    fn share_changes_reject_missing_or_malformed_rows() {
        let initial = snapshot();
        for values in [
            vec![],
            vec![Value::Null, json!(true)],
            vec![Value::Null, json!(true), Value::Null],
        ] {
            assert!(share_changes(&initial, &initial, &values).is_err());
        }
    }
}
