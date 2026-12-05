//! Cross-platform theme preferences, Omarchy desktop theme parsing, XDG
//! appearance integration, and semantic surface palette derivation.
//!
//! Pure parsing and color-mapping helpers live here (without Linux-only crates)
//! so unit tests run on every platform and shared UI modules can consume the
//! resolved [`Surface`] uniformly.

use crate::ui::dark_blue;

/// Built-in dark color theme preference.
pub const THEME_DARK: &str = "Dark";
/// Built-in light color theme preference.
pub const THEME_LIGHT: &str = "Light";
/// Follow the operating system / desktop portal theme preference.
pub const THEME_SYSTEM: &str = "System";
/// Follow the active Omarchy desktop theme on Linux.
pub const THEME_OMARCHY: &str = "Omarchy";

/// Returns whether `theme` is a valid Color theme preference on the current platform.
#[must_use]
pub fn is_supported_theme(theme: &str) -> bool {
    #[cfg(target_os = "linux")]
    {
        matches!(
            theme,
            THEME_DARK | THEME_LIGHT | THEME_SYSTEM | THEME_OMARCHY
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        matches!(theme, THEME_DARK | THEME_LIGHT | THEME_SYSTEM)
    }
}

/// Cycles to the next Color theme preference for the View menu command.
#[must_use]
pub fn next_theme(current: &str) -> &'static str {
    #[cfg(target_os = "linux")]
    {
        match current {
            THEME_DARK => THEME_LIGHT,
            THEME_LIGHT => THEME_SYSTEM,
            THEME_SYSTEM => THEME_OMARCHY,
            _ => THEME_DARK,
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        match current {
            THEME_DARK => THEME_LIGHT,
            THEME_LIGHT => THEME_SYSTEM,
            _ => THEME_DARK,
        }
    }
}

/// Label for the View menu theme-cycling item.
#[allow(dead_code)]
#[must_use]
pub const fn menu_cycle_label() -> &'static str {
    if cfg!(target_os = "linux") {
        "_Theme: dark / light / system / omarchy"
    } else {
        "_Theme: dark / light / system"
    }
}

/// An opaque sRGB color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const BLACK: Self = Self::new(0x00, 0x00, 0x00);
    pub const WHITE: Self = Self::new(0xFF, 0xFF, 0xFF);
    pub const DARK_INK: Self = Self::new(0x10, 0x14, 0x1C);

    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    #[must_use]
    pub const fn from_argb(argb: u32) -> Self {
        Self {
            r: ((argb >> 16) & 0xFF) as u8,
            g: ((argb >> 8) & 0xFF) as u8,
            b: (argb & 0xFF) as u8,
        }
    }

    #[must_use]
    pub const fn to_argb(self) -> u32 {
        0xFF00_0000 | ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    /// Converts normalized sRGB channels in `0.0..=1.0` (as reported by the XDG
    /// Desktop Portal `org.freedesktop.appearance accent-color` setting).
    /// Values outside `[0.0, 1.0]` or non-finite values indicate no preference.
    #[cfg(any(target_os = "linux", test))]
    #[must_use]
    pub fn from_unit_f64(r: f64, g: f64, b: f64) -> Option<Self> {
        let valid = |v: f64| v.is_finite() && (0.0..=1.0).contains(&v);
        if !(valid(r) && valid(g) && valid(b)) {
            return None;
        }
        Some(Self {
            r: (r * 255.0).round() as u8,
            g: (g * 255.0).round() as u8,
            b: (b * 255.0).round() as u8,
        })
    }

    /// Formats the color as `#RRGGBB`.
    #[cfg(any(target_os = "linux", test))]
    #[must_use]
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// Parses `#RRGGBB`, `RRGGBB`, `#RGB`, `#RRGGBBAA`, `0xRRGGBB`, or `rgb(r, g, b)`.
#[cfg(any(target_os = "linux", test))]
#[must_use]
pub fn parse_color(input: &str) -> Option<Rgb> {
    let trimmed = input.trim();
    if let Some(inner) = trimmed
        .strip_prefix("rgb(")
        .or_else(|| trimmed.strip_prefix("RGB("))
        .and_then(|s| s.strip_suffix(')'))
    {
        let mut parts = inner.split(',').map(|p| p.trim().parse::<u8>().ok());
        let r = parts.next()??;
        let g = parts.next()??;
        let b = parts.next()??;
        if parts.next().is_some() {
            return None;
        }
        return Some(Rgb::new(r, g, b));
    }

    let hex = trimmed
        .strip_prefix('#')
        .or_else(|| trimmed.strip_prefix("0x"))
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);

    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()?;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()?;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()?;
            Some(Rgb::new(r * 17, g * 17, b * 17))
        }
        6 | 8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            if hex.len() == 8 {
                let _ = u8::from_str_radix(&hex[6..8], 16).ok()?;
            }
            Some(Rgb::new(r, g, b))
        }
        _ => None,
    }
}

/// Relative luminance per WCAG 2.1, in `0.0..=1.0`.
#[must_use]
pub fn relative_luminance(color: Rgb) -> f64 {
    fn channel(v: u8) -> f64 {
        let s = f64::from(v) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

/// WCAG contrast ratio between two opaque colors, in `1.0..=21.0`.
#[must_use]
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (light, dark) = if la >= lb { (la, lb) } else { (lb, la) };
    (light + 0.05) / (dark + 0.05)
}

/// Linearly blends `base` toward `target` by `ratio` (clamped to `0.0..=1.0`).
#[must_use]
pub fn mix(base: Rgb, target: Rgb, ratio: f64) -> Rgb {
    let t = ratio.clamp(0.0, 1.0);
    let blend = |a: u8, b: u8| -> u8 {
        (f64::from(a) + (f64::from(b) - f64::from(a)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Rgb::new(
        blend(base.r, target.r),
        blend(base.g, target.g),
        blend(base.b, target.b),
    )
}

/// Picks white or dark ink for foreground text/icons over `background`.
#[must_use]
pub fn contrast_foreground(background: Rgb) -> Rgb {
    if contrast_ratio(Rgb::WHITE, background) >= contrast_ratio(Rgb::DARK_INK, background) {
        Rgb::WHITE
    } else {
        Rgb::DARK_INK
    }
}

/// Nudges `color` toward white (dark surfaces) or black (light surfaces) until
/// it reaches `min_ratio` contrast against `background`.
#[must_use]
pub fn ensure_text_contrast(
    color: Rgb,
    background: Rgb,
    dark_surface: bool,
    min_ratio: f64,
) -> Rgb {
    if contrast_ratio(color, background) >= min_ratio {
        return color;
    }
    let target = if dark_surface { Rgb::WHITE } else { Rgb::BLACK };
    let mut best = color;
    for step in 1..=20 {
        let candidate = mix(color, target, f64::from(step) / 20.0);
        best = candidate;
        if contrast_ratio(candidate, background) >= min_ratio {
            break;
        }
    }
    best
}

/// Preferred color scheme reported by `org.freedesktop.appearance color-scheme`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorSchemePreference {
    #[default]
    NoPreference,
    PreferDark,
    PreferLight,
}

/// Appearance values read from the XDG Desktop Portal Settings interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PortalAppearance {
    pub color_scheme: ColorSchemePreference,
    pub accent_color: Option<Rgb>,
}

/// Active Omarchy desktop theme palette parsed from `colors.toml` (or legacy
/// `alacritty.toml` / `waybar.css` fallbacks).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OmarchyPalette {
    pub name: Option<String>,
    pub dark: bool,
    pub background: Rgb,
    pub foreground: Rgb,
    pub accent: Rgb,
    pub dark_background: Option<Rgb>,
    pub darker_background: Option<Rgb>,
    pub lighter_background: Option<Rgb>,
    pub dark_foreground: Option<Rgb>,
    pub light_foreground: Option<Rgb>,
    pub bright_foreground: Option<Rgb>,
    pub muted: Option<Rgb>,
    pub selection: Option<Rgb>,
    pub active_border: Option<Rgb>,
}

/// Semantic colors for a themed Jiffshot window, editor, Capture window, or dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Surface {
    pub window: u32,
    pub panel: u32,
    pub tray: u32,
    pub card: u32,
    pub hover: u32,
    pub pressed: u32,
    pub border: u32,
    pub divider: u32,
    pub input_border: u32,
    pub strong_border: u32,
    pub text: u32,
    pub secondary_text: u32,
    pub caption: u32,
    pub muted_text: u32,
    pub accent: u32,
    pub accent_hover: u32,
    pub accent_pressed: u32,
    pub accent_text: u32,
    pub accent_foreground: u32,
    pub selection: u32,
    pub backdrop: u32,
}

impl Surface {
    /// Built-in Devolutions DarkBlue (Windows) / Dark / Light surface palette.
    #[must_use]
    pub const fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                window: dark_blue::windows_or(dark_blue::WINDOW, 0xFF1B1C1F),
                panel: dark_blue::windows_or(dark_blue::PANEL, 0xFF232428),
                tray: dark_blue::windows_or(dark_blue::CHROME, 0xFF1F2023),
                card: dark_blue::windows_or(dark_blue::CARD, 0xFF26282C),
                hover: dark_blue::windows_or(dark_blue::HOVER, 0xFF2C2E33),
                pressed: dark_blue::windows_or(0xFF19202B, 0xFF202226),
                border: dark_blue::windows_or(dark_blue::BORDER, 0xFF2E3034),
                divider: dark_blue::windows_or(0xFF262B36, 0xFF2C2E33),
                input_border: dark_blue::windows_or(dark_blue::INPUT_BORDER, 0xFF3A3C40),
                strong_border: dark_blue::windows_or(dark_blue::STRONG_BORDER, 0xFF484C52),
                text: dark_blue::windows_or(dark_blue::TEXT, 0xFFF2F3F5),
                secondary_text: dark_blue::windows_or(dark_blue::SECONDARY_TEXT, 0xFFC8CACE),
                caption: dark_blue::windows_or(dark_blue::SECONDARY_TEXT, 0xFFC0C4CC),
                muted_text: dark_blue::windows_or(dark_blue::MUTED_TEXT, 0xFF8A8F98),
                accent: dark_blue::windows_or(dark_blue::ACCENT, 0xFF2F5DA8),
                accent_hover: dark_blue::windows_or(0xFF1E8CF0, 0xFF3A6EC0),
                accent_pressed: dark_blue::windows_or(0xFF086AC2, 0xFF264D8E),
                accent_text: dark_blue::windows_or(dark_blue::ACCENT_TEXT, 0xFF3D8BFF),
                accent_foreground: 0xFFFFFFFF,
                selection: dark_blue::windows_or(dark_blue::SELECTION, 0xFF284662),
                backdrop: dark_blue::windows_or(dark_blue::CARD, 0xFF26282C),
            }
        } else {
            Self {
                window: 0xFFF6F7F9,
                panel: 0xFFF0F2F5,
                tray: 0xFFF2F2F2,
                card: 0xFFFFFFFF,
                hover: 0xFFF2F4F7,
                pressed: 0xFFE4E7EC,
                border: 0xFFD9DCE3,
                divider: 0xFFEAECF0,
                input_border: 0xFFC6CBD4,
                strong_border: 0xFF98A2B3,
                text: 0xFF101828,
                secondary_text: 0xFF344054,
                caption: 0xFF404040,
                muted_text: 0xFF667085,
                accent: 0xFF0068C3,
                accent_hover: 0xFF0058A6,
                accent_pressed: 0xFF004887,
                accent_text: 0xFF0068C3,
                accent_foreground: 0xFFFFFFFF,
                selection: 0xFFDCEEFF,
                backdrop: 0xFFE8EAED,
            }
        }
    }

    /// Standard dark or light surface tinted with a desktop portal `accent` color.
    #[must_use]
    pub fn with_accent(dark: bool, accent: Rgb) -> Self {
        let mut s = Self::for_theme(dark);
        let window_rgb = Rgb::from_argb(s.window);
        let panel_rgb = Rgb::from_argb(s.panel);
        let (accent_hover, accent_pressed, selection) = if dark {
            (
                mix(accent, Rgb::WHITE, 0.14),
                mix(accent, Rgb::BLACK, 0.18),
                mix(window_rgb, accent, 0.28),
            )
        } else {
            (
                mix(accent, Rgb::BLACK, 0.12),
                mix(accent, Rgb::BLACK, 0.24),
                mix(window_rgb, accent, 0.16),
            )
        };
        let accent_text = ensure_text_contrast(accent, panel_rgb, dark, 4.5);
        s.accent = accent.to_argb();
        s.accent_hover = accent_hover.to_argb();
        s.accent_pressed = accent_pressed.to_argb();
        s.accent_text = accent_text.to_argb();
        s.accent_foreground = contrast_foreground(accent).to_argb();
        s.selection = selection.to_argb();
        s
    }

    /// Maps an [`OmarchyPalette`] to Jiffshot's full semantic [`Surface`] hierarchy.
    #[must_use]
    pub fn from_omarchy(palette: &OmarchyPalette) -> Self {
        let bg = palette.background;
        let fg = palette.foreground;
        let accent = palette.accent;
        let dark = palette.dark;

        if dark {
            let panel = palette
                .lighter_background
                .filter(|&c| c != bg && relative_luminance(c) <= 0.35)
                .unwrap_or_else(|| mix(bg, fg, 0.06));
            let tray = palette
                .dark_background
                .or(palette.darker_background)
                .filter(|&c| c != bg)
                .unwrap_or_else(|| mix(bg, Rgb::BLACK, 0.18));
            let card = {
                let derived = mix(panel, fg, 0.05);
                if derived == bg {
                    mix(bg, Rgb::WHITE, 0.08)
                } else {
                    derived
                }
            };
            let hover = mix(card, fg, 0.08);
            let pressed = palette
                .darker_background
                .filter(|&c| c != bg)
                .unwrap_or_else(|| mix(bg, Rgb::BLACK, 0.22));
            let border = mix(bg, fg, 0.16);
            let divider = mix(bg, fg, 0.12);
            let input_border = mix(bg, fg, 0.24);
            let strong_border = palette
                .active_border
                .map(|b| mix(bg, b, 0.55))
                .unwrap_or_else(|| mix(bg, fg, 0.36));

            let primary_text =
                ensure_text_contrast(palette.bright_foreground.unwrap_or(fg), bg, true, 7.0);
            let secondary_text = ensure_text_contrast(
                palette
                    .light_foreground
                    .unwrap_or_else(|| mix(fg, bg, 0.16)),
                panel,
                true,
                4.5,
            );
            let caption = ensure_text_contrast(mix(fg, bg, 0.20), panel, true, 4.5);
            let muted_candidate = palette
                .muted
                .filter(|&m| contrast_ratio(m, panel) >= 3.2)
                .unwrap_or_else(|| mix(fg, bg, 0.36));
            let muted_text = ensure_text_contrast(muted_candidate, panel, true, 3.2);

            let accent_hover = mix(accent, Rgb::WHITE, 0.14);
            let accent_pressed = mix(accent, Rgb::BLACK, 0.18);
            let accent_text = ensure_text_contrast(accent, panel, true, 4.5);
            let accent_foreground = contrast_foreground(accent);
            let selection = palette
                .selection
                .filter(|&sel| sel != bg && relative_luminance(sel) <= 0.45)
                .unwrap_or_else(|| mix(bg, accent, 0.26));

            Self {
                window: bg.to_argb(),
                panel: panel.to_argb(),
                tray: tray.to_argb(),
                card: card.to_argb(),
                hover: hover.to_argb(),
                pressed: pressed.to_argb(),
                border: border.to_argb(),
                divider: divider.to_argb(),
                input_border: input_border.to_argb(),
                strong_border: strong_border.to_argb(),
                text: primary_text.to_argb(),
                secondary_text: secondary_text.to_argb(),
                caption: caption.to_argb(),
                muted_text: muted_text.to_argb(),
                accent: accent.to_argb(),
                accent_hover: accent_hover.to_argb(),
                accent_pressed: accent_pressed.to_argb(),
                accent_text: accent_text.to_argb(),
                accent_foreground: accent_foreground.to_argb(),
                selection: selection.to_argb(),
                backdrop: card.to_argb(),
            }
        } else {
            let near_white = relative_luminance(bg) > 0.94;
            let panel = palette
                .dark_background
                .filter(|&c| c != bg && relative_luminance(c) >= 0.72)
                .unwrap_or_else(|| mix(bg, fg, 0.04));
            let tray = palette
                .darker_background
                .filter(|&c| c != bg && relative_luminance(c) >= 0.68)
                .unwrap_or_else(|| mix(bg, fg, 0.06));
            let card = palette
                .lighter_background
                .filter(|&c| c != bg)
                .unwrap_or_else(|| {
                    if near_white {
                        mix(bg, fg, 0.025)
                    } else {
                        let lifted = mix(bg, Rgb::WHITE, 0.65);
                        if lifted == bg {
                            mix(bg, fg, 0.03)
                        } else {
                            lifted
                        }
                    }
                });
            let hover = mix(bg, fg, 0.07);
            let pressed = mix(bg, fg, 0.13);
            let border = mix(bg, fg, 0.16);
            let divider = mix(bg, fg, 0.10);
            let input_border = mix(bg, fg, 0.24);
            let strong_border = palette
                .active_border
                .map(|b| mix(bg, b, 0.55))
                .unwrap_or_else(|| mix(bg, fg, 0.36));

            let primary_text =
                ensure_text_contrast(palette.dark_foreground.unwrap_or(fg), bg, false, 7.0);
            let secondary_text = ensure_text_contrast(mix(fg, bg, 0.16), panel, false, 4.5);
            let caption = ensure_text_contrast(mix(fg, bg, 0.20), panel, false, 4.5);
            let muted_candidate = palette
                .muted
                .filter(|&m| contrast_ratio(m, panel) >= 3.2)
                .unwrap_or_else(|| mix(fg, bg, 0.36));
            let muted_text = ensure_text_contrast(muted_candidate, panel, false, 3.2);

            let accent_hover = mix(accent, Rgb::BLACK, 0.12);
            let accent_pressed = mix(accent, Rgb::BLACK, 0.24);
            let accent_text = ensure_text_contrast(accent, panel, false, 4.5);
            let accent_foreground = contrast_foreground(accent);
            let selection = palette
                .selection
                .filter(|&sel| sel != bg && relative_luminance(sel) >= 0.55)
                .unwrap_or_else(|| mix(bg, accent, 0.18));
            let backdrop = mix(bg, fg, 0.07);

            Self {
                window: bg.to_argb(),
                panel: panel.to_argb(),
                tray: tray.to_argb(),
                card: card.to_argb(),
                hover: hover.to_argb(),
                pressed: pressed.to_argb(),
                border: border.to_argb(),
                divider: divider.to_argb(),
                input_border: input_border.to_argb(),
                strong_border: strong_border.to_argb(),
                text: primary_text.to_argb(),
                secondary_text: secondary_text.to_argb(),
                caption: caption.to_argb(),
                muted_text: muted_text.to_argb(),
                accent: accent.to_argb(),
                accent_hover: accent_hover.to_argb(),
                accent_pressed: accent_pressed.to_argb(),
                accent_text: accent_text.to_argb(),
                accent_foreground: accent_foreground.to_argb(),
                selection: selection.to_argb(),
                backdrop: backdrop.to_argb(),
            }
        }
    }
}

/// Platform-independent mirror of `rustolonia::ThemeVariant`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestedVariant {
    Default,
    Light,
    Dark,
}

/// Resolved runtime theme state applied across all Jiffshot windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedTheme {
    pub dark: bool,
    pub variant: RequestedVariant,
    pub custom_palette: bool,
    pub surface: Surface,
}

impl ResolvedTheme {
    /// Default dark or light theme without desktop overrides.
    #[must_use]
    pub const fn standard(dark: bool) -> Self {
        Self {
            dark,
            variant: if dark {
                RequestedVariant::Dark
            } else {
                RequestedVariant::Light
            },
            custom_palette: false,
            surface: Surface::for_theme(dark),
        }
    }
}

/// Resolves the effective Jiffshot theme from the user's saved preference,
/// XDG portal appearance, active Omarchy palette, and Avalonia's fallback polarity.
#[must_use]
pub fn resolve_theme(
    preference: &str,
    portal: PortalAppearance,
    omarchy: Option<&OmarchyPalette>,
    fallback_dark: bool,
) -> ResolvedTheme {
    match preference {
        THEME_LIGHT => ResolvedTheme {
            dark: false,
            variant: RequestedVariant::Light,
            custom_palette: false,
            surface: Surface::for_theme(false),
        },
        THEME_DARK => ResolvedTheme {
            dark: true,
            variant: RequestedVariant::Dark,
            custom_palette: false,
            surface: Surface::for_theme(true),
        },
        THEME_OMARCHY => {
            if let Some(palette) = omarchy {
                ResolvedTheme {
                    dark: palette.dark,
                    variant: if palette.dark {
                        RequestedVariant::Dark
                    } else {
                        RequestedVariant::Light
                    },
                    custom_palette: true,
                    surface: Surface::from_omarchy(palette),
                }
            } else {
                resolve_system(portal, fallback_dark)
            }
        }
        _ => resolve_system(portal, fallback_dark),
    }
}

fn resolve_system(portal: PortalAppearance, fallback_dark: bool) -> ResolvedTheme {
    let (dark, variant) = match portal.color_scheme {
        ColorSchemePreference::PreferDark => (true, RequestedVariant::Dark),
        ColorSchemePreference::PreferLight => (false, RequestedVariant::Light),
        ColorSchemePreference::NoPreference => (fallback_dark, RequestedVariant::Default),
    };
    let (custom_palette, surface) = match portal.accent_color {
        Some(accent) => (true, Surface::with_accent(dark, accent)),
        None => (false, Surface::for_theme(dark)),
    };
    ResolvedTheme {
        dark,
        variant,
        custom_palette,
        surface,
    }
}

// ---- Omarchy file parsing & discovery --------------------------------------

#[cfg(any(target_os = "linux", test))]
mod omarchy_io {
    use super::*;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    /// Strips a trailing `# ...` comment outside single or double quotes.
    fn strip_toml_comment(line: &str) -> &str {
        let mut in_single = false;
        let mut in_double = false;
        let mut escaped = false;
        for (idx, ch) in line.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            match ch {
                '\\' if in_double => escaped = true,
                '"' if !in_single => in_double = !in_double,
                '\'' if !in_double => in_single = !in_single,
                '#' if !in_single && !in_double => return &line[..idx],
                _ => {}
            }
        }
        line
    }

    fn unquote_toml_value(raw: &str) -> &str {
        let trimmed = raw.trim();
        if trimmed.len() >= 2
            && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
                || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
        {
            &trimmed[1..trimmed.len() - 1]
        } else {
            trimmed
        }
    }

    fn first_color(map: &HashMap<String, String>, keys: &[&str]) -> Option<Rgb> {
        keys.iter()
            .find_map(|key| map.get(*key).and_then(|v| parse_color(v)))
    }

    /// Parses an Omarchy `colors.toml` (both Omarchy 3.x and 4.x/4.5 formats).
    #[must_use]
    pub fn parse_colors_toml(contents: &str, light_mode_marker: bool) -> Option<OmarchyPalette> {
        let mut values = HashMap::<String, String>::new();
        for raw_line in contents.lines() {
            let line = strip_toml_comment(raw_line).trim();
            if line.is_empty() || line.starts_with('[') {
                continue;
            }
            let Some((key, val)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim().to_ascii_lowercase();
            let val = unquote_toml_value(val).trim().to_owned();
            if !key.is_empty() && !val.is_empty() {
                values.insert(key, val);
            }
        }

        let background = first_color(&values, &["background", "bg", "color0"])?;
        let foreground = first_color(
            &values,
            &["foreground", "fg", "bright_foreground", "color7", "color15"],
        )?;
        let dark = match values.get("mode").map(|s| s.to_ascii_lowercase()) {
            Some(ref mode) if mode == "light" => false,
            Some(ref mode) if mode == "dark" => true,
            _ if light_mode_marker => false,
            _ => relative_luminance(background) <= 0.5,
        };

        let default_accent = Rgb::from_argb(Surface::for_theme(dark).accent);
        let accent = first_color(
            &values,
            &[
                "accent",
                "active_tab_background",
                "active_border_color",
                "color4",
                "blue",
                "color6",
                "cyan",
                "color12",
            ],
        )
        .unwrap_or(default_accent);

        Some(OmarchyPalette {
            name: None,
            dark,
            background,
            foreground,
            accent,
            dark_background: first_color(&values, &["dark_background", "dark_bg"]),
            darker_background: first_color(&values, &["darker_background", "darker_bg"]),
            lighter_background: first_color(&values, &["lighter_background", "lighter_bg"]),
            dark_foreground: first_color(&values, &["dark_foreground", "dark_fg"]),
            light_foreground: first_color(&values, &["light_foreground", "light_fg"]),
            bright_foreground: first_color(&values, &["bright_foreground", "bright_fg", "color15"]),
            muted: first_color(&values, &["muted", "color8"]),
            selection: first_color(&values, &["selection", "selection_background"]),
            active_border: first_color(&values, &["active_border_color"]),
        })
    }

    /// Fallback parser for legacy Omarchy themes that only ship `alacritty.toml`.
    #[must_use]
    pub fn parse_alacritty_toml(contents: &str, light_mode_marker: bool) -> Option<OmarchyPalette> {
        let mut section = String::new();
        let mut values = HashMap::<String, String>::new();
        for raw_line in contents.lines() {
            let line = strip_toml_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(header) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                section = header.trim().to_ascii_lowercase();
                continue;
            }
            let Some((key, val)) = line.split_once('=') else {
                continue;
            };
            let full_key = if section.is_empty() {
                key.trim().to_ascii_lowercase()
            } else {
                format!("{section}.{}", key.trim().to_ascii_lowercase())
            };
            let val = unquote_toml_value(val).trim().to_owned();
            if !val.is_empty() {
                values.insert(full_key, val);
            }
        }

        let background = first_color(
            &values,
            &["colors.primary.background", "colors.normal.black"],
        )?;
        let foreground = first_color(
            &values,
            &["colors.primary.foreground", "colors.normal.white"],
        )?;
        let dark = if light_mode_marker {
            false
        } else {
            relative_luminance(background) <= 0.5
        };
        let default_accent = Rgb::from_argb(Surface::for_theme(dark).accent);
        let accent = first_color(
            &values,
            &[
                "colors.normal.blue",
                "colors.bright.blue",
                "colors.normal.cyan",
                "colors.cursor.cursor",
            ],
        )
        .unwrap_or(default_accent);

        Some(OmarchyPalette {
            name: None,
            dark,
            background,
            foreground,
            accent,
            dark_background: None,
            darker_background: None,
            lighter_background: None,
            dark_foreground: None,
            light_foreground: None,
            bright_foreground: first_color(&values, &["colors.bright.white"]),
            muted: first_color(&values, &["colors.bright.black"]),
            selection: first_color(&values, &["colors.selection.background"]),
            active_border: None,
        })
    }

    /// Fallback parser for themes exposing GTK/Waybar `@define-color` rules.
    #[must_use]
    pub fn parse_waybar_css(contents: &str, light_mode_marker: bool) -> Option<OmarchyPalette> {
        let mut values = HashMap::<String, String>::new();
        for line in contents.lines() {
            let trimmed = line.trim();
            let Some(rest) = trimmed.strip_prefix("@define-color") else {
                continue;
            };
            let rest = rest.trim().trim_end_matches(';').trim();
            let mut parts = rest.split_whitespace();
            let Some(name) = parts.next() else { continue };
            let value = parts.collect::<Vec<_>>().join(" ");
            if !value.is_empty() {
                values.insert(name.to_ascii_lowercase(), value);
            }
        }

        let background = first_color(&values, &["background", "bg", "base"])?;
        let foreground = first_color(&values, &["foreground", "fg", "text"])?;
        let dark = if light_mode_marker {
            false
        } else {
            relative_luminance(background) <= 0.5
        };
        let default_accent = Rgb::from_argb(Surface::for_theme(dark).accent);
        let accent = first_color(&values, &["accent", "active", "blue", "primary"])
            .unwrap_or(default_accent);

        Some(OmarchyPalette {
            name: None,
            dark,
            background,
            foreground,
            accent,
            dark_background: None,
            darker_background: None,
            lighter_background: None,
            dark_foreground: None,
            light_foreground: None,
            bright_foreground: None,
            muted: first_color(&values, &["muted", "subtext"]),
            selection: first_color(&values, &["selection"]),
            active_border: first_color(&values, &["border"]),
        })
    }

    fn read_theme_name(theme_dir: &Path) -> Option<String> {
        if let Some(parent) = theme_dir.parent() {
            if let Ok(raw) = std::fs::read_to_string(parent.join("theme.name")) {
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
            }
        }
        let resolved = std::fs::canonicalize(theme_dir).unwrap_or_else(|_| theme_dir.to_path_buf());
        resolved
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty() && *name != "theme")
            .map(str::to_owned)
    }

    /// Loads an [`OmarchyPalette`] from a single Omarchy theme directory.
    #[must_use]
    pub fn load_omarchy_from_dir(dir: &Path) -> Option<OmarchyPalette> {
        if !dir.is_dir() {
            return None;
        }
        let light_marker = dir.join("light.mode").exists();
        let mut palette = std::fs::read_to_string(dir.join("colors.toml"))
            .ok()
            .and_then(|s| parse_colors_toml(&s, light_marker))
            .or_else(|| {
                std::fs::read_to_string(dir.join("alacritty.toml"))
                    .ok()
                    .and_then(|s| parse_alacritty_toml(&s, light_marker))
            })
            .or_else(|| {
                std::fs::read_to_string(dir.join("waybar.css"))
                    .ok()
                    .and_then(|s| parse_waybar_css(&s, light_marker))
            })?;
        palette.name = read_theme_name(dir);
        Some(palette)
    }

    /// Returns the candidate `omarchy/current` parent directories in priority order:
    /// 1. `$XDG_STATE_HOME/omarchy/current` (or `~/.local/state/omarchy/current`, Omarchy 4.x/4.5)
    /// 2. `$XDG_CONFIG_HOME/omarchy/current` (or `~/.config/omarchy/current`, Omarchy 3.x / legacy)
    #[must_use]
    pub fn omarchy_current_dirs(
        xdg_state_home: Option<&Path>,
        xdg_config_home: Option<&Path>,
        home: Option<&Path>,
    ) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        if let Some(state) = xdg_state_home
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .or_else(|| home.map(|h| h.join(".local").join("state")))
        {
            dirs.push(state.join("omarchy").join("current"));
        }
        if let Some(config) = xdg_config_home
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .or_else(|| home.map(|h| h.join(".config")))
        {
            let candidate = config.join("omarchy").join("current");
            if !dirs.contains(&candidate) {
                dirs.push(candidate);
            }
        }
        dirs
    }

    fn theme_dir_mtime(current_dir: &Path) -> Option<SystemTime> {
        let theme_dir = current_dir.join("theme");
        let candidates = [
            current_dir.join("theme.name"),
            theme_dir.join("colors.toml"),
            theme_dir.join("alacritty.toml"),
            theme_dir.join("waybar.css"),
            theme_dir.join("light.mode"),
            theme_dir,
        ];
        candidates
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok()?.modified().ok())
            .max()
    }

    /// Loads the active Omarchy theme from XDG state/config directories, preferring
    /// the most recently updated active theme when both Omarchy 4.x (`state`) and
    /// legacy (`config`) directories exist.
    #[must_use]
    pub fn load_omarchy_from_roots(
        xdg_state_home: Option<&Path>,
        xdg_config_home: Option<&Path>,
        home: Option<&Path>,
        system_themes_dir: Option<&Path>,
    ) -> Option<OmarchyPalette> {
        let current_dirs = omarchy_current_dirs(xdg_state_home, xdg_config_home, home);

        let mut loaded: Vec<(usize, Option<SystemTime>, OmarchyPalette)> = Vec::new();
        for (priority, current) in current_dirs.iter().enumerate() {
            let theme_dir = current.join("theme");
            if let Some(palette) = load_omarchy_from_dir(&theme_dir) {
                loaded.push((priority, theme_dir_mtime(current), palette));
            }
        }

        if !loaded.is_empty() {
            // Prefer the newest mtime; break ties in favor of lower priority index
            // (Omarchy 4.x state dir before legacy config dir).
            loaded.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            return Some(loaded.remove(0).2);
        }

        // Fallback: if `current/theme.name` exists without `current/theme/`, look up
        // the named theme under user and system themes directories.
        let theme_name = current_dirs.iter().find_map(|current| {
            std::fs::read_to_string(current.join("theme.name"))
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty() && !s.contains('/') && !s.contains('\\') && s != "..")
        })?;

        let mut theme_roots = Vec::new();
        if let Some(config) = xdg_config_home
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .or_else(|| home.map(|h| h.join(".config")))
        {
            theme_roots.push(config.join("omarchy").join("themes"));
        }
        if let Some(sys) = system_themes_dir {
            theme_roots.push(sys.to_path_buf());
        }

        for root in theme_roots {
            if let Some(mut palette) = load_omarchy_from_dir(&root.join(&theme_name)) {
                palette.name = Some(theme_name);
                return Some(palette);
            }
        }
        None
    }
}

#[cfg(target_os = "linux")]
pub use omarchy_io::{load_omarchy_from_roots, omarchy_current_dirs};

#[cfg(test)]
mod tests {
    use super::omarchy_io::*;
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "jiffshot-desktop-theme-{label}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp theme dir");
        dir
    }

    #[test]
    fn parses_hex_and_rgb_colors() {
        assert_eq!(parse_color("#7aa2f7"), Some(Rgb::new(0x7A, 0xA2, 0xF7)));
        assert_eq!(parse_color("  #ABC  "), Some(Rgb::new(0xAA, 0xBB, 0xCC)));
        assert_eq!(parse_color("0x1A1B26"), Some(Rgb::new(0x1A, 0x1B, 0x26)));
        assert_eq!(parse_color("#1A1B26CC"), Some(Rgb::new(0x1A, 0x1B, 0x26)));
        assert_eq!(
            parse_color("rgb(122, 162, 247)"),
            Some(Rgb::new(122, 162, 247))
        );
        assert_eq!(parse_color("#GGGGGG"), None);
        assert_eq!(parse_color("rgb(300, 0, 0)"), None);
        assert_eq!(parse_color(""), None);
    }

    #[test]
    fn converts_portal_unit_accent_colors_and_rejects_out_of_range() {
        let color = Rgb::from_unit_f64(0.0, 0.5, 1.0).expect("valid unit RGB");
        assert_eq!(color, Rgb::new(0, 128, 255));
        assert_eq!(color.to_hex(), "#0080FF");
        assert_eq!(Rgb::from_unit_f64(-0.1, 0.5, 0.5), None);
        assert_eq!(Rgb::from_unit_f64(0.5, 1.2, 0.5), None);
        assert_eq!(Rgb::from_unit_f64(f64::NAN, 0.5, 0.5), None);
    }

    #[test]
    fn parses_omarchy_v4_colors_toml_with_comments_and_semantic_keys() {
        let toml = r##"
# Tokyo Night
mode = "dark"
accent = "#7aa2f7" # inline comment after quoted hex
selection = "#292e42"
muted = "#565f89"
background = "#1a1b26"
dark_background = "#13141c"
lighter_background = "#24283b"
foreground = "#a9b1d6"
bright_foreground = "#c0caf5"
"##;
        let palette = parse_colors_toml(toml, false).expect("parse Tokyo Night colors.toml");
        assert!(palette.dark);
        assert_eq!(palette.accent, Rgb::new(0x7A, 0xA2, 0xF7));
        assert_eq!(palette.background, Rgb::new(0x1A, 0x1B, 0x26));
        assert_eq!(palette.foreground, Rgb::new(0xA9, 0xB1, 0xD6));
        assert_eq!(palette.dark_background, Some(Rgb::new(0x13, 0x14, 0x1C)));
        assert_eq!(palette.lighter_background, Some(Rgb::new(0x24, 0x28, 0x3B)));
        assert_eq!(palette.selection, Some(Rgb::new(0x29, 0x2E, 0x42)));
    }

    #[test]
    fn parses_omarchy_v3_colors_toml_and_light_mode_marker() {
        let toml = r##"
accent = "#1e66f5"
foreground = "#4c4f69"
background = "#eff1f5"
color0 = "#bcc0cc"
color8 = "#6c6f85"
"##;
        let by_luminance = parse_colors_toml(toml, false).expect("parse light palette");
        assert!(
            !by_luminance.dark,
            "light background should infer light mode"
        );
        assert_eq!(by_luminance.accent, Rgb::new(0x1E, 0x66, 0xF5));

        let dark_bg_with_marker = r##"
accent = "#88c0d0"
foreground = "#eceff4"
background = "#2e3440"
"##;
        let forced_light = parse_colors_toml(dark_bg_with_marker, true).expect("parse marker");
        assert!(
            !forced_light.dark,
            "light.mode marker should select light mode"
        );

        let explicit_dark_wins = r##"
mode = "dark"
accent = "#88c0d0"
foreground = "#4c4f69"
background = "#eff1f5"
"##;
        let parsed = parse_colors_toml(explicit_dark_wins, true).expect("parse explicit mode");
        assert!(parsed.dark, "explicit mode = \"dark\" takes precedence");
    }

    #[test]
    fn parses_alacritty_and_waybar_fallbacks() {
        let alacritty = r##"
[colors.primary]
background = '#2e3440'
foreground = '#d8dee9'

[colors.normal]
blue = '#81a1c1'
"##;
        let p = parse_alacritty_toml(alacritty, false).expect("parse alacritty fallback");
        assert!(p.dark);
        assert_eq!(p.background, Rgb::new(0x2E, 0x34, 0x40));
        assert_eq!(p.foreground, Rgb::new(0xD8, 0xDE, 0xE9));
        assert_eq!(p.accent, Rgb::new(0x81, 0xA1, 0xC1));

        let waybar = r##"
@define-color background #1e1e2e;
@define-color foreground #cdd6f4;
@define-color accent #cba6f7;
"##;
        let w = parse_waybar_css(waybar, false).expect("parse waybar fallback");
        assert!(w.dark);
        assert_eq!(w.accent, Rgb::new(0xCB, 0xA6, 0xF7));
    }

    #[test]
    fn maps_omarchy_dark_and_light_palettes_with_readable_contrast() {
        // Nord has a bright pastel cyan accent (#88C0D0); accent_foreground must stay legible.
        let nord = parse_colors_toml(
            r##"
mode = "dark"
accent = "#88c0d0"
background = "#2e3440"
foreground = "#d8dee9"
"##,
            false,
        )
        .expect("parse Nord");
        let surface = Surface::from_omarchy(&nord);
        assert_eq!(surface.window, 0xFF2E3440);
        assert_eq!(surface.accent, 0xFF88C0D0);
        assert_ne!(surface.window, surface.panel);
        assert_ne!(surface.window, surface.card);
        assert!(
            contrast_ratio(
                Rgb::from_argb(surface.accent_foreground),
                Rgb::from_argb(surface.accent),
            ) >= 4.5,
            "accent foreground should have >= 4.5:1 contrast on Nord cyan"
        );
        assert!(
            contrast_ratio(Rgb::from_argb(surface.text), Rgb::from_argb(surface.window),) >= 7.0
        );
        assert!(
            contrast_ratio(
                Rgb::from_argb(surface.accent_text),
                Rgb::from_argb(surface.panel),
            ) >= 4.5
        );

        // Pure-white light theme still maintains distinct window/panel/card layers.
        let pure_light = parse_colors_toml(
            r##"
mode = "light"
accent = "#d79921"
background = "#ffffff"
foreground = "#1d2021"
"##,
            false,
        )
        .expect("parse pure light");
        let light_surface = Surface::from_omarchy(&pure_light);
        assert_ne!(light_surface.window, light_surface.panel);
        assert_ne!(light_surface.window, light_surface.card);
        assert!(
            contrast_ratio(
                Rgb::from_argb(light_surface.accent_text),
                Rgb::from_argb(light_surface.panel),
            ) >= 4.5
        );
    }

    #[test]
    fn resolves_system_portal_and_omarchy_fallback() {
        let portal = PortalAppearance {
            color_scheme: ColorSchemePreference::PreferLight,
            accent_color: Some(Rgb::new(0xE0, 0x5A, 0x47)),
        };

        // System picks up portal color-scheme and accent color.
        let system = resolve_theme(THEME_SYSTEM, portal, None, true);
        assert!(!system.dark);
        assert_eq!(system.variant, RequestedVariant::Light);
        assert!(system.custom_palette);
        assert_eq!(system.surface.accent, 0xFFE05A47);

        let dark_portal = PortalAppearance {
            color_scheme: ColorSchemePreference::PreferDark,
            accent_color: None,
        };
        let system_dark = resolve_theme(THEME_SYSTEM, dark_portal, None, false);
        assert!(system_dark.dark);
        assert_eq!(system_dark.variant, RequestedVariant::Dark);
        assert!(!system_dark.custom_palette);

        // Dark ignores portal color-scheme and accent.
        let dark = resolve_theme(THEME_DARK, portal, None, false);
        assert!(dark.dark);
        assert_eq!(dark.variant, RequestedVariant::Dark);
        assert!(!dark.custom_palette);
        assert_eq!(dark.surface, Surface::for_theme(true));

        // Omarchy without files falls back cleanly to System.
        let omarchy_missing = resolve_theme(THEME_OMARCHY, portal, None, true);
        assert_eq!(omarchy_missing, system);

        // Omarchy with an active theme applies its palette and polarity.
        let tokyo = parse_colors_toml(
            r##"
mode = "dark"
accent = "#7aa2f7"
background = "#1a1b26"
foreground = "#a9b1d6"
"##,
            false,
        )
        .expect("parse Tokyo Night");
        let omarchy_active = resolve_theme(THEME_OMARCHY, portal, Some(&tokyo), false);
        assert!(omarchy_active.dark);
        assert_eq!(omarchy_active.variant, RequestedVariant::Dark);
        assert!(omarchy_active.custom_palette);
        assert_eq!(omarchy_active.surface.window, 0xFF1A1B26);
        assert_eq!(omarchy_active.surface.accent, 0xFF7AA2F7);
    }

    #[test]
    fn loads_omarchy_from_state_and_config_roots() {
        let root = temp_dir("roots");
        let state = root.join("state");
        let config = root.join("config");
        let theme_dir = state.join("omarchy").join("current").join("theme");
        std::fs::create_dir_all(&theme_dir).unwrap();
        std::fs::write(
            state.join("omarchy").join("current").join("theme.name"),
            "nord\n",
        )
        .unwrap();
        std::fs::write(
            theme_dir.join("colors.toml"),
            "accent = \"#88c0d0\"\nbackground = \"#2e3440\"\nforeground = \"#d8dee9\"\n",
        )
        .unwrap();

        let loaded = load_omarchy_from_roots(Some(&state), Some(&config), None, None)
            .expect("load active theme from XDG_STATE_HOME");
        assert_eq!(loaded.name.as_deref(), Some("nord"));
        assert_eq!(loaded.accent, Rgb::new(0x88, 0xC0, 0xD0));

        // Fallback via theme.name into user themes directory when current/theme is absent.
        let root2 = temp_dir("named-fallback");
        let cfg2 = root2.join("config");
        std::fs::create_dir_all(cfg2.join("omarchy").join("current")).unwrap();
        std::fs::write(
            cfg2.join("omarchy").join("current").join("theme.name"),
            "catppuccin-latte",
        )
        .unwrap();
        let named_dir = cfg2.join("omarchy").join("themes").join("catppuccin-latte");
        std::fs::create_dir_all(&named_dir).unwrap();
        std::fs::write(named_dir.join("light.mode"), "").unwrap();
        std::fs::write(
            named_dir.join("colors.toml"),
            "accent = \"#1e66f5\"\nbackground = \"#eff1f5\"\nforeground = \"#4c4f69\"\n",
        )
        .unwrap();

        let fallback = load_omarchy_from_roots(None, Some(&cfg2), None, None)
            .expect("load named theme fallback");
        assert_eq!(fallback.name.as_deref(), Some("catppuccin-latte"));
        assert!(!fallback.dark);

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&root2);
    }

    #[test]
    fn cycles_themes_predictably() {
        assert_eq!(next_theme(THEME_DARK), THEME_LIGHT);
        assert_eq!(next_theme(THEME_LIGHT), THEME_SYSTEM);
        #[cfg(target_os = "linux")]
        {
            assert!(is_supported_theme(THEME_OMARCHY));
            assert_eq!(next_theme(THEME_SYSTEM), THEME_OMARCHY);
            assert_eq!(next_theme(THEME_OMARCHY), THEME_DARK);
        }
        #[cfg(not(target_os = "linux"))]
        {
            assert!(!is_supported_theme(THEME_OMARCHY));
            assert_eq!(next_theme(THEME_SYSTEM), THEME_DARK);
        }
    }
}
