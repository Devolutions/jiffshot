//! Internationalization support for Jiffshot.
//!
//! Stores the active [`Language`] process-wide so UI, workflow, capture, and CLI
//! crates can format localized messages without depending on Rustolonia, while
//! the desktop UI layer mirrors changes into a reactive `Signal<Language>` and
//! synchronizes the Rustolonia host culture and `FluentTheme` string resources.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

/// Supported UI languages (matching Devolutions RDM's 18 supported locales).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Language {
    /// English (default fallback).
    #[default]
    En = 0,
    /// Czech.
    Cs = 1,
    /// German.
    De = 2,
    /// Spanish.
    Es = 3,
    /// French.
    Fr = 4,
    /// Hungarian.
    Hu = 5,
    /// Italian.
    It = 6,
    /// Japanese.
    Ja = 7,
    /// Norwegian Bokmål.
    Nb = 8,
    /// Dutch.
    Nl = 9,
    /// Polish.
    Pl = 10,
    /// Portuguese (Brazilian wording, neutral `pt` code).
    Pt = 11,
    /// Russian.
    Ru = 12,
    /// Swedish.
    Sv = 13,
    /// Turkish.
    Tr = 14,
    /// Ukrainian.
    Uk = 15,
    /// Chinese (Simplified).
    ZhHans = 16,
    /// Chinese (Traditional, Taiwan).
    ZhHantTw = 17,
}

impl Language {
    /// All 18 supported languages in display order (English first, then sorted by code).
    pub const ALL: [Language; 18] = [
        Language::En,
        Language::Cs,
        Language::De,
        Language::Es,
        Language::Fr,
        Language::Hu,
        Language::It,
        Language::Ja,
        Language::Nb,
        Language::Nl,
        Language::Pl,
        Language::Pt,
        Language::Ru,
        Language::Sv,
        Language::Tr,
        Language::Uk,
        Language::ZhHans,
        Language::ZhHantTw,
    ];

    /// Canonical language/locale code stored in `jiffshot.json` and matching RDM.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Cs => "cs",
            Self::De => "de",
            Self::Es => "es",
            Self::Fr => "fr",
            Self::Hu => "hu",
            Self::It => "it",
            Self::Ja => "ja",
            Self::Nb => "nb",
            Self::Nl => "nl",
            Self::Pl => "pl",
            Self::Pt => "pt",
            Self::Ru => "ru",
            Self::Sv => "sv",
            Self::Tr => "tr",
            Self::Uk => "uk",
            Self::ZhHans => "zh-Hans",
            Self::ZhHantTw => "zh-Hant-TW",
        }
    }

    /// Default BCP-47 culture tag for `.NET` / Avalonia `CultureInfo`.
    #[must_use]
    pub const fn culture_tag(self) -> &'static str {
        match self {
            Self::En => "en-US",
            Self::Cs => "cs-CZ",
            Self::De => "de-DE",
            Self::Es => "es-ES",
            Self::Fr => "fr-FR",
            Self::Hu => "hu-HU",
            Self::It => "it-IT",
            Self::Ja => "ja-JP",
            Self::Nb => "nb-NO",
            Self::Nl => "nl-NL",
            Self::Pl => "pl-PL",
            Self::Pt => "pt-BR",
            Self::Ru => "ru-RU",
            Self::Sv => "sv-SE",
            Self::Tr => "tr-TR",
            Self::Uk => "uk-UA",
            Self::ZhHans => "zh-CN",
            Self::ZhHantTw => "zh-TW",
        }
    }

    /// Endonym shown in language selectors regardless of the active language.
    #[must_use]
    pub const fn native_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Cs => "Čeština",
            Self::De => "Deutsch",
            Self::Es => "Español",
            Self::Fr => "Français",
            Self::Hu => "Magyar",
            Self::It => "Italiano",
            Self::Ja => "日本語",
            Self::Nb => "Norsk Bokmål",
            Self::Nl => "Nederlands",
            Self::Pl => "Polski",
            Self::Pt => "Português",
            Self::Ru => "Русский",
            Self::Sv => "Svenska",
            Self::Tr => "Türkçe",
            Self::Uk => "Українська",
            Self::ZhHans => "中文 (简体)",
            Self::ZhHantTw => "中文 (繁體)",
        }
    }

    /// Parses a BCP-47, POSIX, or legacy culture tag (e.g. `"fr-CA"`, `"zh-CHS"`,
    /// `"zh-TW"`, `"zh-Hant"`, `"nb_NO.UTF-8"`).
    #[must_use]
    pub fn from_tag(tag: &str) -> Option<Self> {
        let base = tag.trim().split(['.', '@']).next().unwrap_or_default();
        let mut subtags = base.split(['-', '_']).filter(|s| !s.is_empty());
        let primary = subtags.next()?.to_ascii_lowercase();
        let rest: Vec<String> = subtags.map(|s| s.to_ascii_lowercase()).collect();

        match primary.as_str() {
            "en" => Some(Self::En),
            "cs" => Some(Self::Cs),
            "de" => Some(Self::De),
            "es" => Some(Self::Es),
            "fr" => Some(Self::Fr),
            "hu" => Some(Self::Hu),
            "it" => Some(Self::It),
            "ja" => Some(Self::Ja),
            "nb" | "no" => Some(Self::Nb),
            "nl" => Some(Self::Nl),
            "pl" => Some(Self::Pl),
            "pt" => Some(Self::Pt),
            "ru" => Some(Self::Ru),
            "sv" => Some(Self::Sv),
            "tr" => Some(Self::Tr),
            "uk" => Some(Self::Uk),
            "zh" => {
                if rest
                    .iter()
                    .any(|s| matches!(s.as_str(), "hant" | "cht" | "tw" | "hk" | "mo"))
                {
                    Some(Self::ZhHantTw)
                } else {
                    Some(Self::ZhHans)
                }
            }
            _ => None,
        }
    }

    /// Resolves any locale tag, falling back to [`Language::En`].
    #[must_use]
    pub fn resolve_tag(tag: &str) -> Self {
        Self::from_tag(tag).unwrap_or(Self::En)
    }

    const fn from_u8(raw: u8) -> Self {
        match raw {
            1 => Self::Cs,
            2 => Self::De,
            3 => Self::Es,
            4 => Self::Fr,
            5 => Self::Hu,
            6 => Self::It,
            7 => Self::Ja,
            8 => Self::Nb,
            9 => Self::Nl,
            10 => Self::Pl,
            11 => Self::Pt,
            12 => Self::Ru,
            13 => Self::Sv,
            14 => Self::Tr,
            15 => Self::Uk,
            16 => Self::ZhHans,
            17 => Self::ZhHantTw,
            _ => Self::En,
        }
    }

    const fn uses_decimal_comma(self) -> bool {
        !matches!(self, Self::En | Self::Ja | Self::ZhHans | Self::ZhHantTw)
    }
}

/// Persisted language preference stored in `jiffshot.json`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LanguagePreference {
    /// Follow the operating system's display language.
    #[default]
    System,
    /// Always use a specific language.
    Fixed(Language),
}

impl LanguagePreference {
    /// All choices offered in Preferences, in index order (`System` + all 18 languages).
    pub const ALL: [LanguagePreference; 19] = [
        LanguagePreference::System,
        LanguagePreference::Fixed(Language::En),
        LanguagePreference::Fixed(Language::Cs),
        LanguagePreference::Fixed(Language::De),
        LanguagePreference::Fixed(Language::Es),
        LanguagePreference::Fixed(Language::Fr),
        LanguagePreference::Fixed(Language::Hu),
        LanguagePreference::Fixed(Language::It),
        LanguagePreference::Fixed(Language::Ja),
        LanguagePreference::Fixed(Language::Nb),
        LanguagePreference::Fixed(Language::Nl),
        LanguagePreference::Fixed(Language::Pl),
        LanguagePreference::Fixed(Language::Pt),
        LanguagePreference::Fixed(Language::Ru),
        LanguagePreference::Fixed(Language::Sv),
        LanguagePreference::Fixed(Language::Tr),
        LanguagePreference::Fixed(Language::Uk),
        LanguagePreference::Fixed(Language::ZhHans),
        LanguagePreference::Fixed(Language::ZhHantTw),
    ];

    /// Parses the `"language"` value from `jiffshot.json`.
    #[must_use]
    pub fn parse(raw: Option<&str>) -> Self {
        let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Self::System;
        };
        if raw.eq_ignore_ascii_case("system") || raw.eq_ignore_ascii_case("auto") {
            return Self::System;
        }
        Language::from_tag(raw).map_or(Self::System, Self::Fixed)
    }

    /// Canonical string persisted to `jiffshot.json`.
    #[must_use]
    pub const fn as_config_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Fixed(lang) => lang.code(),
        }
    }

    /// Index inside [`Self::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::System => 0,
            Self::Fixed(lang) => (lang as usize) + 1,
        }
    }

    /// Looks up a preference from its index in [`Self::ALL`].
    #[must_use]
    pub const fn from_index(index: usize) -> Self {
        if index == 0 || index >= Self::ALL.len() {
            Self::System
        } else {
            Self::ALL[index]
        }
    }

    /// Resolves the active [`Language`], honoring `JIFFSHOT_LANG` when set.
    #[must_use]
    pub fn resolve(self, system_culture: Option<&str>) -> Language {
        if let Some(overridden) = env_override() {
            return overridden;
        }
        match self {
            Self::Fixed(lang) => lang,
            Self::System => system_culture
                .filter(|tag| !tag.trim().is_empty())
                .and_then(Language::from_tag)
                .or_else(|| detect_system_culture().and_then(|tag| Language::from_tag(&tag)))
                .unwrap_or(Language::En),
        }
    }

    /// Returns the BCP-47 culture tag to apply to the `.NET` / Avalonia host.
    ///
    /// Preserves regional variants (such as `fr-CA` or `en-GB`) when the
    /// preference is [`Self::System`] and the host culture matches the resolved
    /// language, so decimal/date formatting stays regional.
    #[must_use]
    pub fn effective_culture_tag(self, system_culture: Option<&str>) -> String {
        if let Some(raw) = env_override_tag() {
            let lang = Language::resolve_tag(&raw);
            if looks_like_bcp47_region(&raw) && Language::from_tag(&raw) == Some(lang) {
                return normalize_bcp47(&raw);
            }
            return lang.culture_tag().to_owned();
        }
        let lang = self.resolve(system_culture);
        if matches!(self, Self::System) {
            if let Some(sys) = system_culture
                .map(str::trim)
                .filter(|s| !s.is_empty() && Language::from_tag(s) == Some(lang))
            {
                return normalize_bcp47(sys);
            }
        }
        lang.culture_tag().to_owned()
    }
}

fn looks_like_bcp47_region(tag: &str) -> bool {
    let normalized = normalize_bcp47(tag);
    normalized.contains('-')
        && normalized
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
}

fn normalize_bcp47(tag: &str) -> String {
    let base = tag.trim().split(['.', '@']).next().unwrap_or_default();
    base.replace('_', "-")
}

static ACTIVE_LANGUAGE: AtomicU8 = AtomicU8::new(Language::En as u8);

/// Returns the active process-wide [`Language`].
#[must_use]
pub fn language() -> Language {
    Language::from_u8(ACTIVE_LANGUAGE.load(Ordering::Acquire))
}

/// Sets the active process-wide [`Language`]. Returns `true` if it changed.
pub fn set_language(lang: Language) -> bool {
    ACTIVE_LANGUAGE.swap(lang as u8, Ordering::AcqRel) != lang as u8
}

fn env_override_tag() -> Option<String> {
    std::env::var("JIFFSHOT_LANG")
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// Returns the language forced by `JIFFSHOT_LANG`, if set.
#[must_use]
pub fn env_override() -> Option<Language> {
    env_override_tag().map(|tag| Language::resolve_tag(&tag))
}

/// Best-effort OS locale detection for pre-UI startup and CLI processes.
///
/// Inside the desktop UI, prefer Rustolonia's `scope.system_culture()` when available.
#[must_use]
pub fn detect_system_culture() -> Option<String> {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(var) {
            let trimmed = value.trim();
            if !trimmed.is_empty() && trimmed != "C" && trimmed != "POSIX" {
                return Some(normalize_bcp47(trimmed));
            }
        }
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
        let mut buf = [0u16; 85];
        // SAFETY: `buf` is a writable UTF-16 buffer of length `buf.len()`.
        let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
        if len > 1 {
            let text = String::from_utf16_lossy(&buf[..(len as usize - 1)]);
            if !text.trim().is_empty() {
                return Some(text);
            }
        }
    }
    None
}

struct Catalog {
    tables: [HashMap<String, String>; 18],
}

static CATALOG: OnceLock<Catalog> = OnceLock::new();

fn parse_catalog(raw: &'static str, name: &str) -> HashMap<String, String> {
    serde_json::from_str(raw)
        .unwrap_or_else(|error| panic!("embedded {name}.json catalog must be valid JSON: {error}"))
}

fn catalog() -> &'static Catalog {
    CATALOG.get_or_init(|| Catalog {
        tables: [
            parse_catalog(include_str!("../locales/en.json"), "en"),
            parse_catalog(include_str!("../locales/cs.json"), "cs"),
            parse_catalog(include_str!("../locales/de.json"), "de"),
            parse_catalog(include_str!("../locales/es.json"), "es"),
            parse_catalog(include_str!("../locales/fr.json"), "fr"),
            parse_catalog(include_str!("../locales/hu.json"), "hu"),
            parse_catalog(include_str!("../locales/it.json"), "it"),
            parse_catalog(include_str!("../locales/ja.json"), "ja"),
            parse_catalog(include_str!("../locales/nb.json"), "nb"),
            parse_catalog(include_str!("../locales/nl.json"), "nl"),
            parse_catalog(include_str!("../locales/pl.json"), "pl"),
            parse_catalog(include_str!("../locales/pt.json"), "pt"),
            parse_catalog(include_str!("../locales/ru.json"), "ru"),
            parse_catalog(include_str!("../locales/sv.json"), "sv"),
            parse_catalog(include_str!("../locales/tr.json"), "tr"),
            parse_catalog(include_str!("../locales/uk.json"), "uk"),
            parse_catalog(include_str!("../locales/zh-Hans.json"), "zh-Hans"),
            parse_catalog(include_str!("../locales/zh-Hant-TW.json"), "zh-Hant-TW"),
        ],
    })
}

/// Looks up `key` in `lang` without falling back to the raw key when missing.
#[must_use]
pub fn try_t_for(lang: Language, key: &str) -> Option<&'static str> {
    let cat = catalog();
    cat.tables[lang as usize]
        .get(key)
        .or_else(|| cat.tables[Language::En as usize].get(key))
        .map(String::as_str)
}

/// Looks up a static message key in `lang`, falling back to English then `key`.
#[must_use]
pub fn t_for(lang: Language, key: &'static str) -> &'static str {
    try_t_for(lang, key).unwrap_or(key)
}

/// Looks up a static message key in the active language.
#[must_use]
pub fn t(key: &'static str) -> &'static str {
    t_for(language(), key)
}

/// Looks up `key` in `lang` and replaces `{name}` placeholders with `args`.
#[must_use]
pub fn tf_for(lang: Language, key: &'static str, args: &[(&str, &str)]) -> String {
    let mut text = t_for(lang, key).to_owned();
    for &(name, value) in args {
        let needle = format!("{{{name}}}");
        if text.contains(&needle) {
            text = text.replace(&needle, value);
        }
    }
    text
}

/// Looks up `key` in the active language and replaces `{name}` placeholders.
#[must_use]
pub fn tf(key: &'static str, args: &[(&str, &str)]) -> String {
    tf_for(language(), key, args)
}

/// CLDR cardinal plural rule (`one` vs `other`) for supported languages.
///
/// In French and Brazilian Portuguese, `0` and `1` use singular; in CJK/Japanese
/// /Hungarian/Turkish there is no grammatical plural distinction on count phrases;
/// in Slavic (`ru`/`uk`) numbers ending in 1 except 11 are singular.
#[must_use]
pub const fn is_singular(lang: Language, count: usize) -> bool {
    match lang {
        Language::Fr | Language::Pt => count <= 1,
        Language::Ru | Language::Uk => count % 10 == 1 && count % 100 != 11,
        Language::Ja | Language::ZhHans | Language::ZhHantTw | Language::Hu | Language::Tr => {
            count == 1
        }
        _ => count == 1,
    }
}

/// Formats a count-dependent message in `lang`, substituting `{count}`.
#[must_use]
pub fn tp_for(
    lang: Language,
    key_one: &'static str,
    key_other: &'static str,
    count: usize,
) -> String {
    let key = if is_singular(lang, count) {
        key_one
    } else {
        key_other
    };
    let count_str = count.to_string();
    tf_for(lang, key, &[("count", &count_str)])
}

/// Formats a count-dependent message in the active language.
#[must_use]
pub fn tp(key_one: &'static str, key_other: &'static str, count: usize) -> String {
    tp_for(language(), key_one, key_other, count)
}

/// Formats a count-dependent message in `lang` with `{count}` plus extra `args`.
#[must_use]
pub fn tpf_for(
    lang: Language,
    key_one: &'static str,
    key_other: &'static str,
    count: usize,
    extra: &[(&str, &str)],
) -> String {
    let key = if is_singular(lang, count) {
        key_one
    } else {
        key_other
    };
    let count_str = count.to_string();
    let mut all = Vec::with_capacity(extra.len() + 1);
    all.push(("count", count_str.as_str()));
    all.extend_from_slice(extra);
    tf_for(lang, key, &all)
}

/// Formats a slider/numeric label with whole numbers omitted and locale decimal separator.
#[must_use]
pub fn format_decimal(lang: Language, value: f64) -> String {
    let shown = (value * 10.0).round() / 10.0 + 0.0;
    if shown.fract() == 0.0 {
        format!("{shown:.0}")
    } else if lang.uses_decimal_comma() {
        format!("{shown:.1}").replace('.', ",")
    } else {
        format!("{shown:.1}")
    }
}

/// Localizes human-readable keyboard shortcut strings for tooltips and dialogs.
///
/// Do NOT pass the output to Avalonia `KeyGesture.Parse` (which expects canonical English key names).
#[must_use]
pub fn localize_shortcut(lang: Language, text: &str) -> String {
    match lang {
        Language::Fr => text
            .replace("Print Screen", "Impr.\u{00A0}écran")
            .replace("PrtScn", "Impr.\u{00A0}écran")
            .replace("Backspace", "Retour arrière")
            .replace("Shift+", "Maj+")
            .replace("Delete", "Suppr")
            .replace("Enter", "Entrée")
            .replace("Esc", "Échap"),
        Language::De => text
            .replace("Print Screen", "Druck")
            .replace("PrtScn", "Druck")
            .replace("Backspace", "Rücktaste")
            .replace("Ctrl+", "Strg+")
            .replace("Shift+", "Umschalt+")
            .replace("Delete", "Entf")
            .replace("Enter", "Eingabe"),
        Language::Es => text
            .replace("Print Screen", "Impr Pant")
            .replace("PrtScn", "Impr Pant")
            .replace("Backspace", "Retroceso")
            .replace("Shift+", "Mayús+")
            .replace("Delete", "Supr")
            .replace("Enter", "Intro"),
        Language::It => text
            .replace("Print Screen", "Stamp")
            .replace("PrtScn", "Stamp")
            .replace("Shift+", "Maiusc+")
            .replace("Delete", "Canc")
            .replace("Enter", "Invio"),
        Language::Pt => text.replace("Delete", "Excluir"),
        _ => text.to_owned(),
    }
}

/// Avalonia `FluentTheme` `Application.Resources` string overrides for `lang`.
#[must_use]
pub const fn fluent_theme_resources(lang: Language) -> &'static [(&'static str, &'static str)] {
    match lang {
        Language::En => &[
            ("StringTextFlyoutCutText", "Cut"),
            ("StringTextFlyoutCopyText", "Copy"),
            ("StringTextFlyoutPasteText", "Paste"),
            ("StringScrollBarScrollHere", "Scroll Here"),
            ("StringScrollBarTop", "Top"),
            ("StringScrollBarBottom", "Bottom"),
            ("StringScrollBarPageUp", "Page Up"),
            ("StringScrollBarPageDown", "Page Down"),
            ("StringScrollBarScrollUp", "Scroll Up"),
            ("StringScrollBarScrollDown", "Scroll Down"),
            ("StringScrollBarLeftEdge", "Left Edge"),
            ("StringScrollBarRightEdge", "Right Edge"),
            ("StringScrollBarPageLeft", "Page Left"),
            ("StringScrollBarPageRight", "Page Right"),
            ("StringScrollBarScrollLeft", "Scroll Left"),
            ("StringScrollBarScrollRight", "Scroll Right"),
            ("StringDatePickerDayText", "day"),
            ("StringDatePickerMonthText", "month"),
            ("StringDatePickerYearText", "year"),
            ("StringTimePickerHourText", "hour"),
            ("StringTimePickerMinuteText", "minute"),
            ("StringTimePickerSecondText", "second"),
        ],
        Language::Cs => &[
            ("StringTextFlyoutCutText", "Vyjmout"),
            ("StringTextFlyoutCopyText", "Kopírovat"),
            ("StringTextFlyoutPasteText", "Vložit"),
            ("StringScrollBarScrollHere", "Posunout sem"),
            ("StringScrollBarTop", "Nahoru"),
            ("StringScrollBarBottom", "Dolů"),
            ("StringScrollBarPageUp", "O stránku nahoru"),
            ("StringScrollBarPageDown", "O stránku dolů"),
            ("StringScrollBarScrollUp", "Posunout nahoru"),
            ("StringScrollBarScrollDown", "Posunout dolů"),
            ("StringScrollBarLeftEdge", "Levý okraj"),
            ("StringScrollBarRightEdge", "Pravý okraj"),
            ("StringScrollBarPageLeft", "O stránku doleva"),
            ("StringScrollBarPageRight", "O stránku doprava"),
            ("StringScrollBarScrollLeft", "Posunout doleva"),
            ("StringScrollBarScrollRight", "Posunout doprava"),
            ("StringDatePickerDayText", "den"),
            ("StringDatePickerMonthText", "měsíc"),
            ("StringDatePickerYearText", "rok"),
            ("StringTimePickerHourText", "hodina"),
            ("StringTimePickerMinuteText", "minuta"),
            ("StringTimePickerSecondText", "sekunda"),
        ],
        Language::De => &[
            ("StringTextFlyoutCutText", "Ausschneiden"),
            ("StringTextFlyoutCopyText", "Kopieren"),
            ("StringTextFlyoutPasteText", "Einfügen"),
            ("StringScrollBarScrollHere", "Hierher scrollen"),
            ("StringScrollBarTop", "Oben"),
            ("StringScrollBarBottom", "Unten"),
            ("StringScrollBarPageUp", "Seite nach oben"),
            ("StringScrollBarPageDown", "Seite nach unten"),
            ("StringScrollBarScrollUp", "Nach oben scrollen"),
            ("StringScrollBarScrollDown", "Nach unten scrollen"),
            ("StringScrollBarLeftEdge", "Linker Rand"),
            ("StringScrollBarRightEdge", "Rechter Rand"),
            ("StringScrollBarPageLeft", "Seite nach links"),
            ("StringScrollBarPageRight", "Seite nach rechts"),
            ("StringScrollBarScrollLeft", "Nach links scrollen"),
            ("StringScrollBarScrollRight", "Nach rechts scrollen"),
            ("StringDatePickerDayText", "Tag"),
            ("StringDatePickerMonthText", "Monat"),
            ("StringDatePickerYearText", "Jahr"),
            ("StringTimePickerHourText", "Stunde"),
            ("StringTimePickerMinuteText", "Minute"),
            ("StringTimePickerSecondText", "Sekunde"),
        ],
        Language::Es => &[
            ("StringTextFlyoutCutText", "Cortar"),
            ("StringTextFlyoutCopyText", "Copiar"),
            ("StringTextFlyoutPasteText", "Pegar"),
            ("StringScrollBarScrollHere", "Desplazar aquí"),
            ("StringScrollBarTop", "Principio"),
            ("StringScrollBarBottom", "Final"),
            ("StringScrollBarPageUp", "Página arriba"),
            ("StringScrollBarPageDown", "Página abajo"),
            ("StringScrollBarScrollUp", "Desplazar arriba"),
            ("StringScrollBarScrollDown", "Desplazar abajo"),
            ("StringScrollBarLeftEdge", "Borde izquierdo"),
            ("StringScrollBarRightEdge", "Borde derecho"),
            ("StringScrollBarPageLeft", "Página izquierda"),
            ("StringScrollBarPageRight", "Página derecha"),
            ("StringScrollBarScrollLeft", "Desplazar izquierda"),
            ("StringScrollBarScrollRight", "Desplazar derecha"),
            ("StringDatePickerDayText", "día"),
            ("StringDatePickerMonthText", "mes"),
            ("StringDatePickerYearText", "año"),
            ("StringTimePickerHourText", "hora"),
            ("StringTimePickerMinuteText", "minuto"),
            ("StringTimePickerSecondText", "segundo"),
        ],
        Language::Fr => &[
            ("StringTextFlyoutCutText", "Couper"),
            ("StringTextFlyoutCopyText", "Copier"),
            ("StringTextFlyoutPasteText", "Coller"),
            ("StringScrollBarScrollHere", "Défiler ici"),
            ("StringScrollBarTop", "Haut"),
            ("StringScrollBarBottom", "Bas"),
            ("StringScrollBarPageUp", "Page précédente"),
            ("StringScrollBarPageDown", "Page suivante"),
            ("StringScrollBarScrollUp", "Défiler vers le haut"),
            ("StringScrollBarScrollDown", "Défiler vers le bas"),
            ("StringScrollBarLeftEdge", "Bord gauche"),
            ("StringScrollBarRightEdge", "Bord droit"),
            ("StringScrollBarPageLeft", "Page à gauche"),
            ("StringScrollBarPageRight", "Page à droite"),
            ("StringScrollBarScrollLeft", "Défiler vers la gauche"),
            ("StringScrollBarScrollRight", "Défiler vers la droite"),
            ("StringDatePickerDayText", "jour"),
            ("StringDatePickerMonthText", "mois"),
            ("StringDatePickerYearText", "année"),
            ("StringTimePickerHourText", "heure"),
            ("StringTimePickerMinuteText", "minute"),
            ("StringTimePickerSecondText", "seconde"),
        ],
        Language::Hu => &[
            ("StringTextFlyoutCutText", "Kivágás"),
            ("StringTextFlyoutCopyText", "Másolás"),
            ("StringTextFlyoutPasteText", "Beillesztés"),
            ("StringScrollBarScrollHere", "Görgetés ide"),
            ("StringScrollBarTop", "Tetejére"),
            ("StringScrollBarBottom", "Aljára"),
            ("StringScrollBarPageUp", "Oldal fel"),
            ("StringScrollBarPageDown", "Oldal le"),
            ("StringScrollBarScrollUp", "Görgetés felfelé"),
            ("StringScrollBarScrollDown", "Görgetés lefelé"),
            ("StringScrollBarLeftEdge", "Bal szél"),
            ("StringScrollBarRightEdge", "Jobb szél"),
            ("StringScrollBarPageLeft", "Oldal balra"),
            ("StringScrollBarPageRight", "Oldal jobbra"),
            ("StringScrollBarScrollLeft", "Görgetés balra"),
            ("StringScrollBarScrollRight", "Görgetés jobbra"),
            ("StringDatePickerDayText", "nap"),
            ("StringDatePickerMonthText", "hónap"),
            ("StringDatePickerYearText", "év"),
            ("StringTimePickerHourText", "óra"),
            ("StringTimePickerMinuteText", "perc"),
            ("StringTimePickerSecondText", "másodperc"),
        ],
        Language::It => &[
            ("StringTextFlyoutCutText", "Taglia"),
            ("StringTextFlyoutCopyText", "Copia"),
            ("StringTextFlyoutPasteText", "Incolla"),
            ("StringScrollBarScrollHere", "Scorri qui"),
            ("StringScrollBarTop", "In alto"),
            ("StringScrollBarBottom", "In basso"),
            ("StringScrollBarPageUp", "Pagina su"),
            ("StringScrollBarPageDown", "Pagina giù"),
            ("StringScrollBarScrollUp", "Scorri su"),
            ("StringScrollBarScrollDown", "Scorri giù"),
            ("StringScrollBarLeftEdge", "Bordo sinistro"),
            ("StringScrollBarRightEdge", "Bordo destro"),
            ("StringScrollBarPageLeft", "Pagina a sinistra"),
            ("StringScrollBarPageRight", "Pagina a destra"),
            ("StringScrollBarScrollLeft", "Scorri a sinistra"),
            ("StringScrollBarScrollRight", "Scorri a destra"),
            ("StringDatePickerDayText", "giorno"),
            ("StringDatePickerMonthText", "mese"),
            ("StringDatePickerYearText", "anno"),
            ("StringTimePickerHourText", "ora"),
            ("StringTimePickerMinuteText", "minuto"),
            ("StringTimePickerSecondText", "secondo"),
        ],
        Language::Ja => &[
            ("StringTextFlyoutCutText", "切り取り"),
            ("StringTextFlyoutCopyText", "コピー"),
            ("StringTextFlyoutPasteText", "貼り付け"),
            ("StringScrollBarScrollHere", "ここにスクロール"),
            ("StringScrollBarTop", "上端"),
            ("StringScrollBarBottom", "下端"),
            ("StringScrollBarPageUp", "1ページ上"),
            ("StringScrollBarPageDown", "1ページ下"),
            ("StringScrollBarScrollUp", "上にスクロール"),
            ("StringScrollBarScrollDown", "下にスクロール"),
            ("StringScrollBarLeftEdge", "左端"),
            ("StringScrollBarRightEdge", "右端"),
            ("StringScrollBarPageLeft", "1ページ左"),
            ("StringScrollBarPageRight", "1ページ右"),
            ("StringScrollBarScrollLeft", "左にスクロール"),
            ("StringScrollBarScrollRight", "右にスクロール"),
            ("StringDatePickerDayText", "日"),
            ("StringDatePickerMonthText", "月"),
            ("StringDatePickerYearText", "年"),
            ("StringTimePickerHourText", "時"),
            ("StringTimePickerMinuteText", "分"),
            ("StringTimePickerSecondText", "秒"),
        ],
        Language::Nb => &[
            ("StringTextFlyoutCutText", "Klipp ut"),
            ("StringTextFlyoutCopyText", "Kopier"),
            ("StringTextFlyoutPasteText", "Lim inn"),
            ("StringScrollBarScrollHere", "Rull hit"),
            ("StringScrollBarTop", "Øverst"),
            ("StringScrollBarBottom", "Nederst"),
            ("StringScrollBarPageUp", "Side opp"),
            ("StringScrollBarPageDown", "Side ned"),
            ("StringScrollBarScrollUp", "Rull opp"),
            ("StringScrollBarScrollDown", "Rull ned"),
            ("StringScrollBarLeftEdge", "Venstre kant"),
            ("StringScrollBarRightEdge", "Høyre kant"),
            ("StringScrollBarPageLeft", "Side til venstre"),
            ("StringScrollBarPageRight", "Side til høyre"),
            ("StringScrollBarScrollLeft", "Rull til venstre"),
            ("StringScrollBarScrollRight", "Rull til høyre"),
            ("StringDatePickerDayText", "dag"),
            ("StringDatePickerMonthText", "måned"),
            ("StringDatePickerYearText", "år"),
            ("StringTimePickerHourText", "time"),
            ("StringTimePickerMinuteText", "minutt"),
            ("StringTimePickerSecondText", "sekund"),
        ],
        Language::Nl => &[
            ("StringTextFlyoutCutText", "Knippen"),
            ("StringTextFlyoutCopyText", "Kopiëren"),
            ("StringTextFlyoutPasteText", "Plakken"),
            ("StringScrollBarScrollHere", "Hierheen schuiven"),
            ("StringScrollBarTop", "Boven"),
            ("StringScrollBarBottom", "Onder"),
            ("StringScrollBarPageUp", "Pagina omhoog"),
            ("StringScrollBarPageDown", "Pagina omlaag"),
            ("StringScrollBarScrollUp", "Omhoog schuiven"),
            ("StringScrollBarScrollDown", "Omlaag schuiven"),
            ("StringScrollBarLeftEdge", "Linkerrand"),
            ("StringScrollBarRightEdge", "Rechterrand"),
            ("StringScrollBarPageLeft", "Pagina naar links"),
            ("StringScrollBarPageRight", "Pagina naar rechts"),
            ("StringScrollBarScrollLeft", "Naar links schuiven"),
            ("StringScrollBarScrollRight", "Naar rechts schuiven"),
            ("StringDatePickerDayText", "dag"),
            ("StringDatePickerMonthText", "maand"),
            ("StringDatePickerYearText", "jaar"),
            ("StringTimePickerHourText", "uur"),
            ("StringTimePickerMinuteText", "minuut"),
            ("StringTimePickerSecondText", "seconde"),
        ],
        Language::Pl => &[
            ("StringTextFlyoutCutText", "Wytnij"),
            ("StringTextFlyoutCopyText", "Kopiuj"),
            ("StringTextFlyoutPasteText", "Wklej"),
            ("StringScrollBarScrollHere", "Przewiń tutaj"),
            ("StringScrollBarTop", "Góra"),
            ("StringScrollBarBottom", "Dół"),
            ("StringScrollBarPageUp", "Strona w górę"),
            ("StringScrollBarPageDown", "Strona w dół"),
            ("StringScrollBarScrollUp", "Przewiń w górę"),
            ("StringScrollBarScrollDown", "Przewiń w dół"),
            ("StringScrollBarLeftEdge", "Lewa krawędź"),
            ("StringScrollBarRightEdge", "Prawa krawędź"),
            ("StringScrollBarPageLeft", "Strona w lewo"),
            ("StringScrollBarPageRight", "Strona w prawo"),
            ("StringScrollBarScrollLeft", "Przewiń w lewo"),
            ("StringScrollBarScrollRight", "Przewiń w prawo"),
            ("StringDatePickerDayText", "dzień"),
            ("StringDatePickerMonthText", "miesiąc"),
            ("StringDatePickerYearText", "rok"),
            ("StringTimePickerHourText", "godzina"),
            ("StringTimePickerMinuteText", "minuta"),
            ("StringTimePickerSecondText", "sekunda"),
        ],
        Language::Pt => &[
            ("StringTextFlyoutCutText", "Recortar"),
            ("StringTextFlyoutCopyText", "Copiar"),
            ("StringTextFlyoutPasteText", "Colar"),
            ("StringScrollBarScrollHere", "Rolar até aqui"),
            ("StringScrollBarTop", "Topo"),
            ("StringScrollBarBottom", "Fundo"),
            ("StringScrollBarPageUp", "Página acima"),
            ("StringScrollBarPageDown", "Página abaixo"),
            ("StringScrollBarScrollUp", "Rolar para cima"),
            ("StringScrollBarScrollDown", "Rolar para baixo"),
            ("StringScrollBarLeftEdge", "Borda esquerda"),
            ("StringScrollBarRightEdge", "Borda direita"),
            ("StringScrollBarPageLeft", "Página à esquerda"),
            ("StringScrollBarPageRight", "Página à direita"),
            ("StringScrollBarScrollLeft", "Rolar para a esquerda"),
            ("StringScrollBarScrollRight", "Rolar para a direita"),
            ("StringDatePickerDayText", "dia"),
            ("StringDatePickerMonthText", "mês"),
            ("StringDatePickerYearText", "ano"),
            ("StringTimePickerHourText", "hora"),
            ("StringTimePickerMinuteText", "minuto"),
            ("StringTimePickerSecondText", "segundo"),
        ],
        Language::Ru => &[
            ("StringTextFlyoutCutText", "Вырезать"),
            ("StringTextFlyoutCopyText", "Копировать"),
            ("StringTextFlyoutPasteText", "Вставить"),
            ("StringScrollBarScrollHere", "Прокрутить сюда"),
            ("StringScrollBarTop", "Вверх"),
            ("StringScrollBarBottom", "Вниз"),
            ("StringScrollBarPageUp", "Страница вверх"),
            ("StringScrollBarPageDown", "Страница вниз"),
            ("StringScrollBarScrollUp", "Прокрутить вверх"),
            ("StringScrollBarScrollDown", "Прокрутить вниз"),
            ("StringScrollBarLeftEdge", "Левый край"),
            ("StringScrollBarRightEdge", "Правый край"),
            ("StringScrollBarPageLeft", "Страница влево"),
            ("StringScrollBarPageRight", "Страница вправо"),
            ("StringScrollBarScrollLeft", "Прокрутить влево"),
            ("StringScrollBarScrollRight", "Прокрутить вправо"),
            ("StringDatePickerDayText", "день"),
            ("StringDatePickerMonthText", "месяц"),
            ("StringDatePickerYearText", "год"),
            ("StringTimePickerHourText", "час"),
            ("StringTimePickerMinuteText", "минута"),
            ("StringTimePickerSecondText", "секунда"),
        ],
        Language::Sv => &[
            ("StringTextFlyoutCutText", "Klipp ut"),
            ("StringTextFlyoutCopyText", "Kopiera"),
            ("StringTextFlyoutPasteText", "Klistra in"),
            ("StringScrollBarScrollHere", "Rulla hit"),
            ("StringScrollBarTop", "Överst"),
            ("StringScrollBarBottom", "Nederst"),
            ("StringScrollBarPageUp", "Sida upp"),
            ("StringScrollBarPageDown", "Sida ned"),
            ("StringScrollBarScrollUp", "Rulla upp"),
            ("StringScrollBarScrollDown", "Rulla ned"),
            ("StringScrollBarLeftEdge", "Vänster kant"),
            ("StringScrollBarRightEdge", "Höger kant"),
            ("StringScrollBarPageLeft", "Sida åt vänster"),
            ("StringScrollBarPageRight", "Sida åt höger"),
            ("StringScrollBarScrollLeft", "Rulla åt vänster"),
            ("StringScrollBarScrollRight", "Rulla åt höger"),
            ("StringDatePickerDayText", "dag"),
            ("StringDatePickerMonthText", "månad"),
            ("StringDatePickerYearText", "år"),
            ("StringTimePickerHourText", "timme"),
            ("StringTimePickerMinuteText", "minut"),
            ("StringTimePickerSecondText", "sekund"),
        ],
        Language::Tr => &[
            ("StringTextFlyoutCutText", "Kes"),
            ("StringTextFlyoutCopyText", "Kopyala"),
            ("StringTextFlyoutPasteText", "Yapıştır"),
            ("StringScrollBarScrollHere", "Buraya kaydır"),
            ("StringScrollBarTop", "Üst"),
            ("StringScrollBarBottom", "Alt"),
            ("StringScrollBarPageUp", "Sayfa yukarı"),
            ("StringScrollBarPageDown", "Sayfa aşağı"),
            ("StringScrollBarScrollUp", "Yukarı kaydır"),
            ("StringScrollBarScrollDown", "Aşağı kaydır"),
            ("StringScrollBarLeftEdge", "Sol kenar"),
            ("StringScrollBarRightEdge", "Sağ kenar"),
            ("StringScrollBarPageLeft", "Sayfa sola"),
            ("StringScrollBarPageRight", "Sayfa sağa"),
            ("StringScrollBarScrollLeft", "Sola kaydır"),
            ("StringScrollBarScrollRight", "Sağa kaydır"),
            ("StringDatePickerDayText", "gün"),
            ("StringDatePickerMonthText", "ay"),
            ("StringDatePickerYearText", "yıl"),
            ("StringTimePickerHourText", "saat"),
            ("StringTimePickerMinuteText", "dakika"),
            ("StringTimePickerSecondText", "saniye"),
        ],
        Language::Uk => &[
            ("StringTextFlyoutCutText", "Вирізати"),
            ("StringTextFlyoutCopyText", "Копіювати"),
            ("StringTextFlyoutPasteText", "Вставити"),
            ("StringScrollBarScrollHere", "Прокрутити сюди"),
            ("StringScrollBarTop", "Догори"),
            ("StringScrollBarBottom", "Донизу"),
            ("StringScrollBarPageUp", "Сторінка вгору"),
            ("StringScrollBarPageDown", "Сторінка вниз"),
            ("StringScrollBarScrollUp", "Прокрутити вгору"),
            ("StringScrollBarScrollDown", "Прокрутити вниз"),
            ("StringScrollBarLeftEdge", "Лівий край"),
            ("StringScrollBarRightEdge", "Правий край"),
            ("StringScrollBarPageLeft", "Сторінка ліворуч"),
            ("StringScrollBarPageRight", "Сторінка праворуч"),
            ("StringScrollBarScrollLeft", "Прокрутити ліворуч"),
            ("StringScrollBarScrollRight", "Прокрутити праворуч"),
            ("StringDatePickerDayText", "день"),
            ("StringDatePickerMonthText", "місяць"),
            ("StringDatePickerYearText", "рік"),
            ("StringTimePickerHourText", "година"),
            ("StringTimePickerMinuteText", "хвилина"),
            ("StringTimePickerSecondText", "секунда"),
        ],
        Language::ZhHans => &[
            ("StringTextFlyoutCutText", "剪切"),
            ("StringTextFlyoutCopyText", "复制"),
            ("StringTextFlyoutPasteText", "粘贴"),
            ("StringScrollBarScrollHere", "滚动到此处"),
            ("StringScrollBarTop", "顶部"),
            ("StringScrollBarBottom", "底部"),
            ("StringScrollBarPageUp", "上一页"),
            ("StringScrollBarPageDown", "下一页"),
            ("StringScrollBarScrollUp", "向上滚动"),
            ("StringScrollBarScrollDown", "向下滚动"),
            ("StringScrollBarLeftEdge", "左边缘"),
            ("StringScrollBarRightEdge", "右边缘"),
            ("StringScrollBarPageLeft", "向左翻页"),
            ("StringScrollBarPageRight", "向右翻页"),
            ("StringScrollBarScrollLeft", "向左滚动"),
            ("StringScrollBarScrollRight", "向右滚动"),
            ("StringDatePickerDayText", "日"),
            ("StringDatePickerMonthText", "月"),
            ("StringDatePickerYearText", "年"),
            ("StringTimePickerHourText", "时"),
            ("StringTimePickerMinuteText", "分"),
            ("StringTimePickerSecondText", "秒"),
        ],
        Language::ZhHantTw => &[
            ("StringTextFlyoutCutText", "剪下"),
            ("StringTextFlyoutCopyText", "複製"),
            ("StringTextFlyoutPasteText", "貼上"),
            ("StringScrollBarScrollHere", "捲動至此"),
            ("StringScrollBarTop", "頂端"),
            ("StringScrollBarBottom", "底端"),
            ("StringScrollBarPageUp", "上一頁"),
            ("StringScrollBarPageDown", "下一頁"),
            ("StringScrollBarScrollUp", "向上捲動"),
            ("StringScrollBarScrollDown", "向下捲動"),
            ("StringScrollBarLeftEdge", "左邊緣"),
            ("StringScrollBarRightEdge", "右邊緣"),
            ("StringScrollBarPageLeft", "向左翻頁"),
            ("StringScrollBarPageRight", "向右翻頁"),
            ("StringScrollBarScrollLeft", "向左捲動"),
            ("StringScrollBarScrollRight", "向右捲動"),
            ("StringDatePickerDayText", "日"),
            ("StringDatePickerMonthText", "月"),
            ("StringDatePickerYearText", "年"),
            ("StringTimePickerHourText", "時"),
            ("StringTimePickerMinuteText", "分"),
            ("StringTimePickerSecondText", "秒"),
        ],
    }
}

/// Localized display label for a [`LanguagePreference`] choice in Preferences.
#[must_use]
pub fn language_preference_label(lang: Language, pref: LanguagePreference) -> String {
    match pref {
        LanguagePreference::System => t_for(lang, "prefs.language.system").to_owned(),
        LanguagePreference::Fixed(target) => target.native_name().to_owned(),
    }
}

fn slug(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_sep = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('_');
            prev_sep = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    out
}

fn lookup_slug(lang: Language, prefix: &str, canonical: &str) -> Option<&'static str> {
    let key = format!("{prefix}.{}", slug(canonical));
    try_t_for(lang, &key)
}

/// Translates a canonical tool name (`"Select"`, `"Cut Out"`, ...) to its caption.
#[must_use]
pub fn tool_caption(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "tool.caption", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical tool name to its tooltip description.
#[must_use]
pub fn tool_description(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "tool.desc", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical tool name for menu display (preserving `_` mnemonic markers if present).
#[must_use]
pub fn tool_menu_label(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "tool.menu", canonical)
        .or_else(|| lookup_slug(lang, "tool.caption", canonical))
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical effect name (`"Torn edge"`, `"Sharpen"`, ...).
#[must_use]
pub fn effect_name(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "effect", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical effect group name (`"Edges"`, `"Filters"`, ...).
#[must_use]
pub fn effect_group_name(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "effect_group", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical tool variant name (`"Rectangle"`, `"Pixelate"`, ...).
#[must_use]
pub fn variant_name(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "variant", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical color theme name (`"Dark"`, `"Light"`, `"System"`, `"Omarchy"`).
#[must_use]
pub fn theme_name(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "theme", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical GIF preset name.
#[must_use]
pub fn gif_preset_name(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "gif_preset", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical line-cap name (`"None"`, `"Arrow"`, `"Open arrow"`, ...).
#[must_use]
pub fn cap_name(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "cap", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical line dash style (`"Solid"`, `"Dash"`, `"Dot"`).
#[must_use]
pub fn dash_name(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "dash", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical vertical alignment name (`"Top"`, `"Middle"`, `"Bottom"`).
#[must_use]
pub fn valign_name(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "valign", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical background fill mode (`"Auto-fill"`, `"Transparent"`, `"Color"`).
#[must_use]
pub fn backfill_name(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "backfill", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical amount slider label (`"Tolerance"`, `"Zoom"`, `"Dim"`, `"Smoothing"`, `"Amount"`).
#[must_use]
pub fn amount_label(lang: Language, canonical: &str) -> String {
    if canonical.is_empty() {
        return t_for(lang, "panel.amount").to_owned();
    }
    lookup_slug(lang, "amount", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical library filter (`"All"`, `"Images"`, `"App: foo"`, ...).
#[must_use]
pub fn library_filter_label(lang: Language, canonical: &str) -> String {
    if let Some(rest) = canonical.strip_prefix("App: ") {
        return tf_for(lang, "library.filter.app_prefix", &[("value", rest)]);
    }
    if let Some(rest) = canonical.strip_prefix("Site: ") {
        return tf_for(lang, "library.filter.site_prefix", &[("value", rest)]);
    }
    if let Some(rest) = canonical.strip_prefix("Tag: ") {
        return tf_for(lang, "library.filter.tag_prefix", &[("value", rest)]);
    }
    lookup_slug(lang, "library.filter", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical library sort option (`"Newest"`, `"Oldest"`, `"Name"`, `"App"`, `"Size"`).
#[must_use]
pub fn library_sort_label(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "library.sort", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates built-in share destination names while preserving user-added app names.
#[must_use]
pub fn share_name(lang: Language, canonical: &str) -> String {
    match canonical {
        "Open with…" | "Open with..." => t_for(lang, "share.open_with").to_owned(),
        "Email" => t_for(lang, "share.email").to_owned(),
        "Folder…" | "Folder..." => t_for(lang, "share.folder").to_owned(),
        "Print" => t_for(lang, "share.print").to_owned(),
        "Preview" => t_for(lang, "share.preview").to_owned(),
        "Add program…" | "Add program..." => t_for(lang, "share.add_program").to_owned(),
        "None" => t_for(lang, "common.none").to_owned(),
        "File" => t_for(lang, "share.file").to_owned(),
        "Clipboard" => t_for(lang, "share.clipboard").to_owned(),
        other => other.to_owned(),
    }
}

/// Translates a canonical template name (`"Before and after"`, ...).
#[must_use]
pub fn template_name(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "template", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical template theme name (`"Light"`, `"Dark"`, `"Ocean"`, `"Warm"`, `"Mono"`).
#[must_use]
pub fn template_theme_name(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "template_theme", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

/// Translates a canonical canvas color name.
#[must_use]
pub fn canvas_color_name(lang: Language, canonical: &str) -> String {
    lookup_slug(lang, "color", canonical)
        .unwrap_or(canonical)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn placeholders(text: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            rest = &rest[start + 1..];
            if let Some(end) = rest.find('}') {
                let name = &rest[..end];
                if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    out.insert(name.to_owned());
                }
                rest = &rest[end + 1..];
            } else {
                break;
            }
        }
        out
    }

    #[test]
    fn all_18_rdm_catalogs_have_identical_keys_and_placeholders() {
        let cat = catalog();
        let en = &cat.tables[Language::En as usize];
        let en_keys: BTreeSet<&str> = en.keys().map(String::as_str).collect();
        assert_eq!(Language::ALL.len(), 18);
        assert_eq!(LanguagePreference::ALL.len(), 19);

        for lang in Language::ALL {
            let table = &cat.tables[lang as usize];
            let keys: BTreeSet<&str> = table.keys().map(String::as_str).collect();
            let missing: Vec<&str> = en_keys.difference(&keys).copied().collect();
            let extra: Vec<&str> = keys.difference(&en_keys).copied().collect();
            assert!(
                missing.is_empty(),
                "Missing in {}.json: {missing:?}",
                lang.code()
            );
            assert!(
                extra.is_empty(),
                "Extra keys in {}.json: {extra:?}",
                lang.code()
            );
            for key in &en_keys {
                let en_val = &en[*key];
                let val = &table[*key];
                assert!(
                    !val.trim().is_empty(),
                    "Empty value for {key} in {}.json",
                    lang.code()
                );
                assert_eq!(
                    placeholders(en_val),
                    placeholders(val),
                    "Placeholder mismatch for key {key} in {}.json: en={en_val:?}, val={val:?}",
                    lang.code()
                );
            }
            assert_eq!(
                fluent_theme_resources(lang).len(),
                fluent_theme_resources(Language::En).len(),
                "FluentTheme resources count mismatch for {}",
                lang.code()
            );
        }
    }

    #[test]
    fn bcp47_tags_and_preferences_resolve_cleanly() {
        assert_eq!(Language::from_tag("fr"), Some(Language::Fr));
        assert_eq!(Language::from_tag("fr-CA"), Some(Language::Fr));
        assert_eq!(Language::from_tag("fr_FR.UTF-8"), Some(Language::Fr));
        assert_eq!(Language::from_tag("en-GB"), Some(Language::En));
        assert_eq!(Language::from_tag("de-DE"), Some(Language::De));
        assert_eq!(Language::from_tag("es-MX"), Some(Language::Es));
        assert_eq!(Language::from_tag("pt-BR"), Some(Language::Pt));
        assert_eq!(Language::from_tag("pt-PT"), Some(Language::Pt));
        assert_eq!(Language::from_tag("nb-NO"), Some(Language::Nb));
        assert_eq!(Language::from_tag("no"), Some(Language::Nb));
        assert_eq!(Language::from_tag("ja-JP"), Some(Language::Ja));
        assert_eq!(Language::from_tag("zh-Hans"), Some(Language::ZhHans));
        assert_eq!(Language::from_tag("zh-CN"), Some(Language::ZhHans));
        assert_eq!(Language::from_tag("zh-CHS"), Some(Language::ZhHans));
        assert_eq!(Language::from_tag("zh-Hant"), Some(Language::ZhHantTw));
        assert_eq!(Language::from_tag("zh-Hant-TW"), Some(Language::ZhHantTw));
        assert_eq!(Language::from_tag("zh-TW"), Some(Language::ZhHantTw));
        assert_eq!(Language::from_tag("zh-HK"), Some(Language::ZhHantTw));
        assert_eq!(Language::from_tag("zh-CHT"), Some(Language::ZhHantTw));
        assert_eq!(Language::from_tag("ko-KR"), None);
        assert_eq!(Language::resolve_tag("ko-KR"), Language::En);

        for (idx, &pref) in LanguagePreference::ALL.iter().enumerate() {
            assert_eq!(pref.index(), idx);
            assert_eq!(LanguagePreference::from_index(idx), pref);
            assert_eq!(LanguagePreference::parse(Some(pref.as_config_str())), pref);
        }

        assert_eq!(LanguagePreference::parse(None), LanguagePreference::System);
        assert_eq!(
            LanguagePreference::System.effective_culture_tag(Some("fr-CA")),
            "fr-CA"
        );
        assert_eq!(
            LanguagePreference::Fixed(Language::Fr).effective_culture_tag(Some("en-US")),
            "fr-FR"
        );
        assert_eq!(
            LanguagePreference::Fixed(Language::ZhHantTw).effective_culture_tag(Some("en-US")),
            "zh-TW"
        );
    }

    #[test]
    fn plurals_and_decimals_follow_locale_rules() {
        assert!(!is_singular(Language::En, 0));
        assert!(is_singular(Language::En, 1));
        assert!(!is_singular(Language::En, 2));

        assert!(is_singular(Language::Fr, 0));
        assert!(is_singular(Language::Fr, 1));
        assert!(!is_singular(Language::Fr, 2));
        assert!(is_singular(Language::Ru, 21));
        assert!(!is_singular(Language::Ru, 11));

        assert_eq!(format_decimal(Language::En, 2.5), "2.5");
        assert_eq!(format_decimal(Language::Ja, 2.5), "2.5");
        assert_eq!(format_decimal(Language::ZhHans, 2.5), "2.5");
        assert_eq!(format_decimal(Language::Fr, 2.5), "2,5");
        assert_eq!(format_decimal(Language::De, 2.5), "2,5");
        assert_eq!(format_decimal(Language::Fr, 10.0), "10");
        assert_eq!(format_decimal(Language::Fr, -0.02), "0");
    }

    #[test]
    fn shortcut_localization_translates_display_tokens() {
        assert_eq!(
            localize_shortcut(Language::Fr, "Ctrl+Shift+N"),
            "Ctrl+Maj+N"
        );
        assert_eq!(
            localize_shortcut(Language::Fr, "Ctrl+PrtScn"),
            "Ctrl+Impr.\u{00A0}écran"
        );
        assert_eq!(
            localize_shortcut(Language::De, "Ctrl+Shift+Delete"),
            "Strg+Umschalt+Entf"
        );
        assert_eq!(localize_shortcut(Language::En, "Ctrl+Shift+N"), "Ctrl+Shift+N");
    }
}
