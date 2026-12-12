//! The notification-area icon and its menu. Both platforms use the same
//! menu entries and commands. Windows chooses the menu button in Preferences.

use crate::vm::{TrayBinding, TrayViewModel, TrayViewModelSink};
use jiffshot_workflow::{StartupNotice, TrayClick};
use rustolonia::{AppScope, Result, TrayEvent, TrayMenuItem};
#[cfg(target_os = "macos")]
use rustolonia::{Effect, ShellTray};

#[cfg(windows)]
#[path = "tray_windows.rs"]
mod native_windows;

// Menu item ids. Recent captures are RECENT + their index.
const CAPTURE: u32 = 1;
const CAPTURE_DELAYED: u32 = 2;
const CAPTURE_SCREEN: u32 = 3;
const REPEAT_LAST: u32 = 4;
const CAPTURE_WINDOW: u32 = 5;
const SHOW_EDITOR: u32 = 6;
const SCROLLING: u32 = 7;
const SCROLLING_HORIZONTAL: u32 = 8;
const SCROLLING_BOTH: u32 = 9;
const PANORAMIC: u32 = 10;
const FREEHAND: u32 = 11;
const MULTIPLE_AREAS: u32 = 12;
const FIXED_SIZE: u32 = 13;
const MENU_CAPTURE: u32 = 14;
const GRAB_TEXT: u32 = 15;
const STEP_CAPTURE: u32 = 16;
const FROM_CLIPBOARD: u32 = 17;
const FROM_FILE: u32 = 18;
const RECORD_VIDEO: u32 = 19;
const TIME_LAPSE: u32 = 20;
const SCHEDULE: u32 = 21;
const COPY_TO_CLIPBOARD: u32 = 22;
const OPEN_IN_EDITOR: u32 = 23;
const INCLUDE_CURSOR: u32 = 24;
const SHOW_WIDGET: u32 = 25;
const RUN_AT_STARTUP: u32 = 26;
const OPEN_LIBRARY_FOLDER: u32 = 27;
const PREFERENCES: u32 = 28;
const EXIT: u32 = 29;
const RECENT_SUBMENU: u32 = 30;
const MORE_MODES_SUBMENU: u32 = 31;
const CHECK_UPDATES: u32 = 32;
const RECENT: u32 = 100;

fn schedule_header(paused: bool) -> &'static str {
    if paused {
        jiffshot_i18n::t("tray.schedule_paused")
    } else {
        jiffshot_i18n::t("tray.schedule")
    }
}

fn startup_header(notice: StartupNotice) -> &'static str {
    if cfg!(windows) {
        return match notice {
            StartupNotice::None => jiffshot_i18n::t("tray.startup_win"),
            StartupNotice::NeedsApproval => jiffshot_i18n::t("tray.startup_win_approval"),
            StartupNotice::Legacy => jiffshot_i18n::t("tray.startup_win_legacy"),
            StartupNotice::StatusUnknown => jiffshot_i18n::t("tray.startup_win_unknown"),
            StartupNotice::Unavailable => jiffshot_i18n::t("tray.startup_win_unavailable"),
        };
    }
    match notice {
        StartupNotice::None => jiffshot_i18n::t("tray.startup_mac"),
        StartupNotice::NeedsApproval => jiffshot_i18n::t("tray.startup_mac_approval"),
        StartupNotice::Legacy => jiffshot_i18n::t("tray.startup_mac_legacy"),
        StartupNotice::StatusUnknown => jiffshot_i18n::t("tray.startup_mac_unknown"),
        StartupNotice::Unavailable => jiffshot_i18n::t("tray.startup_mac_unavailable"),
    }
}

/// The switches: menu id, header, and the sink value it shows.
fn switches(sink: &TrayViewModelSink) -> [(u32, &'static str, rustolonia::Signal<bool>); 7] {
    [
        (TIME_LAPSE, jiffshot_i18n::t("tray.time_lapse"), sink.time_lapse.local()),
        (SCHEDULE, schedule_header(sink.schedule_paused.get_untracked()), sink.schedule.local()),
        (COPY_TO_CLIPBOARD, jiffshot_i18n::t("tray.copy_clipboard"), sink.copy_to_clipboard.local()),
        (OPEN_IN_EDITOR, jiffshot_i18n::t("tray.open_in_editor"), sink.open_in_editor.local()),
        (INCLUDE_CURSOR, jiffshot_i18n::t("tray.include_cursor"), sink.include_cursor.local()),
        (SHOW_WIDGET, jiffshot_i18n::t("tray.show_widget"), sink.show_widget.local()),
        (RUN_AT_STARTUP, startup_header(sink.startup_notice.get_untracked()), sink.run_at_startup.local()),
    ]
}

/// A recent capture's menu header: its file name.
fn recent_header(uri: &str) -> String {
    crate::ui::recent_file_name(uri)
}

fn menu(sink: &TrayViewModelSink, recent: &[String]) -> Vec<TrayMenuItem> {
    let switches = switches(sink);
    let check = |id: u32| {
        let (_, header, signal) = switches.iter().copied().find(|(i, ..)| *i == id).expect("switch id");
        TrayMenuItem::check(id, header, signal.get_untracked())
    };
    let recent_items = if recent.is_empty() {
        vec![TrayMenuItem::Command {
            id: RECENT + 99,
            header: jiffshot_i18n::t("tray.none_yet").into(),
            enabled: false,
        }]
    } else {
        recent
            .iter()
            .enumerate()
            .map(|(i, uri)| TrayMenuItem::command(RECENT + i as u32, recent_header(uri)))
            .collect()
    };
    let mut items = vec![
        TrayMenuItem::command(CAPTURE, jiffshot_i18n::t("tray.capture")),
        TrayMenuItem::command(CAPTURE_DELAYED, jiffshot_i18n::t("tray.capture_delayed")),
        TrayMenuItem::command(CAPTURE_SCREEN, jiffshot_i18n::t("tray.capture_screen")),
        TrayMenuItem::Command {
            id: REPEAT_LAST,
            header: jiffshot_i18n::t("tray.repeat_last").into(),
            enabled: sink.can_repeat.get_untracked(),
        },
        TrayMenuItem::Separator,
        TrayMenuItem::command(CAPTURE_WINDOW, jiffshot_i18n::t("tray.capture_window")),
        TrayMenuItem::command(SHOW_EDITOR, jiffshot_i18n::t("tray.open_editor")),
        TrayMenuItem::submenu_with_id(RECENT_SUBMENU, jiffshot_i18n::t("tray.recent_captures"), recent_items),
        TrayMenuItem::Separator,
        TrayMenuItem::submenu_with_id(
            MORE_MODES_SUBMENU,
            jiffshot_i18n::t("tray.more_modes"),
            vec![
                TrayMenuItem::command(SCROLLING, jiffshot_i18n::t("tray.scrolling")),
                TrayMenuItem::command(SCROLLING_HORIZONTAL, jiffshot_i18n::t("tray.scrolling_h")),
                TrayMenuItem::command(SCROLLING_BOTH, jiffshot_i18n::t("tray.scrolling_both")),
                TrayMenuItem::command(PANORAMIC, jiffshot_i18n::t("tray.panoramic")),
                TrayMenuItem::command(FREEHAND, jiffshot_i18n::t("tray.freehand")),
                TrayMenuItem::command(MULTIPLE_AREAS, jiffshot_i18n::t("tray.multi_areas")),
                TrayMenuItem::command(FIXED_SIZE, jiffshot_i18n::t("tray.fixed_size")),
                TrayMenuItem::command(MENU_CAPTURE, jiffshot_i18n::t("tray.menu_capture")),
                TrayMenuItem::command(GRAB_TEXT, jiffshot_i18n::t("tray.grab_text")),
                TrayMenuItem::command(STEP_CAPTURE, jiffshot_i18n::t("tray.step_capture")),
                TrayMenuItem::Separator,
                TrayMenuItem::command(FROM_CLIPBOARD, jiffshot_i18n::t("tray.from_clipboard")),
                TrayMenuItem::command(FROM_FILE, jiffshot_i18n::t("tray.from_file")),
            ],
        ),
        TrayMenuItem::command(RECORD_VIDEO, jiffshot_i18n::t("tray.record_video")),
        TrayMenuItem::Separator,
        check(TIME_LAPSE),
        check(SCHEDULE),
        TrayMenuItem::Separator,
        check(COPY_TO_CLIPBOARD),
        check(OPEN_IN_EDITOR),
        check(INCLUDE_CURSOR),
        TrayMenuItem::Separator,
        check(SHOW_WIDGET),
        check(RUN_AT_STARTUP),
        TrayMenuItem::command(OPEN_LIBRARY_FOLDER, jiffshot_i18n::t("tray.open_library")),
        TrayMenuItem::command(PREFERENCES, jiffshot_i18n::t("tray.preferences")),
    ];
    #[cfg(windows)]
    if crate::portable_update::is_portable() {
        items.push(TrayMenuItem::command(CHECK_UPDATES, jiffshot_i18n::t("tray.check_updates")));
    }
    items.push(TrayMenuItem::Separator);
    items.push(TrayMenuItem::command(EXIT, jiffshot_i18n::t("tray.exit")));
    items
}

/// The tray icon's action selected in Preferences.
fn activate(model: &mut dyn TrayViewModel, click: TrayClick) -> Result<()> {
    match click {
        TrayClick::CaptureWindow => model.show_capture_window(),
        TrayClick::Editor => model.show_editor(),
        TrayClick::Capture => model.capture(),
    }
}

fn clicked(binding: &TrayBinding, event: TrayEvent) {
    let sink = binding.sink;
    let id = match event {
        TrayEvent::Activate => {
            let click = sink.tray_click.get_untracked();
            binding.model.run(|m: &mut dyn TrayViewModel| activate(m, click));
            return;
        }
        TrayEvent::MenuItem(id) => id,
    };
    if let Some((_, _, signal)) = switches(&sink).into_iter().find(|(i, ..)| *i == id) {
        let on = !signal.get_untracked();
        binding.model.run(|m| match id {
            TIME_LAPSE => m.set_time_lapse(on),
            SCHEDULE => m.set_schedule(on),
            COPY_TO_CLIPBOARD => m.set_copy_to_clipboard(on),
            OPEN_IN_EDITOR => m.set_open_in_editor(on),
            INCLUDE_CURSOR => m.set_include_cursor(on),
            SHOW_WIDGET => m.set_show_widget(on),
            _ => m.set_run_at_startup(on),
        });
        return;
    }
    if id >= RECENT {
        let recent = sink.recent_captures.get_untracked();
        if let Some(uri) = recent.get((id - RECENT) as usize).cloned() {
            binding.model.run(|m| m.open_recent_capture(uri));
        }
        return;
    }
    binding.model.run(|m: &mut dyn TrayViewModel| match id {
        CAPTURE => m.capture(),
        CAPTURE_DELAYED => m.capture_delayed(),
        CAPTURE_SCREEN => m.capture_screen(),
        REPEAT_LAST => m.repeat_last(),
        CAPTURE_WINDOW => m.capture_window(),
        SHOW_EDITOR => m.show_editor(),
        SCROLLING => m.scrolling(),
        SCROLLING_HORIZONTAL => m.scrolling_horizontal(),
        SCROLLING_BOTH => m.scrolling_both(),
        PANORAMIC => m.panoramic(),
        FREEHAND => m.freehand(),
        MULTIPLE_AREAS => m.multiple_areas(),
        FIXED_SIZE => m.fixed_size(),
        MENU_CAPTURE => m.menu_capture(),
        GRAB_TEXT => m.grab_text(),
        STEP_CAPTURE => m.step_capture(),
        FROM_CLIPBOARD => m.from_clipboard(),
        FROM_FILE => m.from_file(),
        RECORD_VIDEO => m.record_video(),
        OPEN_LIBRARY_FOLDER => m.open_library_folder(),
        PREFERENCES => m.preferences(),
        CHECK_UPDATES => m.check_for_updates(),
        EXIT => m.exit(),
        _ => Ok(()),
    });
}

#[cfg(target_os = "macos")]
pub(super) fn select_recent_for_selftest(binding: &TrayBinding, index: u32) {
    clicked(binding, TrayEvent::MenuItem(RECENT + index));
}

pub(super) struct MountedTray {
    pub(super) binding: TrayBinding,
    #[cfg(windows)]
    pub(super) native: native_windows::Tray,
}

/// Shows the tray icon for `model`; it stays until the application exits.
pub(super) fn mount(scope: &AppScope, model: impl TrayViewModel) -> Result<MountedTray> {
    #[cfg(windows)]
    let native = native_windows::Tray::new(scope.clone())?;
    let binding = TrayBinding::new(model)?;
    #[cfg(target_os = "macos")]
    mount_shell_tray(scope, &binding)?;
    Ok(MountedTray {
        binding,
        #[cfg(windows)]
        native,
    })
}

#[cfg(target_os = "macos")]
fn mount_shell_tray(scope: &AppScope, binding: &TrayBinding) -> Result<()> {
    let handler_binding = binding.clone();
    // The handler runs on the UI thread; the binding never leaves it.
    let handler_binding = crate::ui::UiOnly::new(handler_binding);
    let tray: ShellTray = scope.create_tray(move |event| {
        clicked(handler_binding.get(), event);
        Ok(())
    }).inspect_err(|error| eprintln!("could not create the tray icon: {error}"))?;
    let sink = binding.sink;
    let initial_dark = sink.dark_tray_icon.get_untracked();
    tray.set_icon(&super::tray_icon_file(initial_dark)?).inspect_err(|error| eprintln!("could not set the tray image: {error}"))?;
    tray.set_tool_tip("Jiffshot").inspect_err(|error| eprintln!("could not set the tray tooltip: {error}"))?;
    let current_dark = std::cell::Cell::new(initial_dark);
    Effect::new(move || {
        let dark = sink.dark_tray_icon.get();
        if current_dark.get() != dark {
            tray.set_icon(&super::tray_icon_file(dark)?)
                .inspect_err(|error| eprintln!("could not update the tray image: {error}"))?;
            current_dark.set(dark);
        }
        // Menu changes, including UI language, rebuild the menu.
        let _ = crate::i18n::current();
        let recent = sink.recent_captures.get();
        sink.can_repeat.get();
        sink.schedule_paused.get();
        sink.startup_notice.get();
        for (_, _, signal) in switches(&sink) {
            signal.get();
        }
        tray.set_menu(&menu(&sink, &recent))
            .inspect_err(|error| eprintln!("could not update the tray menu: {error}"))
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_header_distinguishes_paused_from_active() {
        assert!(!schedule_header(false).contains("paused"));
        assert!(schedule_header(true).contains("paused"));
        assert!(schedule_header(true).contains("Time delay"));
    }

    #[test]
    fn tray_activation_does_what_preferences_chose() {
        #[derive(Default)]
        struct Recorder(Vec<&'static str>);
        macro_rules! record {
            ($($name:ident $(($ty:ty))?),* $(,)?) => {
                $(fn $name(&mut self $(, _: $ty)?) -> Result<()> {
                    self.0.push(stringify!($name));
                    Ok(())
                })*
            };
        }
        impl TrayViewModel for Recorder {
            fn attach(&mut self, _: TrayViewModelSink) -> Result<()> {
                Ok(())
            }
            record!(
                detach, set_copy_to_clipboard(bool), set_open_in_editor(bool), set_include_cursor(bool),
                set_show_widget(bool), set_run_at_startup(bool), set_time_lapse(bool), set_schedule(bool), capture,
                capture_delayed, capture_screen, repeat_last, capture_window, show_capture_window, show_editor,
                scrolling, scrolling_horizontal, scrolling_both, panoramic, freehand, multiple_areas, fixed_size,
                menu_capture, grab_text, step_capture, from_clipboard, from_file, record_video, open_library_folder,
                exit, preferences, open_recent_capture(String),
            );
        }
        for (click, expected) in [
            (TrayClick::CaptureWindow, "show_capture_window"),
            (TrayClick::Editor, "show_editor"),
            (TrayClick::Capture, "capture"),
        ] {
            let mut model = Recorder::default();
            activate(&mut model, click).unwrap();
            assert_eq!(model.0, [expected]);
        }
        assert_eq!(TrayClick::default(), TrayClick::CaptureWindow, "the default keeps the old behavior");
    }

    #[test]
    fn recent_header_preserves_encoded_filename_characters() {
        assert_eq!(recent_header("file:///tmp/caf%C3%A9%20%5C%20100%25.png"), "café \\ 100%.png");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn startup_header_explains_non_running_and_legacy_items() {
        assert!(startup_header(StartupNotice::NeedsApproval).contains("needs approval"));
        assert!(startup_header(StartupNotice::Legacy).contains("older login item"));
        assert!(startup_header(StartupNotice::StatusUnknown).contains("status unknown"));
        assert!(startup_header(StartupNotice::Unavailable).contains("unavailable"));
        assert_eq!(startup_header(StartupNotice::None), "Open at _login");
    }
}
