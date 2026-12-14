//! The capture side's tabs of the Preferences dialog, Capture and Hotkeys:
//! their rows (as in the Capture window's panels, see `panel.rs`) and how
//! the values the dialog sends back change the settings.

use crate::panel::{check_row, choice, hotkey, int, note, number, on, string, Row, FPS};
use crate::settings::{Settings, TrayClick};
use serde_json::Value;

/// The Capture tab's tray-click row (Windows), after the twelve rows every
/// platform has.
const TRAY_CLICK_ROW: usize = 12;
const DARK_TRAY_ICON_ROW: usize = if cfg!(windows) { TRAY_CLICK_ROW + 1 } else { TRAY_CLICK_ROW };
const SWAP_TRAY_BUTTONS_ROW: usize = TRAY_CLICK_ROW + 2;

const AUDIO: [(&str, &str); 4] = [
    ("system", "prefs.audio.system"),
    ("microphone", "prefs.audio.microphone"),
    ("both", "prefs.audio.both"),
    ("none", "prefs.audio.none"),
];
/// The longest capture delay, as the Capture window's Time delay panel allows.
const MAX_DELAY: i64 = 600;

/// The Capture tab.
pub fn capture(s: &Settings, runs_at_startup: bool) -> Vec<Row> {
    let fps = FPS.iter().position(|&f| f == s.record_fps).unwrap_or(2);
    let audio = AUDIO
        .iter()
        .position(|(v, _)| *v == s.record_audio)
        .unwrap_or(0);
    let audio_labels: Vec<&str> = AUDIO.iter().map(|(_, key)| jiffshot_i18n::t(key)).collect();
    #[allow(unused_mut)]
    let mut rows = vec![
        check_row(
            if cfg!(target_os = "macos") {
                jiffshot_i18n::t("prefs.row.startup_mac")
            } else {
                jiffshot_i18n::t("prefs.row.startup_win")
            },
            runs_at_startup,
        )
        .with_id("startup"),
        check_row(jiffshot_i18n::t("prefs.row.show_widget"), s.show_widget).with_id("show_widget"),
        check_row(jiffshot_i18n::t("prefs.row.copy_clipboard"), s.copy_to_clipboard)
            .with_id("copy_clipboard"),
        check_row(jiffshot_i18n::t("prefs.row.open_editor"), s.open_in_editor)
            .with_id("open_editor"),
        check_row(jiffshot_i18n::t("prefs.row.cursor_object"), s.cursor_as_object)
            .with_id("cursor_object"),
        number(
            jiffshot_i18n::t("prefs.row.time_delay"),
            s.delay_seconds as i64,
            0,
            MAX_DELAY,
        )
        .with_id("time_delay"),
        number(
            jiffshot_i18n::t("prefs.row.countdown"),
            s.countdown as i64,
            0,
            10,
        )
        .with_id("countdown"),
        choice(
            jiffshot_i18n::t("prefs.row.record_fps"),
            &["15", "24", "30", "60"],
            fps,
        )
        .with_id("record_fps"),
        choice(
            jiffshot_i18n::t("prefs.row.record_audio"),
            &audio_labels,
            audio,
        )
        .with_id("record_audio"),
        check_row(jiffshot_i18n::t("prefs.row.record_cursor"), s.record_cursor)
            .with_id("record_cursor"),
        check_row(jiffshot_i18n::t("prefs.row.screen_draw"), s.screen_draw)
            .with_id("screen_draw"),
        number(
            jiffshot_i18n::t("prefs.row.draw_fade"),
            s.draw_fade_seconds as i64,
            0,
            60,
        )
        .with_id("draw_fade"),
    ];
    // Only Windows offers a choice of tray action and mouse button.
    #[cfg(windows)]
    {
        let labels: Vec<&str> = TrayClick::ALL.iter().map(|c| jiffshot_i18n::t(c.label_key())).collect();
        rows.push(
            choice(jiffshot_i18n::t("prefs.row.tray_click"), &labels, s.tray_click.index())
                .with_id("tray_click"),
        );
    }
    rows.push(
        check_row(jiffshot_i18n::t("prefs.row.dark_tray_icon"), s.dark_tray_icon)
            .with_id("dark_tray_icon"),
    );
    #[cfg(windows)]
    rows.push(
        check_row(jiffshot_i18n::t("prefs.row.swap_tray_buttons"), s.swap_tray_buttons)
            .with_id("swap_tray_buttons"),
    );
    rows
}

/// Applies the Capture tab; returns the Run-at-startup choice when it changed.
pub fn apply_capture(s: &mut Settings, values: &[Value], runs_at_startup: bool) -> Option<bool> {
    let clamp = |i: usize, min: i64, max: i64| int(values, i).clamp(min, max);
    s.show_widget = on(values, 1);
    s.copy_to_clipboard = on(values, 2);
    s.open_in_editor = on(values, 3);
    s.cursor_as_object = on(values, 4);
    s.delay_seconds = clamp(5, 0, MAX_DELAY) as u32;
    s.countdown = clamp(6, 0, 10) as u32;
    s.record_fps = FPS[clamp(7, 0, 3) as usize];
    s.record_audio = AUDIO[clamp(8, 0, 3) as usize].0.to_owned();
    s.record_cursor = on(values, 9);
    s.screen_draw = on(values, 10);
    s.draw_fade_seconds = clamp(11, 0, 60) as u32;
    // Absent (macOS, or a dialog built before this row existed): unchanged.
    if let Some(index) = values.get(TRAY_CLICK_ROW).and_then(Value::as_u64) {
        s.tray_click = TrayClick::from_index(index as usize);
    }
    if let Some(dark) = values.get(DARK_TRAY_ICON_ROW).and_then(Value::as_bool) {
        s.dark_tray_icon = dark;
    }
    if let Some(swap) = values.get(SWAP_TRAY_BUTTONS_ROW).and_then(Value::as_bool) {
        s.swap_tray_buttons = swap;
    }
    (on(values, 0) != runs_at_startup).then(|| on(values, 0))
}

/// The Hotkeys tab: configurable global shortcuts and a hotkey per preset.
pub fn hotkeys(s: &Settings, capture_key: &str) -> Vec<Row> {
    let lang = jiffshot_i18n::language();
    let key = jiffshot_i18n::localize_shortcut(lang, &crate::panel::key_name(capture_key));
    let default = |key: Option<&str>, default: &str| match key {
        Some(key) => {
            let shown = jiffshot_i18n::localize_shortcut(lang, &crate::keys::display(key));
            jiffshot_i18n::tf("prefs.hotkey.default", &[("key", &shown)])
        }
        None => {
            let shown = jiffshot_i18n::localize_shortcut(lang, &crate::keys::display(default));
            jiffshot_i18n::tf("prefs.hotkey.taken", &[("key", &shown)])
        }
    };
    let cap_def = jiffshot_i18n::localize_shortcut(lang, &crate::keys::display(crate::keys::CAPTURE.2));
    let scr_def = jiffshot_i18n::localize_shortcut(lang, &crate::keys::display(crate::keys::SCREEN.2));
    let rep_def = jiffshot_i18n::localize_shortcut(lang, &crate::keys::display(crate::keys::REPEAT.2));
    let rec_keys = jiffshot_i18n::localize_shortcut(lang, &crate::recorder::keys_text(", "));
    let example = jiffshot_i18n::localize_shortcut(lang, crate::keys::EXAMPLE);
    let mut rows = vec![
        note(jiffshot_i18n::tf("prefs.hotkey.current_note", &[("key", &key)])),
        hotkey(
            jiffshot_i18n::t("prefs.hotkey.capture"),
            s.capture_hotkey.clone().unwrap_or_default(),
            default(Some(s.capture_key()), crate::keys::CAPTURE.2),
        )
        .with_id("hotkey_capture"),
        hotkey(
            jiffshot_i18n::t("prefs.hotkey.fullscreen"),
            s.screen_hotkey.clone().unwrap_or_default(),
            default(s.screen_key(), crate::keys::SCREEN.2),
        )
        .with_id("hotkey_fullscreen"),
        hotkey(
            jiffshot_i18n::t("prefs.hotkey.repeat"),
            s.repeat_hotkey.clone().unwrap_or_default(),
            default(s.repeat_key(), crate::keys::REPEAT.2),
        )
        .with_id("hotkey_repeat"),
        note(jiffshot_i18n::tf(
            "prefs.hotkey.help",
            &[("capture", &cap_def), ("screen", &scr_def), ("repeat", &rep_def)],
        )),
        note(jiffshot_i18n::tf("prefs.hotkey.while_recording", &[("keys", &rec_keys)])),
        note(jiffshot_i18n::tf("prefs.hotkey.presets_note", &[("example", &example)])),
    ];
    rows.extend(
        s.presets
            .iter()
            .map(|p| hotkey(&p.name, p.hotkey.clone().unwrap_or_default(), jiffshot_i18n::t("common.none"))),
    );
    if s.presets.is_empty() {
        rows.push(note(jiffshot_i18n::t("prefs.hotkey.no_presets")));
    }
    rows
}

/// Checks configured global and preset hotkeys as one set.
pub fn validate_hotkeys(settings: &Settings) -> Result<(), String> {
    fn checked(key: &str, label: &str) -> Result<(crate::sys::HOT_KEY_MODIFIERS, u16), String> {
        let parsed = crate::keys::parse(key)
            .filter(|(_, vk)| crate::keys::supported(*vk))
            .ok_or_else(|| {
                format!(
                    "“{key}” (for {label}) is not a supported hotkey; try {}.",
                    crate::keys::EXAMPLE
                )
            })?;
        if crate::keys::reserved(parsed.0, parsed.1) {
            return Err(format!("“{key}” is reserved for macOS screenshots."));
        }
        Ok(parsed)
    }

    let mut seen = std::collections::HashMap::new();
    for (label, key) in [
        ("capture", Some(settings.capture_key())),
        ("full screen", settings.screen_key()),
        ("repeat last region", settings.repeat_key()),
    ]
    .into_iter()
    .chain(
        settings
            .presets
            .iter()
            .map(|preset| (preset.name.as_str(), preset.hotkey.as_deref())),
    ) {
        let Some(key) = key else { continue };
        let parsed = checked(key, label)?;
        if let Some(previous) = seen.insert(parsed, label) {
            return Err(format!("“{key}” is used by both {previous} and {label}."));
        }
    }
    Ok(())
}

/// Validates the whole tab before changing any setting.
pub fn apply_hotkeys(settings: &mut Settings, values: &[Value]) -> Result<(), String> {
    let mut updated = settings.clone();
    let optional = |index| {
        let value = string(values, index);
        let value = crate::keys::normalize(&value);
        (!value.is_empty()).then_some(value)
    };
    updated.capture_hotkey = optional(1);
    updated.screen_hotkey = optional(2);
    updated.repeat_hotkey = optional(3);
    for (i, preset) in updated.presets.iter_mut().enumerate() {
        preset.hotkey = optional(7 + i);
    }
    validate_hotkeys(&updated)?;
    *settings = updated;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_capture_tab_round_trips_and_reports_a_startup_change() {
        let mut s = Settings::default();
        let rows = capture(&s, false);
        let values: Vec<Value> = rows
            .iter()
            .map(|r| match r {
                Row::Check { value, .. } => json!(value),
                Row::Number { value, .. } => json!(value),
                Row::Choice { value, .. } => json!(value),
                _ => Value::Null,
            })
            .collect();
        let before = serde_json::to_value(&s).unwrap();
        assert_eq!(apply_capture(&mut s, &values, false), None);
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            before,
            "unchanged values change nothing"
        );
        let mut changed = values.clone();
        changed[0] = json!(true);
        changed[7] = json!(3);
        changed[8] = json!(1);
        assert_eq!(apply_capture(&mut s, &changed, false), Some(true));
        assert_eq!((s.record_fps, s.record_audio.as_str()), (60, "microphone"));
    }

    #[test]
    fn a_long_time_delay_set_in_the_capture_window_survives_preferences() {
        let mut s = Settings {
            delay_seconds: 120,
            ..Settings::default()
        };
        let values: Vec<Value> = capture(&s, false)
            .iter()
            .map(|r| match r {
                Row::Check { value, .. } => json!(value),
                Row::Number { value, .. } => json!(value),
                Row::Choice { value, .. } => json!(value),
                _ => Value::Null,
            })
            .collect();
        apply_capture(&mut s, &values, false);
        assert_eq!(s.delay_seconds, 120);
    }

    #[test]
    fn the_tray_click_choice_is_applied_and_kept_when_absent() {
        let mut s = Settings::default();
        let mut values = vec![Value::Null; SWAP_TRAY_BUTTONS_ROW + 1];
        values[TRAY_CLICK_ROW] = json!(TrayClick::Editor.index());
        values[SWAP_TRAY_BUTTONS_ROW] = json!(true);
        apply_capture(&mut s, &values, false);
        assert_eq!(s.tray_click, TrayClick::Editor);
        assert!(s.swap_tray_buttons);
        apply_capture(&mut s, &values[..TRAY_CLICK_ROW], false);
        assert_eq!(s.tray_click, TrayClick::Editor, "a dialog without the row leaves it alone");
        assert!(s.swap_tray_buttons);
        values[TRAY_CLICK_ROW] = json!(99);
        values[SWAP_TRAY_BUTTONS_ROW] = json!(false);
        apply_capture(&mut s, &values, false);
        assert_eq!(s.tray_click, TrayClick::CaptureWindow, "an out-of-range choice is the default");
        assert!(!s.swap_tray_buttons);
    }

    #[cfg(windows)]
    #[test]
    fn the_capture_tab_offers_the_tray_click_choice_on_windows() {
        let s = Settings { tray_click: TrayClick::Capture, swap_tray_buttons: true, ..Settings::default() };
        let rows = capture(&s, false);
        match &rows[TRAY_CLICK_ROW] {
            Row::Choice { id, choices, value, .. } => {
                assert_eq!(id.as_deref(), Some("tray_click"));
                assert_eq!(choices.len(), TrayClick::ALL.len());
                assert_eq!(*value, TrayClick::Capture.index());
            }
            _ => panic!("the tray click row is not a choice"),
        }
        assert!(matches!(
            &rows[SWAP_TRAY_BUTTONS_ROW],
            Row::Check { id, value: true, .. } if id.as_deref() == Some("swap_tray_buttons")
        ));
    }

    #[test]
    fn dark_tray_icon_is_opt_in_and_preserved_by_older_dialogs() {
        let mut settings: Settings = serde_json::from_value(json!({})).unwrap();
        let row = DARK_TRAY_ICON_ROW;
        assert!(matches!(
            &capture(&settings, false)[row],
            Row::Check { id: Some(id), value: false, .. } if id == "dark_tray_icon"
        ));
        let mut values = vec![Value::Null; row + 1];
        values[row] = json!(true);
        apply_capture(&mut settings, &values, false);
        assert!(!settings.swap_tray_buttons, "the dark icon row does not swap buttons");
        apply_capture(&mut settings, &values[..row], false);
        let saved = serde_json::to_value(&settings).unwrap();
        assert!(serde_json::from_value::<Settings>(saved).unwrap().dark_tray_icon);
        values[row] = json!(false);
        apply_capture(&mut settings, &values, false);
        assert!(!settings.dark_tray_icon);
    }

    #[test]
    fn unchanged_startup_choice_uses_the_dialogs_original_status() {
        let mut settings = Settings::default();
        let values = [json!(false)];
        assert_eq!(apply_capture(&mut settings, &values, false), None);
        assert_eq!(apply_capture(&mut settings, &values, true), Some(false));
    }

    #[test]
    fn preset_hotkeys_are_checked() {
        let mut settings = Settings::default();
        let with = |keys: &[&str]| {
            std::iter::repeat_n(Value::Null, 7)
                .chain(keys.iter().map(|k| json!(k)))
                .collect::<Vec<_>>()
        };
        apply_hotkeys(&mut settings, &with(&["Ctrl+Shift+1", ""])).unwrap();
        assert_eq!(settings.presets[0].hotkey.as_deref(), Some("Ctrl+Shift+1"));
        assert_eq!(settings.presets[1].hotkey, None);
        let before = serde_json::to_value(&settings).unwrap();
        assert!(apply_hotkeys(&mut settings, &with(&["Banana", ""])).is_err());
        assert!(apply_hotkeys(&mut settings, &with(&["Ctrl+Shift+1", "shift+control+1"])).is_err());
        assert_eq!(serde_json::to_value(&settings).unwrap(), before);
    }

    #[test]
    fn a_chosen_hotkey_takes_a_default_from_another_action() {
        let mut settings = Settings::default();
        let mut values = vec![Value::Null; 7 + settings.presets.len()];
        let typed = if cfg!(windows) { crate::keys::display(crate::keys::SCREEN.2) } else { crate::keys::SCREEN.2.to_owned() };
        values[1] = json!(format!("{typed}  "));
        apply_hotkeys(&mut settings, &values).unwrap();
        let expected = if cfg!(target_os = "macos") { "Shift+Cmd+1" } else { "Ctrl+PrtScn" };
        assert_eq!(settings.capture_hotkey.as_deref(), Some(expected));
        assert_eq!(settings.capture_key(), expected);
        assert_eq!(settings.screen_key(), None, "the full-screen default gave up its key");
        assert_eq!(settings.repeat_key(), Some(crate::keys::REPEAT.2));

        let mut settings = Settings::default();
        values[1] = Value::Null;
        values[3] = json!(crate::keys::CAPTURE.2);
        apply_hotkeys(&mut settings, &values).unwrap();
        assert_eq!(settings.capture_key(), crate::keys::CAPTURE_FALLBACKS[0].2, "capture moves to a free fallback");

        values[3] = Value::Null;
        values[2] = json!(crate::keys::REPEAT.2);
        values[1] = json!(crate::keys::REPEAT.2);
        assert!(apply_hotkeys(&mut settings, &values).is_err(), "two chosen keys still collide");
    }

    #[test]
    fn global_hotkeys_are_editable_and_checked_against_presets() {
        let mut settings = Settings::default();
        let mut values = vec![Value::Null; 7 + settings.presets.len()];
        values[1] = json!("Ctrl+Alt+9");
        values[2] = json!("Ctrl+Alt+8");
        values[3] = json!("Ctrl+Alt+7");
        values[7] = json!("Shift+F9");
        apply_hotkeys(&mut settings, &values).unwrap();
        assert_eq!(settings.capture_key(), "Ctrl+Alt+9");
        assert_eq!(settings.screen_key(), Some("Ctrl+Alt+8"));
        assert_eq!(settings.repeat_key(), Some("Ctrl+Alt+7"));
        values[7] = json!("Alt+Control+9");
        assert!(apply_hotkeys(&mut settings, &values).is_err());
        #[cfg(target_os = "macos")]
        {
            values[7] = Value::Null;
            values[2] = json!("Cmd+Shift+3");
            assert!(apply_hotkeys(&mut settings, &values).is_err());
            values[2] = json!("Ctrl+Cmd+Shift+4");
            assert!(apply_hotkeys(&mut settings, &values).is_err());
        }
    }
}
