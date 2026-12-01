//! Shared Devolutions DarkBlue / Light / Linux desktop surface tokens,
//! primary/secondary button styles, and dialog chrome helpers used across
//! Preferences, editor dialogs, and notifications.

use super::capture_view::parts;
pub use crate::desktop_theme::{RequestedVariant, ResolvedTheme, Surface};
use rustolonia::{
    AppScope, Brush, Color, Effect, El, FontWeight, Result, Signal, Style, StyleSheet,
    StyledElement, ThemeVariant, Upcast, Window,
};
use std::cell::RefCell;
use std::time::Duration;

pub fn argb_color(argb: u32) -> Color {
    Color::from(argb)
}

pub fn solid(argb: u32) -> Brush {
    Brush::solid(Color::from(argb))
}

/// Visual button roles following RDM and UniGetUI's primary/secondary hierarchy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonRole {
    Primary,
    Secondary,
    Compact,
    Link,
}

impl ButtonRole {
    pub const fn class_pair(self) -> (&'static str, &'static str) {
        match self {
            ButtonRole::Primary => ("jiffshot-btn-primary-dark", "jiffshot-btn-primary-light"),
            ButtonRole::Secondary => (
                "jiffshot-btn-secondary-dark",
                "jiffshot-btn-secondary-light",
            ),
            ButtonRole::Compact => ("jiffshot-btn-compact-dark", "jiffshot-btn-compact-light"),
            ButtonRole::Link => ("jiffshot-btn-link-dark", "jiffshot-btn-link-light"),
        }
    }
}

thread_local! {
    static ACTIVE_THEME: RefCell<Option<Signal<ResolvedTheme>>> = const { RefCell::new(None) };
    static CURRENT_PREFERENCE: RefCell<String> = RefCell::new(crate::settings::DEFAULT_THEME.to_owned());
    static LAST_STYLED: RefCell<Option<(Surface, Surface)>> = const { RefCell::new(None) };
}

fn to_theme_variant(variant: RequestedVariant) -> ThemeVariant {
    match variant {
        RequestedVariant::Default => ThemeVariant::Default,
        RequestedVariant::Light => ThemeVariant::Light,
        RequestedVariant::Dark => ThemeVariant::Dark,
    }
}

fn resolve_for_scope(scope: &AppScope, preference: &str) -> ResolvedTheme {
    let fallback_dark = parts::dark_theme(scope);
    #[cfg(target_os = "linux")]
    {
        crate::linux::theme::resolve_current(preference, fallback_dark)
    }
    #[cfg(not(target_os = "linux"))]
    {
        crate::desktop_theme::resolve_theme(
            preference,
            crate::desktop_theme::PortalAppearance::default(),
            None,
            fallback_dark,
        )
    }
}

/// Initializes the UI-thread reactive theme signal once at root scope.
pub fn init(scope: &AppScope) {
    ACTIVE_THEME.with(|slot| {
        if slot.borrow().is_none() {
            let initial = ResolvedTheme::standard(parts::dark_theme(scope));
            *slot.borrow_mut() = Some(Signal::new(initial));
        }
    });
}

/// Returns the current resolved theme, tracking reactive updates when called
/// inside an Avalonia binding or [`Effect`].
pub fn active_theme() -> ResolvedTheme {
    ACTIVE_THEME
        .with(|slot| slot.borrow().map(|sig| sig.get()))
        .unwrap_or_else(|| ResolvedTheme::standard(true))
}

/// Returns the active [`Surface`] matching `dark`, tracking reactive theme updates
/// even when the desktop palette changes without flipping dark/light polarity.
pub fn surface_for(dark: bool) -> Surface {
    let resolved = active_theme();
    if resolved.dark == dark {
        resolved.surface
    } else {
        Surface::for_theme(dark)
    }
}

/// Applies `preference` (`"Dark"`, `"Light"`, `"System"`, or `"Omarchy"` on Linux)
/// to `scope`, updating Avalonia's theme variant, reactive surfaces, and stylesheets.
pub fn apply_preference(scope: &AppScope, preference: &str) -> Result<()> {
    init(scope);
    CURRENT_PREFERENCE.with(|slot| {
        let mut current = slot.borrow_mut();
        if current.as_str() != preference {
            current.clear();
            current.push_str(preference);
        }
    });

    let mut resolved = resolve_for_scope(scope, preference);
    scope.set_requested_theme_variant(to_theme_variant(resolved.variant))?;
    // Under ThemeVariant::Default, Avalonia may flip its actual variant synchronously.
    if resolved.variant == RequestedVariant::Default {
        resolved = resolve_for_scope(scope, preference);
    }

    ACTIVE_THEME.with(|slot| {
        if let Some(sig) = *slot.borrow() {
            sig.set_if_changed(resolved);
        }
    });

    let (dark_surface, light_surface) = if resolved.dark {
        (resolved.surface, Surface::for_theme(false))
    } else {
        (Surface::for_theme(true), resolved.surface)
    };
    sync_styles(scope, dark_surface, light_surface)?;
    Ok(())
}

/// Re-applies the active theme preference after an OS/portal/Omarchy change.
pub fn refresh_active_theme(scope: &AppScope) -> Result<()> {
    let preference = CURRENT_PREFERENCE.with(|slot| slot.borrow().clone());
    apply_preference(scope, &preference)
}

/// Builds the application-wide stylesheet for primary, secondary, compact, and
/// link buttons, plus compact Preferences tabs.
#[cfg(test)]
pub fn build_stylesheet() -> StyleSheet {
    build_stylesheet_for(Surface::for_theme(true), Surface::for_theme(false))
}

/// Builds the button/tab stylesheet using explicit dark and light [`Surface`] palettes.
pub fn build_stylesheet_for(dark_surface: Surface, light_surface: Surface) -> StyleSheet {
    let mut rules = Vec::new();
    let fade = Duration::from_millis(90);

    for (s, suffix) in [(dark_surface, "dark"), (light_surface, "light")] {
        let accent_fg = argb_color(s.accent_foreground);

        let primary = format!("jiffshot-btn-primary-{suffix}");
        rules.push(
            Style::control("Button")
                .class(&primary)
                .min_width(96.0)
                .height(32.0)
                .padding((16.0, 5.0))
                .corner_radius(4.0)
                .border_thickness(1.0)
                .font_size(13.0)
                .font_weight(FontWeight::DemiBold)
                .background(argb_color(s.accent))
                .border_brush(argb_color(s.accent_hover))
                .foreground(accent_fg)
                .transition_background(fade)
                .transition_border_brush(fade),
        );
        rules.push(
            Style::control("Button")
                .class(&primary)
                .hover()
                .background(argb_color(s.accent_hover))
                .border_brush(argb_color(s.accent_hover))
                .foreground(accent_fg),
        );
        rules.push(
            Style::control("Button")
                .class(&primary)
                .pressed()
                .background(argb_color(s.accent_pressed))
                .border_brush(argb_color(s.accent_pressed))
                .foreground(accent_fg),
        );
        rules.push(
            Style::control("Button")
                .class(&primary)
                .disabled()
                .opacity(0.45),
        );

        let secondary = format!("jiffshot-btn-secondary-{suffix}");
        rules.push(
            Style::control("Button")
                .class(&secondary)
                .min_width(96.0)
                .height(32.0)
                .padding((16.0, 5.0))
                .corner_radius(4.0)
                .border_thickness(1.0)
                .font_size(13.0)
                .background(argb_color(s.card))
                .border_brush(argb_color(s.input_border))
                .foreground(argb_color(s.text))
                .transition_background(fade)
                .transition_border_brush(fade),
        );
        rules.push(
            Style::control("Button")
                .class(&secondary)
                .hover()
                .background(argb_color(s.hover))
                .border_brush(argb_color(s.strong_border))
                .foreground(argb_color(s.text)),
        );
        rules.push(
            Style::control("Button")
                .class(&secondary)
                .pressed()
                .background(argb_color(s.pressed))
                .border_brush(argb_color(s.strong_border))
                .foreground(argb_color(s.text)),
        );
        rules.push(
            Style::control("Button")
                .class(&secondary)
                .disabled()
                .opacity(0.45),
        );

        let compact = format!("jiffshot-btn-compact-{suffix}");
        rules.push(
            Style::control("Button")
                .class(&compact)
                .min_height(28.0)
                .height(28.0)
                .padding((12.0, 4.0))
                .corner_radius(4.0)
                .border_thickness(1.0)
                .font_size(12.0)
                .background(argb_color(s.card))
                .border_brush(argb_color(s.input_border))
                .foreground(argb_color(s.text))
                .transition_background(fade)
                .transition_border_brush(fade),
        );
        rules.push(
            Style::control("Button")
                .class(&compact)
                .hover()
                .background(argb_color(s.hover))
                .border_brush(argb_color(s.strong_border))
                .foreground(argb_color(s.text)),
        );
        rules.push(
            Style::control("Button")
                .class(&compact)
                .pressed()
                .background(argb_color(s.pressed))
                .border_brush(argb_color(s.strong_border))
                .foreground(argb_color(s.text)),
        );
        rules.push(
            Style::control("Button")
                .class(&compact)
                .disabled()
                .opacity(0.45),
        );

        let link = format!("jiffshot-btn-link-{suffix}");
        rules.push(
            Style::control("Button")
                .class(&link)
                .height(30.0)
                .padding((12.0, 4.0))
                .corner_radius(4.0)
                .border_thickness(1.0)
                .font_size(12.5)
                .background(argb_color(s.card))
                .border_brush(argb_color(s.border))
                .foreground(argb_color(s.accent_text))
                .transition_background(fade)
                .transition_border_brush(fade),
        );
        rules.push(
            Style::control("Button")
                .class(&link)
                .hover()
                .background(argb_color(s.hover))
                .border_brush(argb_color(s.accent_text))
                .foreground(argb_color(s.accent_text)),
        );
        rules.push(
            Style::control("Button")
                .class(&link)
                .pressed()
                .background(argb_color(s.pressed))
                .border_brush(argb_color(s.accent_text))
                .foreground(argb_color(s.accent_text)),
        );
    }

    rules.push(
        Style::control("TabItem")
            .class("jiffshot-prefs-tab")
            .font_size(13.5)
            .font_weight(FontWeight::Normal)
            .min_height(36.0)
            .padding((14.0, 6.0)),
    );
    rules.push(
        Style::control("TabItem")
            .class("jiffshot-prefs-tab")
            .selected()
            .font_weight(FontWeight::DemiBold),
    );

    StyleSheet::from(rules)
}

fn sync_styles(scope: &AppScope, dark_surface: Surface, light_surface: Surface) -> Result<()> {
    let pair = (dark_surface, light_surface);
    let already = LAST_STYLED.with(|last| *last.borrow() == Some(pair));
    if !already {
        scope.apply_styles(build_stylesheet_for(dark_surface, light_surface))?;
        LAST_STYLED.with(|last| *last.borrow_mut() = Some(pair));
    }
    Ok(())
}

/// Ensures the shared button/tab stylesheet is installed on `scope`.
pub fn ensure_styles(scope: &AppScope) -> Result<()> {
    let resolved = active_theme();
    let (dark_surface, light_surface) = if resolved.dark {
        (resolved.surface, Surface::for_theme(false))
    } else {
        (Surface::for_theme(true), resolved.surface)
    };
    sync_styles(scope, dark_surface, light_surface)
}

/// Applies a theme-following button role class to an imperative control.
pub fn apply_role_to_control(
    control: &impl Upcast<StyledElement>,
    dark: bool,
    role: ButtonRole,
) -> Result<()> {
    let (dark_cls, light_cls) = role.class_pair();
    let (want, drop) = if dark {
        (dark_cls, light_cls)
    } else {
        (light_cls, dark_cls)
    };
    let classes = control.upcast_ref().classes()?;
    let _ = classes.remove_value(drop);
    if !classes.contains(want)? {
        classes.add(want)?;
    }
    Ok(())
}

/// Attaches a reactive theme-aware [`ButtonRole`] to a declarative element.
pub fn with_role<T>(el: El<T>, dark: Signal<bool>, role: ButtonRole) -> El<T>
where
    T: Upcast<StyledElement> + Clone + 'static,
{
    el.with_op(move |scope, control| {
        ensure_styles(scope)?;
        let target = control.clone();
        Effect::new(move || apply_role_to_control(&target, dark.get(), role))?;
        Ok(())
    })
}

/// Styles `window` with Jiffshot's active surface background, shared button
/// styles, and Windows DWM caption colors, updating `dark` on live theme and
/// desktop-palette switches. Subscriptions are attached to `subs` so closing a
/// dialog or Preferences window releases its COM handle instead of pinning it
/// in `AppScope`.
pub fn bind_window_theme(
    scope: &AppScope,
    window: &Window,
    dark: Signal<bool>,
    subs: &parts::Subscriptions,
) -> Result<()> {
    init(scope);
    ensure_styles(scope)?;
    let initial = active_theme();
    dark.set_if_changed(initial.dark);
    window.set_background(solid(initial.surface.window))?;

    #[cfg(windows)]
    {
        let app = scope.clone();
        let target = super::UiOnly::new(window.clone());
        subs.keep(window.subscribe_loaded(move |_| {
            super::native_theme::apply(&app, target.get());
        })?);
    }

    // Track live palette updates (including Omarchy / portal accent switches
    // where dark/light polarity stays the same). Disposed with the dialog's ReactiveScope.
    let target = super::UiOnly::new(window.clone());
    #[cfg(windows)]
    let effect_app = scope.clone();
    Effect::new(move || {
        let resolved = active_theme();
        dark.set_if_changed(resolved.dark);
        let _ = target.get().set_background(solid(resolved.surface.window));
        #[cfg(windows)]
        super::native_theme::apply(&effect_app, target.get());
        Ok(())
    })?;

    let app = scope.clone();
    let target = super::UiOnly::new(window.clone());
    subs.keep(window.subscribe_actual_theme_variant_changed(move |_| {
        let _ = refresh_active_theme(&app);
        let resolved = active_theme();
        dark.set_if_changed(resolved.dark);
        let _ = target.get().set_background(solid(resolved.surface.window));
        #[cfg(windows)]
        super::native_theme::apply(&app, target.get());
    })?);

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stylesheet_includes_primary_secondary_and_tab_rules() {
        let json = build_stylesheet().to_json();
        assert!(json.contains("jiffshot-btn-primary-dark"));
        assert!(json.contains("jiffshot-btn-primary-light"));
        assert!(json.contains("jiffshot-btn-secondary-dark"));
        assert!(json.contains("jiffshot-btn-compact-dark"));
        assert!(json.contains("jiffshot-btn-link-dark"));
        assert!(json.contains("jiffshot-prefs-tab"));
    }

    #[test]
    fn dark_and_light_surfaces_maintain_contrast_hierarchy() {
        let dark = Surface::for_theme(true);
        let light = Surface::for_theme(false);
        assert_ne!(dark.window, dark.card);
        assert_ne!(light.window, light.card);
        assert_ne!(dark.accent, dark.card);
        assert_ne!(light.accent, light.card);
    }

    #[test]
    fn custom_stylesheet_applies_accent_and_contrast_foreground() {
        let custom_dark = Surface::with_accent(true, crate::desktop_theme::Rgb::new(0x88, 0xC0, 0xD0));
        let json = build_stylesheet_for(custom_dark, Surface::for_theme(false)).to_json();
        assert!(
            json.contains(&custom_dark.accent.to_string()),
            "stylesheet should contain custom accent ARGB {}",
            custom_dark.accent
        );
        assert!(
            json.contains(&custom_dark.accent_foreground.to_string()),
            "stylesheet should contain contrast foreground ARGB {}",
            custom_dark.accent_foreground
        );
        assert_ne!(custom_dark.accent_foreground, 0xFFFFFFFF);
    }
}
