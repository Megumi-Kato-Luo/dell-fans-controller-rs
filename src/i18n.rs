//! Small bilingual (Simplified Chinese / English) helper.

/// UI / CLI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    /// Simplified Chinese.
    Zh,
    /// English.
    #[default]
    En,
}

impl Lang {
    /// Parse a language code. `auto` returns `None` so the caller can fall
    /// back to system / browser detection.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase();
        if normalized.is_empty() || normalized == "auto" {
            return None;
        }
        if normalized.starts_with("zh") || normalized == "chinese" {
            Some(Self::Zh)
        } else if normalized.starts_with("en") || normalized == "english" {
            Some(Self::En)
        } else {
            None
        }
    }

    /// Detect the system language. Chinese locales map to `Zh`, everything
    /// else to `En`.
    #[must_use]
    pub fn system() -> Self {
        let locale = sys_locale::get_locale().unwrap_or_default();
        if locale.to_ascii_lowercase().starts_with("zh") {
            Self::Zh
        } else {
            Self::En
        }
    }

    /// Resolve an explicit language string (`zh`, `en`, `auto`) or fall back
    /// to the system locale.
    #[must_use]
    pub fn resolve(explicit: Option<&str>) -> Self {
        match explicit {
            Some(value) if value.trim().eq_ignore_ascii_case("auto") => Self::system(),
            Some(value) => Self::parse(value).unwrap_or_else(Self::system),
            None => Self::system(),
        }
    }

    /// Language code used by the web UI.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Zh => "zh",
            Self::En => "en",
        }
    }
}

/// Select the Chinese or English literal for the active language.
#[must_use]
pub const fn pick(lang: Lang, zh: &'static str, en: &'static str) -> &'static str {
    match lang {
        Lang::Zh => zh,
        Lang::En => en,
    }
}
