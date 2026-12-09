//! How a name or a piece of on-screen text is matched: the default (an exact
//! match wins, otherwise any containing match), `exact`, `word` (whole words
//! only) or `regex`. Shared by UI Automation element and OCR text searches.

use jiffshot_capture::ocr::Line;
use jiffshot_capture::Rect;
use regex::{Regex, RegexBuilder};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Exact matches if any, else every value containing the pattern.
    Default,
    /// The whole value, ignoring case and runs of spaces.
    Exact,
    /// Whole words, ignoring case: `View` does not match `Overview`.
    Word,
    /// A regular expression, case-insensitive unless it says `(?-i)`.
    Regex,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Default => "default",
            Mode::Exact => "exact",
            Mode::Word => "word",
            Mode::Regex => "regex",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Matcher {
    pub mode: Mode,
    pub pattern: String,
    normalized: String,
    regex: Option<Regex>,
    /// Lazily compiled OCR fallback with optional spaces between words.
    loose: Arc<OnceLock<Option<Regex>>>,
}

/// ASCII case-insensitive substring check without allocating (`needle_lower`
/// must already be ASCII lowercase).
pub fn contains_ascii_icase(haystack: &str, needle_lower: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() {
        return true;
    }
    h.windows(n.len())
        .any(|w| w.iter().zip(n).all(|(a, b)| a.to_ascii_lowercase() == *b))
}

/// Collapses runs of whitespace into single spaces and lowercases in one
/// allocation.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for word in s.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        for c in word.chars() {
            for lc in c.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out
}

fn build(pattern: &str) -> Result<Regex, String> {
    RegexBuilder::new(pattern)
        .case_insensitive(true)
        .size_limit(1 << 20)
        .build()
        .map_err(|e| format!("bad regular expression {pattern:?}: {e}"))
}

impl Matcher {
    pub fn new(pattern: &str, mode: Mode) -> Result<Matcher, String> {
        let normalized = normalize(pattern);
        if normalized.is_empty() && mode != Mode::Regex {
            return Err("the text to match is empty".into());
        }
        let regex = match mode {
            Mode::Default | Mode::Exact => None,
            Mode::Regex => Some(build(pattern)?),
            Mode::Word => Some(build(&shape(&normalized, Mode::Word, r"\s+"))?),
        };
        Ok(Matcher {
            mode,
            pattern: pattern.to_string(),
            normalized,
            regex,
            loose: Arc::new(OnceLock::new()),
        })
    }

    /// Whether `value` matches; in the default mode, `Some(true)` for an
    /// exact match and `Some(false)` for a containing one.
    pub fn grade(&self, value: &str) -> Option<bool> {
        let ascii_word =
            self.normalized.is_ascii() && !self.normalized.contains(' ') && value.is_ascii();
        match self.mode {
            Mode::Default => {
                if ascii_word {
                    if value.trim().eq_ignore_ascii_case(&self.normalized) {
                        return Some(true);
                    }
                    return contains_ascii_icase(value, &self.normalized).then_some(false);
                }
                let v = normalize(value);
                if v == self.normalized {
                    Some(true)
                } else if v.contains(&self.normalized) {
                    Some(false)
                } else {
                    None
                }
            }
            Mode::Exact => {
                if ascii_word {
                    return value
                        .trim()
                        .eq_ignore_ascii_case(&self.normalized)
                        .then_some(true);
                }
                (normalize(value) == self.normalized).then_some(true)
            }
            Mode::Word | Mode::Regex => self
                .regex
                .as_ref()
                .is_some_and(|re| re.is_match(value))
                .then_some(true),
        }
    }

    pub fn is_match(&self, value: &str) -> bool {
        self.grade(value).is_some()
    }

    /// Keeps the matching items; in the default mode only the exact ones
    /// when there are any.
    pub fn select<T>(&self, items: Vec<T>, value: impl Fn(&T) -> &str) -> Vec<T> {
        if self.mode != Mode::Default {
            return items
                .into_iter()
                .filter(|item| self.is_match(value(item)))
                .collect();
        }
        let mut exact = Vec::new();
        let mut partial = Vec::new();
        for item in items {
            match self.grade(value(&item)) {
                Some(true) => {
                    partial.clear();
                    exact.push(item);
                }
                Some(false) if exact.is_empty() => partial.push(item),
                _ => {}
            }
        }
        if exact.is_empty() {
            partial
        } else {
            exact
        }
    }

    /// The same match with the spaces between words made optional, for OCR,
    /// which often runs words together ("QA j11" read as "QAj11"). None for
    /// one word or a regular expression. Compiled at most once per matcher.
    fn loose_regex(&self) -> Option<&Regex> {
        self.loose
            .get_or_init(|| {
                if self.mode == Mode::Regex || !self.normalized.contains(' ') {
                    return None;
                }
                let pattern = match self.mode {
                    Mode::Default => self
                        .normalized
                        .split(' ')
                        .map(regex::escape)
                        .collect::<Vec<_>>()
                        .join(r"\s*"),
                    mode => shape(&self.normalized, mode, r"\s*"),
                };
                build(&pattern).ok()
            })
            .as_ref()
    }
}

/// The regular expression for `exact` or `word` matching of `normalized`
/// text, its words separated by `gap`.
fn shape(normalized: &str, mode: Mode, gap: &str) -> String {
    let words = normalized
        .split(' ')
        .map(regex::escape)
        .collect::<Vec<_>>()
        .join(gap);
    if mode == Mode::Exact {
        return format!(r"^\s*{words}\s*$");
    }
    // Word characters must not continue on either side.
    let word_char = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let before = if word_char(normalized.chars().next()) {
        r"\b"
    } else {
        ""
    };
    let after = if word_char(normalized.chars().next_back()) {
        r"\b"
    } else {
        ""
    };
    format!("{before}{words}{after}")
}

/// Where each OCR word sits in its line's text, as byte ranges.
fn word_spans(line: &Line) -> Vec<(std::ops::Range<usize>, Rect)> {
    let mut spans = Vec::with_capacity(line.words.len());
    let mut cursor = 0;
    for word in &line.words {
        if word.text.is_empty() {
            continue;
        }
        if let Some(at) = line.text[cursor..].find(&word.text) {
            let start = cursor + at;
            let end = start + word.text.len();
            spans.push((start..end, word.rect));
            cursor = end;
        }
    }
    spans
}

fn find_with_regex(lines: &[Line], re: &Regex) -> Vec<(String, Rect)> {
    let mut found = Vec::new();
    for line in lines {
        let mut matches = re
            .find_iter(&line.text)
            .filter(|m| !m.is_empty())
            .peekable();
        if matches.peek().is_none() {
            continue;
        }
        let spans = word_spans(line);
        for m in matches {
            let range = m.range();
            let rect = spans
                .iter()
                .filter(|(span, rect)| {
                    span.start < range.end && range.start < span.end && !rect.is_empty()
                })
                .map(|(_, rect)| *rect)
                .reduce(|a, r| a.union(r))
                .unwrap_or(line.rect);
            found.push((line.text[range].trim().to_string(), rect));
        }
    }
    found
}

/// Occurrences of `m` in OCR lines: the matched text and its screen
/// rectangle (the words it covers, or the whole line when they cannot be
/// placed).
pub fn find_in_lines(lines: &[Line], m: &Matcher) -> Vec<(String, Rect)> {
    let found = match m.mode {
        Mode::Default => jiffshot_capture::ocr::find_text(lines, &m.pattern),
        Mode::Exact => lines
            .iter()
            .filter(|line| normalize(&line.text) == m.normalized)
            .map(|line| (line.text.trim().to_string(), line.rect))
            .collect(),
        Mode::Word | Mode::Regex => m
            .regex
            .as_ref()
            .map(|re| find_with_regex(lines, re))
            .unwrap_or_default(),
    };
    if found.is_empty() {
        if let Some(re) = m.loose_regex() {
            return find_with_regex(lines, re);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiffshot_capture::ocr::Word;

    #[test]
    fn ocr_text_run_together_still_matches() {
        let lines = [line(&["Entry", "QAj11", "created"])];
        for mode in [Mode::Default, Mode::Word] {
            let found = find_in_lines(&lines, &Matcher::new("QA j11", mode).unwrap());
            assert_eq!(found.len(), 1, "{mode:?}");
            assert_eq!(found[0].0, "QAj11");
        }
        // Run together with other text, it is still not a whole word.
        let lines = [line(&["xQAj11"])];
        assert!(find_in_lines(&lines, &Matcher::new("QA j11", Mode::Word).unwrap()).is_empty());
    }

    fn line(words: &[&str]) -> Line {
        let words: Vec<Word> = words
            .iter()
            .enumerate()
            .map(|(i, t)| Word {
                rect: Rect::new(i as i32 * 100, 0, 80, 10),
                text: (*t).into(),
            })
            .collect();
        let text = words
            .iter()
            .map(|w| w.text.clone())
            .collect::<Vec<_>>()
            .join(" ");
        Line {
            rect: Rect::new(0, 0, 100 * words.len() as i32, 10),
            text,
            words,
        }
    }

    #[test]
    fn default_mode_prefers_exact_names() {
        let m = Matcher::new("connect", Mode::Default).unwrap();
        let names = vec!["Quick connect", "Connect", "Connected"];
        assert_eq!(m.select(names.clone(), |s| s), vec!["Connect"]);
        let m = Matcher::new("conn", Mode::Default).unwrap();
        assert_eq!(m.select(names, |s| s).len(), 3);
    }

    #[test]
    fn exact_and_word_modes_refuse_partial_matches() {
        let exact = Matcher::new("Remote Desktop Manager", Mode::Exact).unwrap();
        assert!(exact.is_match("remote  desktop manager"));
        assert!(!exact.is_match("Remote Desktop Manager - Dashboard"));
        let word = Matcher::new("view", Mode::Word).unwrap();
        assert!(word.is_match("View"));
        assert!(word.is_match("Quick view (F3)"));
        assert!(!word.is_match("Overview"));
        let linked = Matcher::new("Linked", Mode::Word).unwrap();
        assert!(linked.is_match("Credentials - Linked - QA-LAB Lab"));
        assert!(!linked.is_match("Unlinked"));
    }

    #[test]
    fn regex_mode_ignores_case_and_reports_bad_patterns() {
        let m = Matcher::new("^host$", Mode::Regex).unwrap();
        assert!(m.is_match("Host"));
        assert!(!m.is_match("Hostname"));
        assert!(Matcher::new("(", Mode::Regex).is_err());
        assert!(Matcher::new("  ", Mode::Exact).is_err());
    }

    #[test]
    fn word_matches_inside_paths_map_to_their_words() {
        let lines = [line(&["Credentials\\AWS", "lab", "access", "key"])];
        let m = Matcher::new("aws lab", Mode::Word).unwrap();
        let found = find_in_lines(&lines, &m);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "AWS lab");
        assert_eq!(found[0].1, Rect::from_ltrb(0, 0, 180, 10));
        let over = [line(&["Overview", "View"])];
        let m = Matcher::new("view", Mode::Word).unwrap();
        let found = find_in_lines(&over, &m);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1, Rect::new(100, 0, 80, 10));
    }

    #[test]
    fn exact_mode_matches_whole_ocr_line_and_normalize_collapses_whitespace() {
        assert_eq!(normalize("  Hello \t  WORLD\n "), "hello world");
        let lines = [line(&["Save", "As"]), line(&["Save", "As", "Copy"])];
        let m = Matcher::new("  save   as ", Mode::Exact).unwrap();
        let found = find_in_lines(&lines, &m);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "Save As");
        assert_eq!(found[0].1, lines[0].rect);
    }
}
