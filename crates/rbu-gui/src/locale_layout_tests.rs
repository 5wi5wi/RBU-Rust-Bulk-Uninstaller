//! Headless zero-clipping audits for every non-English UI language.
//!
//! Each surface is painted through the real `egui` frame at the two supported
//! viewports; a painted label that runs past its clip box fails the audit with
//! the language, size, surface, and the offending text.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::mpsc;

use egui::epaint::ClippedShape;
use rbu_core::quarantine::BatchState;

use crate::fixture::Screen;
use crate::i18n::{self, TextKey, UiLanguage};
use crate::state::history::{
    inspect_backup_folder, quarantine_cache, test_fixture, RemovalOutcome, UninstallHistory,
    UninstallHistoryEntry,
};
use crate::state::settings::ThemeSetting;
use crate::test_support::{clipped_text, paint_app, paint_at_scale, texts, THEMES};
use crate::ui::history::HistoryUiState;

const VIEWPORTS: [(f32, f32); 2] = [(1280.0, 800.0), (960.0, 600.0)];

fn non_english_languages() -> impl Iterator<Item = UiLanguage> {
    i18n::ALL
        .iter()
        .copied()
        .filter(|language| *language != UiLanguage::En)
}

fn assert_unclipped(
    surface: &str,
    language: UiLanguage,
    width: f32,
    height: f32,
    theme: ThemeSetting,
    shapes: &[ClippedShape],
) {
    let clipped = clipped_text(shapes);
    assert!(
        clipped.is_empty(),
        "{surface} {language:?} at {width}x{height} {theme:?}: clipped painted text: {clipped:?}"
    );
}

fn assert_paints(surface: &str, language: UiLanguage, shapes: &[ClippedShape], key: TextKey) {
    let expected = i18n::t(language, key);
    let painted = texts(shapes);
    assert!(
        painted.iter().any(|(text, _)| text == expected),
        "{surface} {language:?}: expected {expected:?} to be painted; got {:?}",
        painted
            .iter()
            .map(|(text, _)| text.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn top_bar_controls_do_not_overlap_in_any_language() {
    for language in i18n::ALL.iter().copied() {
        for (width, height) in VIEWPORTS {
            let shapes = paint_app(
                width,
                height,
                ThemeSetting::Dark,
                Screen::AppsMain,
                language,
            );
            let mut bar: Vec<(String, egui::Rect)> = texts(&shapes)
                .into_iter()
                .filter(|(_, rect)| rect.center().y < crate::ui::chrome::BAR_HEIGHT)
                .collect();
            bar.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
            for (index, (text, rect)) in bar.iter().enumerate() {
                for (other_text, other) in &bar[index + 1..] {
                    let overlap = rect.intersect(*other);
                    assert!(
                        overlap.width() <= 0.5 || overlap.height() <= 0.5,
                        "top bar overlap {language:?} at {width}x{height}: \
                         {text:?} {rect:?} vs {other_text:?} {other:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn main_view_fits_every_non_english_language() {
    for language in non_english_languages() {
        for (width, height) in VIEWPORTS {
            for theme in THEMES {
                let shapes = paint_app(width, height, theme, Screen::AppsMain, language);
                assert_unclipped("main view", language, width, height, theme, &shapes);
                assert_paints("main view", language, &shapes, TextKey::TopBarApplications);
            }
        }
    }
}

#[test]
fn settings_modal_fits_every_non_english_language() {
    for language in non_english_languages() {
        for (width, height) in VIEWPORTS {
            for theme in THEMES {
                let shapes = paint_app(width, height, theme, Screen::Settings, language);
                assert_unclipped("settings", language, width, height, theme, &shapes);
                assert_paints("settings", language, &shapes, TextKey::CommonSettings);
            }
        }
    }
}

#[test]
fn wizard_leftovers_fits_every_non_english_language() {
    for language in non_english_languages() {
        for (width, height) in VIEWPORTS {
            for theme in THEMES {
                let shapes = paint_app(width, height, theme, Screen::WizardLeftovers, language);
                assert_unclipped("wizard leftovers", language, width, height, theme, &shapes);
                assert_paints(
                    "wizard leftovers",
                    language,
                    &shapes,
                    TextKey::WizardBulkUninstall,
                );
            }
        }
    }
}

#[test]
fn wizard_progress_fits_every_non_english_language() {
    for language in non_english_languages() {
        for (width, height) in VIEWPORTS {
            for theme in THEMES {
                let shapes = paint_app(width, height, theme, Screen::WizardProgress, language);
                assert_unclipped("wizard progress", language, width, height, theme, &shapes);
                assert_paints(
                    "wizard progress",
                    language,
                    &shapes,
                    TextKey::WizardBulkUninstall,
                );
            }
        }
    }
}

fn history_entry(
    name: &str,
    timestamp: u64,
    bytes: u64,
    outcome: RemovalOutcome,
) -> UninstallHistoryEntry {
    UninstallHistoryEntry {
        timestamp,
        display_name: name.to_owned(),
        publisher: Some("Example Publisher".to_owned()),
        version: Some("1.2.3".to_owned()),
        source: "Registry".to_owned(),
        reclaimed_bytes: bytes,
        outcome,
        ..Default::default()
    }
}

fn write_backup_manifest(backup: &Path) {
    let mut entries = Vec::new();
    for name in ["key-1.reg", "key-2.reg"] {
        let bytes = std::fs::read(backup.join(name)).unwrap();
        entries.push(serde_json::json!({
            "hive": "hkcu",
            "view": "native64",
            "key": "Software\\Acme",
            "file": name,
            "note": "",
            "bytes": bytes.len(),
            "sha256": rbu_core::update::sha256_bytes(&bytes),
        }));
    }
    let manifest = serde_json::json!({
        "version": 2,
        "created_unix": 1_700_000_000i64,
        "entries": entries,
    });
    std::fs::write(
        backup.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
}

/// Realistic populated history: a surviving verified `.reg` backup plus an
/// active quarantine batch, a dead-key removal, and a failed run.
fn history_fixture(dir: &Path, language: UiLanguage) -> (UninstallHistory, HistoryUiState) {
    let batch = test_fixture::write_batch(&dir.join("quarantine"), BatchState::Active);
    let backup = batch.join("registry-backup");
    std::fs::create_dir_all(&backup).unwrap();
    std::fs::write(backup.join("key-1.reg"), b"Windows Registry Editor").unwrap();
    std::fs::write(backup.join("key-2.reg"), b"Windows Registry Editor").unwrap();
    write_backup_manifest(&backup);

    let mut history = UninstallHistory::load_for_test(dir.join("uninstall-history.json"));
    history
        .record(vec![
            history_entry(
                "Dead Key",
                1_700_100_000,
                0,
                RemovalOutcome::DeadEntryRemoved,
            ),
            UninstallHistoryEntry {
                backup_dir: Some(backup),
                quarantine_dir: Some(batch),
                ..history_entry(
                    "Ghost App",
                    1_700_000_000,
                    3_072,
                    RemovalOutcome::Uninstalled,
                )
            },
            history_entry("Broken Tool", 1_700_050_000, 0, RemovalOutcome::Failed),
        ])
        .unwrap();

    let mut state = HistoryUiState::default();
    state.open = true;
    let backups = history
        .entries()
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let directory = entry.backup_dir.as_deref()?;
            inspect_backup_folder(directory, language).map(|folder| (index, folder))
        })
        .collect::<BTreeMap<_, _>>();
    let quarantines = quarantine_cache(history.entries(), language);
    state.install_cache(&history, backups, quarantines);
    (history, state)
}

#[test]
fn history_modal_fits_every_non_english_language() {
    for language in non_english_languages() {
        for (width, height) in VIEWPORTS {
            for theme in THEMES {
                let dir = tempfile::tempdir().unwrap();
                let (mut history, mut state) = history_fixture(dir.path(), language);
                let (commands, _received) = mpsc::channel();
                let shapes = paint_at_scale(width, height, theme, 1.0, |ui| {
                    crate::ui::history::show(
                        ui.ctx(),
                        &mut state,
                        &mut history,
                        &commands,
                        false,
                        language,
                    );
                });
                assert_unclipped("history", language, width, height, theme, &shapes);
                assert_paints(
                    "history",
                    language,
                    &shapes,
                    TextKey::HistoryUninstallHistory,
                );
            }
        }
    }
}
