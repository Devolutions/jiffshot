//! What the editor window's parts share: model calls and commands, the
//! window's theme colors, its recurring little controls (sections, chips
//! and bars), lists that refill themselves, and value conversions.

use crate::ui::canvas_view::CanvasView;
use crate::ui::dark_blue;
use crate::ui::UiOnly;
use crate::vm::{MainViewModel, MainViewModelSink};
use rustolonia::{
    AnyEl, AppScope, Brush, Button, Color, ComboBox, ComboBoxItem, Command, ContextMenu, Control, Effect, El, EventSubscription, FontWeight, ItemList, ReactiveScope, Rectangle, Result, Signal, TextBlock, TextBox, Upcast,
    Variant,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// A call on the editor's model, as a plain function so `Send` callbacks can
/// carry it.
pub type Call = fn(&mut dyn MainViewModel) -> Result<()>;

/// What the window's builders share. UI thread only.
#[derive(Clone)]
pub struct Ctx {
    pub scope: AppScope,
    pub sink: MainViewModelSink,
    pub theme: Theme,
    pub canvas: CanvasView,
    /// The window's height, for the library view.
    pub window_height: Signal<f64>,
    /// The properties panel's text box, which [`crate::ui::main_window`]
    /// focuses when the model asks.
    pub text_editor: rustolonia::NodeRef<TextBox>,
}

impl Ctx {
    /// The canvas, for `Send` callbacks.
    pub fn canvas_handle(&self) -> UiOnly<CanvasView> {
        UiOnly::new(self.canvas.clone())
    }
}

/// Runs `f` on the editor's model.
pub fn call(f: Call) {
    crate::ui::main().model.run(f);
}

/// Sends `action` to the model's `Run` command.
pub fn run(action: impl Into<String>) {
    let action = action.into();
    crate::ui::main().model.run(move |m| m.run(action));
}

/// A command that runs `f`, enabled while `enabled` is.
pub fn command(enabled: Signal<bool>, f: Call) -> Command {
    let execute = move |_: Variant| {
        call(f);
        Ok(())
    };
    Command::with_can_execute(enabled, execute).unwrap_or_else(|_| Command::new(execute))
}

/// A command that sends `action` to `Run`.
pub fn action(action: impl Into<String>) -> Command {
    let action = action.into();
    Command::new(move |_| {
        run(action.clone());
        Ok(())
    })
}

/// A command that runs `f` (on the UI thread, where commands run).
pub fn act(mut f: impl FnMut() + 'static) -> Command {
    Command::new(move |_| {
        f();
        Ok(())
    })
}

// ---- theme ------------------------------------------------------------------

/// The window's own colors, which follow the light or dark theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Window,
    Panel,
    Tray,
    Chip,
    Well,
    Border,
    BorderStrong,
    Muted,
    Caption,
    Subtle,
    /// Ordinary text, for controls that switch between it and another color.
    Text,
}

impl Tone {
    /// `#AARRGGBB` in the built-in dark and light themes.
    pub(super) fn argb(self, dark: bool) -> u32 {
        let (dark_argb, light_argb) = match self {
            Tone::Window => (dark_blue::windows_or(dark_blue::WINDOW, 0xFF1B1C1F), 0xFFF9F9F9),
            Tone::Panel => (dark_blue::windows_or(dark_blue::PANEL, 0xFF232428), 0xFFFFFFFF),
            Tone::Tray => (dark_blue::windows_or(dark_blue::CHROME, 0xFF1F2023), 0xFFF2F2F2),
            Tone::Chip => (dark_blue::windows_or(dark_blue::CARD, 0xFF26282C), 0xFFF9F9F9),
            Tone::Well => (dark_blue::windows_or(dark_blue::HOVER, 0xFF2C2E33), 0xFFF2F2F2),
            Tone::Border => (dark_blue::windows_or(dark_blue::BORDER, 0xFF2E3034), 0xFFD9D9D9),
            Tone::BorderStrong => (dark_blue::windows_or(dark_blue::INPUT_BORDER, 0xFF3A3C40), 0xFFB2B2B2),
            Tone::Muted => (dark_blue::windows_or(dark_blue::MUTED_TEXT, 0xFF8A8F98), 0xFF737373),
            Tone::Caption => (dark_blue::windows_or(dark_blue::SECONDARY_TEXT, 0xFFC0C4CC), 0xFF404040),
            Tone::Subtle => (dark_blue::windows_or(dark_blue::SECONDARY_TEXT, 0xFFC8CACE), 0xFF404040),
            Tone::Text => (dark_blue::windows_or(dark_blue::TEXT, 0xFFF2F3F5), 0xFF0D0D0D),
        };
        if dark {
            dark_argb
        } else {
            light_argb
        }
    }

    /// `#AARRGGBB` from a custom desktop [`crate::desktop_theme::Surface`].
    pub(super) fn in_surface(self, surface: &crate::ui::theme_kit::Surface) -> u32 {
        match self {
            Tone::Window => surface.window,
            Tone::Panel => surface.panel,
            Tone::Tray => surface.tray,
            Tone::Chip => surface.card,
            Tone::Well => surface.hover,
            Tone::Border => surface.border,
            Tone::BorderStrong => surface.input_border,
            Tone::Muted => surface.muted_text,
            Tone::Caption => surface.caption,
            Tone::Subtle => surface.secondary_text,
            Tone::Text => surface.text,
        }
    }
}

/// Whether the window shows its dark colors; follows the application's
/// actual theme variant and any active desktop palette.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub dark: Signal<bool>,
}

impl Theme {
    /// Dark until the application's theme says otherwise.
    pub fn new() -> Self {
        Self { dark: Signal::new(true) }
    }

    /// `#AARRGGBB` for `tone` now, tracked across dark/light and desktop-palette changes.
    pub fn argb(self, tone: Tone) -> u32 {
        let dark = self.dark.get();
        let resolved = crate::ui::theme_kit::active_theme();
        if resolved.custom_palette && resolved.dark == dark {
            tone.in_surface(&resolved.surface)
        } else {
            tone.argb(dark)
        }
    }

    /// `tone` now, tracked.
    pub fn get(self, tone: Tone) -> Brush {
        solid(self.argb(tone))
    }

    /// A brush binding that follows the theme.
    pub fn brush(self, tone: Tone) -> impl FnMut() -> Brush + 'static {
        move || self.get(tone)
    }
}

/// A solid `#AARRGGBB` brush.
pub fn solid(argb: u32) -> Brush {
    Brush::solid(Color::from(argb))
}

pub const TRANSPARENT: u32 = 0x00000000;
pub const WHITE: u32 = 0xFFFFFFFF;
/// The brand or active desktop accent for the current theme and platform.
pub fn brand_accent(theme: Theme) -> u32 {
    let dark = theme.dark.get();
    let resolved = crate::ui::theme_kit::active_theme();
    if resolved.custom_palette && resolved.dark == dark {
        return resolved.surface.accent;
    }
    if cfg!(windows) {
        if dark { dark_blue::ACCENT } else { 0xFF0068C3 }
    } else {
        0xFF2F5DA8
    }
}

/// The foreground brand color for indicators that need stronger contrast.
pub fn brand_text(theme: Theme) -> u32 {
    let dark = theme.dark.get();
    let resolved = crate::ui::theme_kit::active_theme();
    if resolved.custom_palette && resolved.dark == dark {
        return resolved.surface.accent_text;
    }
    if cfg!(windows) {
        if dark { dark_blue::ACCENT_TEXT } else { 0xFF0068C3 }
    } else {
        0xFF3D8BFF
    }
}

/// Foreground ink on top of [`brand_accent`].
pub fn brand_foreground(theme: Theme) -> u32 {
    let dark = theme.dark.get();
    let resolved = crate::ui::theme_kit::active_theme();
    if resolved.custom_palette && resolved.dark == dark {
        return resolved.surface.accent_foreground;
    }
    WHITE
}

/// Selection tint for active light-mode tool buttons and highlights.
pub fn brand_selection(theme: Theme) -> u32 {
    let dark = theme.dark.get();
    let resolved = crate::ui::theme_kit::active_theme();
    if resolved.custom_palette && resolved.dark == dark {
        return resolved.surface.selection;
    }
    0xFFDCEEFF
}
/// Picked captures, favorites and unsaved edits.
pub const ORANGE: u32 = 0xFFF5A623;
/// Capture and narration.
pub const RED: u32 = 0xFFB3261E;

// ---- converters ---------------------------------------------------------------

/// `#AARRGGBB` text to a brush; transparent when it does not parse
/// (`ColorBrushConverter`).
pub fn color_brush(hex: &str) -> Brush {
    Color::parse_hex(hex).map(Brush::solid).unwrap_or_else(|| solid(TRANSPARENT))
}

/// Seconds as `m:ss.f` (`TimeConverter`).
pub fn time_text(seconds: f64) -> String {
    let seconds = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
    // Round to tenths first, so 59.97 s carries into the minute ("1:00.0", not "0:60.0").
    let tenths = (seconds * 10.0).round_ties_even() as i64;
    format!("{}:{:02}.{}", tenths / 600, tenths % 600 / 10, tenths % 10)
}

/// A slider's value as its label shows it: whole numbers without decimals,
/// formatted using the active locale's decimal separator.
pub fn number_text(value: f64) -> String {
    jiffshot_i18n::format_decimal(crate::i18n::current(), value)
}

/// A file URI's or path's file name, decoded (recent file headers).
pub fn file_name(uri: &str) -> String {
    crate::ui::recent_file_name(uri)
}

// ---- recurring controls -----------------------------------------------------

/// A reactive localized panel section heading.
pub fn section_key(theme: Theme, key: &'static str) -> El<TextBlock> {
    TextBlock::el()
        .text(crate::i18n::text(key))
        .font_size(11.0)
        .font_weight(FontWeight::DemiBold)
        .foreground(theme.brush(Tone::Muted))
        .margin((0.0, 14.0, 0.0, 6.0))
}

/// Reactive localized small muted text.
pub fn note_key(theme: Theme, key: &'static str) -> El<TextBlock> {
    TextBlock::el()
        .text(crate::i18n::text(key))
        .font_size(11.0)
        .foreground(theme.brush(Tone::Muted))
        .text_wrapping(rustolonia::TextWrapping::Wrap)
}

/// A reactive localized compact button for panel actions (uses Rustolonia's reactive closure `content`).
pub fn chip_key(key: &'static str) -> El<Button> {
    Button::el()
        .content(crate::i18n::text(key))
        .padding((8.0, 3.0))
        .margin((0.0, 0.0, 4.0, 4.0))
        .font_size(11.5)
}

/// A flat status-bar button (`Button.bar`).
pub fn bar(label: impl Into<AnyEl>) -> El<Button> {
    Button::el().content(label.into()).padding((8.0, 2.0)).min_height(0.0).font_size(12.0).background(solid(TRANSPARENT))
}

/// A thin vertical divider between groups of buttons.
pub fn rule(theme: Theme, margin: (f64, f64)) -> El<Rectangle> {
    Rectangle::el().width(1.0).fill(theme.brush(Tone::BorderStrong)).margin(margin)
}

/// A label that shows a slider's value, docked right of it.
pub fn value_label(value: Signal<f64>) -> El<TextBlock> {
    TextBlock::el()
        .text(move || number_text(value.get()))
        .width(36.0)
        .text_alignment(rustolonia::TextAlignment::Right)
        .vertical_alignment(rustolonia::VerticalAlignment::Center)
        .dock_panel_dock(rustolonia::Dock::Right)
}

/// Keeps event subscriptions alive only for the current [`ReactiveScope`].
/// Unlike `El::on_*` helpers (which retain subscriptions in `AppScope` for the
/// life of the process), these unsubscribe when a dynamic list item is removed.
pub fn retain_in_scope(subs: Vec<EventSubscription>) -> Result<()> {
    Effect::new(move || {
        let _keep = &subs;
        Ok(())
    })?;
    Ok(())
}

/// Gives the control a context menu whose items are built only while the menu
/// is open, and torn down once it closes. Both the menu subscriptions and its
/// opened items are tied to the current [`ReactiveScope`], so dynamic list
/// items do not eagerly instantiate or leak idle menu controls.
pub fn with_lazy_context_menu<T, F>(el: El<T>, build: F) -> El<T>
where
    T: Upcast<Control> + 'static,
    F: Fn() -> Vec<AnyEl> + 'static,
{
    el.with_op(move |scope, control| {
        let menu = ContextMenu::new()?;
        Upcast::<Control>::upcast_ref(control).set_context_menu(Some(&menu))?;
        let state = Rc::new(RefCell::new(None::<ReactiveScope>));
        let build = Rc::new(build);

        let open_scope = scope.clone();
        let open_menu = UiOnly::new(menu.clone());
        let open_state = UiOnly::new(state.clone());
        let open_build = UiOnly::new(build);
        let opening = menu.subscribe_opening(move |_| {
            if let Some(previous) = open_state.get().borrow_mut().take() {
                previous.dispose();
            }
            let reactive = ReactiveScope::new();
            let controls = reactive.run(|| {
                (open_build.get())()
                    .into_iter()
                    .map(|item| item.build(&open_scope))
                    .collect::<Result<Vec<_>>>()
            });
            *open_state.get().borrow_mut() = Some(reactive);
            if let Ok(controls) = controls {
                if let Ok(list) = open_menu.get().items() {
                    let _ = list.clear();
                    for item in controls {
                        let _ = list.add(item);
                    }
                }
            }
        })?;

        let close_scope = scope.clone();
        let close_menu = UiOnly::new(menu.clone());
        let close_state = UiOnly::new(state.clone());
        let closed = menu.subscribe_closed(move |_| {
            let menu = close_menu.clone();
            let state = close_state.clone();
            // Defer teardown by one dispatcher turn so a clicked MenuItem
            // command executes before its items are cleared.
            let _ = close_scope.post(move || {
                if menu.get().is_open().unwrap_or(false) {
                    return;
                }
                if let Ok(list) = menu.get().items() {
                    let _ = list.clear();
                }
                if let Some(reactive) = state.get().borrow_mut().take() {
                    reactive.dispose();
                }
            });
        })?;

        struct Cleanup {
            scope: AppScope,
            control: Control,
            menu: ContextMenu,
            state: Rc<RefCell<Option<ReactiveScope>>>,
            _subs: [EventSubscription; 2],
        }
        impl Drop for Cleanup {
            fn drop(&mut self) {
                if let Ok(list) = self.menu.items() {
                    let _ = list.clear();
                }
                let _ = self.control.set_context_menu(None);
                if let Some(reactive) = self.state.borrow_mut().take() {
                    // Drop may run inside ReactiveScope::dispose; defer
                    // disposing the menu's scope to avoid re-entering it.
                    let pending = UiOnly::new(Cell::new(Some(reactive)));
                    let _ = self.scope.post(move || {
                        if let Some(reactive) = pending.get().take() {
                            reactive.dispose();
                        }
                    });
                }
            }
        }
        let cleanup = Cleanup {
            scope: scope.clone(),
            control: Upcast::<Control>::upcast_ref(control).clone(),
            menu,
            state,
            _subs: [opening, closed],
        };
        Effect::new(move || {
            let _keep = &cleanup;
            Ok(())
        })?;
        Ok(())
    })
}

/// Keeps the items of a menu, menu item or flyout built from `data`: they
/// are rebuilt whenever what `data` reads changes to something new.
pub fn reactive_items<T, D, F, B>(el: El<T>, items: fn(&T) -> Result<ItemList>, mut data: F, build: B) -> El<T>
where
    T: Clone + 'static,
    D: PartialEq + 'static,
    F: FnMut() -> D + 'static,
    B: Fn(&D) -> Vec<AnyEl> + 'static,
{
    el.with_op(move |scope, owner| {
        let (scope, owner) = (scope.clone(), owner.clone());
        let shown: RefCell<Option<D>> = RefCell::new(None);
        let built_in: Cell<Option<ReactiveScope>> = Cell::new(None);
        Effect::new(move || {
            let next = data();
            if shown.borrow().as_ref() == Some(&next) {
                return Ok(());
            }
            if let Some(previous) = built_in.take() {
                previous.dispose();
            }
            let reactive = ReactiveScope::new();
            let controls = reactive.run(|| build(&next).into_iter().map(|el| el.build(&scope)).collect::<Result<Vec<_>>>());
            built_in.set(Some(reactive));
            *shown.borrow_mut() = Some(next);
            let list = items(&owner)?;
            list.clear()?;
            for control in controls? {
                list.add(control)?;
            }
            Ok(())
        })?;
        Ok(())
    })
}

/// A list of strings bound to a string property: picking an entry sets `value`, and
/// `value` selects its entry (none when it is not listed).
pub fn choice_box(theme: Theme, items: impl Fn() -> Vec<String> + 'static, value: Signal<String>) -> El<ComboBox> {
    choices(theme, items, |entry| entry.to_owned(), move || value.get(), move |picked| value.set_if_changed(picked))
}

/// A list of canonical string IDs bound to `value` while rendering localized
/// display labels from `label_of` (reactively updated when the UI language changes).
pub fn choice_box_mapped(
    theme: Theme,
    items: impl Fn() -> Vec<String> + 'static,
    value: Signal<String>,
    label_of: impl Fn(jiffshot_i18n::Language, &str) -> String + 'static,
) -> El<ComboBox> {
    choices(
        theme,
        items,
        move |entry| label_of(crate::i18n::current(), entry),
        move || value.get(),
        move |picked| value.set_if_changed(picked),
    )
}

/// A list of canonical IDs that displays localized labels and calls `pick` with
/// the canonical ID before resetting selection.
pub fn action_box_mapped(
    theme: Theme,
    items: impl Fn() -> Vec<String> + 'static,
    pick: impl Fn(String) + 'static,
    label_of: impl Fn(jiffshot_i18n::Language, &str) -> String + 'static,
) -> El<ComboBox> {
    choices(
        theme,
        items,
        move |entry| label_of(crate::i18n::current(), entry),
        String::new,
        pick,
    )
    .with_op(|scope, combo| {
        let (scope, reset) = (scope.clone(), combo.clone());
        combo.clone().on_selection_changed(&scope.clone(), move |_| {
            if reset.selected_index().unwrap_or(-1) >= 0 {
                let reset = reset.clone();
                let _ = scope.post(move || {
                    let _ = reset.set_selected_index(-1);
                });
            }
        })?;
        Ok(())
    })
}

fn choices(
    theme: Theme,
    items: impl Fn() -> Vec<String> + 'static,
    label_of: impl Fn(&str) -> String + 'static,
    current: impl Fn() -> String + 'static,
    pick: impl Fn(String) + 'static,
) -> El<ComboBox> {
    ComboBox::el().with_op(move |scope, combo| {
        let shown: Arc<Mutex<Shown>> = Arc::default();
        // Set while the list or its selection is changed from here.
        let syncing = Arc::new(AtomicBool::new(false));
        {
            let (combo, shown, syncing) = (combo.clone(), shown.clone(), syncing.clone());
            Effect::new(move || {
                let list = items();
                let labels: Vec<String> = list.iter().map(|entry| label_of(entry)).collect();
                let value = current();
                let text = theme.get(Tone::Text);
                syncing.store(true, Ordering::SeqCst);
                let result = show_choices(&combo, &shown, list, labels, text, &value);
                syncing.store(false, Ordering::SeqCst);
                result
            })?;
        }
        let reader = combo.clone();
        combo.clone().on_selection_changed(scope, move |_| {
            if syncing.load(Ordering::SeqCst) {
                return;
            }
            let index = reader.selected_index().unwrap_or(-1);
            let list = shown.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(picked) = usize::try_from(index).ok().and_then(|i| list.items.get(i)).cloned() {
                drop(list);
                pick(picked);
            }
        })?;
        Ok(())
    })
}

/// What a list shows: its canonical entries, rendered labels, and text color
/// (an entry draws itself in the closed box, outside the theme's styles).
#[derive(Default)]
struct Shown {
    items: Vec<String>,
    labels: Vec<String>,
    text: Option<Brush>,
}

/// Lists `list` in `combo` (when it, its labels, or the text color changed)
/// and selects `value`.
fn show_choices(
    combo: &ComboBox,
    shown: &Mutex<Shown>,
    list: Vec<String>,
    labels: Vec<String>,
    text: Brush,
    value: &str,
) -> Result<()> {
    let mut current = shown.lock().unwrap_or_else(PoisonError::into_inner);
    if current.items != list || current.labels != labels || current.text != Some(text) {
        let items = combo.items()?;
        // Rebuilding the entries drops the selection; it is restored below.
        combo.set_selected_index(-1)?;
        items.clear()?;
        for label in &labels {
            items.add({
                let control = ComboBoxItem::new()?;
                control.set_content(&{
                    let control = TextBlock::new()?;
                    control.set_text(label)?;
                    control.set_foreground(text)?;
                    control
                })?;
                control
            })?;
        }
        *current = Shown { items: list, labels, text: Some(text) };
    }
    let index = current.items.iter().position(|s| s == value).and_then(|i| i32::try_from(i).ok()).unwrap_or(-1);
    if combo.selected_index()? != index {
        combo.set_selected_index(index)?;
    }
    Ok(())
}

/// A toggle that shows `value` (one way) and runs `toggle` when clicked; it
/// shows `value` again afterwards, so a toggle the model refused springs
/// back.
pub fn one_way_toggle(value: impl Fn() -> bool + Clone + 'static, toggle: impl Fn() + 'static) -> El<rustolonia::ToggleButton> {
    let shown = value.clone();
    rustolonia::ToggleButton::el().checked(move || Some(shown())).with_op(move |scope, button| {
        let target = button.clone();
        button.clone().on_click(scope, move |_| {
            toggle();
            let _ = target.set_checked(Some(value()));
        })?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_text_shows_minutes_and_tenths() {
        assert_eq!(time_text(0.0), "0:00.0");
        assert_eq!(time_text(65.25), "1:05.2");
        assert_eq!(time_text(f64::NAN), "0:00.0");
        assert_eq!(time_text(59.97), "1:00.0");
        assert_eq!(time_text(119.96), "2:00.0");
        assert_eq!(time_text(3599.99), "60:00.0");
    }

    #[test]
    fn colors_that_do_not_parse_are_transparent() {
        assert_eq!(color_brush("#FF102030"), Brush::solid(Color::new(0xFF, 0x10, 0x20, 0x30)));
        assert_eq!(color_brush("not a color"), solid(TRANSPARENT));
    }

    #[test]
    fn labels_come_from_uris_and_values() {
        assert_eq!(file_name("file:///C:/Captures/My%20shot.png"), "My shot.png");
        assert_eq!(file_name("file:///tmp/caf%C3%A9%20%5C%20100%25.png"), "café \\ 100%.png");
        assert_eq!(file_name("file:///tmp/%é.png"), "%é.png");
        assert_eq!(number_text(28.0), "28");
        assert_eq!(number_text(2.46), "2.5");
        assert_eq!(number_text(-0.02), "0");
        assert_eq!(number_text(-0.96), "-1");
        assert_eq!(number_text(2.95), "3");
        assert_eq!(number_text(0.05), "0.1");
    }
}
