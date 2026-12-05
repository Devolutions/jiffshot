//! UI-thread reactive i18n bridge over [`jiffshot_i18n`] and Rustolonia's
//! culture / resource APIs.

use jiffshot_i18n::{Language, LanguagePreference};
use rustolonia::{AppScope, Signal};
use std::cell::Cell;

thread_local! {
    static UI_LANGUAGE: Cell<Option<Signal<Language>>> = const { Cell::new(None) };
    static UI_PREFERENCE: Cell<LanguagePreference> = const { Cell::new(LanguagePreference::System) };
}

/// Initializes the UI-thread reactive language signal, sets the Rustolonia host
/// culture, and applies Avalonia `FluentTheme` string resource overrides.
pub fn init(scope: &AppScope, pref: LanguagePreference) -> Language {
    let sys = scope.system_culture().ok().filter(|s| !s.trim().is_empty());
    let lang = pref.resolve(sys.as_deref());
    jiffshot_i18n::set_language(lang);
    UI_PREFERENCE.with(|cell| cell.set(pref));
    UI_LANGUAGE.with(|cell| {
        if let Some(sig) = cell.get() {
            sig.set_if_changed(lang);
        } else {
            cell.set(Some(Signal::new(lang)));
        }
    });
    apply_host(scope, pref, lang, sys.as_deref());
    lang
}

/// Applies a new language preference live on the UI thread, updating the
/// process-wide catalog, the reactive `Signal<Language>`, `.NET`/`Avalonia`
/// culture, and `FluentTheme` string resources.
pub fn apply(scope: &AppScope, pref: LanguagePreference) -> Language {
    let sys = scope.system_culture().ok().filter(|s| !s.trim().is_empty());
    let lang = pref.resolve(sys.as_deref());
    jiffshot_i18n::set_language(lang);
    UI_PREFERENCE.with(|cell| cell.set(pref));
    UI_LANGUAGE.with(|cell| {
        if let Some(sig) = cell.get() {
            sig.set_if_changed(lang);
        } else {
            cell.set(Some(Signal::new(lang)));
        }
    });
    apply_host(scope, pref, lang, sys.as_deref());
    lang
}

fn apply_host(
    scope: &AppScope,
    pref: LanguagePreference,
    lang: Language,
    system_culture: Option<&str>,
) {
    let culture = pref.effective_culture_tag(system_culture);
    if let Err(error) = scope.set_culture(&culture) {
        eprintln!("i18n: could not set host culture to {culture}: {error}");
    }
    for &(key, value) in jiffshot_i18n::fluent_theme_resources(lang) {
        if let Err(error) = scope.set_resource(key, value) {
            eprintln!("i18n: could not set FluentTheme resource {key}: {error}");
            break;
        }
    }
}

/// Returns the active UI language, tracking the reactive language signal when
/// called inside an effect or reactive property closure.
#[must_use]
pub fn current() -> Language {
    UI_LANGUAGE.with(|cell| cell.get().map_or_else(jiffshot_i18n::language, |sig| sig.get()))
}

/// Returns the active language without subscribing the current reactive scope.
#[must_use]
pub fn untracked() -> Language {
    jiffshot_i18n::language()
}

/// Looks up `key` in the active language (reactively tracked on the UI thread).
#[must_use]
pub fn t(key: &'static str) -> String {
    jiffshot_i18n::t_for(current(), key).to_owned()
}

/// Looks up `key` with `{name}` substitutions (reactively tracked on the UI thread).
#[must_use]
pub fn tf(key: &'static str, args: &[(&str, &str)]) -> String {
    jiffshot_i18n::tf_for(current(), key, args)
}

/// Returns a reactive closure yielding the localized string for `key`.
pub fn text(key: &'static str) -> impl Fn() -> String + Clone + 'static {
    move || t(key)
}

/// Localizes a shortcut string for human-readable display in tooltips and dialogs.
///
/// Do not pass to Avalonia `input_gesture`/`hot_key` (which require canonical
/// English key names).
#[must_use]
pub fn shortcut_display(raw: &str) -> String {
    let platform = crate::ui::shortcut(raw);
    jiffshot_i18n::localize_shortcut(current(), &platform)
}

/// Reactive closure for a localized tooltip that includes a shortcut (`{shortcut}`).
pub fn tip_with_shortcut(
    key: &'static str,
    raw_shortcut: &'static str,
) -> impl Fn() -> String + Clone + 'static {
    move || {
        let sc = shortcut_display(raw_shortcut);
        tf(key, &[("shortcut", &sc)])
    }
}
