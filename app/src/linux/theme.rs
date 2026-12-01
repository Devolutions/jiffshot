//! Linux desktop theme discovery and live reloading:
//!
//! - Reads the active Omarchy theme (`colors.toml` / `light.mode`, with
//!   `alacritty.toml` and `waybar.css` fallbacks) from `$XDG_STATE_HOME/omarchy/current/theme`
//!   (Omarchy 4.x) and `$XDG_CONFIG_HOME/omarchy/current/theme` (Omarchy 3.x).
//! - Queries and watches the XDG Desktop Portal Settings interface
//!   (`org.freedesktop.appearance` `color-scheme` and `accent-color`) for the
//!   "System" theme and as fallback when Omarchy files are unavailable.
//! - Watches active Omarchy theme files in the background and exposes [`reload`]
//!   for `jiffshot-cli theme reload` (usable from `~/.config/omarchy/hooks/theme-set.d/`).

use crate::desktop_theme::{
    load_omarchy_from_roots, omarchy_current_dirs, resolve_theme, ColorSchemePreference,
    OmarchyPalette, PortalAppearance, ResolvedTheme, Rgb, THEME_SYSTEM,
};
use ashpd::desktop::settings::{
    ColorScheme, Settings, ACCENT_COLOR_SCHEME_KEY, APPEARANCE_NAMESPACE, COLOR_SCHEME_KEY,
};
use futures_lite::future;
use futures_util::StreamExt;
use parking_lot::{Mutex, RwLock};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

const PORTAL_INIT_TIMEOUT: Duration = Duration::from_millis(400);
const OMARCHY_POLL_ACTIVE: Duration = Duration::from_secs(1);
const OMARCHY_POLL_IDLE: Duration = Duration::from_secs(2);
const SYSTEM_OMARCHY_THEMES: &str = "/usr/share/omarchy/themes";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct DesktopSnapshot {
    portal: PortalAppearance,
    omarchy: Option<OmarchyPalette>,
}

type RefreshHook = Box<dyn Fn() + Send + Sync>;

static SNAPSHOT: RwLock<DesktopSnapshot> = RwLock::new(DesktopSnapshot {
    portal: PortalAppearance {
        color_scheme: ColorSchemePreference::NoPreference,
        accent_color: None,
    },
    omarchy: None,
});
static INITIALIZED: AtomicBool = AtomicBool::new(false);
static WATCHERS_STARTED: AtomicBool = AtomicBool::new(false);
static ACTIVE_PREFERENCE: RwLock<Option<String>> = RwLock::new(None);
static REFRESH_HOOK: Mutex<Option<RefreshHook>> = Mutex::new(None);

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn read_omarchy_now() -> Option<OmarchyPalette> {
    let state = env_path("XDG_STATE_HOME");
    let config = env_path("XDG_CONFIG_HOME");
    let home = dirs::home_dir();
    load_omarchy_from_roots(
        state.as_deref(),
        config.as_deref(),
        home.as_deref(),
        Some(Path::new(SYSTEM_OMARCHY_THEMES)),
    )
}

fn map_color_scheme(scheme: ColorScheme) -> ColorSchemePreference {
    match scheme {
        ColorScheme::PreferDark => ColorSchemePreference::PreferDark,
        ColorScheme::PreferLight => ColorSchemePreference::PreferLight,
        ColorScheme::NoPreference => ColorSchemePreference::NoPreference,
    }
}

async fn query_portal_appearance() -> Option<PortalAppearance> {
    let settings = Settings::new().await.ok()?;
    let color_scheme = settings
        .color_scheme()
        .await
        .map(map_color_scheme)
        .unwrap_or(ColorSchemePreference::NoPreference);
    let accent_color = settings
        .accent_color()
        .await
        .ok()
        .and_then(|c| Rgb::from_unit_f64(c.red(), c.green(), c.blue()));
    Some(PortalAppearance {
        color_scheme,
        accent_color,
    })
}

fn query_portal_bounded(timeout: Duration) -> Option<PortalAppearance> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let _ = std::thread::Builder::new()
        .name("jiffshot-portal-theme-init".into())
        .spawn(move || {
            let result = future::block_on(query_portal_appearance());
            let _ = tx.send(result);
        });
    rx.recv_timeout(timeout).ok().flatten()
}

/// Initializes the cached Omarchy palette and XDG Settings portal appearance
/// once at startup (bounded so headless environments never stall).
pub fn init() {
    if INITIALIZED.swap(true, Ordering::AcqRel) {
        return;
    }
    let omarchy = read_omarchy_now();
    let portal = query_portal_bounded(PORTAL_INIT_TIMEOUT).unwrap_or_default();
    *SNAPSHOT.write() = DesktopSnapshot { portal, omarchy };
}

/// Records the active Color theme preference name for `theme.status` / `theme.reload`.
pub fn set_active_preference(preference: &str) {
    *ACTIVE_PREFERENCE.write() = Some(preference.to_owned());
}

/// Registers a callback invoked on background theme changes and `theme.reload`.
pub fn register_refresh_hook(hook: impl Fn() + Send + Sync + 'static) {
    *REFRESH_HOOK.lock() = Some(Box::new(hook));
}

fn notify_ui() {
    if let Some(hook) = REFRESH_HOOK.lock().as_ref() {
        hook();
    }
}

/// Resolves the current Linux theme using the cached portal + Omarchy snapshot.
pub fn resolve_current(preference: &str, fallback_dark: bool) -> ResolvedTheme {
    init();
    set_active_preference(preference);
    let snapshot = SNAPSHOT.read().clone();
    resolve_theme(
        preference,
        snapshot.portal,
        snapshot.omarchy.as_ref(),
        fallback_dark,
    )
}

/// Starts background watchers for XDG Settings portal appearance changes and
/// Omarchy theme directory updates. Safe to call more than once.
pub fn start_watchers() {
    init();
    if WATCHERS_STARTED.swap(true, Ordering::AcqRel) {
        return;
    }

    let _ = std::thread::Builder::new()
        .name("jiffshot-portal-theme".into())
        .spawn(watch_portal);
    let _ = std::thread::Builder::new()
        .name("jiffshot-omarchy-theme".into())
        .spawn(watch_omarchy);
}

fn parse_setting_color_scheme(value: &zbus::zvariant::OwnedValue) -> Option<ColorSchemePreference> {
    let raw = match value.downcast_ref::<zbus::zvariant::Value>() {
        Ok(inner) => u32::try_from(inner).ok(),
        Err(_) => u32::try_from(value).ok(),
    }?;
    Some(match raw {
        1 => ColorSchemePreference::PreferDark,
        2 => ColorSchemePreference::PreferLight,
        _ => ColorSchemePreference::NoPreference,
    })
}

fn parse_setting_accent_color(value: &zbus::zvariant::OwnedValue) -> Option<Option<Rgb>> {
    let tuple: (f64, f64, f64) = match value.downcast_ref::<zbus::zvariant::Value>() {
        Ok(inner) => inner.try_to_owned().ok().and_then(|v| v.try_into().ok()),
        Err(_) => value.try_clone().ok().and_then(|v| v.try_into().ok()),
    }?;
    Some(Rgb::from_unit_f64(tuple.0, tuple.1, tuple.2))
}

fn watch_portal() {
    future::block_on(async {
        let Ok(settings) = Settings::new().await else {
            return;
        };

        // Refresh once connected in case startup init timed out before D-Bus replied.
        let initial_portal = PortalAppearance {
            color_scheme: settings
                .color_scheme()
                .await
                .map(map_color_scheme)
                .unwrap_or(ColorSchemePreference::NoPreference),
            accent_color: settings
                .accent_color()
                .await
                .ok()
                .and_then(|c| Rgb::from_unit_f64(c.red(), c.green(), c.blue())),
        };
        let changed = {
            let mut snap = SNAPSHOT.write();
            if snap.portal != initial_portal {
                snap.portal = initial_portal;
                true
            } else {
                false
            }
        };
        if changed {
            notify_ui();
        }

        let Ok(mut stream) = settings.receive_setting_changed().await else {
            return;
        };
        while let Some(setting) = stream.next().await {
            if setting.namespace() != APPEARANCE_NAMESPACE {
                continue;
            }
            let updated = match setting.key() {
                COLOR_SCHEME_KEY => {
                    let Some(scheme) = parse_setting_color_scheme(setting.value()) else {
                        continue;
                    };
                    let mut snap = SNAPSHOT.write();
                    if snap.portal.color_scheme != scheme {
                        snap.portal.color_scheme = scheme;
                        true
                    } else {
                        false
                    }
                }
                ACCENT_COLOR_SCHEME_KEY => {
                    let Some(accent) = parse_setting_accent_color(setting.value()) else {
                        continue;
                    };
                    let mut snap = SNAPSHOT.write();
                    if snap.portal.accent_color != accent {
                        snap.portal.accent_color = accent;
                        true
                    } else {
                        false
                    }
                }
                _ => false,
            };
            if updated {
                notify_ui();
            }
        }
    });
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileStamp {
    modified: Option<SystemTime>,
    len: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DirFingerprint {
    link_target: Option<PathBuf>,
    theme_name: Option<String>,
    stamps: [Option<FileStamp>; 4],
}

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some(FileStamp {
        modified: meta.modified().ok(),
        len: meta.len(),
    })
}

fn fingerprint_current_dir(current: &Path) -> Option<DirFingerprint> {
    let theme_dir = current.join("theme");
    let link_target = std::fs::read_link(&theme_dir).ok();
    let theme_name = std::fs::read_to_string(current.join("theme.name"))
        .ok()
        .map(|s| s.trim().to_owned());
    let stamps = [
        file_stamp(&theme_dir.join("colors.toml")),
        file_stamp(&theme_dir.join("light.mode")),
        file_stamp(&theme_dir.join("alacritty.toml")),
        file_stamp(&theme_dir.join("waybar.css")),
    ];
    if link_target.is_none() && theme_name.is_none() && stamps.iter().all(Option::is_none) {
        return None;
    }
    Some(DirFingerprint {
        link_target,
        theme_name,
        stamps,
    })
}

fn current_omarchy_fingerprint() -> Vec<Option<DirFingerprint>> {
    let state = env_path("XDG_STATE_HOME");
    let config = env_path("XDG_CONFIG_HOME");
    let home = dirs::home_dir();
    omarchy_current_dirs(state.as_deref(), config.as_deref(), home.as_deref())
        .into_iter()
        .map(|dir| fingerprint_current_dir(&dir))
        .collect()
}

fn watch_omarchy() {
    let mut last = current_omarchy_fingerprint();
    loop {
        let has_any = last.iter().any(Option::is_some);
        std::thread::sleep(if has_any {
            OMARCHY_POLL_ACTIVE
        } else {
            OMARCHY_POLL_IDLE
        });
        let next = current_omarchy_fingerprint();
        if next == last {
            continue;
        }
        last = next;
        let omarchy = read_omarchy_now();
        let changed = {
            let mut snap = SNAPSHOT.write();
            if snap.omarchy != omarchy {
                snap.omarchy = omarchy;
                true
            } else {
                false
            }
        };
        if changed {
            notify_ui();
        }
    }
}

fn current_preference() -> String {
    if let Some(pref) = ACTIVE_PREFERENCE.read().clone() {
        return pref;
    }
    jiffshot_capture::config::theme()
        .or_else(|| super::settings::theme().ok())
        .unwrap_or_else(|| THEME_SYSTEM.to_owned())
}

fn color_scheme_label(scheme: ColorSchemePreference) -> &'static str {
    match scheme {
        ColorSchemePreference::NoPreference => "no-preference",
        ColorSchemePreference::PreferDark => "prefer-dark",
        ColorSchemePreference::PreferLight => "prefer-light",
    }
}

fn snapshot_to_json(preference: &str, snap: &DesktopSnapshot) -> Value {
    let resolved = resolve_theme(preference, snap.portal, snap.omarchy.as_ref(), true);
    json!({
        "preference": preference,
        "dark": resolved.dark,
        "custom_palette": resolved.custom_palette,
        "omarchy_theme": snap.omarchy.as_ref().and_then(|p| p.name.as_deref()),
        "omarchy_available": snap.omarchy.is_some(),
        "portal_color_scheme": color_scheme_label(snap.portal.color_scheme),
        "portal_accent": snap.portal.accent_color.map(Rgb::to_hex),
        "background": Rgb::from_argb(resolved.surface.window).to_hex(),
        "foreground": Rgb::from_argb(resolved.surface.text).to_hex(),
        "accent": Rgb::from_argb(resolved.surface.accent).to_hex(),
    })
}

/// Returns the current theme preference, Omarchy / portal inputs, and resolved colors.
pub fn status() -> Value {
    init();
    let preference = current_preference();
    let snap = SNAPSHOT.read().clone();
    snapshot_to_json(&preference, &snap)
}

/// Immediately reloads Omarchy theme files and XDG Settings portal appearance,
/// updates the running UI, and returns the resolved theme summary.
pub fn reload() -> Value {
    let omarchy = read_omarchy_now();
    let portal = query_portal_bounded(PORTAL_INIT_TIMEOUT);
    let snap = {
        let mut guard = SNAPSHOT.write();
        guard.omarchy = omarchy;
        if let Some(portal) = portal {
            guard.portal = portal;
        }
        guard.clone()
    };
    INITIALIZED.store(true, Ordering::Release);
    notify_ui();
    let preference = current_preference();
    snapshot_to_json(&preference, &snap)
}
