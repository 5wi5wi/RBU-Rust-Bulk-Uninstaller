//! Advanced application search query parsing and matching.
//!
//! Owned by SA-3C. The query is compiled once by [`SearchQuery::parse`] and then
//! evaluated per row by [`SearchQuery::matches`] without per-call recompilation.

use crate::i18n::{self, TextKey, UiLanguage};

use std::borrow::Cow;
use std::ops::Range;

use rbu_core::AppEntry;
use regex::RegexBuilder;

/// Which application field a query targets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SearchField {
    /// Match against all searchable fields.
    #[default]
    Any,
    /// Match the display name only.
    Name,
    /// Match the publisher only.
    Publisher,
    /// Match the install location/path only.
    Path,
    /// Match the registry key/path string only.
    Registry,
}

impl SearchField {
    pub fn all(lang: UiLanguage) -> [(Self, &'static str); 5] {
        [
            (Self::Any, i18n::t(lang, TextKey::CommonAnyField)),
            (Self::Name, i18n::t(lang, TextKey::CommonName)),
            (Self::Publisher, i18n::t(lang, TextKey::CommonPublisher)),
            (Self::Path, i18n::t(lang, TextKey::CommonPath)),
            (Self::Registry, i18n::t(lang, TextKey::CommonRegistry)),
        ]
    }

    pub fn label(self, lang: UiLanguage) -> &'static str {
        match self {
            Self::Any => i18n::t(lang, TextKey::CommonAnyField),
            Self::Name => i18n::t(lang, TextKey::CommonName),
            Self::Publisher => i18n::t(lang, TextKey::CommonPublisher),
            Self::Path => i18n::t(lang, TextKey::CommonPath),
            Self::Registry => i18n::t(lang, TextKey::CommonRegistry),
        }
    }
}

/// How a query is interpreted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SearchMode {
    /// Case-insensitive substring match.
    #[default]
    Contains,
    /// Case-insensitive whole-field equality.
    Exact,
    /// Case-insensitive regular expression.
    Regex,
}

impl SearchMode {
    pub fn all(lang: UiLanguage) -> [(Self, &'static str); 3] {
        [
            (Self::Contains, i18n::t(lang, TextKey::CommonContains)),
            (Self::Exact, i18n::t(lang, TextKey::CommonExact)),
            (Self::Regex, i18n::t(lang, TextKey::CommonRegex)),
        ]
    }

    pub fn label(self, lang: UiLanguage) -> &'static str {
        match self {
            Self::Contains => i18n::t(lang, TextKey::CommonContains),
            Self::Exact => i18n::t(lang, TextKey::CommonExact),
            Self::Regex => i18n::t(lang, TextKey::CommonRegex),
        }
    }
}

/// Options that control query parsing and matching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchOptions {
    pub field: SearchField,
    pub mode: SearchMode,
    pub invert: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            field: SearchField::Any,
            mode: SearchMode::Contains,
            invert: false,
        }
    }
}

/// A human-readable search parse/compile error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchError(pub String);

impl std::fmt::Display for SearchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SearchError {}

/// Match quality for one query, from strongest to weakest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub(crate) enum MatchRank {
    Exact,
    Prefix,
    WordBoundary,
    Substring,
    Subsequence,
    #[default]
    Other,
}

/// Case-folded searchable fields for one app, rebuilt only when its catalog
/// entry or note changes. All text lives in one contiguous lowercase buffer and
/// the fields are ranges into it, so keystroke matching allocates nothing per
/// app. Original strings stay in `AppEntry` for regex matching.
pub(crate) struct PreparedSearchFields {
    lower: String,
    name_lower: Range<usize>,
    publisher_lower: Option<Range<usize>>,
    path_lower: Option<Range<usize>>,
    registry_lower: Option<Range<usize>>,
    id_lower: Range<usize>,
    source_lower: Range<usize>,
    notes_lower: Option<Range<usize>>,
    registry_text: Option<String>,
    notes_text: Option<String>,
}

impl PreparedSearchFields {
    pub(crate) fn new(
        app: &AppEntry,
        registry_text: Option<String>,
        notes: Option<&str>,
        source_label: &str,
    ) -> Self {
        let mut lower = String::new();
        let name_lower = push_lowercase(&mut lower, &app.display_name);
        let publisher_lower = app
            .publisher
            .as_deref()
            .map(|value| push_lowercase(&mut lower, value));
        let path_lower = app.install_location.as_deref().map(|path| {
            let path = path.to_string_lossy();
            push_lowercase(&mut lower, &path)
        });
        let registry_lower = registry_text
            .as_deref()
            .map(|value| push_lowercase(&mut lower, value));
        let id_lower = push_lowercase(&mut lower, &app.id);
        let source_lower = push_lowercase(&mut lower, source_label);
        let notes_lower = notes.map(|value| push_lowercase(&mut lower, value));
        Self {
            lower,
            name_lower,
            publisher_lower,
            path_lower,
            registry_lower,
            id_lower,
            source_lower,
            notes_lower,
            registry_text,
            notes_text: notes.map(str::to_owned),
        }
    }

    pub(crate) fn name_lower(&self) -> &str {
        &self.lower[self.name_lower.clone()]
    }

    fn source_lower(&self) -> &str {
        &self.lower[self.source_lower.clone()]
    }

    fn field_lower(&self, field: SearchField) -> Option<&str> {
        match field {
            SearchField::Any => None,
            SearchField::Name => Some(self.name_lower()),
            SearchField::Publisher => self
                .publisher_lower
                .as_ref()
                .map(|range| &self.lower[range.clone()]),
            SearchField::Path => self
                .path_lower
                .as_ref()
                .map(|range| &self.lower[range.clone()]),
            SearchField::Registry => self
                .registry_lower
                .as_ref()
                .map(|range| &self.lower[range.clone()]),
        }
    }

    fn all_lower(&self) -> impl Iterator<Item = &str> {
        [
            Some(self.name_lower()),
            self.field_lower(SearchField::Publisher),
            self.field_lower(SearchField::Path),
            self.field_lower(SearchField::Registry),
            Some(&self.lower[self.id_lower.clone()]),
            Some(self.source_lower()),
            self.notes_lower
                .as_ref()
                .map(|range| &self.lower[range.clone()]),
        ]
        .into_iter()
        .flatten()
    }
}

/// Fold one character identically for both haystacks and queries.
///
/// Greek final sigma (`ς`, U+03C2) folds to standard sigma (`σ`, U+03C3) so
/// `Σ`, `σ`, and `ς` match consistently regardless of word position or prefix
/// truncation.
fn fold_char(ch: char) -> std::char::ToLowercase {
    let normalized = if ch == '\u{03C2}' { '\u{03C3}' } else { ch };
    normalized.to_lowercase()
}

fn fold_string(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let mut folded = String::with_capacity(text.len());
    folded.extend(text.chars().flat_map(fold_char));
    folded
}

fn push_lowercase(buffer: &mut String, text: &str) -> Range<usize> {
    let start = buffer.len();
    if text.is_ascii() {
        for &byte in text.as_bytes() {
            buffer.push(byte.to_ascii_lowercase() as char);
        }
    } else {
        buffer.extend(text.chars().flat_map(fold_char));
    }
    let end = buffer.len();
    buffer.push('\n');
    start..end
}

#[derive(Debug, Clone)]
enum Matcher {
    /// Empty/whitespace query: matches everything (invert is ignored by caller).
    All,
    ContainsAny {
        terms: Vec<String>,
        needle: String,
    },
    ContainsField {
        needle: String,
    },
    ExactAny {
        needle: String,
    },
    ExactField {
        needle: String,
    },
    RegexAny {
        regex: regex::Regex,
    },
    RegexField {
        regex: regex::Regex,
    },
}

/// A compiled search query.
///
/// Compilation happens once in [`parse`](Self::parse); [`matches`](Self::matches)
/// reuses the compiled matcher and performs no regex recompilation.
#[derive(Debug, Clone)]
pub struct SearchQuery {
    options: SearchOptions,
    matcher: Matcher,
}

impl SearchQuery {
    /// Parse and compile a search query.
    pub fn parse(
        input: &str,
        options: SearchOptions,
        lang: UiLanguage,
    ) -> Result<Self, SearchError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Ok(Self {
                options,
                matcher: Matcher::All,
            });
        }

        let matcher = match options.mode {
            SearchMode::Contains => compile_contains(trimmed, options.field),
            SearchMode::Exact => compile_exact(trimmed, options.field),
            SearchMode::Regex => compile_regex(trimmed, options.field, lang)?,
        };

        Ok(Self { options, matcher })
    }

    /// Returns whether `app` matches this query.
    ///
    /// `registry_key` is the registry path string shown to the user; it is the
    /// field used for [`SearchField::Registry`] and is also included in
    /// [`SearchField::Any`]. `notes` and `source_label` participate in Any-mode
    /// matching, mirroring the existing app-list haystack.
    pub fn matches(
        &self,
        app: &AppEntry,
        registry_key: Option<&str>,
        notes: Option<&str>,
        source_label: &str,
    ) -> bool {
        let fields =
            PreparedSearchFields::new(app, registry_key.map(str::to_owned), notes, source_label);
        self.matches_prepared(app, &fields)
    }

    pub(crate) fn is_filtering(&self) -> bool {
        !matches!(self.matcher, Matcher::All)
    }

    /// Byte ranges in `text` matched by this query for a Name/Publisher cell.
    /// Empty when not searching, inverted, or when the query targets another
    /// field. Contains/Exact/Regex are all supported.
    pub fn highlight_ranges(&self, field: SearchField, text: &str) -> Vec<Range<usize>> {
        if !self.is_filtering()
            || self.options.invert
            || !matches!(field, SearchField::Name | SearchField::Publisher)
            || (self.options.field != SearchField::Any && self.options.field != field)
        {
            return Vec::new();
        }
        let mut ranges: Vec<Range<usize>> = Vec::new();
        match &self.matcher {
            Matcher::All => {}
            Matcher::ContainsAny { terms, .. } => {
                for term in terms {
                    find_case_insensitive_all(text, term, &mut ranges);
                }
            }
            Matcher::ContainsField { needle } => {
                find_case_insensitive_all(text, needle, &mut ranges);
            }
            Matcher::ExactAny { needle } | Matcher::ExactField { needle } => {
                if eq_ignore_case_mapped(text, needle) && !text.is_empty() {
                    ranges.push(0..text.len());
                }
            }
            Matcher::RegexAny { regex } | Matcher::RegexField { regex } => {
                for matched in regex.find_iter(text) {
                    if matched.start() < matched.end() {
                        ranges.push(matched.start()..matched.end());
                    }
                }
            }
        }
        ranges.sort_by_key(|range| (range.start, range.end));
        let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
        for range in ranges {
            if range.start >= range.end || range.end > text.len() {
                continue;
            }
            if let Some(last) = merged.last_mut() {
                if range.start <= last.end {
                    last.end = last.end.max(range.end);
                    continue;
                }
            }
            merged.push(range);
        }
        merged
    }

    pub(crate) fn matches_prepared(&self, app: &AppEntry, fields: &PreparedSearchFields) -> bool {
        self.match_rank_prepared(app, fields).is_some()
    }

    /// Match quality, or `None` when the app is filtered out. `Exact` is best;
    /// subsequence/acronym matches are ranked last.
    pub(crate) fn match_rank_prepared(
        &self,
        app: &AppEntry,
        fields: &PreparedSearchFields,
    ) -> Option<MatchRank> {
        if matches!(self.matcher, Matcher::All) {
            return Some(MatchRank::Exact);
        }
        let matched = match &self.matcher {
            Matcher::All => unreachable!(),
            Matcher::ContainsAny { terms, needle } => {
                if terms.len() == 1 {
                    best_term_rank(fields, &terms[0], self.options.field)
                } else {
                    let mut worst = MatchRank::Exact;
                    let mut all = true;
                    for term in terms {
                        let Some(rank) = best_term_rank(fields, term, self.options.field) else {
                            all = false;
                            break;
                        };
                        if rank > worst {
                            worst = rank;
                        }
                    }
                    if !all {
                        None
                    } else {
                        let full = if worst == MatchRank::Exact {
                            None
                        } else if self.options.field == SearchField::Any {
                            fields
                                .all_lower()
                                .filter_map(|text| rank_text(text, needle))
                                .min()
                        } else {
                            fields
                                .field_lower(self.options.field)
                                .and_then(|text| rank_text(text, needle))
                        };
                        Some(full.map_or(worst, |full| full.min(worst)))
                    }
                }
            }
            Matcher::ContainsField { needle } => fields
                .field_lower(self.options.field)
                .and_then(|text| rank_text(text, needle)),
            Matcher::ExactAny { needle } => fields
                .all_lower()
                .any(|text| text == needle.as_str())
                .then_some(MatchRank::Exact),
            Matcher::ExactField { needle } => fields
                .field_lower(self.options.field)
                .is_some_and(|text| text == needle.as_str())
                .then_some(MatchRank::Exact),
            Matcher::RegexAny { regex } => regex_any(
                regex,
                app,
                fields.registry_text.as_deref(),
                fields.notes_text.as_deref(),
                fields.source_lower(),
            )
            .then_some(MatchRank::Substring),
            Matcher::RegexField { regex } => {
                field_text(app, fields.registry_text.as_deref(), self.options.field)
                    .is_some_and(|value| regex.is_match(value.as_ref()))
                    .then_some(MatchRank::Substring)
            }
        };
        if self.options.invert {
            matched.is_none().then_some(MatchRank::Other)
        } else {
            matched
        }
    }
}

fn eq_ignore_case_mapped(text: &str, needle_lower: &str) -> bool {
    lowercase_with_byte_map(text).0 == needle_lower
}

fn lowercase_with_byte_map(text: &str) -> (String, Vec<(usize, usize)>) {
    let mut lower = String::with_capacity(text.len());
    let mut map: Vec<(usize, usize)> = Vec::with_capacity(text.len());
    for (start, ch) in text.char_indices() {
        let end = start + ch.len_utf8();
        for lowered in fold_char(ch) {
            let lowered_start = lower.len();
            lower.push(lowered);
            for _ in lowered_start..lower.len() {
                map.push((start, end));
            }
        }
    }
    (lower, map)
}

fn find_case_insensitive_all(text: &str, needle_lower: &str, ranges: &mut Vec<Range<usize>>) {
    if needle_lower.is_empty() || text.is_empty() {
        return;
    }
    if text.is_ascii() && needle_lower.is_ascii() {
        let haystack = text.to_ascii_lowercase();
        let mut offset = 0;
        while let Some(found) = haystack[offset..].find(needle_lower) {
            let start = offset + found;
            let end = start + needle_lower.len();
            ranges.push(start..end);
            offset = end.max(start + 1);
        }
        return;
    }
    let (haystack, map) = lowercase_with_byte_map(text);
    let mut offset = 0;
    while let Some(found) = haystack[offset..].find(needle_lower) {
        let start = offset + found;
        let end = start + needle_lower.len();
        if let (Some((orig_start, _)), Some((_, orig_end))) =
            (map.get(start), map.get(end.saturating_sub(1)))
        {
            ranges.push(*orig_start..*orig_end);
        }
        offset = end.max(start + 1);
    }
}

fn best_term_rank(
    fields: &PreparedSearchFields,
    term: &str,
    field: SearchField,
) -> Option<MatchRank> {
    if field != SearchField::Any {
        return fields
            .field_lower(field)
            .and_then(|text| rank_text(text, term));
    }
    let mut best: Option<MatchRank> = None;
    for text in fields.all_lower() {
        let Some(rank) = rank_text(text, term) else {
            continue;
        };
        if rank == MatchRank::Exact {
            return Some(rank);
        }
        best = Some(best.map_or(rank, |current| current.min(rank)));
    }
    best
}

fn rank_text(text: &str, needle: &str) -> Option<MatchRank> {
    if text == needle {
        return Some(MatchRank::Exact);
    }
    if text.starts_with(needle) {
        return Some(MatchRank::Prefix);
    }
    if let Some(index) = text.find(needle) {
        let at_word_boundary = text[..index]
            .chars()
            .next_back()
            .is_none_or(|character| !character.is_alphanumeric());
        return Some(if at_word_boundary {
            MatchRank::WordBoundary
        } else {
            MatchRank::Substring
        });
    }
    if needle.chars().count() >= 3 && is_subsequence(text, needle) {
        return Some(MatchRank::Subsequence);
    }
    None
}

fn is_subsequence(text: &str, needle: &str) -> bool {
    if text.is_ascii() && needle.is_ascii() {
        let mut remaining = text.bytes();
        return needle
            .bytes()
            .all(|wanted| remaining.any(|candidate| candidate == wanted));
    }
    let mut remaining = text.chars();
    needle
        .chars()
        .all(|wanted| remaining.any(|candidate| candidate == wanted))
}

fn compile_contains(trimmed: &str, field: SearchField) -> Matcher {
    match field {
        SearchField::Any => {
            let terms = trimmed.split_whitespace().map(fold_string).collect();
            Matcher::ContainsAny {
                terms,
                needle: fold_string(trimmed),
            }
        }
        _ => Matcher::ContainsField {
            needle: fold_string(trimmed),
        },
    }
}

fn compile_exact(trimmed: &str, field: SearchField) -> Matcher {
    let needle = fold_string(trimmed);
    match field {
        SearchField::Any => Matcher::ExactAny { needle },
        _ => Matcher::ExactField { needle },
    }
}

fn compile_regex(
    trimmed: &str,
    field: SearchField,
    lang: UiLanguage,
) -> Result<Matcher, SearchError> {
    let char_count = trimmed.chars().count();
    if char_count > 512 {
        return Err(SearchError(i18n::fill(
            lang,
            TextKey::SearchQueryRegexPatternIsTooLongCharactersMaximum,
            &[("char_count", &char_count.to_string())],
        )));
    }

    let regex = RegexBuilder::new(trimmed)
        .case_insensitive(true)
        .size_limit(1 << 20)
        .build()
        .map_err(|err| SearchError(err.to_string()))?;

    Ok(match field {
        SearchField::Any => Matcher::RegexAny { regex },
        _ => Matcher::RegexField { regex },
    })
}

fn field_text<'a>(
    app: &'a AppEntry,
    registry_key: Option<&'a str>,
    field: SearchField,
) -> Option<Cow<'a, str>> {
    match field {
        SearchField::Any => None,
        SearchField::Name => Some(Cow::Borrowed(app.display_name.as_str())),
        SearchField::Publisher => app.publisher.as_deref().map(Cow::Borrowed),
        SearchField::Path => path_text(app),
        SearchField::Registry => registry_key.map(Cow::Borrowed),
    }
}

/// Borrows valid UTF-8 paths and allocates only for lossy conversions.
fn path_text(app: &AppEntry) -> Option<Cow<'_, str>> {
    app.install_location
        .as_deref()
        .map(|path| match path.to_str() {
            Some(text) => Cow::Borrowed(text),
            None => Cow::Owned(path.to_string_lossy().into_owned()),
        })
}

fn regex_any(
    regex: &regex::Regex,
    app: &AppEntry,
    registry_key: Option<&str>,
    notes: Option<&str>,
    source_label: &str,
) -> bool {
    let path = path_text(app);
    regex.is_match(&app.display_name)
        || app.publisher.as_deref().is_some_and(|v| regex.is_match(v))
        || path.as_deref().is_some_and(|v| regex.is_match(v))
        || registry_key.is_some_and(|v| regex.is_match(v))
        || regex.is_match(&app.id)
        || regex.is_match(source_label)
        || notes.is_some_and(|v| regex.is_match(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rbu_core::AppSource;
    use std::path::PathBuf;
    use std::time::Instant;

    fn app(name: &str, publisher: Option<&str>, path: Option<&str>) -> AppEntry {
        let mut entry = AppEntry::new(format!("id-{name}"), name.to_owned(), AppSource::Registry);
        entry.publisher = publisher.map(str::to_owned);
        entry.install_location = path.map(PathBuf::from);
        entry
    }

    fn parse(input: &str, field: SearchField, mode: SearchMode, invert: bool) -> SearchQuery {
        SearchQuery::parse(
            input,
            SearchOptions {
                field,
                mode,
                invert,
            },
            UiLanguage::En,
        )
        .expect("query should parse")
    }

    #[test]
    fn contains_any_multi_term_and_case_insensitive_across_fields() {
        let mut entry = app("Alpha App", Some("Acme Corp"), Some(r"C:\Tools\Alpha"));
        entry.id = "pkg.alpha".into();
        let q = parse("ALPHA acme", SearchField::Any, SearchMode::Contains, false);
        assert!(q.matches(&entry, None, None, "Registry"));

        // term split across different searchable fields (name + source + note)
        let q2 = parse(
            "alpha registry marker",
            SearchField::Any,
            SearchMode::Contains,
            false,
        );
        assert!(q2.matches(&entry, None, Some("MARKER note"), "Registry"));

        // registry key participates in Any contains
        let q3 = parse("uninstall", SearchField::Any, SearchMode::Contains, false);
        assert!(q3.matches(
            &entry,
            Some(r"HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\Alpha"),
            None,
            "Registry"
        ));

        // id participates
        let q4 = parse("pkg.alpha", SearchField::Any, SearchMode::Contains, false);
        assert!(q4.matches(&entry, None, None, "Registry"));

        // missing term fails AND
        let q5 = parse(
            "alpha missing",
            SearchField::Any,
            SearchMode::Contains,
            false,
        );
        assert!(!q5.matches(&entry, None, None, "Registry"));
    }

    #[test]
    fn contains_field_specific_targets_only_that_field() {
        let entry = app("Alpha", Some("Bravo Publisher"), Some(r"C:\Gamma\Path"));

        assert!(parse("alp", SearchField::Name, SearchMode::Contains, false)
            .matches(&entry, None, None, "Registry"));
        assert!(
            !parse("bravo", SearchField::Name, SearchMode::Contains, false)
                .matches(&entry, None, None, "Registry")
        );

        assert!(
            parse("BRAVO", SearchField::Publisher, SearchMode::Contains, false)
                .matches(&entry, None, None, "Registry")
        );
        assert!(
            !parse("alpha", SearchField::Publisher, SearchMode::Contains, false)
                .matches(&entry, None, None, "Registry")
        );

        assert!(
            parse("gamma", SearchField::Path, SearchMode::Contains, false)
                .matches(&entry, None, None, "Registry")
        );
        assert!(
            !parse("bravo", SearchField::Path, SearchMode::Contains, false)
                .matches(&entry, None, None, "Registry")
        );

        let reg = r"HKCU\Software\Vendor\App";
        assert!(
            parse("vendor", SearchField::Registry, SearchMode::Contains, false).matches(
                &entry,
                Some(reg),
                None,
                "Registry"
            )
        );
        assert!(
            !parse("alpha", SearchField::Registry, SearchMode::Contains, false).matches(
                &entry,
                Some(reg),
                None,
                "Registry"
            )
        );
        assert!(
            !parse("vendor", SearchField::Registry, SearchMode::Contains, false)
                .matches(&entry, None, None, "Registry")
        );
    }

    #[test]
    fn exact_any_and_fields_case_insensitive_whole_value() {
        let entry = app("Alpha App", Some("Acme Corp"), Some(r"C:\Tools\Alpha"));
        assert!(
            parse("alpha app", SearchField::Any, SearchMode::Exact, false)
                .matches(&entry, None, None, "Registry")
        );
        assert!(
            parse("ACME CORP", SearchField::Any, SearchMode::Exact, false)
                .matches(&entry, None, None, "Registry")
        );
        assert!(parse(
            r"c:\tools\alpha",
            SearchField::Any,
            SearchMode::Exact,
            false
        )
        .matches(&entry, None, None, "Registry"));
        assert!(
            parse("id-alpha app", SearchField::Any, SearchMode::Exact, false)
                .matches(&entry, None, None, "Registry")
        );
        assert!(
            parse("registry", SearchField::Any, SearchMode::Exact, false)
                .matches(&entry, None, None, "Registry")
        );
        assert!(
            parse("my note", SearchField::Any, SearchMode::Exact, false).matches(
                &entry,
                None,
                Some("My Note"),
                "Registry"
            )
        );
        // partial does not match
        assert!(!parse("alpha", SearchField::Any, SearchMode::Exact, false)
            .matches(&entry, None, None, "Registry"));

        assert!(
            parse("alpha app", SearchField::Name, SearchMode::Exact, false)
                .matches(&entry, None, None, "Registry")
        );
        assert!(!parse("alpha", SearchField::Name, SearchMode::Exact, false)
            .matches(&entry, None, None, "Registry"));

        assert!(parse(
            "acme corp",
            SearchField::Publisher,
            SearchMode::Exact,
            false
        )
        .matches(&entry, None, None, "Registry"));
        assert!(
            !parse("acme", SearchField::Publisher, SearchMode::Exact, false)
                .matches(&entry, None, None, "Registry")
        );

        assert!(parse(
            r"C:\TOOLS\ALPHA",
            SearchField::Path,
            SearchMode::Exact,
            false
        )
        .matches(&entry, None, None, "Registry"));
        assert!(
            !parse(r"C:\Tools", SearchField::Path, SearchMode::Exact, false)
                .matches(&entry, None, None, "Registry")
        );

        let reg = r"HKLM\Software\App";
        assert!(parse(
            r"hklm\software\app",
            SearchField::Registry,
            SearchMode::Exact,
            false
        )
        .matches(&entry, Some(reg), None, "Registry"));
        assert!(!parse(
            r"hklm\software",
            SearchField::Registry,
            SearchMode::Exact,
            false
        )
        .matches(&entry, Some(reg), None, "Registry"));
    }

    #[test]
    fn exact_missing_optional_fields_do_not_match() {
        let entry = app("Alpha", None, None);
        assert!(
            !parse("anything", SearchField::Publisher, SearchMode::Exact, false)
                .matches(&entry, None, None, "Registry")
        );
        assert!(
            !parse("anything", SearchField::Path, SearchMode::Exact, false)
                .matches(&entry, None, None, "Registry")
        );
        assert!(
            !parse("anything", SearchField::Registry, SearchMode::Exact, false)
                .matches(&entry, None, None, "Registry")
        );
        // Any exact must not match because optional is missing
        assert!(
            !parse("missing", SearchField::Any, SearchMode::Exact, false)
                .matches(&entry, None, None, "Registry")
        );
    }

    #[test]
    fn regex_case_insensitive_field_specific_and_escaping() {
        let entry = app("Foo.Bar", Some("Acme+Inc"), Some(r"C:\Temp\foo.bar"));
        assert!(
            parse(r"foo\.bar", SearchField::Name, SearchMode::Regex, false)
                .matches(&entry, None, None, "Registry")
        );
        assert!(!parse(
            r"foo\.bar",
            SearchField::Publisher,
            SearchMode::Regex,
            false
        )
        .matches(&entry, None, None, "Registry"));
        assert!(parse(
            r"acme\+inc",
            SearchField::Publisher,
            SearchMode::Regex,
            false
        )
        .matches(&entry, None, None, "Registry"));
        // case-insensitive by default
        assert!(
            parse(r"FOO\.BAR", SearchField::Name, SearchMode::Regex, false)
                .matches(&entry, None, None, "Registry")
        );
        // Any matches when any field matches
        assert!(
            parse(r"temp\\foo", SearchField::Any, SearchMode::Regex, false)
                .matches(&entry, None, None, "Registry")
        );
        assert!(
            parse(r"acme\+inc", SearchField::Any, SearchMode::Regex, false)
                .matches(&entry, None, None, "Registry")
        );
        // no match
        assert!(!parse(r"^zzz$", SearchField::Any, SearchMode::Regex, false)
            .matches(&entry, None, None, "Registry"));
    }

    #[test]
    fn regex_invalid_and_unsupported_lookaround_return_error() {
        let err = SearchQuery::parse(
            "(",
            SearchOptions {
                field: SearchField::Any,
                mode: SearchMode::Regex,
                invert: false,
            },
            UiLanguage::En,
        )
        .expect_err("invalid regex must error");
        assert!(!err.0.is_empty(), "error message should be human-readable");
        assert!(
            err.to_string().contains("regex")
                || err.to_string().to_lowercase().contains("unclosed")
                || err.to_string().to_lowercase().contains("error")
        );

        // lookaround is not supported by regex crate
        let lookahead = SearchQuery::parse(
            r"foo(?=bar)",
            SearchOptions {
                field: SearchField::Any,
                mode: SearchMode::Regex,
                invert: false,
            },
            UiLanguage::En,
        );
        assert!(lookahead.is_err(), "lookahead should be rejected");

        let lookbehind = SearchQuery::parse(
            r"(?<=foo)bar",
            SearchOptions {
                field: SearchField::Name,
                mode: SearchMode::Regex,
                invert: false,
            },
            UiLanguage::En,
        );
        assert!(lookbehind.is_err(), "lookbehind should be rejected");
    }

    #[test]
    fn regex_length_cap_512_accepted_513_rejected() {
        let ok = "a".repeat(512);
        let parsed = SearchQuery::parse(
            &ok,
            SearchOptions {
                field: SearchField::Any,
                mode: SearchMode::Regex,
                invert: false,
            },
            UiLanguage::En,
        );
        assert!(parsed.is_ok(), "512 chars should be accepted");

        let too_long = "a".repeat(513);
        let err = SearchQuery::parse(
            &too_long,
            SearchOptions {
                field: SearchField::Any,
                mode: SearchMode::Regex,
                invert: false,
            },
            UiLanguage::En,
        )
        .expect_err("513 chars should be rejected");
        let msg = err.to_string();
        assert!(
            msg.contains("513"),
            "message should mention actual length: {msg}"
        );
        assert!(msg.contains("512"), "message should mention limit: {msg}");
    }

    #[test]
    fn invert_negates_non_empty_and_empty_stays_match_all() {
        let entry = app("Alpha", Some("Acme"), None);
        let q = parse("alpha", SearchField::Name, SearchMode::Contains, true);
        assert!(!q.matches(&entry, None, None, "Registry"));
        let q2 = parse("zzz", SearchField::Name, SearchMode::Contains, true);
        assert!(q2.matches(&entry, None, None, "Registry"));

        // empty/whitespace query matches all even when invert is true
        for mode in [SearchMode::Contains, SearchMode::Exact, SearchMode::Regex] {
            for field in [
                SearchField::Any,
                SearchField::Name,
                SearchField::Publisher,
                SearchField::Path,
                SearchField::Registry,
            ] {
                let q = SearchQuery::parse(
                    "   ",
                    SearchOptions {
                        field,
                        mode,
                        invert: true,
                    },
                    UiLanguage::En,
                )
                .unwrap();
                assert!(
                    q.matches(&entry, None, None, "Registry"),
                    "empty query must match all for {field:?}/{mode:?}"
                );
            }
        }
    }

    #[test]
    fn empty_query_matches_all_fields_and_modes() {
        let entry = app("Alpha", Some("Acme"), Some(r"C:\Alpha"));
        for mode in [SearchMode::Contains, SearchMode::Exact, SearchMode::Regex] {
            for field in [
                SearchField::Any,
                SearchField::Name,
                SearchField::Publisher,
                SearchField::Path,
                SearchField::Registry,
            ] {
                let q = SearchQuery::parse(
                    "",
                    SearchOptions {
                        field,
                        mode,
                        invert: false,
                    },
                    UiLanguage::En,
                )
                .unwrap();
                assert!(q.matches(&entry, Some(r"HKLM\X"), Some("note"), "Registry"));
            }
        }
    }

    #[test]
    fn performance_sanity_500_items() {
        let mut apps: Vec<AppEntry> = (0..500)
            .map(|i| {
                let mut e =
                    AppEntry::new(format!("id-{i}"), format!("App {i}"), AppSource::Registry);
                e.publisher = Some(format!("Publisher {}", i % 20));
                e.install_location = Some(PathBuf::from(format!(r"C:\Program Files\App{i}")));
                e
            })
            .collect();
        // a known target
        apps.push({
            let mut e = AppEntry::new(
                "special".to_owned(),
                "NeedleTarget".to_owned(),
                AppSource::Registry,
            );
            e.publisher = Some("SpecialPub".into());
            e
        });

        let q = parse("needle.*", SearchField::Any, SearchMode::Regex, false);
        let start = Instant::now();
        let count = apps
            .iter()
            .filter(|a| q.matches(a, None, None, "Registry"))
            .count();
        let elapsed = start.elapsed();
        assert_eq!(count, 1, "only the NeedleTarget/name-regex match expected");
        assert!(
            elapsed.as_secs() < 2,
            "matching 501 items took too long: {elapsed:?}"
        );

        let q2 = parse(
            "app publisher",
            SearchField::Any,
            SearchMode::Contains,
            false,
        );
        let start = Instant::now();
        let count2 = apps
            .iter()
            .filter(|a| q2.matches(a, None, None, "Registry"))
            .count();
        let elapsed2 = start.elapsed();
        assert!(count2 > 0);
        assert!(
            elapsed2.as_secs() < 2,
            "contains matching took too long: {elapsed2:?}"
        );
    }

    #[test]
    fn contains_matching_ranks_quality_and_matches_acronyms() {
        let entry = app("Visual Studio Code", Some("Microsoft"), None);
        let fields = PreparedSearchFields::new(&entry, None, None, "Registry");
        let rank = |query: &str| {
            parse(query, SearchField::Any, SearchMode::Contains, false)
                .match_rank_prepared(&entry, &fields)
        };
        assert_eq!(rank("visual studio code"), Some(MatchRank::Exact));
        assert_eq!(rank("visual"), Some(MatchRank::Prefix));
        assert_eq!(rank("studio"), Some(MatchRank::WordBoundary));
        assert_eq!(rank("tudio"), Some(MatchRank::Substring));
        assert_eq!(rank("vsc"), Some(MatchRank::Subsequence));
        assert!(parse("vsc", SearchField::Any, SearchMode::Contains, false)
            .matches(&entry, None, None, "Registry"));
    }

    #[test]
    fn highlight_ranges_cover_contains_exact_and_regex_for_name_and_publisher() {
        let name = parse("alp", SearchField::Name, SearchMode::Contains, false);
        assert_eq!(
            name.highlight_ranges(SearchField::Name, "Alpha App"),
            vec![0..3]
        );
        assert!(name
            .highlight_ranges(SearchField::Publisher, "Acme")
            .is_empty());
        assert_eq!(
            parse("ALPHA", SearchField::Name, SearchMode::Contains, false)
                .highlight_ranges(SearchField::Name, "Alpha"),
            vec![0..5]
        );

        let any = parse("alp ha", SearchField::Any, SearchMode::Contains, false);
        assert_eq!(any.highlight_ranges(SearchField::Name, "Alpha"), vec![0..5]);

        let exact = parse("alpha", SearchField::Name, SearchMode::Exact, false);
        assert_eq!(
            exact.highlight_ranges(SearchField::Name, "ALPHA"),
            vec![0..5]
        );
        assert!(exact
            .highlight_ranges(SearchField::Name, "Alpha App")
            .is_empty());

        let publisher = parse("acme", SearchField::Publisher, SearchMode::Contains, false);
        assert_eq!(
            publisher.highlight_ranges(SearchField::Publisher, "Acme Corp"),
            vec![0..4]
        );
        assert!(publisher
            .highlight_ranges(SearchField::Publisher, "Other")
            .is_empty());

        let regex = parse(r"al\w+", SearchField::Name, SearchMode::Regex, false);
        assert_eq!(
            regex.highlight_ranges(SearchField::Name, "Alpha Beta"),
            vec![0..5]
        );
        let regex_pub = parse("acme", SearchField::Publisher, SearchMode::Regex, false);
        assert_eq!(
            regex_pub.highlight_ranges(SearchField::Publisher, "Acme+Inc"),
            vec![0..4]
        );

        // Other fields, inversion, and empty queries never highlight.
        assert!(
            parse("alpha", SearchField::Path, SearchMode::Contains, false)
                .highlight_ranges(SearchField::Name, "Alpha")
                .is_empty()
        );
        assert!(
            parse("alpha", SearchField::Name, SearchMode::Contains, true)
                .highlight_ranges(SearchField::Name, "Alpha")
                .is_empty()
        );
        assert!(parse("   ", SearchField::Name, SearchMode::Contains, false)
            .highlight_ranges(SearchField::Name, "Alpha")
            .is_empty());
    }

    #[test]
    fn highlight_ranges_handle_unicode_case_folding() {
        let query = parse("äp", SearchField::Name, SearchMode::Contains, false);
        assert_eq!(
            query.highlight_ranges(SearchField::Name, "Äpfel"),
            vec![0..3]
        );
    }

    #[test]
    fn v28_greek_final_sigma_matches_original_and_folded_queries() {
        let upper_app = AppEntry::new("greek-upper", "ΟΔΥΣΣΕΥΣ", AppSource::Registry);
        let lower_app = AppEntry::new("greek-lower", "Οδυσσευς", AppSource::Registry);

        for needle in ["ΟΔΥΣΣΕΥΣ", "οδυσσευς", "οδυσσευσ"] {
            for mode in [SearchMode::Contains, SearchMode::Exact] {
                for field in [SearchField::Any, SearchField::Name] {
                    let query = parse(needle, field, mode, false);
                    assert!(
                        query.matches(&upper_app, None, None, "Registry"),
                        "{needle:?} ({mode:?}, {field:?}) must match ΟΔΥΣΣΕΥΣ"
                    );
                    assert!(
                        query.matches(&lower_app, None, None, "Registry"),
                        "{needle:?} ({mode:?}, {field:?}) must match Οδυσσευς"
                    );
                    assert_eq!(
                        query.highlight_ranges(SearchField::Name, &upper_app.display_name),
                        vec![0..upper_app.display_name.len()],
                        "{needle:?} ({mode:?}) highlight on ΟΔΥΣΣΕΥΣ"
                    );
                    assert_eq!(
                        query.highlight_ranges(SearchField::Name, &lower_app.display_name),
                        vec![0..lower_app.display_name.len()],
                        "{needle:?} ({mode:?}) highlight on Οδυσσευς"
                    );
                }
            }
        }

        // Prefix ending in uppercase sigma must still match non-final sigma.
        let prefix = parse("ΟΔΥΣΣ", SearchField::Name, SearchMode::Contains, false);
        assert!(prefix.matches(&upper_app, None, None, "Registry"));
        assert!(prefix.matches(&lower_app, None, None, "Registry"));
        assert_eq!(
            prefix.highlight_ranges(SearchField::Name, &upper_app.display_name),
            vec![0.."ΟΔΥΣΣ".len()]
        );
    }
}
