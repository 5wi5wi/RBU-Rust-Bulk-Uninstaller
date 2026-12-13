//! "Export selected apps" modal state.
//!
//! The encoder itself lives in `rbu_core::export` so the GUI and `rbu export`
//! write the same bytes. This module owns only what the dialog needs: the
//! format the user picked, the target path, and the selection being exported.

use std::path::{Path, PathBuf};

use crate::state::history::now_seconds;

/// One of the three files the selection export can write.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ExportFormat {
    /// One app id per line — the exact input `rbu uninstall <file>` reads.
    #[default]
    AppIds,
    Csv,
    Json,
}

impl ExportFormat {
    /// Segmented-toggle label.
    pub fn label(self) -> &'static str {
        match self {
            Self::AppIds => "App IDs",
            Self::Csv => "CSV",
            Self::Json => "JSON",
        }
    }

    /// Tooltip for the format segment.
    pub fn tooltip(self) -> &'static str {
        match self {
            Self::AppIds => "One app ID per line, ready for `rbu uninstall <file>`",
            Self::Csv => "One row per app, with formula-safe cells",
            Self::Json => "The same shape as `rbu export --json`",
        }
    }

    /// Extension without the dot, used in the default file name.
    pub fn extension(self) -> &'static str {
        match self {
            Self::AppIds => "txt",
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }

    /// Every format in toggle order.
    pub fn all() -> [(Self, &'static str, &'static str); 3] {
        [
            (Self::AppIds, Self::AppIds.label(), Self::AppIds.tooltip()),
            (Self::Csv, Self::Csv.label(), Self::Csv.tooltip()),
            (Self::Json, Self::Json.label(), Self::Json.tooltip()),
        ]
    }
}

/// Open/closed state plus the fields the dialog edits.
#[derive(Debug, Default)]
pub struct ExportState {
    pub open: bool,
    pub format: ExportFormat,
    /// Full target path as typed; [`Self::target_path`] validates it.
    pub path: String,
    /// Ids of the apps selected when the dialog opened, in selection order.
    pub app_ids: Vec<String>,
    pub error: Option<String>,
    /// Path last written successfully; the dialog stays open to report it.
    pub done: Option<String>,
}

impl ExportState {
    /// Opens for a selection and seeds a path that matches the picked format.
    pub fn begin(&mut self, app_ids: Vec<String>) {
        self.open = true;
        self.error = None;
        self.done = None;
        self.app_ids = app_ids;
        self.path = default_export_path(self.format).display().to_string();
    }

    pub fn close(&mut self) {
        self.open = false;
        self.error = None;
        self.done = None;
    }

    /// Switches format, retargeting the file name so the extension matches.
    pub fn set_format(&mut self, format: ExportFormat) {
        if self.format == format {
            return;
        }
        self.format = format;
        self.error = None;
        self.done = None;
        self.path = retarget_extension(&self.path, format.extension());
    }

    pub fn count(&self) -> usize {
        self.app_ids.len()
    }

    /// Folds the writer's result back into the dialog.
    ///
    /// A success keeps the dialog open so the full path stays readable; a
    /// failure replaces any earlier success so the notice is never stale.
    pub fn on_finished(&mut self, result: Result<String, String>) {
        match result {
            Ok(message) => {
                self.error = None;
                self.done = Some(message);
            }
            Err(message) => {
                self.done = None;
                self.error = Some(message);
            }
        }
    }

    /// Validated destination.
    ///
    /// Refuses a relative or extension-less path: a silent write next to the
    /// working directory is not what "export" should mean, and the format is
    /// chosen in the dialog, so the name has to agree with it.
    pub fn target_path(&self) -> Result<PathBuf, String> {
        let trimmed = self.path.trim();
        if trimmed.is_empty() {
            return Err("Choose a file name for the export.".to_owned());
        }
        let path = PathBuf::from(trimmed);
        if !path.is_absolute() {
            return Err("The export path must be absolute.".to_owned());
        }
        let extension = path.extension().and_then(|value| value.to_str());
        if !extension.is_some_and(|value| value.eq_ignore_ascii_case(self.format.extension())) {
            return Err(format!(
                "The file name must end in .{}",
                self.format.extension()
            ));
        }
        if path
            .file_name()
            .is_none_or(|name| name.to_string_lossy().trim().is_empty())
        {
            return Err("The export path must name a file.".to_owned());
        }
        Ok(path)
    }
}

/// `rbu-selected-<UTC stamp>.<ext>` under the first usable of Desktop, the
/// user profile, then the working directory.
fn default_export_path(format: ExportFormat) -> PathBuf {
    let name = format!("rbu-selected-{}.{}", stamp(), format.extension());
    default_directory().join(name)
}

fn default_directory() -> PathBuf {
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
        return PathBuf::from(".");
    };
    let desktop = home.join("Desktop");
    if desktop.is_dir() {
        desktop
    } else {
        home
    }
}

/// Compact UTC stamp: `20261213-0115`.
fn stamp() -> String {
    let seconds = now_seconds();
    let Ok(seconds) = i64::try_from(seconds) else {
        return "00000000-0000".to_owned();
    };
    match time::OffsetDateTime::from_unix_timestamp(seconds) {
        Ok(stamp) => format!(
            "{:04}{:02}{:02}-{:02}{:02}",
            stamp.year(),
            u8::from(stamp.month()),
            stamp.day(),
            stamp.hour(),
            stamp.minute()
        ),
        Err(_) => "00000000-0000".to_owned(),
    }
}

/// Replaces the extension in a typed path, keeping its directory.
fn retarget_extension(path: &str, extension: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return path.to_owned();
    }
    let path = Path::new(trimmed);
    let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
        return trimmed.to_owned();
    };
    let stem = file_name
        .rsplit_once('.')
        .map_or(file_name, |(stem, _)| stem);
    let renamed = format!("{stem}.{extension}");
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => {
            parent.join(renamed).display().to_string()
        }
        _ => renamed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn absolute(name: &str) -> String {
        std::env::temp_dir().join(name).display().to_string()
    }

    #[test]
    fn switching_format_retargets_the_extension() {
        let mut state = ExportState::default();
        state.begin(vec!["app:1".into()]);
        assert_eq!(state.format, ExportFormat::AppIds);
        assert!(state.path.ends_with(".txt"), "{}", state.path);
        assert!(state.target_path().is_ok());

        state.set_format(ExportFormat::Csv);
        assert!(state.path.ends_with(".csv"), "{}", state.path);
        assert_eq!(state.target_path().unwrap().extension().unwrap(), "csv");

        state.set_format(ExportFormat::Json);
        assert!(state.path.ends_with(".json"), "{}", state.path);
        assert_eq!(state.count(), 1);
    }

    #[test]
    fn only_a_matching_absolute_file_name_is_accepted() {
        let mut state = ExportState::default();
        state.begin(vec!["app:1".into()]);

        state.path = String::new();
        assert_eq!(
            state.target_path().unwrap_err(),
            "Choose a file name for the export."
        );

        state.path = "relative.txt".to_owned();
        assert_eq!(
            state.target_path().unwrap_err(),
            "The export path must be absolute."
        );

        state.path = absolute("list.csv");
        assert_eq!(
            state.target_path().unwrap_err(),
            "The file name must end in .txt"
        );

        state.path = absolute("list.txt");
        assert!(state.target_path().is_ok());
        // The extension check is case-insensitive, like Explorer's.
        state.path = absolute("list.TXT");
        assert!(state.target_path().is_ok());
    }

    #[test]
    fn reopening_clears_the_previous_result() {
        let mut state = ExportState::default();
        state.begin(vec!["app:1".into()]);
        state.error = Some("disk full".into());
        state.done = Some("wrote".into());
        state.begin(vec!["app:2".into()]);
        assert!(state.open);
        assert!(state.error.is_none());
        assert!(state.done.is_none());
        assert_eq!(state.app_ids, vec!["app:2".to_owned()]);

        state.done = Some("wrote".into());
        state.close();
        assert!(!state.open);
        assert!(state.done.is_none());
    }

    #[test]
    fn default_name_is_stamped_and_format_tagged() {
        let path = default_export_path(ExportFormat::Csv);
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("rbu-selected-"), "{name}");
        assert!(name.ends_with(".csv"), "{name}");
        // `rbu-selected-YYYYMMDD-HHMM.csv`: the stamp carries exactly one dash.
        let stamp = name
            .trim_start_matches("rbu-selected-")
            .trim_end_matches(".csv");
        let (date, time) = stamp.split_once('-').expect("YYYYMMDD-HHMM");
        assert_eq!((date.len(), time.len()), (8, 4), "{stamp}");
        assert!(
            date.chars()
                .chain(time.chars())
                .all(|ch| ch.is_ascii_digit()),
            "{stamp}"
        );
        assert!(path.parent().is_some_and(|parent| parent.is_absolute()));
    }
}
