//! The Capture window's behaviour, with no UI toolkit: what each tab shows,
//! what its dropdowns, menus and option panels offer, and what each choice
//! changes. The app's Avalonia window shows a [`View`], [`MenuItem`] lists
//! and [`Panel`]s (sent to it as JSON) and hands back the ids and values the
//! user picked.

#[cfg(target_os = "macos")]
use crate::geometry::{self, SavedAreaChanges, SavedAreaKind};
#[cfg(target_os = "macos")]
use crate::settings::SavedAreaConfirmation;
use crate::settings::{Preset, Settings};
use crate::workflow::{SHARES, VIDEO_SHARES};
use jiffshot_capture::Rect;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const TABS: [&str; 3] = ["Choose", "Image", "Video"];

/// The chooser shown after selecting an area on Choose.
pub const SELECT_CREATE_PROMPT: &str = "Choose what to create";
/// The chooser's actions, in dispatch order.
pub const SELECT_CREATE_CHOICES: [&str; 5] = ["Image", "Video", "Scrolling (auto)", "Panoramic (manual)", "Cancel"];

/// The Image tab's selections, with the preset mode names they stand for.
const SELECTIONS: &[(&str, &str)] = &[
    ("Region", "image"),
    ("Window", "window"),
    ("Fullscreen", "fullscreen"),
    ("Scrolling Window", "scrolling"),
    ("Grab Text", "text"),
    ("Clipboard", "clipboard"),
    ("File", "file"),
];
/// The rest, under Advanced.
const ADVANCED: &[(&str, &str)] = &[
    ("Menu", "menu"),
    ("Freehand", "freehand"),
    ("Multiple Area", "multi"),
    ("Panoramic", "panoramic"),
    ("Scrolling Horizontal", "horizontal"),
    ("Scrolling Both Ways", "both"),
];
const VIDEO_SELECTIONS: &[(&str, &str)] = &[
    ("Region", "region"),
    ("Window", "window"),
    ("Fullscreen", "fullscreen"),
];
/// Capture effects in groups, as (group, effects); a group of one is a
/// plain item.
const EFFECT_GROUPS: &[(&str, &[&str])] = &[
    ("Border", &["Border"]),
    (
        "Edges",
        &[
            "Torn edge",
            "Torn bottom",
            "Sawtooth edge",
            "Wave edge",
            "Fade edges",
        ],
    ),
    ("Shadow", &["Shadow"]),
    ("Perspective", &["Perspective", "Tilt"]),
    ("Page Curl", &["Page curl"]),
    ("Rounded Corners", &["Rounded corners"]),
    ("Reflection", &["Reflection"]),
    (
        "Filters",
        &[
            "Sharpen",
            "Blur image",
            "Monochrome",
            "Grayscale",
            "Sepia",
            "Invert",
            "Vignette",
        ],
    ),
    (
        "Color Adjustment",
        &[
            "Brighten",
            "Darken",
            "More contrast",
            "Less contrast",
            "Saturate",
            "Desaturate",
            "Hue shift",
            "Gamma up",
            "Gamma down",
        ],
    ),
    ("Color Replacement", &["Replace color"]),
    ("Scale Image", &["Scale to 1920"]),
];
const CORNER_NAMES: [&str; 4] = ["Top Left", "Top Right", "Bottom Left", "Bottom Right"];
const CORNERS: [&str; 4] = ["top-left", "top-right", "bottom-left", "bottom-right"];
const TIMINGS: [&str; 3] = ["delay", "interval", "schedule"];
pub(crate) const FPS: [u32; 4] = [15, 24, 30, 60];
/// The largest fixed recording side; MP4 post-production stops at 8192.
const VIDEO_MAX_SIDE: i64 = 8192;
/// The Video Region options' rows before the recording rows: Fixed region,
/// Width, Height and, where positions can be saved, Set position, X, Y.
const VIDEO_REGION_ROWS: usize = if cfg!(windows) { 6 } else { 3 };

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Selection,
    Effects,
    Share,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Switch {
    Preview,
    Clipboard,
    Cursor,
    Delay,
    Webcam,
    Microphone,
    SystemAudio,
    RecordCursor,
    ScreenDraw,
}

impl Field {
    fn id(self) -> &'static str {
        match self {
            Field::Selection => "selection",
            Field::Effects => "effects",
            Field::Share => "share",
        }
    }
}

impl Switch {
    const ALL: [Switch; 9] = [
        Switch::Preview,
        Switch::Clipboard,
        Switch::Cursor,
        Switch::Delay,
        Switch::Webcam,
        Switch::Microphone,
        Switch::SystemAudio,
        Switch::RecordCursor,
        Switch::ScreenDraw,
    ];

    fn id(self) -> &'static str {
        match self {
            Switch::Preview => "preview",
            Switch::Clipboard => "clipboard",
            Switch::Cursor => "cursor",
            Switch::Delay => "delay",
            Switch::Webcam => "webcam",
            Switch::Microphone => "microphone",
            Switch::SystemAudio => "system-audio",
            Switch::RecordCursor => "record-cursor",
            Switch::ScreenDraw => "draw",
        }
    }

    pub fn from_id(id: &str) -> Option<Switch> {
        Switch::ALL.into_iter().find(|s| s.id() == id)
    }
}

/// The visible field actions a tab shows. Choose asks what to capture after an
/// area is selected.
pub fn fields(tab: usize) -> &'static [Field] {
    match tab {
        0 => &[Field::Share],
        1 => &[Field::Selection, Field::Effects, Field::Share],
        _ => &[Field::Selection, Field::Share],
    }
}

pub fn switches(tab: usize) -> &'static [Switch] {
    match tab {
        0 | 1 => &[
            Switch::Preview,
            Switch::Clipboard,
            Switch::Cursor,
            Switch::Delay,
        ],
        _ => &[
            Switch::Webcam,
            Switch::Microphone,
            Switch::SystemAudio,
            Switch::RecordCursor,
            Switch::ScreenDraw,
            Switch::Preview,
        ],
    }
}

fn has_gear(tab: usize, field: Field) -> bool {
    matches!((tab, field), (1 | 2, Field::Selection))
}

/// The panel behind a switch's › button, if it has one.
fn field_label(tab: usize, field: Field) -> &'static str {
    match (tab, field) {
        (0, Field::Share) => "Share",
        (_, Field::Selection) => "Selection:",
        (_, Field::Effects) => "Effects:",
        (_, Field::Share) => "Share:",
    }
}

fn timing(s: &Settings) -> &str {
    s.capture_window.timing.as_str()
}

pub fn switch_label(s: &Settings, switch: Switch) -> String {
    match switch {
        Switch::Preview => "Preview in Editor".into(),
        Switch::Clipboard => "Copy to Clipboard".into(),
        Switch::Cursor | Switch::RecordCursor => "Capture Cursor".into(),
        Switch::Delay if !switch_on(s, switch) => "Time Delay".into(),
        Switch::Delay => match timing(s) {
            "interval" => format!("Interval ({} s)", s.interval_seconds.max(1)),
            "schedule" => format!(
                "Schedule ({})",
                s.schedule
                    .as_deref()
                    .or(s.schedule_default.as_deref())
                    .unwrap_or("09:00")
            ),
            _ => format!("Time Delay ({} s)", s.delay_seconds),
        },
        Switch::Webcam => "Webcam".into(),
        Switch::Microphone => "Microphone".into(),
        Switch::SystemAudio => "System Audio".into(),
        Switch::ScreenDraw => "Screen Draw".into(),
    }
}

fn label_of<'a>(list: &[(&'a str, &str)], value: &str) -> &'a str {
    list.iter()
        .find(|(_, v)| *v == value)
        .map_or(list[0].0, |(l, _)| l)
}

fn selection_label(canonical: &str) -> &'static str {
    match canonical {
        "Region" => jiffshot_i18n::t("capture.sel.region"),
        "Window" => jiffshot_i18n::t("capture.sel.window"),
        "Fullscreen" => jiffshot_i18n::t("capture.sel.fullscreen"),
        "Scrolling Window" => jiffshot_i18n::t("capture.sel.scrolling"),
        "Grab Text" => jiffshot_i18n::t("capture.sel.grab_text"),
        "Clipboard" => jiffshot_i18n::t("capture.sel.clipboard"),
        "File" => jiffshot_i18n::t("capture.sel.file"),
        "Menu" => jiffshot_i18n::t("capture.sel.menu"),
        "Freehand" => jiffshot_i18n::t("capture.sel.freehand"),
        "Multiple Area" => jiffshot_i18n::t("capture.sel.multi"),
        "Panoramic" => jiffshot_i18n::t("capture.sel.panoramic"),
        "Scrolling Horizontal" => jiffshot_i18n::t("capture.sel.horizontal"),
        "Scrolling Both Ways" => jiffshot_i18n::t("capture.sel.both"),
        _ => jiffshot_i18n::t("capture.sel.region"),
    }
}

/// What a dropdown shows.
pub fn field_text(s: &Settings, tab: usize, field: Field) -> String {
    let lang = jiffshot_i18n::language();
    match field {
        Field::Selection if tab == 2 && video_fixed(s) => {
            let (w, h) = (s.video_fixed_size.0.to_string(), s.video_fixed_size.1.to_string());
            jiffshot_i18n::tf_for(lang, "capture.sel.region_fixed", &[("w", &w), ("h", &h)])
        }
        Field::Selection if tab == 2 => {
            selection_label(label_of(VIDEO_SELECTIONS, &s.capture_window.video_selection)).into()
        }
        Field::Selection => {
            let all: Vec<(&str, &str)> = SELECTIONS.iter().chain(ADVANCED).copied().collect();
            let name = label_of(&all, &s.capture_window.selection);
            if name == "Region" && fixed(s) {
                let (w, h) = (s.fixed_size.0.to_string(), s.fixed_size.1.to_string());
                jiffshot_i18n::tf_for(lang, "capture.sel.region_fixed", &[("w", &w), ("h", &h)])
            } else {
                selection_label(name).into()
            }
        }
        Field::Effects if s.capture_effects.is_empty() => jiffshot_i18n::t_for(lang, "common.none").into(),
        Field::Effects => s
            .capture_effects
            .iter()
            .map(|name| jiffshot_i18n::effect_name(lang, name))
            .collect::<Vec<_>>()
            .join(", "),
        Field::Share if tab == 2 => jiffshot_i18n::share_name(lang, label_of(VIDEO_SHARES, &s.video_share)),
        Field::Share => jiffshot_i18n::share_name(lang, label_of(SHARES, &s.share)),
    }
}

/// A Region selection is a fixed size ("fixed" is the older setting).
pub fn fixed(s: &Settings) -> bool {
    match s.capture_window.selection.as_str() {
        "fixed" => true,
        "image" => s.capture_window.fixed,
        _ => false,
    }
}

/// A Video Region selection is a fixed size.
pub fn video_fixed(s: &Settings) -> bool {
    s.capture_window.video_selection == "region" && s.capture_window.video_fixed
}

fn video_side(pixels: i32) -> i32 {
    pixels.clamp(16, VIDEO_MAX_SIDE as i32)
}

/// The Video Region size, within what a recording can be.
pub fn video_fixed_size(s: &Settings) -> (i32, i32) {
    (video_side(s.video_fixed_size.0), video_side(s.video_fixed_size.1))
}

/// Makes `rect` the Image (or, with `video`, the Video) Region's fixed
/// region (Select region on screen…): its size, and its position when the
/// region has one.
pub fn set_fixed_region(s: &mut Settings, video: bool, rect: Rect) {
    if video {
        s.capture_window.video_selection = "region".into();
        s.capture_window.video_fixed = true;
        s.video_fixed_size = (video_side(rect.width), video_side(rect.height));
        if s.capture_window.video_fixed_at.is_some() {
            s.capture_window.video_fixed_at = Some((rect.x, rect.y));
        }
    } else {
        s.capture_window.selection = "image".into();
        s.capture_window.fixed = true;
        s.fixed_size = (rect.width.clamp(16, 16384), rect.height.clamp(16, 16384));
        if s.capture_window.fixed_at.is_some() {
            s.capture_window.fixed_at = Some((rect.x, rect.y));
        }
    }
}

/// The Video tab's frame rate and countdown rows.
fn recording_rows(s: &Settings) -> [Row; 2] {
    let fps = FPS.iter().position(|&f| f == s.record_fps).unwrap_or(2);
    [
        choice("Frames a second", &["15", "24", "30", "60"], fps),
        number("Countdown (seconds)", s.countdown as i64, 0, 10),
    ]
}

fn audio(s: &Settings) -> (bool, bool) {
    (
        matches!(s.record_audio.as_str(), "system" | "both"),
        matches!(s.record_audio.as_str(), "microphone" | "both"),
    )
}

fn set_audio(s: &mut Settings, system: bool, mic: bool) {
    s.record_audio = match (system, mic) {
        (true, true) => "both",
        (true, false) => "system",
        (false, true) => "microphone",
        (false, false) => "none",
    }
    .to_owned();
}

pub fn switch_on(s: &Settings, switch: Switch) -> bool {
    match switch {
        Switch::Preview => s.open_in_editor,
        Switch::Clipboard => s.copy_to_clipboard,
        Switch::Cursor => s.include_cursor,
        Switch::Delay if timing(s) == "delay" => s.delay_seconds > 0,
        Switch::Delay => s.capture_window.timer,
        Switch::Webcam => s.webcam.is_some(),
        Switch::SystemAudio => audio(s).0,
        Switch::Microphone => audio(s).1,
        Switch::RecordCursor => s.record_cursor,
        Switch::ScreenDraw => s.screen_draw,
    }
}

pub fn flip(s: &mut Settings, switch: Switch) {
    match switch {
        Switch::Preview => s.open_in_editor ^= true,
        Switch::Clipboard => s.copy_to_clipboard ^= true,
        Switch::Cursor => s.include_cursor ^= true,
        Switch::Delay if timing(s) != "delay" => s.capture_window.timer ^= true,
        Switch::Delay if s.delay_seconds > 0 => {
            s.capture_window.delay = s.delay_seconds;
            s.delay_seconds = 0;
        }
        Switch::Delay => s.delay_seconds = s.capture_window.delay.clamp(1, 600),
        Switch::Webcam => {
            s.webcam = match s.webcam.take() {
                Some(corner) => {
                    s.capture_window.webcam_corner = corner;
                    None
                }
                None => Some(s.capture_window.webcam_corner.clone()),
            }
        }
        Switch::RecordCursor => s.record_cursor ^= true,
        Switch::ScreenDraw => s.screen_draw ^= true,
        Switch::SystemAudio => {
            let (system, mic) = audio(s);
            set_audio(s, !system, mic);
        }
        Switch::Microphone => {
            let (system, mic) = audio(s);
            set_audio(s, system, !mic);
        }
    }
}

/// Puts the tab's options back to their defaults.
pub fn reset(s: &mut Settings, tab: usize) {
    let d = Settings::default();
    s.open_in_editor = d.open_in_editor;
    if tab == 2 {
        s.record_audio = d.record_audio;
        s.record_fps = d.record_fps;
        s.noise_gate = d.noise_gate;
        s.countdown = d.countdown;
        s.cursor_highlight = d.cursor_highlight;
        s.click_rings = d.click_rings;
        s.webcam = d.webcam;
        s.webcam_shape = d.webcam_shape;
        s.webcam_size = d.webcam_size;
        s.record_cursor = d.record_cursor;
        s.screen_draw = d.screen_draw;
        s.draw_fade_seconds = d.draw_fade_seconds;
        s.video_share = d.video_share;
        s.capture_window.video_selection = d.capture_window.video_selection;
        s.video_fixed_size = d.video_fixed_size;
        s.capture_window.video_fixed = false;
        s.capture_window.video_fixed_at = None;
    } else {
        s.copy_to_clipboard = d.copy_to_clipboard;
        s.include_cursor = d.include_cursor;
        s.delay_seconds = 0;
        s.cursor_as_object = d.cursor_as_object;
        s.capture_effects = d.capture_effects;
        s.fixed_size = d.fixed_size;
        s.share = d.share;
        s.capture_window.selection = d.capture_window.selection;
        s.capture_window.fixed = false;
        s.capture_window.fixed_at = None;
        s.capture_window.timer = false;
        s.capture_window.timing = d.capture_window.timing;
    }
}

/// The preset mode name a capture from `tab` starts.
pub fn mode_of(s: &Settings, tab: usize) -> String {
    match tab {
        0 => "all".into(),
        1 if fixed(s) => "fixed".into(),
        1 => s.capture_window.selection.clone(),
        _ if s.capture_window.video_selection == "fullscreen" => "video-fullscreen".into(),
        _ if video_fixed(s) => "video-fixed".into(),
        _ => "video".into(),
    }
}

/// "PrtScn" as it reads under the Capture button.
pub(crate) fn key_name(key: &str) -> String {
    crate::keys::display(key)
}

/// The primary button: its verb, what it will do, and the shortcut that
/// does the same.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Action {
    pub verb: &'static str,
    pub detail: String,
    pub hint: String,
}

fn action(verb: &'static str, detail: String, hint: String) -> Action {
    Action { verb, detail, hint }
}

/// The active timing workflow, including whether selection is bypassed.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureTiming {
    #[default]
    Manual,
    Interval,
    Schedule,
}

/// The timing workflow shown for a Capture window tab.
pub fn capture_timing(s: &Settings, tab: usize) -> CaptureTiming {
    if tab == 2 || !s.capture_window.timer {
        return CaptureTiming::Manual;
    }
    match timing(s) {
        "interval" => CaptureTiming::Interval,
        "schedule" => CaptureTiming::Schedule,
        _ => CaptureTiming::Manual,
    }
}

/// What the Capture button says for the current tab and timer.
pub fn capture_button(s: &Settings, tab: usize, _capture_key: &str, timelapse_running: bool) -> Action {
    let lang = jiffshot_i18n::language();
    if tab == 2 {
        let stops = crate::recorder::key_names().1.map_or_else(
            || jiffshot_i18n::t_for(lang, "capture.hint.stop_toolbar").to_owned(),
            |k| {
                let localized = jiffshot_i18n::localize_shortcut(lang, &k);
                jiffshot_i18n::tf_for(lang, "capture.hint.key_stops", &[("key", &localized)])
            },
        );
        return action(jiffshot_i18n::t_for(lang, "capture.verb.record"), field_text(s, 2, Field::Selection), stops);
    }
    let what = if tab == 0 {
        jiffshot_i18n::t_for(lang, "capture.detail.select_area").to_owned()
    } else {
        field_text(s, 1, Field::Selection)
    };
    let press = || jiffshot_i18n::t_for(lang, "capture.hint.or_enter").to_owned();
    match capture_timing(s, tab) {
        CaptureTiming::Interval if timelapse_running => action(
            jiffshot_i18n::t_for(lang, "capture.verb.stop"),
            jiffshot_i18n::t_for(lang, "capture.detail.interval_running").to_owned(),
            press(),
        ),
        CaptureTiming::Interval => {
            let secs = s.interval_seconds.max(1).to_string();
            let every = jiffshot_i18n::tf_for(lang, "capture.detail.interval_every", &[("seconds", &secs)]);
            action(jiffshot_i18n::t_for(lang, "capture.verb.start"), every, press())
        }
        CaptureTiming::Schedule => {
            let at = s.schedule_default.clone().unwrap_or_else(|| "09:00".into());
            match &s.schedule {
                Some(on) => action(
                    jiffshot_i18n::t_for(lang, "capture.verb.cancel"),
                    jiffshot_i18n::tf_for(lang, "capture.detail.daily_at", &[("time", on)]),
                    press(),
                ),
                None => {
                    let area = if s.schedule_area.is_some() {
                        jiffshot_i18n::t_for(lang, "capture.detail.saved_area")
                    } else {
                        jiffshot_i18n::t_for(lang, "capture.detail.screen_under_pointer")
                    };
                    action(
                        jiffshot_i18n::t_for(lang, "capture.verb.schedule"),
                        jiffshot_i18n::tf_for(lang, "capture.detail.schedule_summary", &[("area", area), ("time", &at)]),
                        press(),
                    )
                }
            }
        }
        _ if s.delay_seconds > 0 => {
            let secs = s.delay_seconds.to_string();
            action(
                jiffshot_i18n::t_for(lang, "capture.verb.capture"),
                jiffshot_i18n::tf_for(lang, "capture.detail.capture_in", &[("what", &what), ("seconds", &secs)]),
                press(),
            )
        }
        _ => action(jiffshot_i18n::t_for(lang, "capture.verb.capture"), what, press()),
    }
}

// ---- the view -------------------------------------------------------------

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct FieldRow {
    pub id: &'static str,
    pub label: &'static str,
    pub text: String,
    /// The gear button's panel, if there is one.
    pub gear: Option<&'static str>,
    pub has_more: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<MenuItem>,
}

/// What the window shows for the current tab.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct View {
    pub open_in_editor: bool,
    pub tab: usize,
    pub recording: bool,
    pub timing: CaptureTiming,
    pub interval_running: bool,
    pub active_schedule: Option<String>,
    pub fields: Vec<FieldRow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<MenuItem>,
    pub capture: Action,
    pub widget: bool,
    /// Quick on/off switches shown as one row (the merged window only).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub toggles: Vec<Toggle>,
}

/// An icon toggle: the id it picks, its accessible label, and its state.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Toggle {
    pub id: &'static str,
    pub label: &'static str,
    pub on: bool,
    pub enabled: bool,
}

/// The video area matching the image area, if it can be recorded.
fn video_area_for_image(s: &Settings) -> Option<&'static str> {
    match s.capture_window.selection.as_str() {
        "image" | "fixed" => Some("region"),
        "window" => Some("window"),
        "fullscreen" => Some("fullscreen"),
        _ => None,
    }
}

pub fn view(s: &Settings, capture_key: &str, timelapse_running: bool) -> View {
    let tab = s.capture_window.tab.min(2);
    let timing = capture_timing(s, tab);
    View {
        open_in_editor: s.open_in_editor,
        tab,
        recording: false,
        timing,
        interval_running: timelapse_running,
        active_schedule: s.schedule.clone(),
        fields: fields(tab)
            .iter()
            .map(|&f| FieldRow { id: f.id(), label: field_label(tab, f), text: field_text(s, tab, f), gear: has_gear(tab, f).then_some("selection"), has_more: false, choices: Vec::new() })
            .collect(),
        targets: Vec::new(),
        capture: capture_button(s, tab, capture_key, timelapse_running),
        widget: s.show_widget,
        toggles: Vec::new(),
    }
}

/// One set of controls whose saved mode decides what the main button does:
/// select then choose (0), capture an image (1), or record video (2). Ids are
/// scoped "image:" or "video:" when they only affect one target.
pub fn unified_view(
    s: &Settings,
    capture_key: &str,
    timelapse_running: bool,
    recording: bool,
) -> View {
    let lang = jiffshot_i18n::language();
    let mode = s.capture_window.tab.min(2);
    let mut view = view(s, capture_key, timelapse_running);
    view.recording = recording;
    view.capture = if recording {
        action(
            jiffshot_i18n::t_for(lang, "capture.verb.stop"),
            jiffshot_i18n::t_for(lang, "capture.detail.finish_video").to_owned(),
            jiffshot_i18n::t_for(lang, "capture.hint.or_enter").to_owned(),
        )
    } else {
        capture_button(s, mode, capture_key, timelapse_running)
    };
    let video_area = field_text(s, 2, Field::Selection);
    if !recording && view.timing == CaptureTiming::Manual {
        let mut notes = Vec::new();
        if mode == 0 {
            view.capture.verb = jiffshot_i18n::t_for(lang, "capture.verb.select");
            notes.push(jiffshot_i18n::t_for(lang, "capture.detail.then_choose").to_owned());
        }
        if mode != 2 && s.delay_seconds > 0 {
            let secs = s.delay_seconds.to_string();
            notes.push(jiffshot_i18n::tf_for(lang, "capture.detail.in_seconds", &[("seconds", &secs)]));
        }
        if mode == 2 && video_area_for_image(s) != Some(s.capture_window.video_selection.as_str()) {
            notes.push(jiffshot_i18n::tf_for(lang, "capture.detail.records_area", &[("area", &video_area)]));
        }
        view.capture.detail = notes.join("\n");
    }
    let (image_share, video_share) = (field_text(s, 1, Field::Share), field_text(s, 2, Field::Share));
    let share = match mode {
        1 => image_share,
        2 => video_share,
        _ if image_share == video_share => image_share,
        _ => jiffshot_i18n::tf_for(lang, "capture.share_both", &[("image", &image_share), ("video", &video_share)]),
    };
    view.targets = if mode == 2 {
        scoped_items("video", menu(s, "selection"))
    } else {
        area_buttons(s)
    };
    let area = if mode == 2 { video_area } else { field_text(s, 1, Field::Selection) };
    view.fields = vec![
        FieldRow {
            id: if mode == 2 { "video:selection" } else { "area" },
            label: jiffshot_i18n::t_for(lang, "capture.field.area"),
            text: area,
            gear: Some(if mode == 2 { "video:selection" } else { "image:selection" }),
            has_more: mode != 2,
            choices: if mode == 2 {
                Vec::new()
            } else {
                vec![check("image:sel:text", selection_label("Grab Text"), s.capture_window.selection == "text")]
            },
        },
        FieldRow {
            id: "send",
            label: jiffshot_i18n::t_for(lang, "capture.field.send_to"),
            text: share,
            gear: None,
            has_more: true,
            choices: match mode {
                1 => scoped_items("image", share_items(s, 1, true)),
                2 => scoped_items("video", share_items(s, 2, true)),
                _ => vec![check(
                    "send:none",
                    jiffshot_i18n::t_for(lang, "common.none"),
                    s.share == "none" && s.video_share == "none",
                )],
            },
        },
    ];
    if mode != 2 {
        view.fields.push(FieldRow {
            id: "image:effects",
            label: jiffshot_i18n::t_for(lang, "capture.field.effects"),
            text: field_text(s, 1, Field::Effects),
            gear: None,
            has_more: true,
            choices: effect_shortcuts(s),
        });
    }
    let manual = view.timing == CaptureTiming::Manual;
    let (system, mic) = audio(s);
    let cursor = match mode {
        1 => Toggle { id: "image:switch:cursor", label: jiffshot_i18n::t_for(lang, "capture.toggle.cursor"), on: s.include_cursor, enabled: true },
        2 => Toggle { id: "video:switch:record-cursor", label: jiffshot_i18n::t_for(lang, "capture.toggle.record_cursor"), on: s.record_cursor, enabled: true },
        _ => Toggle { id: "cursor-both", label: jiffshot_i18n::t_for(lang, "capture.toggle.cursor"), on: s.include_cursor && s.record_cursor, enabled: true },
    };
    view.toggles = vec![cursor];
    if mode != 2 {
        view.toggles.push(Toggle { id: "image:switch:clipboard", label: jiffshot_i18n::t_for(lang, "capture.toggle.clipboard"), on: s.copy_to_clipboard, enabled: manual });
    }
    if mode != 1 {
        view.toggles.push(Toggle {
            id: "video:switch:microphone", label: jiffshot_i18n::t_for(lang, "capture.toggle.microphone"), on: mic, enabled: true,
        });
    }
    if mode == 2 {
        view.toggles.extend([
            Toggle { id: "video:switch:system-audio", label: jiffshot_i18n::t_for(lang, "capture.toggle.system_audio"), on: system, enabled: true },
            Toggle { id: "video:switch:webcam", label: jiffshot_i18n::t_for(lang, "capture.toggle.webcam"), on: s.webcam.is_some(), enabled: true },
        ]);
    }
    view.toggles.push(Toggle {
        id: "switch:preview",
        label: if mode == 2 { jiffshot_i18n::t_for(lang, "capture.toggle.open_editor_video") } else { jiffshot_i18n::t_for(lang, "capture.toggle.open_editor_image") },
        on: s.open_in_editor,
        enabled: manual,
    });
    view
}

// ---- menus ----------------------------------------------------------------

/// One menu entry: an id the window sends back when it is picked, or a
/// separator, or a submenu.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct MenuItem {
    pub id: String,
    pub label: String,
    pub checked: bool,
    pub enabled: bool,
    /// The menu stays open after a pick (effects, which combine).
    pub keep_open: bool,
    pub separator: bool,
    pub items: Vec<MenuItem>,
}

fn item(id: impl Into<String>, label: impl Into<String>) -> MenuItem {
    MenuItem {
        id: id.into(),
        label: label.into(),
        enabled: true,
        ..MenuItem::default()
    }
}

fn check(id: impl Into<String>, label: impl Into<String>, checked: bool) -> MenuItem {
    MenuItem {
        checked,
        ..item(id, label)
    }
}

fn separator() -> MenuItem {
    MenuItem {
        separator: true,
        ..MenuItem::default()
    }
}

fn submenu(label: impl Into<String>, items: Vec<MenuItem>) -> MenuItem {
    MenuItem {
        items,
        ..item("", label)
    }
}

fn options_menu(s: &Settings) -> Vec<MenuItem> {
    let tab = s.capture_window.tab.min(2);
    let timing = capture_timing(s, tab);
    let mut items: Vec<MenuItem> = switches(tab)
        .iter()
        .map(|&switch| {
            let label = match (tab, switch) {
                (0, Switch::Clipboard) => jiffshot_i18n::t("capture.menu.copy_images").to_owned(),
                (0, Switch::Cursor) => jiffshot_i18n::t("capture.menu.cursor_image_only").to_owned(),
                _ => switch_label(s, switch),
            };
            MenuItem {
                enabled: timing == CaptureTiming::Manual || switch == Switch::Delay,
                ..check(format!("switch:{}", switch.id()), label, switch_on(s, switch))
            }
        })
        .collect();
    if tab != 2 {
        items.push(separator());
        items.push(item("panel:delay", jiffshot_i18n::t("capture.menu.configure_timing")));
    }
    items
}

/// A menu by name: a dropdown ("selection", "effects", "share"), the bottom
/// bar ("presets", "new-preset") or a title menu ("file", "edit", "view",
/// "help").
pub fn menu(s: &Settings, which: &str) -> Vec<MenuItem> {
    let lang = jiffshot_i18n::language();
    let tab = s.capture_window.tab.min(2);
    match which {
        "options" => options_menu(s),
        "selection" if tab == 2 => VIDEO_SELECTIONS
            .iter()
            .map(|(l, v)| {
                check(
                    format!("vsel:{v}"),
                    selection_label(l),
                    s.capture_window.video_selection == *v,
                )
            })
            .collect(),
        "selection" => image_selection_items(s),
        "share" => share_items(s, tab, false),
        "effects" => {
            let names: Vec<&str> = jiffshot_doc::effects::catalog(jiffshot_doc::Rgba::BLACK)
                .into_iter()
                .map(|(n, _)| n)
                .collect();
            let on = |name: &str| s.capture_effects.iter().any(|c| c == name);
            let effect = |name: &str| MenuItem {
                keep_open: true,
                ..check(format!("fx:{name}"), jiffshot_i18n::effect_name(lang, name), on(name))
            };
            let mut items = Vec::new();
            for (group, effects) in EFFECT_GROUPS {
                let effects: Vec<&str> = effects
                    .iter()
                    .copied()
                    .filter(|e| names.contains(e))
                    .collect();
                match effects.as_slice() {
                    [] => {}
                    [one] => items.push(MenuItem {
                        label: jiffshot_i18n::effect_group_name(lang, group),
                        ..effect(one)
                    }),
                    many => items.push(MenuItem {
                        checked: many.iter().any(|e| on(e)),
                        ..submenu(jiffshot_i18n::effect_group_name(lang, group), many.iter().map(|e| effect(e)).collect())
                    }),
                }
            }
            let grouped: Vec<&str> = EFFECT_GROUPS
                .iter()
                .flat_map(|(_, e)| e.iter().copied())
                .collect();
            items.extend(
                names
                    .iter()
                    .filter(|n| !grouped.contains(n))
                    .map(|n| effect(n)),
            );
            items.push(separator());
            items.push(MenuItem {
                enabled: !s.capture_effects.is_empty(),
                ..item("fx-last", jiffshot_i18n::t_for(lang, "capture.menu.remove_last_effect"))
            });
            items.push(check("fx-none", jiffshot_i18n::t_for(lang, "common.none"), s.capture_effects.is_empty()));
            items
        }
        "presets" => {
            let mut items = Vec::new();
            if s.presets.is_empty() {
                items.push(MenuItem {
                    enabled: false,
                    ..item("", jiffshot_i18n::t_for(lang, "capture.menu.no_presets"))
                });
            }
            for (i, p) in s.presets.iter().enumerate() {
                let label = match &p.hotkey {
                    Some(k) => format!("{}\t{}", p.name, jiffshot_i18n::localize_shortcut(lang, k)),
                    None => p.name.clone(),
                };
                items.push(item(format!("preset:{i}"), label));
            }
            items.push(separator());
            items.push(item("step", jiffshot_i18n::t_for(lang, "capture.menu.step_capture")));
            items.push(separator());
            items.push(item("panel:new-preset", jiffshot_i18n::t_for(lang, "capture.menu.new_preset")));
            if !s.presets.is_empty() {
                items.push(submenu(
                    jiffshot_i18n::t_for(lang, "capture.menu.edit"),
                    s.presets
                        .iter()
                        .enumerate()
                        .map(|(i, p)| item(format!("panel:edit-preset:{i}"), p.name.clone()))
                        .collect(),
                ));
                items.push(submenu(
                    jiffshot_i18n::t_for(lang, "common.delete"),
                    s.presets
                        .iter()
                        .enumerate()
                        .map(|(i, p)| item(format!("preset-delete:{i}"), p.name.clone()))
                        .collect(),
                ));
            }
            items.push(item("presets-import", jiffshot_i18n::t_for(lang, "capture.menu.import_presets")));
            items.push(MenuItem {
                enabled: !s.presets.is_empty(),
                ..item("presets-export", jiffshot_i18n::t_for(lang, "capture.menu.export_presets"))
            });
            items
        }
        "new-preset" => vec![
            item("panel:new-preset", jiffshot_i18n::t_for(lang, "capture.menu.new_preset")),
            item("presets-import", jiffshot_i18n::t_for(lang, "capture.menu.import_presets")),
        ],
        "file" => vec![
            item("panel:prefs", jiffshot_i18n::t_for(lang, "capture.menu.preferences")),
            separator(),
            item("panel:new-preset", jiffshot_i18n::t_for(lang, "capture.menu.new_preset")),
            item("presets-import", jiffshot_i18n::t_for(lang, "capture.menu.import_presets")),
            item("presets-export", jiffshot_i18n::t_for(lang, "capture.menu.export_presets")),
            separator(),
            item("open-editor", jiffshot_i18n::t_for(lang, "capture.menu.open_editor")),
            item("open-library", jiffshot_i18n::t_for(lang, "capture.menu.open_library")),
            separator(),
            item(
                "close",
                format!(
                    "{}\t{}",
                    jiffshot_i18n::t_for(lang, "capture.menu.close_window"),
                    jiffshot_i18n::localize_shortcut(lang, "Esc")
                ),
            ),
            item("exit", jiffshot_i18n::t_for(lang, "capture.menu.exit")),
        ],
        "edit" => vec![
            item("reset", jiffshot_i18n::t_for(lang, "capture.menu.reset_tab")),
            separator(),
            item("panel:prefs", jiffshot_i18n::t_for(lang, "capture.menu.preferences")),
        ],
        "view" => {
            let tab_keys = ["capture.mode.select", "capture.mode.image", "capture.mode.video"];
            let mut items: Vec<MenuItem> = tab_keys
                .iter()
                .enumerate()
                .map(|(t, key)| {
                    check(
                        format!("tab:{t}"),
                        format!(
                            "{}\t{}",
                            jiffshot_i18n::t_for(lang, key),
                            jiffshot_i18n::localize_shortcut(
                                lang,
                                &crate::keys::display(&format!("{}+{}", crate::keys::COMMAND, t + 1))
                            )
                        ),
                        t == tab,
                    )
                })
                .collect();
            items.push(separator());
            items.push(check("widget", jiffshot_i18n::t_for(lang, "capture.menu.show_widget"), s.show_widget));
            items.push(item("window:topmost", jiffshot_i18n::t_for(lang, "capture.menu.keep_on_top")));
            items
        }
        "help" => vec![
            item("panel:shortcuts", jiffshot_i18n::t_for(lang, "app.shortcuts_title")),
            separator(),
            item("window:about", jiffshot_i18n::t_for(lang, "app.about_title")),
        ],
        _ => Vec::new(),
    }
}

/// Prefixes every id in `items` (and their submenus) with `scope:`.
pub fn scoped_items(scope: &str, items: Vec<MenuItem>) -> Vec<MenuItem> {
    items
        .into_iter()
        .map(|mut item| {
            if !item.id.is_empty() {
                item.id = format!("{scope}:{}", item.id);
            }
            item.items = scoped_items(scope, std::mem::take(&mut item.items));
            item
        })
        .collect()
}

fn area_buttons(s: &Settings) -> Vec<MenuItem> {
    let current = video_area_for_image(s);
    VIDEO_SELECTIONS
        .iter()
        .map(|(label, value)| check(format!("area:{value}"), selection_label(label), current == Some(*value)))
        .collect()
}

fn effect_shortcuts(s: &Settings) -> Vec<MenuItem> {
    let lang = jiffshot_i18n::language();
    let mut choices = vec![check("image:fx-none", jiffshot_i18n::t_for(lang, "common.none"), s.capture_effects.is_empty())];
    choices.extend(["Border", "Shadow"].map(|name| {
        check(format!("image:fx:{name}"), jiffshot_i18n::effect_group_name(lang, name),
            s.capture_effects.iter().any(|effect| effect == name))
    }));
    choices
}

fn image_selection_items(s: &Settings) -> Vec<MenuItem> {
    let lang = jiffshot_i18n::language();
    let current = if s.capture_window.selection == "fixed" {
        "image"
    } else {
        s.capture_window.selection.as_str()
    };
    let mut items: Vec<MenuItem> = SELECTIONS
        .iter()
        .map(|(l, v)| check(format!("sel:{v}"), selection_label(l), *v == current))
        .collect();
    items.push(separator());
    let advanced: Vec<MenuItem> = ADVANCED
        .iter()
        .map(|(l, v)| check(format!("sel:{v}"), selection_label(l), *v == current))
        .collect();
    let in_advanced = ADVANCED.iter().any(|(_, v)| *v == current);
    items.push(MenuItem {
        checked: in_advanced,
        ..submenu(jiffshot_i18n::t_for(lang, "capture.sel.advanced"), advanced)
    });
    items
}

fn share_items(s: &Settings, tab: usize, shortcuts_only: bool) -> Vec<MenuItem> {
    let lang = jiffshot_i18n::language();
    let (list, current, prefix) = if tab == 2 {
        (VIDEO_SHARES, &s.video_share, "vshare")
    } else {
        (SHARES, &s.share, "share")
    };
    list.iter()
        .filter(|(_, id)| !shortcuts_only || matches!(*id, "none" | "clipboard"))
        .map(|(label, id)| check(format!("{prefix}:{id}"), jiffshot_i18n::share_name(lang, label), current == id))
        .collect()
}

fn additional_area_buttons(s: &Settings) -> Vec<MenuItem> {
    let entries = image_selection_items(s)
        .into_iter()
        .filter(|item| !item.separator && !matches!(item.id.as_str(), "sel:image" | "sel:window" | "sel:fullscreen"))
        .collect();
    scoped_items("image", entries)
}

/// The merged Capture window's own menus ("area", "send", "more"), scoped
/// like `unified_view`'s ids.
pub fn unified_menu(s: &Settings, which: &str) -> Option<Vec<MenuItem>> {
    let header = |label: &str| MenuItem { enabled: false, ..item("", label) };
    let items = match which {
        "area" => {
            let mut items = area_buttons(s);
            items.push(separator());
            items.push(header("Images only"));
            items.extend(additional_area_buttons(s));
            items
        }
        "send" if s.capture_window.tab == 1 => scoped_items("image", share_items(s, 1, false)),
        "send" if s.capture_window.tab == 2 => scoped_items("video", share_items(s, 2, false)),
        "send" => {
            let mut items = vec![header("Images")];
            items.extend(scoped_items("image", share_items(s, 1, false)));
            items.push(separator());
            items.push(header("Videos"));
            items.extend(scoped_items("video", share_items(s, 2, false)));
            items
        }
        "more" => {
            let mut items = vec![
                check("switch:preview", "Preview in Editor", s.open_in_editor),
                check("image:switch:delay", switch_label(s, Switch::Delay), switch_on(s, Switch::Delay)),
                item("image:panel:delay", "Image timing…"),
                separator(),
            ];
            if s.capture_window.tab == 0 {
                let (system, _) = audio(s);
                let lang = jiffshot_i18n::language();
                items.extend([
                    MenuItem {
                        keep_open: true,
                        ..check("video:switch:system-audio", jiffshot_i18n::t_for(lang, "capture.quick.system_audio"), system)
                    },
                    MenuItem {
                        keep_open: true,
                        ..check("video:switch:webcam", jiffshot_i18n::t_for(lang, "capture.quick.webcam"), s.webcam.is_some())
                    },
                ]);
            }
            items.extend([
                check("video:switch:draw", "Screen Draw while recording", s.screen_draw),
                separator(),
                item("video:panel:selection", "Recording settings…"),
                item("video:panel:microphone", "Microphone settings…"),
                item("video:panel:webcam", "Webcam settings…"),
                item("video:panel:cursor", "Cursor settings…"),
                item("video:panel:draw", "Screen Draw settings…"),
            ]);
            items
        }
        _ => return None,
    };
    Some(items)
}

/// What a pick asks for beyond changing the settings.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    /// Nothing was picked (an unknown id).
    Nothing,
    /// The settings changed; save them.
    Changed,
    /// Show this panel.
    Panel(String),
    RunPreset(usize),
    StepCapture,
    /// Replace the presets (one was deleted).
    Presets(Vec<Preset>),
    ImportPresets,
    ExportPresets,
    OpenEditor,
    OpenLibrary,
    Close,
    Exit,
}

/// Splits a Capture-window action into its optional image or video scope.
pub fn capture_context(id: &str) -> (Option<usize>, &str) {
    match id.split_once(':') {
        Some(("image", name)) => (Some(1), name),
        Some(("video", name)) => (Some(2), name),
        _ => (None, id),
    }
}

/// Retains the target scope when a pick opens another panel.
pub fn scope_capture_id(tab: Option<usize>, id: &str) -> String {
    match tab {
        Some(1) => format!("image:{id}"),
        Some(2) => format!("video:{id}"),
        _ => id.to_owned(),
    }
}

/// Applies a unified Capture-window pick while preserving its target context.
pub fn pick_unified(s: &mut Settings, id: &str) -> Pick {
    let (tab, name) = capture_context(id);
    let previous = s.capture_window.tab;
    if tab.is_none() && name == "reset" {
        reset(s, 1);
        reset(s, 2);
        return Pick::Changed;
    }
    if let Some(tab) = tab {
        s.capture_window.tab = tab;
    }
    let result = pick(s, name);
    if tab.is_some() {
        s.capture_window.tab = previous;
    }
    match result {
        Pick::Panel(id) => Pick::Panel(scope_capture_id(tab, &id)),
        result => result,
    }
}

/// Applies a picked menu id to `s`.
pub fn pick(s: &mut Settings, id: &str) -> Pick {
    let (verb, arg) = id.split_once(':').unwrap_or((id, ""));
    match verb {
        "sel" => {
            if s.capture_window.selection == "fixed" {
                s.capture_window.fixed = true;
            }
            s.capture_window.selection = arg.into();
            Pick::Changed
        }
        "vsel" => {
            s.capture_window.video_selection = arg.into();
            Pick::Changed
        }
        // An area both images and video can use; independent of the saved tab.
        "area" if VIDEO_SELECTIONS.iter().any(|(_, v)| *v == arg) => {
            s.capture_window.video_selection = arg.into();
            if s.capture_window.selection == "fixed" {
                s.capture_window.fixed = true;
            }
            s.capture_window.selection = if arg == "region" { "image" } else { arg }.into();
            Pick::Changed
        }
        "cursor-both" => {
            let on = !(s.include_cursor && s.record_cursor);
            s.include_cursor = on;
            s.record_cursor = on;
            Pick::Changed
        }
        "send" if arg == "none" => {
            s.share = arg.into();
            s.video_share = arg.into();
            Pick::Changed
        }
        "share" => {
            s.share = arg.into();
            Pick::Changed
        }
        "vshare" => {
            s.video_share = arg.into();
            Pick::Changed
        }
        "fx" => {
            match s.capture_effects.iter().position(|c| c == arg) {
                Some(i) => {
                    s.capture_effects.remove(i);
                }
                None => s.capture_effects.push(arg.into()),
            }
            Pick::Changed
        }
        "fx-last" => {
            s.capture_effects.pop();
            Pick::Changed
        }
        "fx-none" => {
            s.capture_effects.clear();
            Pick::Changed
        }
        "tab" => {
            s.capture_window.tab = arg.parse::<usize>().unwrap_or(1).min(2);
            Pick::Changed
        }
        "reset" => {
            reset(s, s.capture_window.tab);
            Pick::Changed
        }
        "widget" => {
            s.show_widget ^= true;
            Pick::Changed
        }
        "switch" => match Switch::from_id(arg) {
            Some(switch) => {
                flip(s, switch);
                Pick::Changed
            }
            None => Pick::Nothing,
        },
        "panel" => Pick::Panel(arg.into()),
        "preset" => arg.parse().map_or(Pick::Nothing, Pick::RunPreset),
        "preset-delete" => match arg.parse::<usize>() {
            Ok(i) if i < s.presets.len() => {
                let mut presets = s.presets.clone();
                presets.remove(i);
                Pick::Presets(presets)
            }
            _ => Pick::Nothing,
        },
        "step" => Pick::StepCapture,
        "presets-import" => Pick::ImportPresets,
        "presets-export" => Pick::ExportPresets,
        "open-editor" => Pick::OpenEditor,
        "open-library" => Pick::OpenLibrary,
        "close" => Pick::Close,
        "exit" => Pick::Exit,
        _ => Pick::Nothing,
    }
}

// ---- option panels --------------------------------------------------------

/// One row of an option panel.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Row {
    Number {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        label: String,
        value: i64,
        min: i64,
        max: i64,
    },
    Check {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        label: String,
        value: bool,
    },
    Choice {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        label: String,
        choices: Vec<String>,
        value: usize,
    },
    Text {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        label: String,
        value: String,
    },
    /// Read-only text.
    Note {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        text: String,
    },
    /// A folder path, with a button to choose one.
    Folder {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        label: String,
        value: String,
    },
    /// A hotkey ("Ctrl+Shift+1"), recorded by pressing it; empty for none.
    Hotkey {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        label: String,
        value: String,
        /// Shown while it is empty: what the empty value does.
        placeholder: String,
    },
}

impl Row {
    /// Attaches a stable language-independent identifier to this row.
    #[must_use]
    pub fn with_id(mut self, row_id: impl Into<String>) -> Self {
        let value = Some(row_id.into());
        match &mut self {
            Row::Number { id, .. }
            | Row::Check { id, .. }
            | Row::Choice { id, .. }
            | Row::Text { id, .. }
            | Row::Note { id, .. }
            | Row::Folder { id, .. }
            | Row::Hotkey { id, .. } => *id = value,
        }
        self
    }
}

pub fn number(label: &str, value: i64, min: i64, max: i64) -> Row {
    Row::Number {
        id: None,
        label: label.into(),
        value,
        min,
        max,
    }
}

fn saved_number(label: &str, value: i64, min: i64, max: i64) -> Row {
    #[cfg(target_os = "macos")]
    let (min, max) = (min.min(value), max.max(value));
    number(label, value, min, max)
}

fn coordinate_number(label: &str, value: i64) -> Row {
    if cfg!(target_os = "macos") {
        number(label, value, i32::MIN as i64, i32::MAX as i64)
    } else {
        number(label, value, -32768, 32767)
    }
}

pub fn check_row(label: &str, value: bool) -> Row {
    Row::Check {
        id: None,
        label: label.into(),
        value,
    }
}

pub fn choice(label: &str, choices: &[&str], value: usize) -> Row {
    Row::Choice {
        id: None,
        label: label.into(),
        choices: choices.iter().map(|c| c.to_string()).collect(),
        value,
    }
}

pub fn text(label: &str, value: impl Into<String>) -> Row {
    Row::Text {
        id: None,
        label: label.into(),
        value: value.into(),
    }
}

pub fn note(text: impl Into<String>) -> Row {
    Row::Note {
        id: None,
        text: text.into(),
    }
}

pub fn folder(label: &str, value: impl Into<String>) -> Row {
    Row::Folder {
        id: None,
        label: label.into(),
        value: value.into(),
    }
}

pub fn hotkey(label: &str, value: impl Into<String>, placeholder: impl Into<String>) -> Row {
    Row::Hotkey {
        id: None,
        label: label.into(),
        value: value.into(),
        placeholder: placeholder.into(),
    }
}

/// A small panel of options behind a gear, a › button or a menu item.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Panel {
    pub id: String,
    pub title: String,
    pub rows: Vec<Row>,
    /// The confirm button's text; none for a read-only panel.
    pub ok: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<PanelAction>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct PanelAction {
    pub id: &'static str,
    pub label: &'static str,
}

fn panel_of(id: &str, title: &str, rows: Vec<Row>) -> Option<Panel> {
    Some(Panel {
        id: id.into(),
        title: title.into(),
        rows,
        ok: Some("OK"),
        action: None,
    })
}

/// The panel named `id`: "selection", "delay", "webcam", "microphone",
/// "cursor", "draw", "prefs", "new-preset", "edit-preset:N", "shortcuts".
/// `runs_at_startup` and `capture_key` come from the capture side.
pub fn panel(s: &Settings, id: &str, runs_at_startup: bool, capture_key: &str) -> Option<Panel> {
    let tab = s.capture_window.tab.min(2);
    match id {
        "selection"
            if tab == 1 && matches!(s.capture_window.selection.as_str(), "image" | "fixed") =>
        {
            let (x, y) = s.capture_window.fixed_at.unwrap_or((0, 0));
            let rows = vec![
                check_row("Fixed region", fixed(s)),
                saved_number("Width", s.fixed_size.0 as i64, 16, 16384),
                saved_number("Height", s.fixed_size.1 as i64, 16, 16384),
                check_row("Set position", s.capture_window.fixed_at.is_some()),
                coordinate_number("X", x as i64),
                coordinate_number("Y", y as i64),
                check_row("Keep the pointer as a movable object", s.cursor_as_object),
            ];
            #[cfg(target_os = "macos")]
            let rows = {
                let mut rows = rows;
                rows.push(note(
                    "The position uses display-grid pixels; width and height are output pixels.",
                ));
                if let Some((x, y)) = s.capture_window.fixed_at {
                    let area = Rect::new(x, y, s.fixed_size.0, s.fixed_size.1);
                    if geometry::saved_area_layout(SavedAreaKind::Fixed, area).is_err() {
                        rows.push(note("Review the saved position in the current display grid. Unconfirmed values stay unchanged unless you remove or confirm them."));
                        rows.push(check_row("Confirm position for these displays", false));
                    } else if s
                        .macos_fixed_area
                        .as_ref()
                        .is_some_and(|confirmation| confirmation.session_only)
                    {
                        rows.push(note(geometry::SESSION_ONLY_AREA_WARNING));
                    }
                }
                rows
            };
            let panel = panel_of(id, "Region options", rows)?;
            #[cfg(windows)]
            let panel = Panel {
                action: Some(PanelAction {
                    id: "select-image-region",
                    label: "Select region on screen…",
                }),
                ..panel
            };
            Some(panel)
        }
        "selection" if tab == 2 && s.capture_window.video_selection == "region" => {
            let mut rows = vec![
                check_row("Fixed region", video_fixed(s)),
                number("Width", s.video_fixed_size.0 as i64, 16, VIDEO_MAX_SIDE),
                number("Height", s.video_fixed_size.1 as i64, 16, VIDEO_MAX_SIDE),
            ];
            // macOS keeps saved positions in a reviewed display grid that
            // recordings do not have yet, so only the size is offered there.
            #[cfg(windows)]
            {
                let (x, y) = s.capture_window.video_fixed_at.unwrap_or((0, 0));
                rows.push(check_row("Set position", s.capture_window.video_fixed_at.is_some()));
                rows.push(coordinate_number("X", x as i64));
                rows.push(coordinate_number("Y", y as i64));
            }
            rows.extend(recording_rows(s));
            let panel = panel_of(id, "Region options", rows)?;
            #[cfg(windows)]
            let panel = Panel {
                action: Some(PanelAction {
                    id: "select-video-region",
                    label: "Select region on screen…",
                }),
                ..panel
            };
            Some(panel)
        }
        "selection" if tab == 1 => panel_of(
            id,
            "Selection options",
            vec![check_row(
                "Keep the pointer as a movable object",
                s.cursor_as_object,
            )],
        ),
        "selection" => panel_of(id, "Recording options", recording_rows(s).to_vec()),
        "delay" => {
            let kind = TIMINGS.iter().position(|t| *t == timing(s)).unwrap_or(0);
            let seconds = if s.delay_seconds > 0 {
                s.delay_seconds
            } else {
                s.capture_window.delay.max(1)
            };
            let rows = vec![
                choice("Type", &["Delay", "Interval", "Schedule"], kind),
                number("Delay (seconds)", seconds as i64, 1, 600),
                number(
                    "Interval (seconds)",
                    s.interval_seconds.max(3) as i64,
                    3,
                    86_400,
                ),
                check_row("Skip identical captures", s.interval_skip_identical),
                text(
                    "Daily at",
                    s.schedule_default.clone().unwrap_or_else(|| "09:00".into()),
                ),
            ];
            #[cfg(target_os = "macos")]
            let rows = {
                let mut rows = rows;
                let (x, y, width, height) = s.schedule_area.unwrap_or((0, 0, 1280, 720));
                rows.extend([
                    check_row("Use a saved schedule area", s.schedule_area.is_some()),
                    coordinate_number("Area X (grid pixels)", x as i64),
                    coordinate_number("Area Y (grid pixels)", y as i64),
                    saved_number("Area width (grid)", width as i64, 1, 32767),
                    saved_number("Area height (grid)", height as i64, 1, 32767),
                ]);
                if let Some((x, y, width, height)) = s.schedule_area {
                    if geometry::saved_area_layout(
                        SavedAreaKind::Scheduled,
                        Rect::new(x, y, width, height),
                    )
                    .is_err()
                    {
                        rows.push(note("Review the saved area in the current display grid. Unconfirmed values stay unchanged unless you remove or confirm them."));
                        rows.push(check_row("Confirm area for these displays", false));
                    } else if s
                        .macos_schedule_area
                        .as_ref()
                        .is_some_and(|confirmation| confirmation.session_only)
                    {
                        rows.push(note(geometry::SESSION_ONLY_AREA_WARNING));
                    }
                }
                rows
            };
            let panel = panel_of(id, "Time delay", rows)?;
            #[cfg(target_os = "macos")]
            let panel = Panel {
                action: Some(PanelAction {
                    id: "select-scheduled-area",
                    label: "Select scheduled area on screen…",
                }),
                ..panel
            };
            Some(panel)
        }
        "webcam" => {
            let current = s
                .webcam
                .clone()
                .unwrap_or_else(|| s.capture_window.webcam_corner.clone());
            let corner = CORNERS.iter().position(|c| *c == current).unwrap_or(3);
            panel_of(
                id,
                "Webcam",
                vec![
                    choice("Corner", &CORNER_NAMES, corner),
                    choice(
                        "Shape",
                        &["Circle", "Rectangle"],
                        (s.webcam_shape == "rectangle") as usize,
                    ),
                    number(
                        "Size (% of height)",
                        (s.webcam_size * 100.0).round() as i64,
                        10,
                        50,
                    ),
                ],
            )
        }
        "microphone" => panel_of(
            id,
            "Microphone",
            vec![check_row("Remove background noise", s.noise_gate)],
        ),
        "cursor" => panel_of(
            id,
            "Cursor effects",
            vec![
                check_row("Highlight cursor", s.cursor_highlight),
                check_row("Click animation", s.click_rings),
            ],
        ),
        "draw" => panel_of(
            id,
            "Screen Draw",
            vec![number(
                "Fade after (s, 0 keeps)",
                s.draw_fade_seconds as i64,
                0,
                60,
            )],
        ),
        "prefs" => {
            let fps = FPS.iter().position(|&f| f == s.record_fps).unwrap_or(2);
            panel_of(
                id,
                "Capture Preferences",
                vec![
                    check_row(
                        if cfg!(target_os = "macos") {
                            "Run at login"
                        } else {
                            "Run when Windows starts"
                        },
                        runs_at_startup,
                    ),
                    check_row("Show the Capture Widget", s.show_widget),
                    number("Recording countdown (s)", s.countdown as i64, 0, 10),
                    choice("Recording frame rate", &["15", "24", "30", "60"], fps),
                ],
            )
        }
        "new-preset" => Some(Panel {
            ok: Some("Save"),
            ..panel_of(
                id,
                "New preset from these settings",
                vec![text("Name", ""), hotkey("Hotkey", "", "None")],
            )?
        }),
        "shortcuts" => {
            let key = key_name(capture_key);
            Some(Panel {
                id: id.into(),
                title: "Keyboard shortcuts".into(),
                ok: None,
                action: None,
                rows: [
                    Some(format!("{key}: capture (region, window or screen)")),
                    s.screen_key().map(|k| format!("{}: full screen", key_name(k))),
                    s.repeat_key().map(|k| format!("{}: repeat the last region", key_name(k))),
                    Some(if cfg!(target_os = "macos") {
                        "While selecting: arrow keys nudge; Shift, Cmd, Cmd+Shift lock square, 16:9, 4:3; M hides the magnifier; F1 shows all keys; Enter captures; Esc cancels"
                    } else {
                        "While selecting: arrow keys nudge; Shift, Ctrl, Ctrl+Shift lock square, 16:9, 4:3; M hides the magnifier; F1 shows all keys; Enter captures; Esc cancels"
                    }.into()),
                    Some(format!("While recording: {}", crate::recorder::keys_text("; "))),
                    Some(format!(
                        "In the Capture window: Enter runs the selected mode; {}, 2, 3 switch modes; Esc closes",
                        key_name(&format!("{}+1", crate::keys::COMMAND))
                    )),
                ]
                .into_iter()
                .flatten()
                .map(note)
                .collect(),
            })
        }
        _ => {
            let i: usize = id.strip_prefix("edit-preset:")?.parse().ok()?;
            let p = s.presets.get(i)?;
            Some(Panel {
                ok: Some("Save"),
                ..panel_of(
                    id,
                    "Edit preset",
                    vec![
                        text("Name", p.name.clone()),
                        hotkey("Hotkey", p.hotkey.clone().unwrap_or_default(), "None"),
                    ],
                )?
            })
        }
    }
}

/// What applying a panel asks for beyond changing the settings.
#[derive(Clone, Debug, PartialEq)]
pub enum Applied {
    /// The settings changed; save them.
    Changed,
    /// The settings changed, but a saved area needs review after restarting.
    #[cfg(target_os = "macos")]
    ChangedWithWarning(String),
    /// The settings changed, and a schedule that is on moves to this time.
    MoveSchedule(String),
    #[cfg(target_os = "macos")]
    MoveScheduleWithWarning(String, String),
    /// Replace the presets.
    Presets(Vec<Preset>),
    /// Run at startup on or off (the settings may have changed too).
    Startup(bool),
    /// Tell the user why nothing was applied.
    Problem(String),
}

pub fn int(values: &[Value], i: usize) -> i64 {
    values
        .get(i)
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_f64().map(|f| f.round() as i64))
                .or_else(|| v.as_bool().map(i64::from))
        })
        .unwrap_or(0)
}

pub fn on(values: &[Value], i: usize) -> bool {
    values
        .get(i)
        .and_then(|v| v.as_bool().or_else(|| v.as_i64().map(|n| n != 0)))
        .unwrap_or(false)
}

pub fn string(values: &[Value], i: usize) -> String {
    values
        .get(i)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned()
}

#[cfg(target_os = "macos")]
enum AreaUpdate {
    Preserve,
    Unchanged,
    Set(Option<SavedAreaConfirmation>),
}

#[cfg(target_os = "macos")]
fn area_number(values: &[Value], index: usize) -> std::result::Result<i32, String> {
    let value = values
        .get(index)
        .and_then(|value| {
            value.as_i64().or_else(|| {
                value
                    .as_f64()
                    .filter(|number| number.is_finite())
                    .map(|number| number.round() as i64)
            })
        })
        .ok_or_else(|| "Type a number for each capture coordinate and dimension.".to_owned())?;
    i32::try_from(value).map_err(|_| "Capture coordinates must fit a 32-bit integer.".into())
}

#[cfg(target_os = "macos")]
fn update_saved_area(
    kind: SavedAreaKind,
    previous: Option<Rect>,
    next: Option<Rect>,
    required: bool,
    confirmed: bool,
    changes: &mut SavedAreaChanges,
) -> std::result::Result<AreaUpdate, String> {
    let Some(next) = next else {
        if previous.is_some() {
            changes.clear(kind);
        }
        return Ok(AreaUpdate::Set(None));
    };
    let validation = previous.map(|area| geometry::saved_area_layout(kind, area));
    match validation {
        Some(Err(error)) if !confirmed => {
            if required {
                Err(error.to_string())
            } else {
                changes.clear(kind);
                Ok(AreaUpdate::Preserve)
            }
        }
        Some(Ok(_)) if previous == Some(next) => Ok(AreaUpdate::Unchanged),
        _ => changes
            .confirm(kind, next)
            .map(|confirmation| AreaUpdate::Set(Some(confirmation)))
            .map_err(|error| error.to_string()),
    }
}

/// Applies the values of panel `id` (one per row, in order: numbers,
/// booleans, choice indexes, strings) to `s`.
pub fn apply(s: &mut Settings, id: &str, values: &[Value], runs_at_startup: bool) -> Applied {
    #[cfg(target_os = "macos")]
    {
        let before = s.clone();
        let (result, changes) = prepare_apply(s, id, values, runs_at_startup);
        if !matches!(result, Applied::Problem(_)) {
            if let Err(error) = changes.commit_after(|| Ok(())) {
                *s = before;
                return Applied::Problem(error.to_string());
            }
        }
        result
    }
    #[cfg(windows)]
    apply_inner(s, id, values, runs_at_startup)
}

#[cfg(target_os = "macos")]
pub(crate) fn prepare_apply(
    s: &mut Settings,
    id: &str,
    values: &[Value],
    runs_at_startup: bool,
) -> (Applied, SavedAreaChanges) {
    let mut changes = SavedAreaChanges::default();
    let result = apply_inner(s, id, values, runs_at_startup, &mut changes);
    (result, changes)
}

fn apply_inner(
    s: &mut Settings,
    id: &str,
    values: &[Value],
    runs_at_startup: bool,
    #[cfg(target_os = "macos")] changes: &mut SavedAreaChanges,
) -> Applied {
    let tab = s.capture_window.tab.min(2);
    let clamp = |i: usize, min: i64, max: i64| int(values, i).clamp(min, max);
    match id {
        "selection"
            if tab == 1
                && (values.len() == 7 || cfg!(target_os = "macos") && values.len() == 8) =>
        {
            #[cfg(windows)]
            let position = on(values, 3).then(|| {
                (
                    clamp(4, -32768, 32767) as i32,
                    clamp(5, -32768, 32767) as i32,
                )
            });
            #[cfg(windows)]
            let size = (clamp(1, 16, 16384) as i32, clamp(2, 16, 16384) as i32);
            #[cfg(target_os = "macos")]
            let (position, size) = {
                let area = (|| {
                    let size = (area_number(values, 1)?, area_number(values, 2)?);
                    let position = if on(values, 3) {
                        Some((area_number(values, 4)?, area_number(values, 5)?))
                    } else {
                        None
                    };
                    Ok::<_, String>((position, size))
                })();
                match area {
                    Ok(area) => area,
                    Err(error) => return Applied::Problem(error),
                }
            };
            #[cfg(target_os = "macos")]
            let mut area_warning = None;
            #[cfg(target_os = "macos")]
            let replace_area = {
                let previous = s
                    .capture_window
                    .fixed_at
                    .map(|(x, y)| Rect::new(x, y, s.fixed_size.0, s.fixed_size.1));
                let next = position.map(|(x, y)| Rect::new(x, y, size.0, size.1));
                if next.is_none()
                    && (!(16..=16384).contains(&size.0) || !(16..=16384).contains(&size.1))
                {
                    return Applied::Problem(
                        "Fixed width and height must be between 16 and 16384 pixels.".into(),
                    );
                }
                match update_saved_area(
                    SavedAreaKind::Fixed,
                    previous,
                    next,
                    on(values, 0),
                    on(values, 7),
                    changes,
                ) {
                    Ok(AreaUpdate::Preserve) => false,
                    Ok(AreaUpdate::Unchanged) => true,
                    Ok(AreaUpdate::Set(confirmation)) => {
                        if confirmation
                            .as_ref()
                            .is_some_and(|confirmation| confirmation.session_only)
                        {
                            area_warning = Some(geometry::SESSION_ONLY_AREA_WARNING.to_owned());
                        }
                        s.macos_fixed_area = confirmation;
                        true
                    }
                    Err(error) => return Applied::Problem(error),
                }
            };
            #[cfg(windows)]
            let replace_area = true;
            s.capture_window.selection = "image".into();
            s.capture_window.fixed = on(values, 0);
            if replace_area {
                s.fixed_size = size;
                s.capture_window.fixed_at = position;
            }
            s.cursor_as_object = on(values, 6);
            #[cfg(target_os = "macos")]
            if let Some(warning) = area_warning {
                return Applied::ChangedWithWarning(warning);
            }
            Applied::Changed
        }
        "selection" if tab == 1 => {
            s.cursor_as_object = on(values, 0);
            Applied::Changed
        }
        "selection" => {
            // Region options lead with the region rows; the recording rows
            // are always last.
            let first = if values.len() == VIDEO_REGION_ROWS + 2 {
                s.capture_window.video_selection = "region".into();
                s.capture_window.video_fixed = on(values, 0);
                s.video_fixed_size = (
                    clamp(1, 16, VIDEO_MAX_SIDE) as i32,
                    clamp(2, 16, VIDEO_MAX_SIDE) as i32,
                );
                #[cfg(windows)]
                {
                    s.capture_window.video_fixed_at = on(values, 3).then(|| {
                        (
                            clamp(4, -32768, 32767) as i32,
                            clamp(5, -32768, 32767) as i32,
                        )
                    });
                }
                VIDEO_REGION_ROWS
            } else {
                0
            };
            s.record_fps = FPS[clamp(first, 0, 3) as usize];
            s.countdown = clamp(first + 1, 0, 10) as u32;
            Applied::Changed
        }
        "delay" => {
            let kind = TIMINGS[clamp(0, 0, 2) as usize];
            let at = string(values, 4);
            let valid = crate::tray::minutes_until(&at).is_some();
            if kind == "schedule" && !valid {
                return Applied::Problem("Type the time as HH:MM, for example 09:30.".into());
            }
            #[cfg(target_os = "macos")]
            let mut area_warning = None;
            #[cfg(target_os = "macos")]
            if values.len() >= 10 {
                let previous = s
                    .schedule_area
                    .map(|(x, y, width, height)| Rect::new(x, y, width, height));
                let next = if on(values, 5) {
                    let area = (|| {
                        Ok::<_, String>(Rect::new(
                            area_number(values, 6)?,
                            area_number(values, 7)?,
                            area_number(values, 8)?,
                            area_number(values, 9)?,
                        ))
                    })();
                    match area {
                        Ok(area) => Some(area),
                        Err(error) => return Applied::Problem(error),
                    }
                } else {
                    None
                };
                let replace_area = match update_saved_area(
                    SavedAreaKind::Scheduled,
                    previous,
                    next,
                    kind == "schedule" || s.schedule.is_some(),
                    on(values, 10),
                    changes,
                ) {
                    Ok(AreaUpdate::Preserve) => false,
                    Ok(AreaUpdate::Unchanged) => true,
                    Ok(AreaUpdate::Set(confirmation)) => {
                        if confirmation
                            .as_ref()
                            .is_some_and(|confirmation| confirmation.session_only)
                        {
                            area_warning = Some(geometry::SESSION_ONLY_AREA_WARNING.to_owned());
                        }
                        s.macos_schedule_area = confirmation;
                        true
                    }
                    Err(error) => return Applied::Problem(error),
                };
                if replace_area {
                    s.schedule_area = next.map(|area| (area.x, area.y, area.width, area.height));
                }
            }
            s.capture_window.timing = kind.into();
            s.capture_window.delay = clamp(1, 1, 600) as u32;
            s.interval_seconds = clamp(2, 3, 86_400) as u32;
            s.interval_skip_identical = on(values, 3);
            if valid {
                s.schedule_default = Some(at.clone());
            }
            // The panel turns the switch on, as the kind chosen.
            s.delay_seconds = if kind == "delay" {
                s.capture_window.delay
            } else {
                0
            };
            s.capture_window.timer = kind != "delay";
            #[cfg(target_os = "macos")]
            if let Some(warning) = area_warning {
                return if kind == "schedule" && s.schedule.is_some() {
                    Applied::MoveScheduleWithWarning(at, warning)
                } else {
                    Applied::ChangedWithWarning(warning)
                };
            }
            if kind == "schedule" && s.schedule.is_some() {
                Applied::MoveSchedule(at)
            } else {
                Applied::Changed
            }
        }
        "webcam" => {
            let corner = CORNERS[clamp(0, 0, 3) as usize].to_owned();
            if s.webcam.is_some() {
                s.webcam = Some(corner.clone());
            }
            s.capture_window.webcam_corner = corner;
            s.webcam_shape = if int(values, 1) == 1 {
                "rectangle"
            } else {
                "circle"
            }
            .into();
            s.webcam_size = clamp(2, 10, 50) as f32 / 100.0;
            Applied::Changed
        }
        "microphone" => {
            s.noise_gate = on(values, 0);
            Applied::Changed
        }
        "cursor" => {
            s.cursor_highlight = on(values, 0);
            s.click_rings = on(values, 1);
            Applied::Changed
        }
        "draw" => {
            s.draw_fade_seconds = clamp(0, 0, 60) as u32;
            Applied::Changed
        }
        "prefs" => {
            s.show_widget = on(values, 1);
            s.countdown = clamp(2, 0, 10) as u32;
            s.record_fps = FPS[clamp(3, 0, 3) as usize];
            if on(values, 0) != runs_at_startup {
                Applied::Startup(on(values, 0))
            } else {
                Applied::Changed
            }
        }
        _ if id == "new-preset" || id.starts_with("edit-preset:") => {
            let (name, hotkey) = (string(values, 0), string(values, 1));
            if name.is_empty() {
                return Applied::Problem("Type a name for the preset.".into());
            }
            if !hotkey.is_empty() && crate::tray::parse_hotkey(&hotkey).is_none() {
                return Applied::Problem(format!(
                    "Hotkeys look like {}, Alt+F9 or {}.",
                    crate::keys::EXAMPLE,
                    crate::keys::CAPTURE.2
                ));
            }
            let hotkey = Some(crate::keys::normalize(&hotkey)).filter(|k| !k.is_empty());
            let mut presets = s.presets.clone();
            match id
                .strip_prefix("edit-preset:")
                .and_then(|i| i.parse::<usize>().ok())
            {
                Some(i) if i < presets.len() => {
                    presets[i] = Preset {
                        name,
                        hotkey,
                        ..presets[i].clone()
                    }
                }
                Some(_) => return Applied::Problem("That preset is gone.".into()),
                None => {
                    let preset = new_preset(s, name, hotkey);
                    match presets.iter().position(|p| p.name == preset.name) {
                        Some(i) => presets[i] = preset,
                        None => presets.push(preset),
                    }
                }
            }
            let mut candidate = s.clone();
            candidate.presets = presets.clone();
            if let Err(error) = crate::prefs::validate_hotkeys(&candidate) {
                return Applied::Problem(error);
            }
            Applied::Presets(presets)
        }
        _ => Applied::Problem(format!("Unknown panel {id}")),
    }
}

/// The current tab's setup as a preset.
pub fn new_preset(s: &Settings, name: String, hotkey: Option<String>) -> Preset {
    let tab = s.capture_window.tab.min(2);
    Preset {
        name,
        mode: mode_of(s, tab),
        delay: s.delay_seconds,
        cursor: s.include_cursor,
        hotkey,
        effects: if tab == 2 {
            Vec::new()
        } else {
            s.capture_effects.clone()
        },
        share: Some(if tab == 2 {
            s.video_share.clone()
        } else {
            s.share.clone()
        }),
    }
}

/// Merges presets read from a file: same names are replaced.
pub fn import_presets(current: &[Preset], json: &[u8]) -> Option<Vec<Preset>> {
    let more: Vec<Preset> = serde_json::from_slice(json).ok()?;
    let mut presets = current.to_vec();
    for p in more {
        presets.retain(|q| q.name != p.name);
        presets.push(p);
    }
    Some(presets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    fn panel_values(panel: &Panel) -> Vec<Value> {
        panel
            .rows
            .iter()
            .filter_map(|row| match row {
                Row::Number { value, .. } => Some((*value).into()),
                Row::Check { value, .. } => Some((*value).into()),
                Row::Choice { value, .. } => Some((*value).into()),
                Row::Text { value, .. } | Row::Folder { value, .. } | Row::Hotkey { value, .. } => Some(value.clone().into()),
                Row::Note { .. } => None,
            })
            .collect()
    }

    fn settings() -> Settings {
        let mut s = Settings {
            fixed_size: (800, 600),
            delay_seconds: 4,
            record_audio: "both".into(),
            webcam: Some("top-left".into()),
            share: "email".into(),
            ..Settings::default()
        };
        s.capture_effects = vec!["Border".into(), "Shadow".into()];
        s.capture_window.selection = "fixed".into();
        s
    }

    #[test]
    fn unified_mode_picks_switch_tabs_and_update_the_view() {
        let expected = [
            ("Select", vec!["area", "send", "image:effects"], 4),
            ("Capture", vec!["area", "send", "image:effects"], 3),
            ("Record", vec!["video:selection", "send"], 5),
        ];
        for previous in 0..=2 {
            for (target, (verb, fields, toggles)) in expected.iter().enumerate() {
                let mut s = Settings { delay_seconds: 0, ..Settings::default() };
                s.capture_window.tab = previous;

                assert_eq!(pick_unified(&mut s, &format!("tab:{target}")), Pick::Changed);

                let view = unified_view(&s, "", false, false);
                assert_eq!(s.capture_window.tab, target, "{previous} -> {target}");
                assert_eq!(view.tab, target, "{previous} -> {target}");
                assert_eq!(view.capture.verb, *verb, "{previous} -> {target}");
                assert_eq!(view.fields.iter().map(|row| row.id).collect::<Vec<_>>(), *fields, "{previous} -> {target}");
                assert_eq!(view.toggles.len(), *toggles, "{previous} -> {target}");
            }
        }
    }

    #[test]
    fn capture_view_contains_shortcuts_while_menus_keep_full_choices() {
        let mut s = Settings::default();
        s.capture_window.tab = 1;
        s.capture_effects = vec!["Border".into()];
        let view = unified_view(&s, "", false, false);
        let choices = |id| &view.fields.iter().find(|field| field.id == id).unwrap().choices;
        assert_eq!(choices("area").iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>(),
            ["image:sel:text"]);
        assert_eq!(choices("send").iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>(),
            ["image:share:none", "image:share:clipboard"]);
        assert_eq!(choices("image:effects").iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>(),
            ["image:fx-none", "image:fx:Border", "image:fx:Shadow"]);
        assert!(choices("image:effects")[1].checked);
        assert!(view.fields.iter().all(|field| field.has_more));
        assert!(unified_menu(&s, "area").unwrap().iter().any(|entry| entry.id == "image:sel:scrolling"));
        assert!(unified_menu(&s, "send").unwrap().iter().any(|entry| entry.id == "image:share:email"));
        assert!(menu(&s, "effects").iter().any(|entry| !entry.items.is_empty()));
    }

    #[test]
    fn select_none_clears_both_destinations() {
        let mut s = Settings { share: "email".into(), video_share: "file".into(), ..Settings::default() };
        s.capture_window.tab = 0;
        let shortcut = |s: &Settings| {
            unified_view(s, "", false, false).fields.into_iter()
                .find(|field| field.id == "send").unwrap().choices.remove(0)
        };
        assert_eq!(shortcut(&s).id, "send:none");
        assert!(!shortcut(&s).checked);
        assert_eq!(pick_unified(&mut s, "send:none"), Pick::Changed);
        assert_eq!(s.capture_window.tab, 0);
        assert_eq!(s.share, "none");
        assert_eq!(s.video_share, "none");
        assert!(shortcut(&s).checked);
    }

    #[test]
    fn select_keeps_audio_and_webcam_choices_in_capture_settings() {
        let mut s = Settings::default();
        s.capture_window.tab = 0;
        for id in ["video:switch:system-audio", "video:switch:webcam"] {
            let view = unified_view(&s, "", false, false);
            assert!(!view.toggles.iter().any(|toggle| toggle.id == id));
            let entry = |settings: &Settings| {
                unified_menu(settings, "more").unwrap().into_iter().find(|entry| entry.id == id).unwrap()
            };
            let before = entry(&s);
            assert!(before.enabled && before.keep_open);
            assert_eq!(pick_unified(&mut s, id), Pick::Changed);
            assert_eq!(s.capture_window.tab, 0);
            assert_ne!(entry(&s).checked, before.checked);
        }
    }

    #[test]
    fn unified_scoped_picks_keep_the_selected_tab_and_panel_context() {
        for tab in 0..=2 {
            let mut s = Settings::default();
            s.capture_window.tab = tab;

            assert_eq!(pick_unified(&mut s, "video:vsel:window"), Pick::Changed);
            assert_eq!(pick_unified(&mut s, "image:sel:scrolling"), Pick::Changed);
            assert_eq!(s.capture_window.tab, tab);
            assert_eq!(s.capture_window.selection, "scrolling");
            assert_eq!(s.capture_window.video_selection, "window");
            assert_eq!(pick_unified(&mut s, "image:panel:selection"), Pick::Panel("image:selection".into()));
            assert_eq!(pick_unified(&mut s, "video:panel:selection"), Pick::Panel("video:selection".into()));
            assert_eq!(s.capture_window.tab, tab);
        }
    }

    #[test]
    fn unified_shared_picks_update_image_and_video_for_each_tab() {
        for tab in 0..=2 {
            let mut s = Settings::default();
            s.capture_window.tab = tab;
            s.capture_window.selection = "scrolling".into();
            s.capture_window.video_selection = "region".into();
            s.include_cursor = false;
            s.record_cursor = true;

            assert_eq!(pick_unified(&mut s, "area:window"), Pick::Changed);
            assert_eq!((s.capture_window.selection.as_str(), s.capture_window.video_selection.as_str()), ("window", "window"));
            assert_eq!(pick_unified(&mut s, "area:region"), Pick::Changed);
            assert_eq!((s.capture_window.selection.as_str(), s.capture_window.video_selection.as_str()), ("image", "region"));
            assert_eq!(pick_unified(&mut s, "cursor-both"), Pick::Changed);
            assert!(s.include_cursor && s.record_cursor);
            assert_eq!(pick_unified(&mut s, "cursor-both"), Pick::Changed);
            assert!(!s.include_cursor && !s.record_cursor);
            assert_eq!(s.capture_window.tab, tab);
        }
    }

    #[test]
    fn unified_reset_restores_both_modes_without_changing_the_tab() {
        let defaults = Settings::default();
        for tab in 0..=2 {
            let mut s = Settings::default();
            s.capture_window.tab = tab;
            s.capture_window.selection = "scrolling".into();
            s.capture_window.video_selection = "fullscreen".into();
            s.capture_window.fixed_at = Some((10, 20));
            s.capture_window.timer = true;
            s.record_audio = "both".into();
            s.record_fps = 60;

            assert_eq!(pick_unified(&mut s, "reset"), Pick::Changed);
            assert_eq!(s.capture_window.tab, tab);
            assert_eq!(s.capture_window.selection, defaults.capture_window.selection);
            assert_eq!(s.capture_window.video_selection, defaults.capture_window.video_selection);
            assert_eq!(s.capture_window.fixed_at, None);
            assert!(!s.capture_window.timer);
            assert_eq!(s.record_audio, defaults.record_audio);
            assert_eq!(s.record_fps, defaults.record_fps);
        }
    }

    #[test]
    fn fields_show_the_current_choices() {
        let s = settings();
        assert_eq!(field_text(&s, 1, Field::Selection), "Region (800 × 600)");
        assert_eq!(field_text(&s, 1, Field::Effects), "Border, Shadow");
        assert_eq!(field_text(&s, 1, Field::Share), "Email");
        assert_eq!(field_text(&s, 2, Field::Selection), "Region");
        let mut m = s.clone();
        m.capture_window.selection = "multi".into();
        assert_eq!(
            (field_text(&m, 1, Field::Selection), mode_of(&m, 1)),
            ("Multiple Area".to_owned(), "multi".to_owned())
        );
    }

    #[test]
    fn switches_flip_and_remember() {
        let mut s = settings();
        assert!(switch_on(&s, Switch::Webcam));
        flip(&mut s, Switch::Webcam);
        assert_eq!(
            (s.webcam.as_deref(), s.capture_window.webcam_corner.as_str()),
            (None, "top-left")
        );
        flip(&mut s, Switch::Webcam);
        assert_eq!(
            s.webcam.as_deref(),
            Some("top-left"),
            "the corner comes back"
        );
        flip(&mut s, Switch::SystemAudio);
        assert_eq!(s.record_audio, "microphone");
        flip(&mut s, Switch::Delay);
        assert_eq!((s.delay_seconds, s.capture_window.delay), (0, 4));
        flip(&mut s, Switch::Delay);
        assert_eq!(s.delay_seconds, 4, "the delay comes back");
    }

    #[test]
    fn video_region_options_fix_the_size_and_keep_the_recording_rows_last() {
        let mut s = settings();
        s.capture_window.tab = 2;
        let p = panel(&s, "selection", false, "PrtScn").unwrap();
        assert_eq!((p.title.as_str(), p.rows.len()), ("Region options", VIDEO_REGION_ROWS + 2));
        assert!(matches!(&p.rows[VIDEO_REGION_ROWS], Row::Choice { label, .. } if label == "Frames a second"));
        assert_eq!(p.action.as_ref().map(|action| action.id), cfg!(windows).then_some("select-video-region"));

        let mut values: Vec<Value> = vec![true.into(), 1280.into(), 720.into()];
        #[cfg(windows)]
        values.extend([true.into(), (-100).into(), 50.into()]);
        values.extend([3.into(), 5.into()]);
        assert_eq!(apply(&mut s, "selection", &values, false), Applied::Changed);
        assert_eq!((s.video_fixed_size, s.record_fps, s.countdown), ((1280, 720), 60, 5));
        assert_eq!(s.fixed_size, (800, 600), "the image region is separate");
        #[cfg(windows)]
        assert_eq!(s.capture_window.video_fixed_at, Some((-100, 50)));
        assert_eq!(field_text(&s, 2, Field::Selection), "Region (1280 × 720)");
        assert_eq!(capture_button(&s, 2, "PrtScn", false).detail, "Region (1280 × 720)");
        assert_eq!(mode_of(&s, 2), "video-fixed");

        // The recording rows alone (as Window and Fullscreen show them)
        // leave the region as it is.
        assert_eq!(apply(&mut s, "selection", &[0.into(), 0.into()], false), Applied::Changed);
        assert_eq!((s.video_fixed_size, s.record_fps, s.countdown), ((1280, 720), 15, 0));
        s.capture_window.video_selection = "window".into();
        let p = panel(&s, "selection", false, "PrtScn").unwrap();
        assert_eq!((p.title.as_str(), p.rows.len(), p.action), ("Recording options", 2, None));
        assert_eq!(mode_of(&s, 2), "video");

        s.capture_window.video_selection = "region".into();
        values[1] = 100_000.into();
        values[2] = 1.into();
        assert_eq!(apply(&mut s, "selection", &values, false), Applied::Changed);
        assert_eq!(s.video_fixed_size, (8192, 16));

        reset(&mut s, 2);
        assert_eq!(
            (s.capture_window.video_fixed, s.capture_window.video_fixed_at, s.video_fixed_size),
            (false, None, (1920, 1080))
        );
        assert_eq!(mode_of(&s, 2), "video");
    }

    #[test]
    fn a_region_selected_on_screen_becomes_the_fixed_region() {
        let mut s = settings();
        s.capture_window.tab = 1;
        let image = panel(&s, "selection", false, "PrtScn").unwrap();
        assert_eq!(image.action.as_ref().map(|action| action.id), cfg!(windows).then_some("select-image-region"));

        set_fixed_region(&mut s, true, Rect::new(10, 20, 1000, 9000));
        assert_eq!(
            (s.capture_window.video_fixed, s.video_fixed_size, s.capture_window.video_fixed_at),
            (true, (1000, 8192), None),
            "without Set position only the size is taken"
        );
        s.capture_window.video_fixed_at = Some((0, 0));
        set_fixed_region(&mut s, true, Rect::new(-30, 40, 640, 480));
        assert_eq!((s.video_fixed_size, s.capture_window.video_fixed_at), ((640, 480), Some((-30, 40))));
        assert_eq!(s.fixed_size, (800, 600), "the video region leaves the image region alone");

        s.capture_window.selection = "window".into();
        set_fixed_region(&mut s, false, Rect::new(5, 6, 8, 300));
        assert_eq!(
            (s.capture_window.selection.as_str(), fixed(&s), s.fixed_size, s.capture_window.fixed_at),
            ("image", true, (16, 300), None)
        );
        s.capture_window.fixed_at = Some((1, 1));
        set_fixed_region(&mut s, false, Rect::new(5, 6, 400, 300));
        assert_eq!((s.fixed_size, s.capture_window.fixed_at), ((400, 300), Some((5, 6))));
        assert_eq!(s.video_fixed_size, (640, 480));
    }

    #[test]
    fn modes_and_the_capture_button_follow_the_tab_and_timer() {
        let mut s = settings();
        assert_eq!(mode_of(&s, 1), "fixed");
        assert_eq!(mode_of(&s, 0), "all");
        s.capture_window.video_selection = "fullscreen".into();
        assert_eq!(mode_of(&s, 2), "video-fullscreen");
        s.capture_window.timing = "interval".into();
        s.delay_seconds = 0;
        flip(&mut s, Switch::Delay);
        assert_eq!(switch_label(&s, Switch::Delay), "Interval (10 s)");
        assert_eq!(capture_button(&s, 1, "PrtScn", false).verb, "Start");
        assert_eq!(capture_button(&s, 1, "PrtScn", true).verb, "Stop");
        s.capture_window.timing = "schedule".into();
        let b = capture_button(&s, 1, "PrtScn", false);
        assert_eq!((b.verb, b.detail.as_str()), ("Schedule", "Screen under pointer · daily at 09:00"));
        s.capture_window.timer = false;
        assert_eq!(capture_button(&s, 1, "PrtScn", false), action("Capture", "Region (800 × 600)".into(), "or press Enter".into()));
        s.delay_seconds = 3;
        assert_eq!(capture_button(&s, 0, "", false).detail, "Select an area · in 3 s");
        assert_eq!(capture_button(&s, 0, "", false).hint, "or press Enter");
        assert_eq!(capture_button(&s, 2, "PrtScn", false).verb, "Record");
    }

    #[test]
    fn unified_capture_button_stops_recording_from_every_tab() {
        let mut settings = Settings {
            delay_seconds: 5,
            ..Settings::default()
        };
        for tab in 0..=2 {
            settings.capture_window.tab = tab;
            let view = unified_view(&settings, "PrtScn", false, true);
            assert!(
                view.recording,
                "recording recovery is available on tab {tab}"
            );
            assert_eq!(
                view.capture,
                action(
                    "Stop",
                    "Finish and open the video".into(),
                    "or press Enter".into()
                )
            );
            assert!(!unified_view(&settings, "PrtScn", false, false).recording);
        }
    }

    #[test]
    fn capture_hint_uses_the_selected_action_not_the_global_image_hotkey() {
        let mut s = settings();
        for (selection, detail) in [
            ("image", "Region · in 4 s"),
            ("window", "Window · in 4 s"),
            ("fullscreen", "Fullscreen · in 4 s"),
            ("scrolling", "Scrolling Window · in 4 s"),
            ("text", "Grab Text · in 4 s"),
        ] {
            s.capture_window.selection = selection.into();
            for key in ["PrtScn", "Ctrl+Shift+X", ""] {
                let action = capture_button(&s, 1, key, false);
                assert_eq!(action.detail, detail, "selection {selection}");
                assert_eq!(action.hint, "or press Enter", "selection {selection}, key {key}");
            }
        }
        assert_eq!(capture_button(&s, 0, "PrtScn", false).hint, "or press Enter");
    }

    #[test]
    fn select_and_create_tab_keeps_its_area_then_choose_workflow() {
        assert_eq!(TABS[0], "Choose");

        let mut s = settings();
        s.capture_window.tab = 0;
        let v = view(&s, "PrtScn", false);
        assert_eq!(v.fields.iter().map(|field| field.id).collect::<Vec<_>>(), ["share"]);
        assert_eq!(v.fields[0].gear, None);
        assert_eq!(
            menu(&s, "options").iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["switch:preview", "switch:clipboard", "switch:cursor", "switch:delay", "", "panel:delay"]
        );
        assert_eq!(v.capture.detail, "Select an area · in 4 s");
        assert_eq!(mode_of(&s, 0), "all", "saved presets retain the compatible mode id");
    }

    #[test]
    fn select_and_create_labels_explain_which_settings_apply_to_images() {
        let mut s = settings();
        s.capture_window.tab = 0;
        s.capture_window.timing = "interval".into();
        s.capture_window.timer = false;
        let v = view(&s, "PrtScn", false);
        let json = serde_json::to_value(&v).expect("serialize select and create view");

        assert_eq!(json["timing"], "manual");
        assert_eq!(v.fields[0].label, "Share");
        let options = menu(&s, "options");
        assert_eq!(options[0].label, "Preview in Editor");
        assert_eq!(options[1].label, "Copy images");
        assert_eq!(options[2].label, "Cursor (Image only)");
        assert!(options.iter().take(4).all(|item| item.enabled));
        assert_eq!(v.capture.detail, "Select an area · in 4 s");
        assert_eq!(mode_of(&s, 0), "all");
    }

    #[test]
    fn interval_capture_shows_its_region_and_disables_inapplicable_settings() {
        let mut s = settings();
        s.capture_window.tab = 0;
        s.capture_window.timing = "interval".into();
        s.capture_window.timer = true;
        s.interval_seconds = 2;
        s.open_in_editor = true;
        s.copy_to_clipboard = true;
        s.include_cursor = true;

        let v = view(&s, "PrtScn", false);
        let json = serde_json::to_value(&v).expect("serialize interval view");
        assert_eq!(json["timing"], "interval");
        assert_eq!(json["interval_running"], false);
        assert_eq!(v.capture.verb, "Start");
        assert_eq!(v.capture.detail, "Last area or screen under pointer · every 2 s");
        let options = menu(&s, "options");
        for (i, option) in options.iter().take(3).enumerate() {
            assert!(!option.enabled, "automatic capture option {i}");
            assert!(option.checked, "stored option {i} is not changed");
        }
        assert!(options[3].enabled);
        assert_eq!(options[3].label, "Interval (2 s)");

        let running = view(&s, "PrtScn", true);
        assert!(running.interval_running);
        assert_eq!((running.capture.verb, running.capture.detail.as_str()), ("Stop", "Interval capture is running"));
        s.capture_window.timer = false;
        let manual = serde_json::to_value(view(&s, "PrtScn", true)).expect("serialize manual view");
        assert_eq!(manual["timing"], "manual");
        assert_eq!(manual["interval_running"], true);
        assert_eq!(manual["capture"]["verb"], "Capture");
        assert!(menu(&s, "options").iter().take(4).all(|item| item.enabled));
    }

    #[test]
    fn scheduled_capture_describes_its_saved_area_or_pointer_screen() {
        let mut s = settings();
        s.capture_window.tab = 0;
        s.capture_window.timing = "schedule".into();
        s.capture_window.timer = true;
        s.schedule_default = Some("12:45".into());

        let screen = view(&s, "PrtScn", false);
        let json = serde_json::to_value(&screen).expect("serialize schedule view");
        assert_eq!(json["timing"], "schedule");
        assert_eq!((screen.capture.verb, screen.capture.detail.as_str()), ("Schedule", "Screen under pointer · daily at 12:45"));
        assert!(!menu(&s, "options")[0].enabled);
        assert!(menu(&s, "options")[3].enabled);

        s.schedule_area = Some((10, 20, 300, 200));
        assert_eq!(view(&s, "PrtScn", false).capture.detail, "Saved area · daily at 12:45");
        s.schedule = Some("12:45".into());
        let armed = view(&s, "PrtScn", false).capture;
        assert_eq!((armed.verb, armed.detail.as_str()), ("Cancel", "Daily at 12:45"));
        s.schedule_default = Some("09:00".into());
        assert_eq!(switch_label(&s, Switch::Delay), "Schedule (12:45)", "the switch shows the active time");
    }

    #[test]
    fn active_schedule_remains_visible_when_switching_timing_modes() {
        let mut s = settings();
        s.capture_window.tab = 0;
        s.schedule = Some("12:45".into());
        s.delay_seconds = 0;

        for (timer, timing, running, button) in [
            (false, "schedule", false, "Capture"),
            (false, "delay", true, "Capture"),
            (true, "interval", true, "Stop"),
            (true, "schedule", true, "Cancel"),
        ] {
            s.capture_window.timer = timer;
            s.capture_window.timing = timing.into();
            let json = serde_json::to_value(view(&s, "PrtScn", running)).expect("serialize capture view");
            assert_eq!(json["active_schedule"], "12:45", "{timing}, timer={timer}");
            assert_eq!(json["interval_running"], running, "{timing}, timer={timer}");
            assert_eq!(json["capture"]["verb"], button, "{timing}, timer={timer}");
        }

        s.schedule = None;
        let json = serde_json::to_value(view(&s, "PrtScn", true)).expect("serialize capture view");
        assert!(json["active_schedule"].is_null(), "a canceled schedule is not reported as active");
    }

    #[test]
    fn automatic_timing_applies_to_image_but_not_video_tab() {
        let mut s = settings();
        s.capture_window.timing = "interval".into();
        s.capture_window.timer = true;
        s.capture_window.tab = 1;
        let image = view(&s, "PrtScn", false);
        let image_json = serde_json::to_value(&image).expect("serialize image view");
        assert_eq!(image_json["timing"], "interval");
        assert_eq!(image.capture.detail, "Last area or screen under pointer · every 10 s");
        assert!(!menu(&s, "options")[0].enabled);

        s.capture_window.tab = 2;
        let video = view(&s, "PrtScn", false);
        let video_json = serde_json::to_value(&video).expect("serialize video view");
        assert_eq!(video_json["timing"], "manual");
        assert_eq!(video.capture.verb, "Record");
        assert!(menu(&s, "options").iter().all(|item| item.enabled));
    }

    #[test]
    fn image_view_shows_dropdowns_and_capture_options() {
        let mut s = settings();
        s.capture_window.tab = 1;
        let v = view(&s, "PrtScn", false);
        assert_eq!(v.fields.iter().map(|field| field.id).collect::<Vec<_>>(), ["selection", "effects", "share"]);
        assert_eq!((v.fields[0].text.as_str(), v.fields[0].gear), ("Region (800 × 600)", Some("selection")));
        assert_eq!(v.fields[1].text, "Border, Shadow");
        assert_eq!(
            menu(&s, "options").iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["switch:preview", "switch:clipboard", "switch:cursor", "switch:delay", "", "panel:delay"]
        );
        assert_eq!(v.capture.detail, "Region (800 × 600) · in 4 s");
        let json = serde_json::to_value(&v).expect("serialize image view");
        assert_eq!(json["fields"][0]["id"], "selection");
        assert_eq!(json["fields"][0]["gear"], "selection");
        assert_eq!(json["capture"]["hint"], "or press Enter");
    }

    #[test]
    fn video_view_shows_selection_and_recording_options() {
        let mut s = settings();
        s.capture_window.tab = 2;
        let v = view(&s, "PrtScn", false);
        assert_eq!(v.fields.iter().map(|field| field.id).collect::<Vec<_>>(), ["selection", "share"]);
        assert_eq!((v.fields[0].text.as_str(), v.fields[0].gear), ("Region", Some("selection")));
        assert_eq!(
            menu(&s, "options").iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["switch:webcam", "switch:microphone", "switch:system-audio", "switch:record-cursor", "switch:draw", "switch:preview"]
        );
        assert_eq!(v.capture.verb, "Record");
    }

    #[test]
    fn option_menu_toggles_settings_and_preserves_their_defaults() {
        let mut s = settings();
        s.capture_window.tab = 0;
        assert!(s.open_in_editor, "captures open in the editor by default");
        assert!(unified_view(&s, "", false, false).open_in_editor);
        assert_eq!(pick(&mut s, "switch:preview"), Pick::Changed);
        assert!(!s.open_in_editor);
        for tab in 0..3 {
            s.capture_window.tab = tab;
            assert!(!unified_view(&s, "", false, false).open_in_editor);
        }
        let persisted = serde_json::to_vec(&s).unwrap();
        let restored: Settings = serde_json::from_slice(&persisted).unwrap();
        assert!(!unified_view(&restored, "", false, false).open_in_editor);
        assert_eq!(pick(&mut s, "switch:preview"), Pick::Changed);
        assert!(s.open_in_editor);
        assert_eq!(pick(&mut s, "switch:unknown"), Pick::Nothing);
    }

    #[test]
    fn selection_dropdown_keeps_main_and_advanced_modes() {
        let mut s = settings();
        s.capture_window.tab = 1;
        let items = menu(&s, "selection");
        assert!(items.iter().any(|item| item.id == "sel:image" && item.checked), "fixed is a Region");
        assert!(items.iter().any(|item| item.id == "sel:window"));
        assert!(items.iter().any(|item| item.id == "sel:clipboard"));
        assert_eq!(pick(&mut s, "sel:panoramic"), Pick::Changed);
        assert_eq!(view(&s, "PrtScn", false).fields[0].text, "Panoramic");
        let items = menu(&s, "selection");
        let advanced = items.iter().find(|item| item.label == "Advanced").expect("advanced selection menu");
        assert!(advanced.checked);
        assert!(advanced.items.iter().any(|item| item.id == "sel:panoramic" && item.checked));

        s.capture_window.tab = 2;
        let video = menu(&s, "selection");
        assert_eq!(video.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["vsel:region", "vsel:window", "vsel:fullscreen"]);
        assert!(video[0].checked);
    }

    #[test]
    fn picks_change_the_settings() {
        let mut s = settings();
        assert_eq!(pick(&mut s, "sel:multi"), Pick::Changed);
        assert!(
            s.capture_window.fixed,
            "the older fixed setting becomes Region's fixed option"
        );
        assert_eq!(pick(&mut s, "fx:Border"), Pick::Changed);
        assert_eq!(s.capture_effects, ["Shadow"]);
        assert_eq!(pick(&mut s, "fx:Tilt"), Pick::Changed);
        assert_eq!(pick(&mut s, "fx-last"), Pick::Changed);
        assert_eq!(s.capture_effects, ["Shadow"]);
        assert_eq!(pick(&mut s, "tab:2"), Pick::Changed);
        assert_eq!(pick(&mut s, "panel:webcam"), Pick::Panel("webcam".into()));
        assert_eq!(
            pick(&mut s, "preset-delete:0"),
            Pick::Presets(s.presets[1..].to_vec())
        );
        assert_eq!(pick(&mut s, "nonsense"), Pick::Nothing);
    }

    #[test]
    fn effects_menu_groups_and_keeps_open() {
        let s = settings();
        let items = menu(&s, "effects");
        let edges = items.iter().find(|i| i.label == "Edges").unwrap();
        assert!(edges.items.len() >= 4 && edges.items.iter().all(|i| i.keep_open));
        assert!(items.iter().find(|i| i.label == "Border").unwrap().checked);
        assert!(items.iter().any(|i| i.id == "fx-none"));
    }

    #[test]
    fn panels_round_trip_their_values() {
        let mut s = settings();
        s.capture_window.tab = 1;
        let p = panel(&s, "selection", false, "PrtScn").unwrap();
        assert_eq!(
            p.rows
                .iter()
                .filter(|row| !matches!(row, Row::Note { .. }))
                .count(),
            7
        );
        let values: Vec<Value> = vec![
            true.into(),
            1024.into(),
            768.into(),
            false.into(),
            0.into(),
            0.into(),
            true.into(),
        ];
        assert_eq!(apply(&mut s, "selection", &values, false), Applied::Changed);
        assert_eq!(
            (
                s.fixed_size,
                s.capture_window.selection.as_str(),
                s.capture_window.fixed
            ),
            ((1024, 768), "image", true)
        );

        let bad: Vec<Value> = vec![2.into(), 3.into(), 10.into(), true.into(), "nine".into()];
        assert!(matches!(
            apply(&mut s, "delay", &bad, false),
            Applied::Problem(_)
        ));
        let good: Vec<Value> = vec![1.into(), 3.into(), 30.into(), true.into(), "09:30".into()];
        assert_eq!(apply(&mut s, "delay", &good, false), Applied::Changed);
        assert_eq!(
            (
                s.capture_window.timing.as_str(),
                s.capture_window.timer,
                s.interval_seconds
            ),
            ("interval", true, 30)
        );

        let preset: Vec<Value> = vec!["Mine".into(), "Ctrl+Shift+9".into()];
        match apply(&mut s, "new-preset", &preset, false) {
            Applied::Presets(p) => assert_eq!(
                p.last().map(|p| (p.name.as_str(), p.hotkey.as_deref())),
                Some(("Mine", Some("Ctrl+Shift+9")))
            ),
            other => panic!("{other:?}"),
        }
        let nameless: Vec<Value> = vec!["".into(), "".into()];
        assert!(matches!(
            apply(&mut s, "new-preset", &nameless, false),
            Applied::Problem(_)
        ));
        assert_eq!(
            apply(
                &mut s,
                "prefs",
                &[true.into(), false.into(), 3.into(), 1.into()],
                false
            ),
            Applied::Startup(true)
        );
    }

    #[test]
    fn scheduled_area_picker_is_macos_only() {
        let panel = panel(&settings(), "delay", false, "Capture").unwrap();
        #[cfg(target_os = "macos")]
        assert_eq!(
            panel.action.as_ref().map(|action| action.id),
            Some("select-scheduled-area")
        );
        #[cfg(windows)]
        assert!(panel.action.is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn legacy_fixed_position_requires_explicit_review_and_tracks_later_edits() {
        let _guard = geometry::SAVED_AREAS_TEST_LOCK.lock().unwrap();
        geometry::clear_saved_area(SavedAreaKind::Fixed).unwrap();
        let layout = crate::geometry::CaptureLayout::current().unwrap();
        let monitor = layout
            .monitors()
            .into_iter()
            .find(|monitor| monitor.primary)
            .unwrap();
        let mut s = Settings::default();
        s.capture_window.fixed = true;
        s.capture_window.fixed_at = Some((monitor.rect.x, monitor.rect.y));
        s.fixed_size = (100, 80);

        let p = panel(&s, "selection", false, "Capture").unwrap();
        let mut values = panel_values(&p);
        assert_eq!(values.len(), 8);
        let before = serde_json::to_value(&s).unwrap();
        assert!(matches!(
            apply(&mut s, "selection", &values, false),
            Applied::Problem(_)
        ));
        assert_eq!(serde_json::to_value(&s).unwrap(), before);
        values[7] = true.into();
        assert_eq!(apply(&mut s, "selection", &values, false), Applied::Changed);
        let rect = Rect::new(monitor.rect.x, monitor.rect.y, 100, 80);
        assert_eq!(s.macos_fixed_area.as_ref().unwrap().rect, rect);
        let old = geometry::saved_area_ticket(SavedAreaKind::Fixed, rect).unwrap();

        let p = panel(&s, "selection", false, "Capture").unwrap();
        let mut values = panel_values(&p);
        assert_eq!(values.len(), 7);
        values[1] = 101.into();
        assert_eq!(apply(&mut s, "selection", &values, false), Applied::Changed);
        assert!(old.validate().is_err());
        assert_eq!(s.macos_fixed_area.as_ref().unwrap().rect.width, 101);
        geometry::clear_saved_area(SavedAreaKind::Fixed).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn unconfirmed_legacy_values_survive_unrelated_panel_edits_without_clamping() {
        let _guard = geometry::SAVED_AREAS_TEST_LOCK.lock().unwrap();
        geometry::clear_saved_area(SavedAreaKind::Fixed).unwrap();
        geometry::clear_saved_area(SavedAreaKind::Scheduled).unwrap();
        let mut s = Settings::default();
        s.capture_window.fixed_at = Some((-50000, 0));
        s.fixed_size = (40000, 50000);
        let p = panel(&s, "selection", false, "Capture").unwrap();
        assert!(matches!(&p.rows[1], Row::Number { value: 40000, max, .. } if *max >= 40000));
        let mut values = panel_values(&p);
        values[6] = false.into();
        assert_eq!(apply(&mut s, "selection", &values, false), Applied::Changed);
        assert_eq!(
            (s.capture_window.fixed_at, s.fixed_size, s.cursor_as_object),
            (Some((-50000, 0)), (40000, 50000), false)
        );
        values[0] = true.into();
        values[7] = true.into();
        assert!(matches!(
            apply(&mut s, "selection", &values, false),
            Applied::Problem(_)
        ));
        assert_eq!(s.fixed_size, (40000, 50000));

        s.schedule_area = Some((-50000, 0, 40000, 50000));
        let p = panel(&s, "delay", false, "Capture").unwrap();
        assert!(matches!(&p.rows[8], Row::Number { value: 40000, max, .. } if *max >= 40000));
        let mut values = panel_values(&p);
        values[0] = 1.into();
        values[4] = "09:30".into();
        assert_eq!(apply(&mut s, "delay", &values, false), Applied::Changed);
        assert_eq!(s.schedule_area, Some((-50000, 0, 40000, 50000)));
        values[5] = false.into();
        assert_eq!(apply(&mut s, "delay", &values, false), Applied::Changed);
        assert_eq!(s.schedule_area, None);
        assert_eq!(s.macos_schedule_area, None);
        geometry::clear_saved_area(SavedAreaKind::Fixed).unwrap();
        geometry::clear_saved_area(SavedAreaKind::Scheduled).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn legacy_scheduled_area_requires_confirmation_and_tracks_replacement() {
        let _guard = geometry::SAVED_AREAS_TEST_LOCK.lock().unwrap();
        geometry::clear_saved_area(SavedAreaKind::Scheduled).unwrap();
        let layout = crate::geometry::CaptureLayout::current().unwrap();
        let monitor = layout
            .monitors()
            .into_iter()
            .find(|monitor| monitor.primary)
            .unwrap();
        let mut s = Settings::default();
        s.schedule = Some("09:00".into());
        s.schedule_area = Some((monitor.rect.x, monitor.rect.y, 100, 80));
        let p = panel(&s, "delay", false, "Capture").unwrap();
        let mut values = panel_values(&p);
        assert_eq!(values.len(), 11);
        values[0] = 2.into();
        values[4] = "10:30".into();
        let before = serde_json::to_value(&s).unwrap();
        assert!(matches!(
            apply(&mut s, "delay", &values, false),
            Applied::Problem(_)
        ));
        assert_eq!(serde_json::to_value(&s).unwrap(), before);
        values[10] = true.into();
        assert_eq!(
            apply(&mut s, "delay", &values, false),
            Applied::MoveSchedule("10:30".into())
        );
        let rect = Rect::new(monitor.rect.x, monitor.rect.y, 100, 80);
        assert_eq!(s.macos_schedule_area.as_ref().unwrap().rect, rect);
        let old = geometry::saved_area_ticket(SavedAreaKind::Scheduled, rect).unwrap();

        let mut values = panel_values(&panel(&s, "delay", false, "Capture").unwrap());
        assert_eq!(values.len(), 10);
        values[8] = 101.into();
        assert_eq!(
            apply(&mut s, "delay", &values, false),
            Applied::MoveSchedule("10:30".into())
        );
        assert!(old.validate().is_err());
        assert_eq!(
            s.schedule_area,
            Some((monitor.rect.x, monitor.rect.y, 101, 80))
        );
        geometry::clear_saved_area(SavedAreaKind::Scheduled).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn unidentifiable_displays_warn_for_fixed_and_scheduled_panel_edits() {
        let _guard = geometry::SAVED_AREAS_TEST_LOCK.lock().unwrap();
        geometry::clear_saved_area(SavedAreaKind::Fixed).unwrap();
        geometry::clear_saved_area(SavedAreaKind::Scheduled).unwrap();
        let layout = crate::geometry::CaptureLayout::current().unwrap();
        let monitor = layout
            .monitors()
            .into_iter()
            .find(|monitor| monitor.primary)
            .unwrap();
        let mut s = Settings::default();
        s.capture_window.fixed = true;
        s.capture_window.fixed_at = Some((monitor.rect.x, monitor.rect.y));
        s.fixed_size = (100, 80);
        let mut values = panel_values(&panel(&s, "selection", false, "Capture").unwrap());
        values[7] = true.into();
        let applied =
            geometry::with_missing_uuid_for_test(|| apply(&mut s, "selection", &values, false));
        assert_eq!(
            applied,
            Applied::ChangedWithWarning(geometry::SESSION_ONLY_AREA_WARNING.into())
        );
        assert!(s.macos_fixed_area.as_ref().unwrap().session_only);
        let rect = Rect::new(monitor.rect.x, monitor.rect.y, 100, 80);
        let old = geometry::saved_area_ticket(SavedAreaKind::Fixed, rect).unwrap();
        let p = panel(&s, "selection", false, "Capture").unwrap();
        assert!(p.rows.iter().any(
            |row| matches!(row, Row::Note { text, .. } if text == geometry::SESSION_ONLY_AREA_WARNING)
        ));
        let mut values = panel_values(&p);
        assert_eq!(apply(&mut s, "selection", &values, false), Applied::Changed);
        values[1] = 101.into();
        assert_eq!(
            geometry::with_missing_uuid_for_test(|| apply(&mut s, "selection", &values, false)),
            Applied::ChangedWithWarning(geometry::SESSION_ONLY_AREA_WARNING.into())
        );
        assert!(old.validate().is_err());

        s.schedule = Some("09:00".into());
        s.schedule_area = Some((monitor.rect.x, monitor.rect.y, 100, 80));
        let mut values = panel_values(&panel(&s, "delay", false, "Capture").unwrap());
        values[0] = 2.into();
        values[4] = "10:30".into();
        values[10] = true.into();
        assert_eq!(
            geometry::with_missing_uuid_for_test(|| apply(&mut s, "delay", &values, false)),
            Applied::MoveScheduleWithWarning(
                "10:30".into(),
                geometry::SESSION_ONLY_AREA_WARNING.into()
            )
        );
        assert!(s.macos_schedule_area.as_ref().unwrap().session_only);
        assert!(geometry::saved_area_ticket(SavedAreaKind::Scheduled, rect).is_ok());
        let p = panel(&s, "delay", false, "Capture").unwrap();
        assert!(p.rows.iter().any(
            |row| matches!(row, Row::Note { text, .. } if text == geometry::SESSION_ONLY_AREA_WARNING)
        ));
        let mut values = panel_values(&p);
        s.schedule = None;
        values[8] = 101.into();
        assert_eq!(
            geometry::with_missing_uuid_for_test(|| apply(&mut s, "delay", &values, false)),
            Applied::ChangedWithWarning(geometry::SESSION_ONLY_AREA_WARNING.into())
        );
        geometry::clear_saved_area(SavedAreaKind::Fixed).unwrap();
        geometry::clear_saved_area(SavedAreaKind::Scheduled).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn windows_saved_area_panels_keep_their_existing_shape() {
        let mut s = Settings::default();
        s.capture_window.fixed_at = Some((10, 20));
        s.schedule_area = Some((10, 20, 100, 80));
        assert_eq!(
            panel(&s, "selection", false, "PrtScn").unwrap().rows.len(),
            7
        );
        assert_eq!(panel(&s, "delay", false, "PrtScn").unwrap().rows.len(), 5);
        let values = [
            true.into(),
            100.into(),
            80.into(),
            true.into(),
            40000.into(),
            20.into(),
            false.into(),
        ];
        assert_eq!(apply(&mut s, "selection", &values, false), Applied::Changed);
        assert_eq!(s.capture_window.fixed_at, Some((32767, 20)));
        assert_eq!(s.schedule_area, Some((10, 20, 100, 80)));
    }

    #[test]
    fn presets_import_merges_by_name() {
        let current = Settings::default().presets;
        let json = serde_json::to_vec(&[Preset {
            name: current[0].name.clone(),
            mode: "video".into(),
            ..Preset::default()
        }])
        .unwrap();
        let merged = import_presets(&current, &json).unwrap();
        assert_eq!(merged.len(), current.len());
        assert_eq!(merged.last().unwrap().mode, "video");
        assert!(import_presets(&current, b"not json").is_none());
    }

    #[test]
    fn preset_edits_reject_collisions_and_reserved_shortcuts() {
        let mut settings = Settings::default();
        settings.capture_hotkey = Some("Ctrl+Alt+9".into());
        settings.presets[0].hotkey = Some("Ctrl+Shift+8".into());
        let before = serde_json::to_value(&settings).unwrap();
        let duplicate_global = vec!["New".into(), "Alt+Control+9".into()];
        assert!(matches!(
            apply(&mut settings, "new-preset", &duplicate_global, false),
            Applied::Problem(_)
        ));
        let duplicate_preset = vec!["Edited".into(), "Shift+Control+8".into()];
        assert!(matches!(
            apply(&mut settings, "edit-preset:1", &duplicate_preset, false),
            Applied::Problem(_)
        ));
        #[cfg(target_os = "macos")]
        {
            let reserved = vec!["New".into(), "Cmd+Shift+4".into()];
            assert!(matches!(
                apply(&mut settings, "new-preset", &reserved, false),
                Applied::Problem(_)
            ));
        }
        assert_eq!(serde_json::to_value(&settings).unwrap(), before);
    }
}
