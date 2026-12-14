//! Jiffshot's one Preferences dialog: Capture, Editor, Library, Share and
//! Hotkeys.
//!
//! The model asks with the `prefs` signal ("serial\x1fJSON", from
//! `crate::prefs::dialog`): the tabs and their rows, in the Capture window's
//! row kinds (number, check, choice, text, folder, hotkey, note). OK sends one value
//! per row and tab as `prefs-apply:{"capture":[…],…}`. Each request builds a
//! new dialog, replacing the one showing.

use super::capture_view::parts::{self, post, Input, Subscriptions};
use super::theme_kit::{bind_window_theme, solid, surface_for, with_role, ButtonRole};
use rustolonia::{
    AnyEl, AppScope, Border, Button, Control, Dock, DockPanel, Effect, FontWeight, HorizontalAlignment, NodeRef, Orientation, ReactiveScope, Result, ScrollBarVisibility,
    ScrollViewer, Signal, StackPanel, TabControl, TabItem, TextBlock, Window, WindowStartupLocation,
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::cell::RefCell;

/// The dialog's JSON.
#[derive(Deserialize)]
struct Dialog {
    /// The tab to open on.
    #[serde(default)]
    tab: String,
    #[serde(default)]
    tabs: Vec<Tab>,
    #[cfg(any(windows, target_os = "macos"))]
    #[serde(default)]
    startup_initial: Option<bool>,
    #[cfg(target_os = "macos")]
    #[serde(default)]
    share_initial: Option<Value>,
}

#[derive(Deserialize)]
struct Tab {
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    rows: Vec<parts::Row>,
}

/// The dialog showing, if any. UI thread only.
struct Open {
    id: u64,
    window: Window,
    /// Its rows' and buttons' subscriptions, ended when it closes or is replaced.
    subs: Subscriptions,
    /// Reactive scope owning the dialog's signals and effects, disposed on close.
    reactive: ReactiveScope,
}

impl Open {
    fn dispose(self, close_window: bool) {
        self.subs.clear();
        if close_window {
            let _ = self.window.close();
        }
        self.reactive.dispose();
    }
}

struct State {
    scope: AppScope,
    next_id: u64,
    open: Option<Open>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

#[cfg(any(windows, target_os = "macos"))]
pub(super) fn showing_for_selftest() -> bool {
    with(|state| state.open.is_some()).unwrap_or(false)
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.borrow_mut().as_mut().map(f))
}

#[cfg(target_os = "macos")]
fn share_checkbox(value: std::result::Result<Option<bool>, String>) -> std::result::Result<Value, String> {
    value?.map(Value::Bool).ok_or_else(|| "a Share destination has no selected state".to_owned())
}

#[cfg(windows)]
fn taskbar_checkbox(value: std::result::Result<Option<bool>, String>) -> std::result::Result<Value, String> {
    value?.map(Value::Bool).ok_or_else(|| "the taskbar setting has no selected state".to_owned())
}

#[cfg(windows)]
pub(super) fn editor_values(inputs: &[Input]) -> std::result::Result<Value, String> {
    let mut values = parts::values(inputs);
    if let Some(input) = inputs.get(5) {
        let Input::Switch(toggle) = input else {
            return Err("the taskbar preference is invalid; reopen Preferences".into());
        };
        let checked = toggle.is_checked().map_err(|error| format!("could not read the taskbar setting: {error}"));
        values[5] = taskbar_checkbox(checked)?;
    }
    Ok(values)
}

#[cfg(target_os = "macos")]
fn share_values(inputs: &[Input]) -> std::result::Result<Value, String> {
    if inputs.is_empty() {
        return Err("the Share preference fields are incomplete".into());
    }
    let values = inputs.iter().enumerate().map(|(index, input)| match (index, input) {
        (0, Input::Nothing) => Ok(Value::Null),
        (1.., Input::Check(control)) => share_checkbox(control.is_checked().map_err(|error| format!("could not read a Share destination: {error}"))),
        (1.., Input::Switch(control)) => share_checkbox(control.is_checked().map_err(|error| format!("could not read a Share destination: {error}"))),
        _ => Err("the Share preference fields are invalid".into()),
    }).collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(Value::Array(values))
}

/// Visual card section inside a Preferences tab.
#[derive(Debug, PartialEq, Eq)]
struct CardGroup {
    heading: &'static str,
    indices: Vec<usize>,
}

/// Concise helper subtitle explaining consequential or layout settings inline,
/// inspired by UniGetUI's grouped settings cards.
fn row_subtitle(tab_id: &str, row: &parts::Row) -> Option<&'static str> {
    if let Some(key) = match row.id() {
        Some("startup") => Some("prefs.sub.startup"),
        Some("show_widget") => Some("prefs.sub.show_widget"),
        Some("copy_clipboard") => Some("prefs.sub.copy_clipboard"),
        Some("open_editor") => Some("prefs.sub.open_editor"),
        Some("cursor_object") => Some("prefs.sub.cursor_object"),
        Some("time_delay") => Some("prefs.sub.time_delay"),
        Some("countdown") => Some("prefs.sub.countdown"),
        Some("record_fps") => Some("prefs.sub.record_fps"),
        Some("record_audio") => Some("prefs.sub.record_audio"),
        Some("record_cursor") => Some("prefs.sub.record_cursor"),
        Some("screen_draw") => Some("prefs.sub.screen_draw"),
        Some("draw_fade") => Some("prefs.sub.draw_fade"),
        Some("tray_icon") => Some("prefs.sub.tray_icon"),
        Some("tray_click") => Some("prefs.sub.tray_click"),
        Some("swap_tray_buttons") => Some("prefs.sub.swap_tray_buttons"),
        Some("theme") => Some("prefs.sub.theme"),
        Some("language") => Some("prefs.language.subtitle"),
        Some("tool_labels") => Some("prefs.sub.tool_labels"),
        Some("side_bar") => Some("prefs.sub.side_bar"),
        Some("recent_tray") => Some("prefs.sub.recent_tray"),
        Some("taskbar") => Some("prefs.sub.taskbar"),
        Some("export_as") => Some("prefs.sub.export_as"),
        Some("library_folder") => Some("prefs.sub.library_folder"),
        Some("hotkey_capture") => Some("prefs.sub.hotkey_capture"),
        Some("hotkey_fullscreen") => Some("prefs.sub.hotkey_fullscreen"),
        Some("hotkey_repeat") => Some("prefs.sub.hotkey_repeat"),
        Some("auto_update") => Some("prefs.sub.auto_update"),
        _ => None,
    } {
        return Some(jiffshot_i18n::t(key));
    }
    let label = match row {
        parts::Row::Number { label, .. }
        | parts::Row::Check { label, .. }
        | parts::Row::Choice { label, .. }
        | parts::Row::Text { label, .. }
        | parts::Row::Folder { label, .. }
        | parts::Row::Hotkey { label, .. } => label.as_str(),
        _ => return None,
    };
    let key = match (tab_id, label) {
        ("capture", l) if l.starts_with("Run Jiffshot") => "prefs.sub.startup",
        ("capture", "Show the Capture Widget at the top of the screen") => "prefs.sub.show_widget",
        ("capture", "Copy captures to the clipboard") | ("capture", "Copy each capture to the clipboard") => "prefs.sub.copy_clipboard",
        ("capture", "Open captures in the editor") => "prefs.sub.open_editor",
        ("capture", "Keep the pointer as a movable object in the editor") => "prefs.sub.cursor_object",
        ("capture", "Time delay (s)") => "prefs.sub.time_delay",
        ("capture", "Recording countdown (s)") => "prefs.sub.countdown",
        ("capture", "Recording frame rate") => "prefs.sub.record_fps",
        ("capture", "Recording sound") => "prefs.sub.record_audio",
        ("capture", "Draw the pointer into recordings") => "prefs.sub.record_cursor",
        ("capture", "Offer Screen Draw while recording") => "prefs.sub.screen_draw",
        ("capture", "Screen Draw marks fade after (s, 0 keeps them)") => "prefs.sub.draw_fade",
        ("capture", "Show a tray icon") => "prefs.sub.tray_icon",
        ("editor", "Color theme (every Jiffshot window)") => "prefs.sub.theme",
        ("editor", "Language") => "prefs.language.subtitle",
        ("editor", "Show tool names in the toolbar") => "prefs.sub.tool_labels",
        ("editor", "Show the side bar (Quick Styles and properties)") => "prefs.sub.side_bar",
        ("editor", "Show the Recent Captures tray") => "prefs.sub.recent_tray",
        ("editor", "Show Capture and Editor separately in the taskbar") => "prefs.sub.taskbar",
        ("editor", "Export as") => "prefs.sub.export_as",
        ("library", "Library folder") => "prefs.sub.library_folder",
        ("hotkeys", "Capture") => "prefs.sub.hotkey_capture",
        ("hotkeys", "Full screen") => "prefs.sub.hotkey_fullscreen",
        ("hotkeys", "Repeat last region") => "prefs.sub.hotkey_repeat",
        _ => return None,
    };
    Some(jiffshot_i18n::t(key))
}

/// Partitions `0..rows.len()` into logical card groups for `tab_id`.
/// Every row index appears exactly once, while `inputs` is always built in
/// strict `0..rows.len()` order beforehand.
fn group_tab_rows(tab_id: &str, rows: &[parts::Row]) -> Vec<CardGroup> {
    let len = rows.len();
    if len == 0 {
        return Vec::new();
    }
    match tab_id {
        "capture" if len >= 12 => {
            // Run at startup and its optional detail note, then the widget and tray preferences.
            let (tray, details): (Vec<_>, Vec<_>) = (12..len).partition(|&index| {
                matches!(rows[index].id(), Some("tray_click" | "dark_tray_icon" | "swap_tray_buttons"))
            });
            let mut startup = vec![0];
            startup.extend(details);
            startup.push(1);
            startup.extend(tray);
            vec![
                CardGroup { heading: jiffshot_i18n::t("prefs.group.startup_workspace"), indices: startup },
                CardGroup { heading: jiffshot_i18n::t("prefs.group.screenshots_clipboard"), indices: (2..6).collect() },
                CardGroup { heading: jiffshot_i18n::t("prefs.group.video_recording"), indices: (6..12).collect() },
            ]
        }
        "capture" => vec![CardGroup { heading: jiffshot_i18n::t("prefs.group.general_capture"), indices: (0..len).collect() }],
        "editor" if len >= 5 => {
            let language = (5..len).find(|&index| rows[index].id() == Some("language"));
            let taskbar = (5..len).find(|&index| {
                rows[index].id() == Some("taskbar")
                    || matches!(&rows[index], parts::Row::Check { label, .. } if label == "Show Capture and Editor separately in the taskbar")
            });
            let mut appearance = Vec::with_capacity(6);
            appearance.push(0);
            if let Some(lang_idx) = language {
                appearance.push(lang_idx);
            }
            appearance.extend(1..4);
            if let Some(tb) = taskbar {
                appearance.push(tb);
            }
            let export: Vec<usize> = (4..len)
                .filter(|&index| Some(index) != taskbar && Some(index) != language)
                .collect();
            vec![
                CardGroup { heading: jiffshot_i18n::t("prefs.group.appearance_workspace"), indices: appearance },
                CardGroup { heading: jiffshot_i18n::t("prefs.group.export"), indices: export },
            ]
        }
        "editor" => vec![CardGroup { heading: jiffshot_i18n::t("prefs.tab.editor"), indices: (0..len).collect() }],
        "library" => vec![CardGroup { heading: jiffshot_i18n::t("prefs.group.storage_location"), indices: (0..len).collect() }],
        "share" => vec![CardGroup { heading: jiffshot_i18n::t("prefs.group.external_destinations"), indices: (0..len).collect() }],
        "hotkeys" if len >= 7 && matches!(rows.get(1), Some(parts::Row::Hotkey { .. })) => vec![
            CardGroup { heading: jiffshot_i18n::t("prefs.group.global_shortcuts"), indices: (0..6).collect() },
            CardGroup { heading: jiffshot_i18n::t("prefs.group.capture_presets"), indices: (6..len).collect() },
        ],
        "hotkeys" => vec![CardGroup { heading: jiffshot_i18n::t("prefs.group.global_shortcuts"), indices: (0..len).collect() }],
        "updates" => vec![CardGroup { heading: jiffshot_i18n::t("prefs.group.updates"), indices: (0..len).collect() }],
        _ => vec![CardGroup { heading: jiffshot_i18n::t("prefs.group.settings"), indices: (0..len).collect() }],
    }
}

fn build_card(scope: &AppScope, dark: Signal<bool>, heading: &str, controls: Vec<Control>) -> Result<StackPanel> {
    let section = StackPanel::new()?;
    section.set_spacing(6.0)?;
    section.children()?.add(
        TextBlock::el()
            .text(heading.to_owned())
            .font_size(12.5)
            .font_weight(FontWeight::DemiBold)
            .margin((2.0, 0.0, 0.0, 0.0))
            .foreground(move || solid(surface_for(dark.get()).secondary_text))
            .build(scope)?,
    )?;

    let list = StackPanel::new()?;
    let list_children = list.children()?;
    for (idx, control) in controls.into_iter().enumerate() {
        if idx > 0 {
            list_children.add(
                Border::el()
                    .height(1.0)
                    .background(move || solid(surface_for(dark.get()).divider))
                    .build(scope)?,
            )?;
        }
        list_children.add(control)?;
    }

    let card = Border::el()
        .corner_radius(8.0)
        .border_thickness(1.0)
        .background(move || solid(surface_for(dark.get()).card))
        .border_brush(move || solid(surface_for(dark.get()).border))
        .child(AnyEl::from_control(list))
        .build(scope)?;
    section.children()?.add(card)?;
    Ok(section)
}

/// Starts following the main view model's signals. Called once, on the UI
/// thread, after the main window is mounted.
pub fn install(scope: &AppScope) -> Result<()> {
    let prefs = super::main().sink.prefs;
    STATE.with(|s| *s.borrow_mut() = Some(State { scope: scope.clone(), next_id: 0, open: None }));
    let scope = scope.clone();
    Effect::new(move || {
        if let Some(json) = parts::payload(&prefs.get()).map(str::to_owned) {
            post(&scope, "Preferences", move || show(&json));
        }
        Ok(())
    })?;
    Ok(())
}

/// Opens the dialog from its JSON, replacing the one showing.
fn show(json: &str) -> Result<()> {
    let Ok(dialog) = serde_json::from_str::<Dialog>(json) else { return Ok(()) };
    let Some((scope, id, previous)) = with(|s| {
        s.next_id = s.next_id.wrapping_add(1);
        (s.scope.clone(), s.next_id, s.open.take())
    }) else {
        return Ok(());
    };
    if let Some(previous) = previous {
        previous.dispose(true);
        parts::pause_hotkeys(false);
    }

    let reactive = ReactiveScope::new();
    let subs = Subscriptions::default();
    let built = reactive.run(|| build_dialog(&scope, &dialog, id, &subs));
    let window = match built {
        Ok(window) => window,
        Err(error) => {
            subs.clear();
            reactive.dispose();
            return Err(error);
        }
    };

    // Over the editor when it is showing.
    let shown = match scope.main_window().filter(|main| main.is_visible().unwrap_or(false)) {
        Some(owner) => window.show_with_window(&owner),
        None => window.show(),
    };
    if let Err(error) = shown {
        subs.clear();
        let _ = window.close();
        reactive.dispose();
        return Err(error);
    }
    if let Some(hwnd) = parts::hwnd(&scope, &window) {
        #[allow(clippy::unnecessary_cast)]
        crate::winutil::bring_forward(hwnd as isize);
    }
    with(|s| s.open = Some(Open { id, window, subs, reactive }));
    Ok(())
}

fn build_dialog(scope: &AppScope, dialog: &Dialog, id: u64, subs: &Subscriptions) -> Result<Window> {
    let window_ref = NodeRef::new();
    let dark = Signal::new(parts::dark_theme(scope));
    let mut tabs: Vec<(String, Vec<Input>)> = Vec::new();
    let mut items = Vec::new();
    for tab in &dialog.tabs {
        let mut inputs = Vec::with_capacity(tab.rows.len());
        let mut rendered: Vec<Option<Control>> = Vec::with_capacity(tab.rows.len());
        for row in &tab.rows {
            let subtitle = row_subtitle(&tab.id, row);
            let ctrl = parts::prefs_row(scope, dark, row, subtitle, window_ref, &mut inputs, subs)?;
            rendered.push(Some(ctrl));
        }
        let page = StackPanel::new()?;
        page.set_spacing(16.0)?;
        page.set_margin((20.0, 14.0, 20.0, 20.0))?;
        let page_children = page.children()?;
        for group in group_tab_rows(&tab.id, &tab.rows) {
            let group_controls: Vec<Control> = group
                .indices
                .into_iter()
                .filter_map(|i| rendered.get_mut(i).and_then(Option::take))
                .collect();
            if !group_controls.is_empty() {
                page_children.add(build_card(scope, dark, group.heading, group_controls)?)?;
            }
        }
        tabs.push((tab.id.clone(), inputs));
        items.push(
            TabItem::el()
                .class("jiffshot-prefs-tab")
                .header(tab.title.clone())
                .content(
                    ScrollViewer::el()
                        .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
                        .content(AnyEl::from_control(page)),
                ),
        );
    }
    let selected = dialog.tabs.iter().position(|t| t.id == dialog.tab).unwrap_or(0);
    #[cfg(any(windows, target_os = "macos"))]
    let startup_initial = dialog.startup_initial;
    #[cfg(target_os = "macos")]
    let share_initial = dialog.share_initial.clone();

    let ok = parts::on_click(
        with_role(
            Button::el()
                .content(jiffshot_i18n::t("common.ok"))
                .default(true)
                .horizontal_content_alignment(HorizontalAlignment::Center),
            dark,
            ButtonRole::Primary,
        ),
        subs,
        move |_| {
            // The values to send, by tab.
            #[cfg(target_os = "linux")]
            let values: Map<String, Value> = tabs.iter().map(|(id, inputs)| (id.clone(), parts::values(inputs))).collect();
            #[cfg(windows)]
            let values: Map<String, Value> = {
                let mut values = Map::new();
                for (id, inputs) in &tabs {
                    let value = if id == "editor" {
                        match editor_values(inputs) {
                            Ok(value) => value,
                            Err(error) => {
                                crate::app::post(move |app| {
                                    app.set_status(format!("Could not apply Preferences: {error}"));
                                    app.toast("Preferences not applied", &error, true);
                                });
                                return;
                            }
                        }
                    } else {
                        parts::values(inputs)
                    };
                    values.insert(id.clone(), value);
                }
                values
            };
            #[cfg(target_os = "macos")]
            let values: Map<String, Value> = {
                let mut values = Map::new();
                for (id, inputs) in &tabs {
                    let value = if id == "share" {
                        match share_values(inputs) {
                            Ok(value) => value,
                            Err(error) => {
                                crate::app::post(move |app| {
                                    app.set_status(format!("Could not apply Preferences: {error}"));
                                    app.toast("Preferences not applied", &error, true);
                                });
                                return;
                            }
                        }
                    } else {
                        parts::values(inputs)
                    };
                    values.insert(id.clone(), value);
                }
                values
            };
            #[cfg(any(windows, target_os = "macos"))]
            let values = {
                let mut values = values;
                if let Some(initial) = startup_initial {
                    values.insert("_startup_initial".into(), Value::Bool(initial));
                }
                #[cfg(target_os = "macos")]
                if let Some(initial) = &share_initial {
                    values.insert("_share_initial".into(), initial.clone());
                }
                values
            };
            let action = format!("prefs-apply:{}", Value::Object(values));
            super::main().model.run(|m| m.run(action));
            close_later();
        },
    );
    let cancel = parts::on_click(
        with_role(
            Button::el()
                .content(jiffshot_i18n::t("common.cancel"))
                .cancel(true)
                .horizontal_content_alignment(HorizontalAlignment::Center),
            dark,
            ButtonRole::Secondary,
        ),
        subs,
        |_| close_later(),
    );
    let footer = Border::el()
        .dock_panel_dock(Dock::Bottom)
        .background(move || solid(surface_for(dark.get()).panel))
        .border_brush(move || solid(surface_for(dark.get()).border))
        .border_thickness((0.0, 1.0, 0.0, 0.0))
        .padding((20.0, 12.0))
        .child(
            StackPanel::el()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .horizontal_alignment(HorizontalAlignment::Right)
                .child(ok)
                .child(cancel),
        );
    let window = Window::el()
        .title(format!("{} — {}", jiffshot_i18n::t("app.name"), jiffshot_i18n::t("app.preferences_title")))
        .icon(super::icon_file())
        .width(700.0)
        .height(620.0)
        .min_width(560.0)
        .min_height(440.0)
        .window_startup_location(WindowStartupLocation::CenterScreen)
        .content(
            DockPanel::el()
                .child(footer)
                .child(TabControl::el().margin((0.0, 4.0, 0.0, 0.0)).items_iter(items).selected_index(i32::try_from(selected).unwrap_or(0))),
        )
        .node_ref(window_ref)
        .build(scope)?;
    bind_window_theme(scope, &window, dark, subs)?;
    // Release subscriptions, COM handles, and reactive scope even when closed via the title bar X button.
    let closing_scope = scope.clone();
    subs.keep(window.subscribe_closing(move |_| {
        parts::pause_hotkeys(false);
        post(&closing_scope, "Preferences cleanup", move || {
            let removed = with(|s| {
                if s.open.as_ref().is_some_and(|open| open.id == id) {
                    s.open.take()
                } else {
                    None
                }
            })
            .flatten();
            if let Some(open) = removed {
                open.dispose(false);
            }
            Ok(())
        });
    })?);
    Ok(window)
}

/// Closes the dialog once the click that asked for it has returned (its
/// subscriptions and reactive scope end with it).
fn close_later() {
    let Some(scope) = with(|s| s.scope.clone()) else { return };
    post(&scope, "Preferences", || {
        if let Some(open) = with(|s| s.open.take()).flatten() {
            open.dispose(true);
        }
        parts::pause_hotkeys(false);
        Ok(())
    });
}

#[cfg(all(test, windows))]
mod taskbar_tests {
    use super::*;

    #[test]
    fn taskbar_checkbox_errors_do_not_become_a_disabled_setting() {
        assert_eq!(taskbar_checkbox(Ok(Some(true))).unwrap(), Value::Bool(true));
        assert_eq!(taskbar_checkbox(Ok(Some(false))).unwrap(), Value::Bool(false));
        assert!(taskbar_checkbox(Ok(None)).is_err());
        assert_eq!(taskbar_checkbox(Err("read failed".into())).unwrap_err(), "read failed");
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn share_input_errors_do_not_become_removals_or_empty_values() {
        assert_eq!(share_checkbox(Ok(Some(true))).unwrap(), Value::Bool(true));
        assert_eq!(share_checkbox(Ok(Some(false))).unwrap(), Value::Bool(false));
        assert!(share_checkbox(Ok(None)).is_err());
        assert_eq!(share_checkbox(Err("checkbox failed".into())).unwrap_err(), "checkbox failed");
        assert!(share_values(&[]).is_err());
        assert!(share_values(&[Input::Nothing, Input::Nothing, Input::Nothing]).is_err());
    }
}

#[cfg(test)]
mod grouping_tests {
    use super::*;

    fn check_row(label: &str) -> parts::Row {
        parts::Row::Check { id: None, label: label.to_owned(), value: false }
    }

    fn hotkey_row(label: &str) -> parts::Row {
        parts::Row::Hotkey { id: None, label: label.to_owned(), value: String::new(), placeholder: "None".into() }
    }

    fn note_row(text: &str) -> parts::Row {
        parts::Row::Note { id: None, text: text.to_owned() }
    }

    fn assert_bijection(groups: &[CardGroup], expected_len: usize) {
        let mut seen: Vec<usize> = groups.iter().flat_map(|g| g.indices.iter().copied()).collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..expected_len).collect::<Vec<_>>());
    }

    #[test]
    fn capture_tab_groups_cover_every_row_including_optional_startup_detail() {
        let mut rows: Vec<parts::Row> = (0..12).map(|i| check_row(&format!("row-{i}"))).collect();
        let groups = group_tab_rows("capture", &rows);
        assert_eq!(groups.len(), 3);
        assert_bijection(&groups, 12);

        rows.push(note_row("Startup requires approval"));
        let groups_with_detail = group_tab_rows("capture", &rows);
        assert_eq!(groups_with_detail[0].indices, vec![0, 12, 1]);
        assert_bijection(&groups_with_detail, 13);
    }

    #[test]
    fn the_tray_rows_follow_the_widget_after_the_startup_detail() {
        let mut rows: Vec<parts::Row> = (0..12).map(|i| check_row(&format!("row-{i}"))).collect();
        rows.push(parts::Row::Choice { id: Some("tray_click".into()), label: "Clic".into(), choices: vec![], value: 0 });
        rows.push(parts::Row::Check { id: Some("dark_tray_icon".into()), label: "Dark icon".into(), value: false });
        rows.push(parts::Row::Check { id: Some("swap_tray_buttons".into()), label: "Swap".into(), value: false });
        let groups = group_tab_rows("capture", &rows);
        assert_eq!(groups[0].indices, vec![0, 1, 12, 13, 14]);
        assert_bijection(&groups, 15);
        assert!(row_subtitle("capture", &rows[12]).is_some());
        assert!(row_subtitle("capture", &rows[14]).is_some());

        rows.push(note_row("Startup requires approval"));
        let groups = group_tab_rows("capture", &rows);
        assert_eq!(groups[0].indices, vec![0, 15, 1, 12, 13, 14]);
        assert_bijection(&groups, 16);
    }

    #[test]
    fn editor_library_share_and_hotkeys_groups_preserve_all_indices() {
        let editor: Vec<parts::Row> = (0..5).map(|i| check_row(&format!("e-{i}"))).collect();
        let editor_groups = group_tab_rows("editor", &editor);
        assert_eq!(editor_groups.len(), 2);
        assert_bijection(&editor_groups, 5);

        let mut editor_with_taskbar = editor;
        editor_with_taskbar.push(check_row("Show Capture and Editor separately in the taskbar"));
        let editor_groups = group_tab_rows("editor", &editor_with_taskbar);
        assert_eq!(editor_groups[0].indices, vec![0, 1, 2, 3, 5]);
        assert_eq!(editor_groups[1].indices, vec![4]);
        assert_bijection(&editor_groups, 6);

        editor_with_taskbar.push(check_row("Another export option"));
        let editor_groups = group_tab_rows("editor", &editor_with_taskbar);
        assert_eq!(editor_groups[0].indices, vec![0, 1, 2, 3, 5]);
        assert_eq!(editor_groups[1].indices, vec![4, 6]);
        assert_bijection(&editor_groups, 7);

        let hotkeys = vec![
            note_row("active"),
            hotkey_row("Capture"),
            hotkey_row("Full screen"),
            hotkey_row("Repeat last region"),
            note_row("defaults"),
            note_row("recording"),
            note_row("presets"),
            hotkey_row("Preset 1"),
        ];
        let hotkey_groups = group_tab_rows("hotkeys", &hotkeys);
        assert_eq!(hotkey_groups.len(), 2);
        assert_bijection(&hotkey_groups, 8);
    }

    #[test]
    fn editor_language_row_groups_right_after_theme_regardless_of_label_language() {
        let rows = vec![
            parts::Row::Choice { id: Some("theme".into()), label: "Thème".into(), choices: vec![], value: 0 },
            parts::Row::Check { id: Some("tool_labels".into()), label: "Noms".into(), value: true },
            parts::Row::Check { id: Some("side_bar".into()), label: "Panneau".into(), value: true },
            parts::Row::Check { id: Some("recent_tray".into()), label: "Bandeau".into(), value: true },
            parts::Row::Choice { id: Some("export_as".into()), label: "Exporter".into(), choices: vec![], value: 0 },
            parts::Row::Check { id: Some("taskbar".into()), label: "Barre des tâches".into(), value: false },
            parts::Row::Choice { id: Some("language".into()), label: "Langue".into(), choices: vec![], value: 2 },
        ];
        let groups = group_tab_rows("editor", &rows);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].indices, vec![0, 6, 1, 2, 3, 5]);
        assert_eq!(groups[1].indices, vec![4]);
        assert_bijection(&groups, 7);
        assert!(row_subtitle("editor", &rows[6]).is_some());
        assert!(row_subtitle("editor", &rows[5]).is_some());
    }
}
