//! Editor settings: the `editor` section of Jiffshot's settings file (see
//! `jiffshot_capture::config`). The library folder and the color theme are
//! shared with the capture side and kept at the top of that file.

use serde::{Deserialize, Serialize};
use jiffshot_doc::editor::{default_style, Tool};
use jiffshot_doc::object::{Cap, Dash, Style};
use jiffshot_doc::Rgba;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The shared library folder, as loaded (changed through
    /// `config::set_library`).
    #[serde(skip)]
    pub library: Option<PathBuf>,
    /// Quick styles saved by the user, by tool name, newest last.
    pub quick_styles: BTreeMap<String, Vec<Style>>,
    /// A tool's whole list of quick styles, once it was reordered,
    /// trimmed or themed (built-in ones included).
    pub style_lists: BTreeMap<String, Vec<Style>>,
    /// Favorite quick styles, by tool name; shown first.
    pub favorite_styles: BTreeMap<String, Vec<Style>>,
    /// Programs added as share destinations (name, executable).
    pub programs: Vec<(String, PathBuf)>,
    /// The shared color theme, "Dark", "Light" or "System", as loaded
    /// (changed through `config::set_theme`).
    #[serde(skip)]
    pub theme: Option<String>,
    /// The shared UI language preference ("system", "en", "fr"), as loaded
    /// (changed through `config::set_language`).
    #[serde(skip)]
    pub language: Option<String>,
    pub video: VideoPrefs,
    pub library_view: LibraryView,
    pub layout: Layout,
    /// Show the Capture window as a separate taskbar group on Windows.
    pub separate_taskbar_windows: bool,
    /// The extension Export used last.
    pub export_format: Option<String>,
    /// The folder of the file saved or exported last; save dialogs start
    /// there (in Pictures when unset or gone).
    pub last_save_folder: Option<PathBuf>,
    pub template: TemplatePrefs,
    /// The tools shown in the toolbar, in order (all, in the usual order,
    /// when empty).
    pub toolbar: Vec<String>,
    /// Files opened lately, newest first.
    pub recent: Vec<PathBuf>,
    /// The portable build's update checks (Windows).
    pub updates: UpdatePrefs,
}

/// The portable build's self-update choices, kept between sessions.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdatePrefs {
    /// Look for a newer release on GitHub once a day.
    pub automatic: bool,
    /// When the last check started, in seconds since the Unix epoch, so
    /// restarts do not check again before a day has passed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_check: Option<u64>,
}

impl Default for UpdatePrefs {
    fn default() -> UpdatePrefs {
        UpdatePrefs { automatic: true, last_check: None }
    }
}

/// Default shared color theme when no preference has been saved yet:
/// follows the operating system's dark or light mode automatically.
pub const DEFAULT_THEME: &str = "System";

/// Default, minimum and maximum widths for the resizable Properties panel.
pub const SIDE_BAR_DEFAULT_WIDTH: f64 = 300.0;
pub const SIDE_BAR_MIN_WIDTH: f64 = 240.0;
pub const SIDE_BAR_MAX_WIDTH: f64 = 520.0;

fn default_side_bar_width() -> f64 {
    SIDE_BAR_DEFAULT_WIDTH
}

pub fn clamp_side_bar_width(width: f64) -> f64 {
    if width.is_finite() {
        width.clamp(SIDE_BAR_MIN_WIDTH, SIDE_BAR_MAX_WIDTH)
    } else {
        SIDE_BAR_DEFAULT_WIDTH
    }
}

/// Which parts of the window show, kept between sessions.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    /// Quick Styles and tool properties, on the right.
    pub side_bar: bool,
    /// Width of the Properties panel in logical pixels.
    #[serde(default = "default_side_bar_width")]
    pub side_bar_width: f64,
    /// The Effects panel, beside the side bar.
    pub effects: bool,
    /// The Recent Captures tray along the bottom.
    pub tray: bool,
    /// Tool names under their icons in the toolbar.
    pub labels: bool,
}

impl Default for Layout {
    fn default() -> Layout {
        Layout {
            side_bar: true,
            side_bar_width: SIDE_BAR_DEFAULT_WIDTH,
            effects: false,
            tray: true,
            labels: true,
        }
    }
}

/// Template choices, kept between sessions.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TemplatePrefs {
    pub theme: String,
    pub captions: bool,
    pub numbers: bool,
    pub footer: String,
}

/// How the library is shown, kept between sessions.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryView {
    pub search: String,
    pub filter: String,
    pub sort: String,
    /// Thumbnail height in the tray, pixels.
    pub thumb: f64,
    pub expanded: bool,
    /// Captures closed from the tray (still in the library).
    pub closed: Vec<PathBuf>,
}

impl Default for LibraryView {
    fn default() -> LibraryView {
        LibraryView { search: String::new(), filter: "All".into(), sort: "Newest".into(), thumb: 120.0, expanded: false, closed: Vec::new() }
    }
}

/// GIF export and playback choices, kept between sessions.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoPrefs {
    /// "Screen recording", "High motion", "Small file" or "Custom".
    pub gif_preset: String,
    /// Used by the Custom preset.
    pub gif_fps: f64,
    pub gif_width: u32,
    pub gif_loop: bool,
    pub gif_fade: bool,
    pub gif_dither: bool,
    /// Playback volume, 0 to 1.
    pub volume: f64,
    pub muted: bool,
    /// Seconds each picture shows in a video made from images.
    pub slide_seconds: f64,
}

impl Default for VideoPrefs {
    fn default() -> VideoPrefs {
        VideoPrefs {
            gif_preset: "Screen recording".into(),
            gif_fps: 12.0,
            gif_width: 800,
            gif_loop: true,
            gif_fade: false,
            gif_dither: false,
            volume: 1.0,
            muted: false,
            slide_seconds: 3.0,
        }
    }
}

pub const GIF_PRESETS: &[&str] = &["Screen recording", "High motion", "Small file", "Custom"];

impl VideoPrefs {
    /// Frames a second and largest width.
    pub fn gif(&self) -> (f64, u32) {
        match self.gif_preset.as_str() {
            "High motion" => (20.0, 640),
            "Small file" => (8.0, 480),
            "Custom" => (self.gif_fps.clamp(1.0, 50.0), self.gif_width.clamp(64, 3840)),
            _ => (10.0, 800),
        }
    }
}

fn built_in(tool: Tool) -> Vec<Style> {
    let base = default_style(tool);
    let blue = Rgba::rgb(0x1E, 0x6F, 0xD9);
    let green = Rgba::rgb(0x2E, 0x9E, 0x4F);
    let ink = Rgba::rgb(0x22, 0x26, 0x2E);
    let with = |stroke: Rgba, fill: Rgba, text: Rgba, width: f32| Style { stroke, fill, text_color: text, width, ..base.clone() };
    match tool {
        Tool::Arrow | Tool::Line => vec![
            with(Rgba::RED, Rgba::TRANSPARENT, Rgba::BLACK, 8.0),
            with(blue, Rgba::TRANSPARENT, Rgba::BLACK, 8.0),
            Style { shadow: true, ..with(Rgba::YELLOW, Rgba::TRANSPARENT, Rgba::BLACK, 10.0) },
            Style { dash: Dash::Dash, end_cap: if tool == Tool::Arrow { Cap::Arrow } else { Cap::None }, ..with(ink, Rgba::TRANSPARENT, Rgba::BLACK, 4.0) },
            Style { start_cap: Cap::Arrow, ..with(green, Rgba::TRANSPARENT, Rgba::BLACK, 6.0) },
        ],
        Tool::Shape => vec![
            with(Rgba::RED, Rgba::TRANSPARENT, Rgba::BLACK, 6.0),
            with(blue, Rgba::TRANSPARENT, Rgba::BLACK, 6.0),
            Style { shadow: true, ..with(Rgba::WHITE, Rgba::TRANSPARENT, Rgba::BLACK, 6.0) },
            with(Rgba::TRANSPARENT, Rgba::YELLOW.with_alpha(110), Rgba::BLACK, 0.0),
            with(ink, ink, Rgba::BLACK, 0.0),
        ],
        Tool::Text => vec![
            with(Rgba::TRANSPARENT, Rgba::TRANSPARENT, Rgba::RED, 0.0),
            with(Rgba::TRANSPARENT, Rgba::TRANSPARENT, ink, 0.0),
            with(Rgba::TRANSPARENT, ink, Rgba::WHITE, 0.0),
            with(Rgba::TRANSPARENT, Rgba::YELLOW, ink, 0.0),
            Style { shadow: true, ..with(Rgba::TRANSPARENT, Rgba::TRANSPARENT, Rgba::WHITE, 0.0) },
        ],
        Tool::Callout => vec![
            with(blue, blue, Rgba::WHITE, 3.0),
            with(Rgba::RED, Rgba::RED, Rgba::WHITE, 3.0),
            with(ink, Rgba::YELLOW, ink, 3.0),
            with(ink, Rgba::WHITE, ink, 3.0),
        ],
        Tool::Step => vec![
            with(Rgba::TRANSPARENT, Rgba::RED, Rgba::WHITE, 0.0),
            with(Rgba::TRANSPARENT, blue, Rgba::WHITE, 0.0),
            with(Rgba::TRANSPARENT, ink, Rgba::WHITE, 0.0),
            with(Rgba::RED, Rgba::WHITE, Rgba::RED, 3.0),
        ],
        Tool::Pen => vec![
            with(Rgba::RED, Rgba::TRANSPARENT, Rgba::BLACK, 5.0),
            with(blue, Rgba::TRANSPARENT, Rgba::BLACK, 5.0),
            with(ink, Rgba::TRANSPARENT, Rgba::BLACK, 3.0),
            Style { multiply: true, ..with(Rgba::YELLOW.with_alpha(180), Rgba::TRANSPARENT, Rgba::BLACK, 20.0) },
        ],
        Tool::Highlight => vec![
            Style { fill: Rgba::YELLOW.with_alpha(180), stroke: Rgba::YELLOW.with_alpha(180), ..base.clone() },
            Style { fill: Rgba::rgb(0x8B, 0xF0, 0x8B).with_alpha(180), stroke: Rgba::rgb(0x8B, 0xF0, 0x8B).with_alpha(180), ..base.clone() },
            Style { fill: Rgba::rgb(0xFF, 0x9E, 0xD6).with_alpha(180), stroke: Rgba::rgb(0xFF, 0x9E, 0xD6).with_alpha(180), ..base.clone() },
            Style { fill: Rgba::rgb(0x8E, 0xD1, 0xFF).with_alpha(180), stroke: Rgba::rgb(0x8E, 0xD1, 0xFF).with_alpha(180), ..base.clone() },
        ],
        Tool::Magnify => vec![
            with(Rgba::rgb(0x30, 0x30, 0x30), Rgba::TRANSPARENT, Rgba::BLACK, 4.0),
            with(Rgba::RED, Rgba::TRANSPARENT, Rgba::BLACK, 5.0),
            with(Rgba::WHITE, Rgba::TRANSPARENT, Rgba::BLACK, 6.0),
        ],
        _ => Vec::new(),
    }
}

impl Settings {
    pub fn load() -> Settings {
        let mut s: Settings = serde_json::from_value(jiffshot_capture::config::section("editor")).unwrap_or_default();
        s.library = jiffshot_capture::config::library();
        s.theme = jiffshot_capture::config::theme();
        s.language = jiffshot_capture::config::language();
        s
    }

    /// Saves the editor's own section (not the shared library or theme).
    pub fn save(&self) {
        if let Ok(value) = serde_json::to_value(self) {
            jiffshot_capture::config::set_section("editor", value);
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub fn try_save(&self) -> std::io::Result<()> {
        let value = serde_json::to_value(self).map_err(std::io::Error::other)?;
        jiffshot_capture::config::try_set_section("editor", value)
    }

    /// Changes the shared color theme.
    pub fn set_theme(&mut self, theme: &str) {
        self.theme = Some(theme.to_owned());
        jiffshot_capture::config::set_theme(theme);
    }

    /// Changes the shared UI language preference (`"system"`, `"en"`, `"fr"`).
    pub fn set_language(&mut self, language: &str) {
        self.language = Some(language.to_owned());
        jiffshot_capture::config::set_language(language);
    }

    /// Changes the shared library folder.
    pub fn set_library(&mut self, folder: PathBuf) {
        jiffshot_capture::config::set_library(Some(&folder));
        self.library = Some(folder);
    }

    /// The folder save dialogs start in: the one saved to last, while it
    /// still exists.
    pub fn save_folder(&self) -> Option<&Path> {
        self.last_save_folder.as_deref().filter(|folder| folder.is_dir())
    }

    /// Remembers the folder of a file just picked in a save dialog.
    /// Returns whether it changed (and so needs saving).
    pub fn remember_save_folder(&mut self, file: &Path) -> bool {
        let Some(folder) = file.parent().filter(|f| !f.as_os_str().is_empty()) else {
            return false;
        };
        if self.last_save_folder.as_deref() == Some(folder) {
            return false;
        }
        self.last_save_folder = Some(folder.to_path_buf());
        true
    }

    /// The tool's quick styles in order: an edited list, or the built-in
    /// styles followed by the user's own.
    pub fn quick_styles(&self, tool: Tool) -> Vec<Style> {
        if let Some(list) = self.style_lists.get(tool.name()) {
            return list.clone();
        }
        let mut all = built_in(tool);
        all.extend(self.quick_styles.get(tool.name()).cloned().unwrap_or_default());
        all
    }

    /// Changes a tool's list of quick styles (keeping it from then on).
    pub fn edit_styles(&mut self, tool: Tool, change: impl FnOnce(&mut Vec<Style>)) {
        let mut list = self.quick_styles(tool);
        change(&mut list);
        self.style_lists.insert(tool.name().to_owned(), list);
    }

    pub fn is_favorite(&self, tool: Tool, style: &Style) -> bool {
        self.favorite_styles.get(tool.name()).is_some_and(|f| f.contains(style))
    }

    pub fn toggle_favorite(&mut self, tool: Tool, style: &Style) {
        let list = self.favorite_styles.entry(tool.name().to_owned()).or_default();
        match list.iter().position(|s| s == style) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(style.clone()),
        }
    }

    /// Back to the built-in styles (saved ones are forgotten).
    pub fn reset_styles(&mut self, tool: Tool) {
        self.style_lists.remove(tool.name());
        self.quick_styles.remove(tool.name());
    }

    /// The built-in styles recolored with a palette (stroke, fill and text
    /// colors that are not white or clear take the palette in turn).
    pub fn themed_styles(tool: Tool, palette: &[Rgba]) -> Vec<Style> {
        let recolor = |c: Rgba, i: usize| {
            if !c.is_visible() || (c.r > 240 && c.g > 240 && c.b > 240) {
                c
            } else {
                palette[i % palette.len()].with_alpha(c.a)
            }
        };
        built_in(tool)
            .into_iter()
            .enumerate()
            .map(|(i, s)| Style { stroke: recolor(s.stroke, i), fill: recolor(s.fill, i), text_color: recolor(s.text_color, i + 1), ..s })
            .collect()
    }

    pub fn add_quick_style(&mut self, tool: &str, style: Style) {
        if let Some(list) = self.style_lists.get_mut(tool) {
            list.retain(|s| *s != style);
            list.push(style);
            return;
        }
        let list = self.quick_styles.entry(tool.to_owned()).or_default();
        list.retain(|s| *s != style);
        list.push(style);
        if list.len() > 12 {
            list.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_styles_reorder_delete_favorite_theme_and_reset() {
        let mut s = Settings::default();
        let built = s.quick_styles(Tool::Arrow);
        assert!(built.len() >= 3);
        s.edit_styles(Tool::Arrow, |l| l.swap(0, 1));
        assert_eq!(s.quick_styles(Tool::Arrow)[0], built[1]);
        s.edit_styles(Tool::Arrow, |l| {
            l.remove(0);
        });
        assert_eq!(s.quick_styles(Tool::Arrow).len(), built.len() - 1);
        s.add_quick_style("Arrow", Style { width: 33.0, ..built[0].clone() });
        assert_eq!(s.quick_styles(Tool::Arrow).last().unwrap().width, 33.0, "saved styles join an edited list");
        s.toggle_favorite(Tool::Arrow, &built[2]);
        assert!(s.is_favorite(Tool::Arrow, &built[2]));
        s.toggle_favorite(Tool::Arrow, &built[2]);
        assert!(!s.is_favorite(Tool::Arrow, &built[2]));
        let palette = [Rgba::rgb(1, 2, 3), Rgba::rgb(4, 5, 6)];
        let themed = Settings::themed_styles(Tool::Arrow, &palette);
        assert_eq!(themed[0].stroke, palette[0]);
        assert_eq!(themed[1].stroke, palette[1]);
        s.reset_styles(Tool::Arrow);
        assert_eq!(s.quick_styles(Tool::Arrow), built);
    }

    #[test]
    fn side_bar_width_defaults_clamps_and_round_trips() {
        let legacy: Layout = serde_json::from_str(r#"{"side_bar":true,"effects":false,"tray":true,"labels":true}"#).unwrap();
        assert_eq!(legacy.side_bar_width, SIDE_BAR_DEFAULT_WIDTH);
        assert_eq!(clamp_side_bar_width(120.0), SIDE_BAR_MIN_WIDTH);
        assert_eq!(clamp_side_bar_width(900.0), SIDE_BAR_MAX_WIDTH);
        assert_eq!(clamp_side_bar_width(f64::NAN), SIDE_BAR_DEFAULT_WIDTH);
        assert_eq!(clamp_side_bar_width(360.0), 360.0);
    }

    #[test]
    fn save_folder_is_remembered_and_falls_back_when_gone() {
        let mut s = Settings::default();
        assert_eq!(s.save_folder(), None);
        let here = std::env::temp_dir();
        assert!(s.remember_save_folder(&here.join("capture.png")));
        assert_eq!(s.save_folder(), Some(here.as_path()));
        assert!(!s.remember_save_folder(&here.join("other.jiff")), "same folder is no change");
        assert!(!s.remember_save_folder(Path::new("bare.png")), "a bare name has no folder");
        assert_eq!(s.save_folder(), Some(here.as_path()));
        let gone = here.join("jiffshot-no-such-folder-119");
        assert!(s.remember_save_folder(&gone.join("capture.png")));
        assert_eq!(s.save_folder(), None, "a folder that no longer exists is skipped");
        let json = serde_json::to_value(&s).unwrap();
        let back: Settings = serde_json::from_value(json).unwrap();
        assert_eq!(back.last_save_folder, Some(gone));
    }

    #[test]
    fn default_theme_follows_the_system_when_unset() {
        let settings = Settings::default();
        assert_eq!(settings.theme.as_deref().unwrap_or(DEFAULT_THEME), "System");
        #[cfg(any(windows, target_os = "macos"))]
        assert_eq!(crate::prefs::THEMES.iter().position(|t| *t == DEFAULT_THEME), Some(2));
    }

    #[test]
    fn taskbar_preference_defaults_to_grouped_and_survives_serialization() {
        let legacy: Settings = serde_json::from_str(r#"{"layout":{"labels":false}}"#).unwrap();
        assert!(!legacy.separate_taskbar_windows);
        assert!(!legacy.layout.labels);

        let separate = Settings { separate_taskbar_windows: true, ..legacy };
        let restored: Settings = serde_json::from_value(serde_json::to_value(separate).unwrap()).unwrap();
        assert!(restored.separate_taskbar_windows);
        assert!(!restored.layout.labels);
    }
}
