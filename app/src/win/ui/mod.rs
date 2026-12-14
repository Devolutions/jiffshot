//! Every window, built from Rust with Rustolonia's code-first API: no AXAML,
//! no managed code. Windows bind to the signals of the view models in
//! [`crate::vm`] and send what the user does to their models.
//!
//! UI callbacks can capture UI-thread state directly. Cross-thread posts
//! still use [`UiOnly`] where needed; view-model sinks carry thread-tagged
//! addresses and resolve reactive handles only on the owning UI thread.

#[path = "../../ui/canvas_view.rs"]
pub mod canvas_view;
#[path = "../../ui/capture_visibility.rs"]
pub(crate) mod capture_visibility;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
pub(crate) mod capture_view;
pub(crate) mod dark_blue;
#[cfg(windows)]
mod editor_placement;
pub mod dialogs;
#[cfg(any(windows, target_os = "macos"))]
mod extras;
#[cfg(any(windows, target_os = "macos"))]
mod hud;
mod icons;
mod main_window;
#[cfg(windows)]
mod native_theme;
#[cfg(any(windows, target_os = "macos"))]
mod overlay;
#[cfg(target_os = "linux")]
#[path = "overlay_linux.rs"]
pub(crate) mod overlay;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
mod prefs_window;
#[cfg(target_os = "macos")]
mod permissions_macos;
#[cfg(any(windows, target_os = "macos"))]
mod selftest;
pub(crate) mod theme_kit;
#[cfg(any(windows, target_os = "macos"))]
mod toast;
#[cfg(windows)]
pub(crate) mod taskbar;
#[cfg(any(windows, target_os = "macos"))]
mod tray;

pub use crate::ui_only::UiOnly;
#[cfg(any(windows, target_os = "macos"))]
use crate::vm::TrayViewModel;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
use crate::vm::CaptureViewModel;
use crate::vm::{CaptureBinding, MainBinding, MainViewModel};
use rustolonia::{AppScope, Result, Window};
use std::cell::RefCell;
use std::path::PathBuf;

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn selftest_failed() -> bool {
    selftest::failed()
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn restore_recording_controls() -> std::result::Result<(), String> {
    hud::restore_recording_controls()
}

#[cfg(target_os = "macos")]
pub(crate) fn check_native_popup_gate() -> std::io::Result<()> {
    hud::native_popup_macos::check_host_gate()
}

/// Translates the editor's shortcut vocabulary to the platform's command key.
pub(crate) fn shortcut(text: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        text.replace("Ctrl+Y", "Cmd+Shift+Z").replace("Ctrl+", "Cmd+")
    }
    #[cfg(not(target_os = "macos"))]
    {
        text.to_owned()
    }
}

#[cfg(target_os = "macos")]
pub(crate) const COMMAND_MODIFIER: rustolonia::KeyModifiers = rustolonia::KeyModifiers::META;
#[cfg(not(target_os = "macos"))]
pub(crate) const COMMAND_MODIFIER: rustolonia::KeyModifiers = rustolonia::KeyModifiers::CONTROL;

thread_local! {
    static MAIN: RefCell<Option<MainBinding>> = const { RefCell::new(None) };
    static CAPTURE: RefCell<Option<CaptureBinding>> = const { RefCell::new(None) };
    #[cfg(any(windows, target_os = "macos"))]
    static TRAY: RefCell<Option<std::rc::Rc<tray::MountedTray>>> = const { RefCell::new(None) };
    static MAIN_SCOPE: RefCell<Option<AppScope>> = const { RefCell::new(None) };
    static MAIN_WINDOW: RefCell<Option<(AppScope, Window)>> = const { RefCell::new(None) };
    static CANVAS: RefCell<Option<canvas_view::CanvasView>> = const { RefCell::new(None) };
}

/// The editor window and its scope, once mounted. On the UI thread.
fn main_window() -> Option<Window> {
    MAIN_WINDOW.with(|m| m.borrow().as_ref().map(|(_, w)| w.clone()))
}

fn scope() -> Option<AppScope> {
    MAIN_WINDOW
        .with(|m| m.borrow().as_ref().map(|(s, _)| s.clone()))
        .or_else(|| MAIN_SCOPE.with(|s| s.borrow().clone()))
}

/// The editor window's native handle (0 until first shown).
pub(crate) fn main_window_handle() -> Option<isize> {
    let (scope, window) = MAIN_WINDOW.with(|m| m.borrow().clone())?;
    scope.platform_handle(&window).ok().filter(|h| *h != 0)
}

/// Call right before showing a window that may be hidden: keeps a hidden
/// editor's maximized state for Avalonia's `Show` (no-op for other windows).
pub(crate) fn before_show(scope: &AppScope, window: &Window) {
    #[cfg(windows)]
    editor_placement::before_show(scope, window);
    #[cfg(not(windows))]
    let _ = (scope, window);
}

#[cfg(target_os = "macos")]
pub(crate) fn forget_native_window(handle: isize) {
    hud::native::forget_cloak(handle);
}

/// The editor canvas, once the editor window is built. On the UI thread.
pub fn canvas() -> Option<canvas_view::CanvasView> {
    CANVAS.with(|c| c.borrow().clone())
}

fn set_canvas(canvas: canvas_view::CanvasView) {
    CANVAS.with(|c| *c.borrow_mut() = Some(canvas));
}

/// The editor window's binding. On the UI thread, once mounted.
pub fn main() -> MainBinding {
    MAIN.with(|m| m.borrow().clone())
        .expect("the main window is mounted")
}

/// The Capture window's binding. On the UI thread, once mounted.
pub fn capture() -> CaptureBinding {
    CAPTURE
        .with(|m| m.borrow().clone())
        .expect("the Capture window is mounted")
}

fn icon_directory() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Jiffshot")
}

fn write_icon_file(name: &str, bytes: &[u8]) -> std::io::Result<String> {
    let dir = icon_directory();
    let path = dir.join(name);
    if std::fs::read(&path).ok().as_deref() != Some(bytes) {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(&path, bytes)?;
    }
    Ok(path.to_string_lossy().into_owned())
}

/// The program icon as a file, for window icons (the executable embeds it too).
pub fn icon_file() -> String {
    static PATH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        write_icon_file("jiffshot.ico", include_bytes!("../../../../assets/jiffshot.ico"))
            .unwrap_or_else(|error| {
                let path = icon_directory().join("jiffshot.ico");
                eprintln!("could not write {}: {error}", path.display());
                path.to_string_lossy().into_owned()
            })
    })
    .clone()
}

#[cfg(any(windows, target_os = "macos"))]
fn tray_icon_file(dark: bool) -> Result<String> {
    let (name, bytes): (_, &[u8]) = if dark {
        ("jiffshot-tray-dark.ico", include_bytes!("../../../../assets/jiffshot-tray-dark.ico"))
    } else {
        ("jiffshot-tray.ico", include_bytes!("../../../../assets/jiffshot-tray.ico"))
    };
    write_icon_file(name, bytes).map_err(|error| rustolonia::Error::Load(format!("could not write the tray image: {error}")))
}

/// The display name for a recent file URI or plain path.
pub(crate) fn recent_file_name(uri: &str) -> String {
    if uri.starts_with("file:") {
        let name = uri.rsplit('/').next().unwrap_or(uri);
        match jiffshot_capture::paths::decode_uri_path(name) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(_) => name.to_owned(),
        }
    } else {
        std::path::Path::new(uri).file_name().unwrap_or_else(|| std::ffi::OsStr::new(uri)).to_string_lossy().into_owned()
    }
}

fn mount_editor_window(scope: &AppScope, binding: &MainBinding, show: bool) -> Result<Window> {
    let window = main_window::build(scope, binding)?;
    #[cfg(windows)]
    if std::env::var_os("JIFFSHOT_UITEST").is_some() {
        window.set_show_activated(false)?;
    }
    MAIN_WINDOW.with(|m| *m.borrow_mut() = Some((scope.clone(), window.clone())));
    if show {
        scope.mount(window.clone())?;
    } else {
        scope.mount_hidden(window.clone())?;
        if let Some(canvas) = canvas() {
            canvas.release();
        }
    }
    #[cfg(windows)]
    {
        crate::winutil::set_main_hwnd(scope.platform_handle(&window).unwrap_or(0));
        crate::drag_out::install(crate::winutil::main_hwnd());
    }
    crate::app::App::install_window_file_drop(scope, &window);
    Ok(window)
}

/// Builds and mounts the editor window lazily on first open when Jiffshot
/// started hidden in the tray.
pub(crate) fn ensure_main_window() -> Option<Window> {
    if let Some(window) = main_window() {
        return Some(window);
    }
    let scope = MAIN_SCOPE.with(|s| s.borrow().clone())?;
    let binding = MAIN.with(|m| m.borrow().clone())?;
    match mount_editor_window(&scope, &binding, false) {
        Ok(window) => Some(window),
        Err(error) => {
            eprintln!("could not build the editor window: {error:?}");
            None
        }
    }
}

/// Mounts the editor window, shown or hidden. It is the application's main
/// window, so it must be mounted first. When `show` is false in normal tray
/// operation, building the Avalonia editor window is deferred until first open.
pub fn mount_main_window(
    scope: &AppScope,
    model: impl MainViewModel,
    show: bool,
) -> Result<()> {
    MAIN_SCOPE.with(|s| *s.borrow_mut() = Some(scope.clone()));
    if !show {
        crate::app::with(|app| app.set_editor_hidden(true));
    }
    let binding = MainBinding::new(model)?;
    MAIN.with(|m| *m.borrow_mut() = Some(binding.clone()));
    // Keep the application theme and active desktop palette synced even while
    // the editor window is deferred.
    theme_kit::init(scope);
    #[cfg(target_os = "linux")]
    {
        let watch_scope = scope.clone();
        crate::linux::theme::register_refresh_hook(move || {
            let scope = watch_scope.clone();
            let _ = watch_scope.post(move || {
                let _ = theme_kit::refresh_active_theme(&scope);
            });
        });
        crate::linux::theme::start_watchers();
    }
    let theme_scope = scope.clone();
    let theme_signal = binding.sink.theme;
    rustolonia::Effect::new(move || {
        let preference = theme_signal.get();
        theme_kit::apply_preference(&theme_scope, &preference)
    })?;
    let lazy_idle_test = std::env::var_os("JIFFSHOT_UITEST_IDLE").is_some();
    let eager_editor = show
        || (std::env::var_os("JIFFSHOT_UITEST").is_some() && !lazy_idle_test)
        || cfg!(target_os = "linux");
    if eager_editor {
        mount_editor_window(scope, &binding, show)?;
    }
    // The windows the main view model asks for.
    #[cfg(any(windows, target_os = "macos"))]
    {
        toast::install(scope)?;
        extras::install(scope)?;
        prefs_window::install(scope)?;
        overlay::install(scope)?;
        hud::install(scope)?;
        #[cfg(target_os = "macos")]
        permissions_macos::install(scope);
    }
    #[cfg(target_os = "linux")]
    prefs_window::install(scope)?;
    capture_visibility::install(scope)?;
    #[cfg(windows)]
    if !show {
        capture_view::parts::after(scope, std::time::Duration::from_millis(500), || {
            if crate::app::with(|app| app.is_editor_hidden()).unwrap_or(false) {
                crate::winutil::trim_working_set();
            }
        });
    }
    // JIFFSHOT_UITEST=DIR: the editor drives itself (see `selftest`).
    #[cfg(any(windows, target_os = "macos"))]
    if let Some(dir) = std::env::var_os("JIFFSHOT_UITEST").filter(|d| !d.is_empty()) {
        let test_scope = scope.clone();
        scope.post(move || selftest::start(&test_scope, std::path::Path::new(&dir)))?;
    }
    Ok(())
}

/// Mounts the Capture window, hidden.
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
pub fn mount_capture_window(scope: &AppScope, model: impl CaptureViewModel) -> Result<Window> {
    let binding = CaptureBinding::new(model)?;
    CAPTURE.with(|m| *m.borrow_mut() = Some(binding.clone()));
    let window = capture_view::build(scope, &binding)?;
    scope.mount_hidden(window.clone())?;
    Ok(window)
}

/// Shows the tray icon.
#[cfg(any(windows, target_os = "macos"))]
pub fn mount_tray(scope: &AppScope, model: impl TrayViewModel) -> Result<()> {
    let tray = std::rc::Rc::new(tray::mount(scope, model)?);
    #[cfg(windows)]
    {
        let dark_icon = tray.binding.sink.dark_tray_icon;
        let target = UiOnly::new(std::rc::Rc::downgrade(&tray));
        rustolonia::Effect::new(move || {
            let dark = dark_icon.get();
            if let Some(tray) = target.get().upgrade() {
                tray.native.set_dark_icon(dark)
                    .inspect_err(|error| eprintln!("could not update the tray image: {error}"))?;
            }
            Ok(())
        })?;
    }
    TRAY.set(Some(tray));
    Ok(())
}

#[cfg(windows)]
pub(crate) fn ensure_tray_icon() -> Result<()> {
    if let Some(tray) = TRAY.with_borrow(Clone::clone) {
        tray.native.set_dark_icon(tray.binding.sink.dark_tray_icon.get_untracked())?;
        tray.native.ensure_icon()?;
    }
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
fn tray_binding() -> Option<crate::vm::TrayBinding> {
    TRAY.with(|slot| slot.borrow().as_ref().map(|tray| tray.binding.clone()))
}

#[cfg(target_os = "macos")]
pub(crate) fn selftest_before_native_termination() -> std::result::Result<(), String> {
    selftest::before_native_termination()
}

/// Detaches every view model (the editor saves its work), once the
/// application has stopped running, however it stopped.
pub fn detach_all() {
    #[cfg(target_os = "macos")]
    // The editor's final autosave can refresh the tray after the runtime stops.
    if let Some(tray) = TRAY.with(|t| t.borrow_mut().take()) {
        tray.binding.model.run(|m| m.detach());
    }
    if let Some(main) = MAIN.with(|m| m.borrow_mut().take()) {
        main.model.run(|m| m.detach());
    }
    #[cfg(any(windows, target_os = "macos"))]
    if let Some(capture) = CAPTURE.with(|c| c.borrow_mut().take()) {
        capture.model.run(|m| m.detach());
    }
    #[cfg(windows)]
    if let Some(tray) = TRAY.with(|t| t.borrow_mut().take()) {
        tray.binding.model.run(|m| m.detach());
    }
    #[cfg(target_os = "macos")]
    {
        hud::native_popup_macos::after_run();
        permissions_macos::after_run();
        selftest::after_run();
    }
}

/// Stops native popup protection before the application's platform is disposed.
pub(crate) fn shutdown(scope: &AppScope) -> std::result::Result<(), String> {
    #[cfg(target_os = "macos")]
    hud::native_popup_macos::prepare_shutdown(scope).map_err(|error| error.to_string())?;
    #[cfg(target_os = "macos")]
    if let Err(error) = crate::termination_macos::uninstall() {
        hud::native_popup_macos::cancel_shutdown();
        return Err(error.to_string());
    }
    if let Err(error) = scope.shutdown() {
        #[cfg(target_os = "macos")]
        {
            hud::native_popup_macos::cancel_shutdown();
            if let Err(restore) = crate::termination_macos::install(scope) {
                return Err(format!("{error}; could not restore macOS termination coordination: {restore}"));
            }
        }
        return Err(error.to_string());
    }
    Ok(())
}
