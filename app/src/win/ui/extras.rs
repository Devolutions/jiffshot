//! The Capture Widget (the `widget` signal) and Grab Text's result window
//! (the `grab_text` signal, "serial\x1ftext").
//!
//! Both windows are built the first time they are asked for and then shown
//! and hidden, instead of being closed and made again.

use super::capture_view::parts::{self, post, rgb, Subscriptions, GLYPHS, SIZE_TO_CONTENT};
use super::dark_blue;
use rustolonia::{
    AnyEl, AppScope, Border, Brush, Button, Color, Command, Dock, DockPanel, Effect, HorizontalAlignment, MenuFlyout, MenuItem, NodeRef, Orientation,
    Path, PlacementMode, ReactiveScope, Result, Separator, Signal, StackPanel, TextBlock, TextBox, TextWrapping, VerticalAlignment, Window,
    WindowDecorations, WindowStartupLocation,
};
use std::cell::RefCell;
use std::time::Duration;

/// How long the widget stays open once the pointer has left it.
const COLLAPSE_AFTER: Duration = Duration::from_millis(400);

/// How long a disabled Capture Widget window stays hidden before closing to
/// release its window and GPU swapchain.
const WIDGET_IDLE_CLOSE_AFTER: Duration = Duration::from_secs(15);

/// The widget's buttons: the mode sent as "widget:MODE", glyph, tooltip key.
const MODES: [(&str, &str, &str); 4] = [
    ("image", "\u{E722}", "widget.image"),
    ("video", "\u{E714}", "widget.video"),
    ("scrolling", "\u{E74B}", "widget.scrolling"),
    ("text", "\u{E8D2}", "widget.grab_text"),
];

const STRIP: Color = rgb(dark_blue::windows_or(0x0068C3, 0x3D8BFF));

/// What the windows need. UI thread only.
struct Extras {
    scope: AppScope,
    widget: Option<Widget>,
    widget_generation: u64,
    grab_text: Option<GrabText>,
    grab_text_generation: u64,
}

/// The Capture Widget: a thin strip at the top of the primary screen that
/// opens into capture buttons when the pointer comes near, and closes again
/// when it leaves. It never takes the focus.
struct Widget {
    window: Window,
    expanded: Signal<bool>,
    dark: Signal<bool>,
    /// Bumped each time the pointer comes or goes, so that a collapse timer
    /// started before is ignored.
    hover: u64,
    inside: bool,
    menu_open: bool,
    menu: MenuFlyout,
    more_button: NodeRef<Button>,
    #[cfg(windows)]
    prepared: bool,
    #[cfg(target_os = "macos")]
    pending: bool,
    #[cfg(target_os = "macos")]
    test_button: NodeRef<Button>,
    subs: Subscriptions,
    reactive: ReactiveScope,
}

impl Widget {
    fn dispose(self) {
        self.subs.clear();
        let _ = self.window.close();
        self.reactive.dispose();
    }
}

/// Grab Text's result: the recognized text, editable, with Copy all.
struct GrabText {
    id: u64,
    window: Window,
    text: TextBox,
    subs: Subscriptions,
    reactive: ReactiveScope,
}

impl GrabText {
    fn dispose(self, close_window: bool) {
        self.subs.clear();
        let _ = self.text.set_text("");
        if close_window {
            let _ = self.window.close();
        }
        self.reactive.dispose();
    }
}

thread_local! {
    static EXTRAS: RefCell<Option<Extras>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Extras) -> R) -> Option<R> {
    EXTRAS.with(|e| e.borrow_mut().as_mut().map(f))
}

/// Starts following the main view model's signals. Called once, on the UI
/// thread, after the main window is mounted.
pub fn install(scope: &AppScope) -> Result<()> {
    let sink = super::main().sink;
    EXTRAS.with(|e| {
        *e.borrow_mut() = Some(Extras {
            scope: scope.clone(),
            widget: None,
            widget_generation: 0,
            grab_text: None,
            grab_text_generation: 0,
        })
    });
    let s = scope.clone();
    Effect::new(move || {
        #[cfg(windows)]
        let on = sink.widget.get();
        #[cfg(windows)]
        post(&s, "Capture Widget", move || set_widget(on));
        #[cfg(target_os = "macos")]
        {
            let _ = sink.widget.get();
            post(&s, "Capture Widget", latest_widget_update(sink));
        }
        Ok(())
    })?;
    let s = scope.clone();
    Effect::new(move || {
        if let Some(text) = parts::payload(&sink.grab_text.get()).map(str::to_owned) {
            post(&s, "Grab Text", move || show_grab_text(text));
        }
        Ok(())
    })?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn latest_widget_update(sink: crate::vm::MainViewModelSink) -> impl FnOnce() -> Result<()> + Send + 'static {
    move || set_widget(sink.widget.get_untracked())
}

#[cfg(target_os = "macos")]
pub(super) fn delayed_widget_for_selftest() -> impl FnOnce() -> Result<()> + Send + 'static {
    latest_widget_update(super::main().sink)
}

// ---- the Capture Widget -----------------------------------------------------

/// Shows or hides the widget.
fn set_widget(on: bool) -> Result<()> {
    let Some(scope) = with(|e| e.scope.clone()) else { return Ok(()) };
    if !on {
        close_widget_menu()?;
        let hidden = with(|e| {
            e.widget_generation = e.widget_generation.wrapping_add(1);
            let generation = e.widget_generation;
            e.widget.as_mut().map(|widget| {
                #[cfg(target_os = "macos")]
                {
                    widget.pending = false;
                }
                (widget.window.clone(), generation)
            })
        })
        .flatten();
        if let Some((window, generation)) = hidden {
            collapse();
            window.hide()?;
            parts::after(&scope, WIDGET_IDLE_CLOSE_AFTER, move || {
                close_idle_widget(generation);
            });
        }
        return Ok(());
    }
    with(|e| e.widget_generation = e.widget_generation.wrapping_add(1));
    if with(|e| e.widget.is_none()) == Some(true) {
        let widget = match build_widget(&scope) {
            Ok(widget) => widget,
            Err(error) => {
                #[cfg(target_os = "macos")]
                widget_failed(format!("could not create the window: {error:?}"));
                return Err(error);
            }
        };
        with(|e| e.widget = Some(widget));
    }
    let Some((window, dark)) =
        with(|e| e.widget.as_mut().map(|w| (w.window.clone(), w.dark))).flatten()
    else {
        return Ok(());
    };
    dark.set_if_changed(parts::dark_theme(&scope));
    #[cfg(target_os = "macos")]
    if let Err(error) = super::hud::native_popup_macos::install(&scope, &window) {
        widget_failed(format!("could not protect its popups: {error}"));
        return Ok(());
    }
    if window.is_visible()? {
        return Ok(());
    }
    #[cfg(windows)]
    {
        // Windows keeps top-level windows at least ~38 px high, and Avalonia
        // restyles the window as it shows it: a popup before and after.
        if let Some(hwnd) = parts::hwnd(&scope, &window) {
            parts::make_popup(hwnd);
        }
        // Showing off-screen initializes at 100% DPI and can clip the last
        // buttons when the popup is then moved to a scaled primary display.
        window.set_position((parts::primary_screen_width() / 2, 0))?;
        window.show()?;
        let prepare = with(|e| e.widget.as_mut().is_some_and(|widget| !std::mem::replace(&mut widget.prepared, true))).unwrap_or(false);
        if prepare {
            parts::make_tool_window(&scope, &window);
        }
        if let Some(hwnd) = parts::hwnd(&scope, &window) {
            parts::make_popup(hwnd);
        }
        if let Err(error) = place_widget(&scope, &window) {
            eprintln!("Capture Widget: could not place the window: {error}");
        }
    }
    #[cfg(target_os = "macos")]
    {
        with(|e| {
            if let Some(widget) = e.widget.as_mut() {
                widget.pending = true;
            }
        });
        let protected = match super::hud::native::show_protected(&scope, &window, false) {
            Ok(protected) => protected,
            Err(error) => {
                widget_failed(format!("could not protect the window: {error}"));
                return Ok(());
            }
        };
        if let Some(hwnd) = parts::hwnd(&scope, &window) {
            parts::make_popup(hwnd);
        }
        let position_scope = scope.clone();
        let positioned = window.clone();
        if let Err(error) = super::hud::native::reveal_when_excluded(
            &scope, &window, protected, false,
            move || place_widget(&position_scope, &positioned),
            move || {
                with(|e| {
                    if let Some(widget) = e.widget.as_mut() {
                        widget.pending = false;
                    }
                });
                Ok(())
            },
            widget_failed,
        ) {
            if let Err(hide_error) = window.hide() {
                eprintln!("Capture Widget: could not hide a failed window: {hide_error:?}");
            }
            widget_failed(format!("could not schedule the window: {error}"));
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn widget_failed(message: String) {
    with(|e| {
        if let Some(widget) = e.widget.as_mut() {
            widget.pending = false;
        }
    });
    eprintln!("Capture Widget: {message}");
    crate::app::post(move |app| app.toast("Capture Widget failed", &message, true));
}

/// Centered at the top of the primary screen.
fn place_widget(scope: &AppScope, window: &Window) -> std::result::Result<(), String> {
    let hwnd = parts::hwnd(scope, window).ok_or("the native Capture Widget window is unavailable")?;
    let (width, height) = parts::outer_size(hwnd).ok_or("the Capture Widget window has no size")?;
    if width <= 0 || height <= 0 {
        return Err("the Capture Widget window has invalid bounds".into());
    }
    #[cfg(windows)]
    {
        parts::move_topmost(hwnd, (parts::primary_screen_width() - width) / 2, 0);
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        let area = parts::primary_work_area();
        if area.is_empty() {
            return Err("the primary display has invalid bounds".into());
        }
        super::hud::native::position(scope, window, area.x + (area.width - width) / 2, area.y)
            .map_err(|error| error.to_string())
    }
}

fn collapse() {
    let expanded = with(|e| {
        e.widget.as_mut().map(|widget| {
            widget.hover += 1;
            widget.expanded
        })
    });
    // Outside the borrow: the window reacts to it.
    if let Some(expanded) = expanded.flatten() {
        expanded.set_if_changed(false);
    }
}

/// The pointer came in (open now) or left (close soon).
fn hovered(inside: bool) {
    let Some((scope, hover, expanded)) = with(|e| {
        e.widget.as_mut().map(|widget| {
            widget.hover += 1;
            widget.inside = inside;
            (e.scope.clone(), widget.hover, widget.expanded)
        })
    })
    .flatten() else {
        return;
    };
    if inside {
        expanded.set_if_changed(true);
    } else {
        parts::after(&scope, COLLAPSE_AFTER, move || {
            if with(|e| e.widget.as_ref().is_some_and(|w| w.hover == hover && !w.menu_open)) == Some(true) {
                collapse();
            }
        });
    }
}

pub(super) fn widget_visible_for_selftest() -> std::result::Result<bool, String> {
    let window = with(|extras| extras.widget.as_ref().map(|widget| widget.window.clone())).flatten();
    match window {
        Some(window) => window.is_visible().map_err(|error| error.to_string()),
        None => Ok(false),
    }
}

pub(super) fn expand_widget_for_selftest() -> std::result::Result<(), String> {
    let expanded = with(|extras| extras.widget.as_ref().map(|widget| widget.expanded))
        .flatten().ok_or("the test Capture Widget is unavailable")?;
    expanded.set_if_changed(true);
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn close_widget_for_selftest() -> std::result::Result<(), String> {
    let (scope, window) = with(|extras| extras.widget.as_ref().map(|widget| (extras.scope.clone(), widget.window.clone())))
        .flatten().ok_or("the test Capture Widget is unavailable")?;
    let handle = scope.platform_handle(&window).map_err(|error| error.to_string())?;
    let native = crate::mac_window::window(handle).ok_or("the native Capture Widget is unavailable")?;
    native.close();
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn try_close_widget_for_selftest() -> std::result::Result<bool, String> {
    let window = with(|extras| extras.widget.as_ref().map(|widget| widget.window.clone()))
        .flatten().ok_or("the test Capture Widget is unavailable")?;
    window.close().map_err(|error| error.to_string())?;
    window.is_visible().map_err(|error| error.to_string())
}

#[cfg(target_os = "macos")]
pub(super) fn widget_tooltip_for_selftest(open: bool) -> std::result::Result<(), String> {
    let button = with(|extras| {
        let widget = extras.widget.as_ref()?;
        widget.test_button.get()
    }).flatten().ok_or("the test Capture Widget button is unavailable")?;
    if open {
        button.set_tool_tip_placement(rustolonia::PlacementMode::Bottom).map_err(|error| error.to_string())?;
    }
    button.set_tool_tip_is_open(open).map_err(|error| error.to_string())?;
    if !open {
        button.set_tool_tip_placement(rustolonia::PlacementMode::Pointer).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn close_idle_widget(generation: u64) {
    let stale = with(|e| {
        if e.widget_generation == generation
            && e.widget
                .as_ref()
                .is_some_and(|w| !w.window.is_visible().unwrap_or(false))
        {
            e.widget.take()
        } else {
            None
        }
    })
    .flatten();
    if let Some(widget) = stale {
        widget.dispose();
    }
}

fn build_widget(scope: &AppScope) -> Result<Widget> {
    let reactive = ReactiveScope::new();
    let subs = Subscriptions::default();
    let built = reactive.run(|| {
        let expanded = Signal::new(false);
        let dark = Signal::new(parts::dark_theme(scope));
        let more_button = NodeRef::<Button>::new();
        let menu = {
            let control = MenuFlyout::new()?;
            control.set_placement(PlacementMode::BottomEdgeAlignedRight)?;
            control
        };
        let items = menu.items()?;
        for (label_key, command) in [
            ("widget.hide", "hide"),
            ("widget.open_capture", "capture-window"),
            ("widget.open_editor", "editor"),
            ("widget.preferences", "preferences"),
        ] {
            let item = MenuItem::el()
                .header(crate::i18n::text(label_key))
                .command(Command::new(move |_| {
                    widget_command(command);
                    Ok(())
                }))
                .build(scope)?;
            items.add(item)?;
            if command == "hide" {
                items.add(Separator::new()?)?;
            }
        }
        subs.keep(menu.subscribe_closed(|_| {
            let inside = with(|extras| {
                extras.widget.as_mut().map(|widget| {
                    widget.menu_open = false;
                    widget.inside
                })
            })
            .flatten();
            if let Some(inside) = inside {
                hovered(inside);
            }
        })?);
        #[cfg(target_os = "macos")]
        let test_button = NodeRef::<Button>::new();
        let buttons = StackPanel::el()
            .orientation(Orientation::Horizontal)
            .spacing(2.0)
            .margin((6.0, 4.0))
            .visible(expanded)
            .children_iter(MODES.iter().map(|&(mode, glyph, tip)| {
                let icon = if mode == "text" {
                    // Draw OCR's selection corners and T without relying on an icon-font glyph.
                    AnyEl::from(
                        Path::el()
                            .width(16.0)
                            .height(16.0)
                            .data("M 4,0 L 0,0 L 0,4 M 12,0 L 16,0 L 16,4 M 0,12 L 0,16 L 4,16 M 12,16 L 16,16 L 16,12 M 4,5 L 12,5 M 8,5 L 8,12 M 6,12 L 10,12")
                            .stroke(move || Some(Brush::solid(if dark.get() { rgb(dark_blue::TEXT) } else { rgb(0x202020) })))
                            .stroke_thickness(1.5)
                            .vertical_alignment(VerticalAlignment::Center),
                    )
                } else {
                    AnyEl::from(TextBlock::el().text(super::icons::glyph(glyph)).font_family(GLYPHS).font_size(16.0))
                };
                let button = Button::el()
                    .background(parts::TRANSPARENT)
                    .padding((10.0, 6.0))
                    .tool_tip_tip(crate::i18n::text(tip))
                    .automation_properties_name(crate::i18n::text(tip))
                    .content(icon);
                #[cfg(target_os = "macos")]
                let button = if mode == "image" { button.node_ref(test_button) } else { button };
                parts::on_click(button, &subs, move |_| {
                    collapse();
                    super::main().model.run(|m| m.run(format!("widget:{mode}")));
                })
            }))
            .child(Border::el().width(1.0).margin((4.0, 4.0)).background(move || if dark.get() {
                rgb(dark_blue::windows_or(dark_blue::STRONG_BORDER, 0x555555))
            } else { rgb(0xDDDDDD) }))
            .child(parts::on_click(
                Button::el()
                    .node_ref(more_button)
                    .background(parts::TRANSPARENT)
                    .padding((10.0, 6.0))
                    .tool_tip_tip("More options, including Hide Capture Widget")
                    .content(StackPanel::el().orientation(Orientation::Horizontal).spacing(6.0)
                        .child(TextBlock::el().text(crate::i18n::text("common.more")))
                        .child(Path::el().width(8.0).height(4.0).data("M 0,0 L 4,4 L 8,0")
                            .stroke(move || Some(Brush::solid(if dark.get() { rgb(dark_blue::TEXT) } else { rgb(0x202020) })))
                            .stroke_thickness(1.0).vertical_alignment(VerticalAlignment::Center))),
                &subs,
                |button| {
                    if let Err(error) = toggle_widget_menu(button) {
                        eprintln!("Capture Widget menu: {error:?}");
                    }
                },
            ));
        let strip = Border::el()
            .width(90.0)
            .height(6.0)
            .background(move || if dark.get() && cfg!(windows) { rgb(dark_blue::ACCENT_TEXT) } else { STRIP })
            .corner_radius((0.0, 0.0, 3.0, 3.0));
        let resize_scope = scope.clone();
        let window = Window::el()
            .title("Jiffshot Capture Widget")
            .window_decorations(WindowDecorations::None)
            .show_activated(false)
            .show_in_taskbar(false)
            .can_resize(false)
            .size_to_content(SIZE_TO_CONTENT)
            .background(move || if dark.get() { rgb(dark_blue::windows_or(dark_blue::CARD, 0x2B2D31)) } else { rgb(0xFFFFFF) })
            .content(StackPanel::el().child(buttons).child(strip))
            .build(scope)?;
        subs.keep(window.subscribe_pointer_entered(|_| hovered(true))?);
        subs.keep(window.subscribe_pointer_exited(|_| hovered(false))?);
        // Opening and closing changes its width: keep it centered.
        subs.keep(window.subscribe_size_changed(move |_| {
            if let Some(window) = with(|e| e.widget.as_ref().and_then(|widget| {
                #[cfg(target_os = "macos")]
                if widget.pending { return None; }
                Some(widget.window.clone())
            })).flatten() {
                if window.is_visible().unwrap_or(false) {
                    if let Err(error) = place_widget(&resize_scope, &window) {
                        eprintln!("Capture Widget: could not place the window: {error}");
                    }
                }
            }
        })?);
        // It follows the setting: only Jiffshot's Exit or idle teardown ends it.
        subs.keep(window.subscribe_closing(|e| {
            #[cfg(target_os = "macos")]
            if super::hud::native_popup_macos::stopping() {
                return;
            }
            e.cancel = !parts::closing_for_good(e.close_reason);
        })?);
        #[cfg(target_os = "macos")]
        scope.set_transparent(&window, true)?;
        scope.set_topmost(&window, true)?;
        let theme_scope = scope.clone();
        subs.keep(window.subscribe_actual_theme_variant_changed(move |_| {
            dark.set_if_changed(parts::dark_theme(&theme_scope));
        })?);
        Ok(Widget {
            window,
            expanded,
            dark,
            hover: 0,
            inside: false,
            menu_open: false,
            menu,
            more_button,
            #[cfg(windows)]
            prepared: false,
            #[cfg(target_os = "macos")]
            pending: false,
            #[cfg(target_os = "macos")]
            test_button,
            subs: subs.clone(),
            reactive,
        })
    });
    match built {
        Ok(widget) => Ok(widget),
        Err(error) => {
            subs.clear();
            reactive.dispose();
            Err(error)
        }
    }
}

pub(super) fn hide_widget_for_selftest() -> Result<()> {
    let menu = with(|extras| extras.widget.as_ref().map(|widget| widget.menu.clone()))
        .flatten().expect("the test widget is mounted");
    let item = menu.items()?.get(0)?.cast::<MenuItem>().expect("the first widget option is a menu item");
    let command = item.command()?.expect("Hide Capture Widget has a bound command");
    Ok(command.execute(rustolonia::Variant::None)?)
}

fn widget_command(command: &str) {
    if let Err(error) = close_widget_menu() {
        eprintln!("Capture Widget menu: {error:?}");
    }
    collapse();
    let run = |model: &mut dyn crate::vm::TrayViewModel| match command {
        "hide" => model.set_show_widget(false),
        "capture-window" => model.show_capture_window(),
        "editor" => model.show_editor(),
        "preferences" => model.preferences(),
        _ => unreachable!("unknown Capture Widget command: {command}"),
    };
    match super::TRAY.with(|tray| tray.borrow().clone()) {
        Some(binding) => binding.model.run(run),
        // Windows shows the widget even when the tray icon could not be made;
        // the tray's model works without its icon.
        None => {
            if let Err(error) = run(&mut crate::tray::TrayModel) {
                eprintln!("Capture Widget menu: {error:?}");
            }
        }
    }
}

fn close_widget_menu() -> Result<()> {
    let menu = with(|extras| extras.widget.as_mut().map(|widget| {
        widget.menu_open = false;
        widget.menu.clone()
    })).flatten();
    if let Some(menu) = menu {
        menu.hide()?;
    }
    Ok(())
}

fn toggle_widget_menu(button: &Button) -> Result<()> {
    let Some((menu, open)) = with(|extras| extras.widget.as_mut().map(|widget| {
        let open = widget.menu_open;
        widget.menu_open = !open;
        (widget.menu.clone(), open)
    })).flatten() else {
        return Ok(());
    };
    if open {
        close_widget_menu()
    } else if let Err(error) = menu.show_at_with_control(button) {
        with(|extras| {
            if let Some(widget) = extras.widget.as_mut() {
                widget.menu_open = false;
            }
        });
        Err(error)
    } else {
        Ok(())
    }
}

pub(super) fn widget_menu_for_selftest(open: bool) -> Result<()> {
    if !open {
        return close_widget_menu();
    }
    let button = with(|extras| extras.widget.as_ref().and_then(|widget| widget.more_button.get()))
        .flatten().expect("the test widget More button is mounted");
    toggle_widget_menu(&button)?;
    hovered(false);
    Ok(())
}

pub(super) fn widget_menu_open_for_selftest() -> Result<bool> {
    let (menu, expanded) = with(|extras| extras.widget.as_ref().map(|widget| (widget.menu.clone(), widget.expanded)))
        .flatten().expect("the test widget is mounted");
    Ok(menu.is_open()? && expanded.get_untracked())
}

// ---- Grab Text ----------------------------------------------------------------

pub(super) fn grab_text_for_selftest() -> Option<(Window, TextBox)> {
    with(|extras| extras.grab_text.as_ref().map(|grab| (grab.window.clone(), grab.text.clone()))).flatten()
}

/// Shows the recognized text, in front.
fn show_grab_text(text: String) -> Result<()> {
    let Some(scope) = with(|e| e.scope.clone()) else { return Ok(()) };
    if with(|e| e.grab_text.is_none()) == Some(true) {
        let Some(id) = with(|e| {
            e.grab_text_generation = e.grab_text_generation.wrapping_add(1);
            e.grab_text_generation
        }) else {
            return Ok(());
        };
        let window = build_grab_text(&scope, id)?;
        with(|e| e.grab_text = Some(window));
    }
    let Some((window, text_box)) = with(|e| e.grab_text.as_ref().map(|g| (g.window.clone(), g.text.clone()))).flatten() else { return Ok(()) };
    text_box.set_text(text)?;
    window.show()?;
    scope.set_topmost(&window, true)?;
    if let Some(hwnd) = parts::hwnd(&scope, &window) {
        crate::winutil::bring_forward(hwnd as isize);
    }
    Ok(())
}

fn close_grab_text(id: u64, close_window: bool) {
    let removed = with(|e| {
        if e.grab_text.as_ref().is_some_and(|g| g.id == id) {
            e.grab_text.take()
        } else {
            None
        }
    })
    .flatten();
    if let Some(grab) = removed {
        grab.dispose(close_window);
    }
}

fn build_grab_text(scope: &AppScope, id: u64) -> Result<GrabText> {
    let reactive = ReactiveScope::new();
    let subs = Subscriptions::default();
    let built = reactive.run(|| {
        let text = TextBox::el()
            .accepts_return(true)
            .text_wrapping(TextWrapping::Wrap)
            .font_family("Consolas, Cascadia Mono, monospace")
            .build(scope)?;
        let window_ref = NodeRef::new();
        let copy_scope = scope.clone();
        let close_scope = scope.clone();
        let closing_scope = scope.clone();
        let source = text.clone();
        let copy = parts::on_click(
            Button::el()
                .content("Copy all")
                .min_width(90.0)
                .horizontal_content_alignment(HorizontalAlignment::Center),
            &subs,
            move |_| {
                let Some(window) = window_ref.get() else { return };
                let all = source.text().ok().flatten().unwrap_or_default();
                let copied = copy_scope.clipboard_set_text(&window, all).and_then(|operation| {
                    copy_scope.spawn(async move {
                        let _ = operation.await;
                    })
                });
                if let Err(error) = copied {
                    eprintln!("Grab Text: {error:?}");
                }
            },
        );
        let close = parts::on_click(
            Button::el()
                .content("Close")
                .min_width(90.0)
                .cancel(true)
                .horizontal_content_alignment(HorizontalAlignment::Center),
            &subs,
            move |_| {
                post(&close_scope, "Grab Text", move || {
                    close_grab_text(id, true);
                    Ok(())
                });
            },
        );
        let window = Window::el()
            .title("Grab Text")
            .icon(super::icon_file())
            .width(560.0)
            .height(420.0)
            .window_startup_location(WindowStartupLocation::CenterScreen)
            .content(
                DockPanel::el()
                    .margin(14.0)
                    .child(
                        StackPanel::el()
                            .orientation(Orientation::Horizontal)
                            .spacing(8.0)
                            .horizontal_alignment(HorizontalAlignment::Right)
                            .margin((0.0, 10.0, 0.0, 0.0))
                            .dock_panel_dock(Dock::Bottom)
                            .child(copy)
                            .child(close),
                    )
                    .child(AnyEl::from_control(text.clone())),
            )
            .node_ref(window_ref)
            .build(scope)?;
        subs.keep(window.subscribe_closing(move |_| {
            post(&closing_scope, "Grab Text cleanup", move || {
                close_grab_text(id, false);
                Ok(())
            });
        })?);
        Ok((window, text))
    });
    let (window, text) = match built {
        Ok(built) => built,
        Err(error) => {
            subs.clear();
            reactive.dispose();
            return Err(error);
        }
    };
    Ok(GrabText {
        id,
        window,
        text,
        subs,
        reactive,
    })
}
