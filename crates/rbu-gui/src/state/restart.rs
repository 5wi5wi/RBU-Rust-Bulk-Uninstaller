use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

use rbu_core::{AppEntry, ElevationError, ElevationService};
use serde::{Deserialize, Serialize};

use crate::i18n::{self, TextKey, UiLanguage};
use crate::state::cli_args::{CliArgs, NO_AUTO_ELEVATE_FLAG, TARGET_FLAG};
use crate::state::filters::Filters;
use crate::state::settings::{Tab, ThemeSetting};
use crate::state::sort::SortSpec;
use crate::state::view_model::AppListModel;
use crate::state::wizard::{WizardOptions, WizardState, WizardStep};

pub const RESTORE_FLAG: &str = "--restore-state";

/// Result of attempting automatic startup elevation when the user enabled
/// "Always launch as administrator".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoElevateOutcome {
    /// Already elevated, disabled by preference, or suppressed by a launch flag.
    NotNeeded,
    /// Elevated sibling process was launched; the current unelevated process should exit.
    Elevated,
    /// User dismissed the UAC prompt; continue running unelevated.
    Cancelled,
    /// Elevation could not be started; continue running unelevated with a notice.
    Failed(String),
}

fn strict_path_arg(path: &Path, label: &str) -> Result<String, String> {
    path.to_str().map(str::to_owned).ok_or_else(|| {
        format!("{label} contains ill-formed UTF-16 and cannot be forwarded without loss")
    })
}

/// Relaunch `program` with administrator rights before the GUI window opens
/// when the user opted into automatic elevation.
///
/// Always forwards `--no-auto-elevate` so a restricted environment where the
/// child still lands unelevated can never enter an infinite relaunch loop.
pub fn try_auto_elevate(
    run_as_admin_by_default: bool,
    args: &CliArgs,
    program: &Path,
    elevation: &dyn ElevationService,
) -> AutoElevateOutcome {
    if !run_as_admin_by_default
        || args.no_auto_elevate
        || args.restore_state.is_some()
        || args.fixture
        || args.render_screens.is_some()
        || elevation.is_elevated()
    {
        return AutoElevateOutcome::NotNeeded;
    }
    let mut forward = vec![NO_AUTO_ELEVATE_FLAG.to_owned()];
    if let Some(target) = &args.target_path {
        let target_arg = match strict_path_arg(target, "target path") {
            Ok(arg) => arg,
            Err(message) => return AutoElevateOutcome::Failed(message),
        };
        forward.push(TARGET_FLAG.to_owned());
        forward.push(target_arg);
    }
    match elevation.spawn_elevated(program, &forward) {
        Ok(()) => AutoElevateOutcome::Elevated,
        Err(ElevationError::Cancelled) => AutoElevateOutcome::Cancelled,
        Err(error) => AutoElevateOutcome::Failed(error.to_string()),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RestartState {
    pub tab: Tab,
    pub search: String,
    pub filters: Filters,
    pub sort: SortSpec,
    pub theme: ThemeSetting,
    pub selected: Vec<String>,
    pub focused: Option<String>,
    pub wizard: Option<WizardResume>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WizardResume {
    pub app_ids: Vec<String>,
    pub targets: Vec<AppEntry>,
    pub step: WizardStep,
    pub options: WizardOptions,
}

pub fn restore_path_from_args<I>(args: I) -> Option<PathBuf>
where
    I: IntoIterator<Item = OsString>,
{
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg.as_os_str() == OsStr::new(RESTORE_FLAG) {
            return args.next().map(PathBuf::from);
        }
    }
    None
}

/// Write a one-shot handoff file under `root` and return its path.
///
/// The file is created with `create_new` under an unguessable name, so a
/// pre-created file or symlink in the staging directory cannot be hijacked.
pub fn write_handoff(
    root: &Path,
    state: &RestartState,
    lang: UiLanguage,
) -> Result<PathBuf, String> {
    let json = serde_json::to_vec(state).map_err(|error| error.to_string())?;
    if json.len() > MAX_HANDOFF / 2 {
        return Err(i18n::t(lang, TextKey::RestartSelectionTooLargeForRestart).into());
    }
    let bytes = rbu_win32::elevation::restart_envelope(&json, true)?;
    let prefix = format!("restart-{}", rbu_core::update::sha256_bytes(&bytes));
    rbu_core::staging::write_new_staged_file(root, &prefix, ".bin", &bytes)
        .map_err(|e| e.to_string())
}

const MAX_HANDOFF: usize = 4 * 1024 * 1024;

pub fn load_once(path: &Path) -> Option<RestartState> {
    load_in(&rbu_core::staging::staging_root()?, path)
}

fn load_in(root: &Path, path: &Path) -> Option<RestartState> {
    use std::io::Read;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    if !root.is_absolute()
        || path.parent()? != root
        || root.ancestors().any(|dir| {
            fs::symlink_metadata(dir)
                .map_or(true, |m| !m.is_dir() || m.file_attributes() & 0x400 != 0)
        })
    {
        return None;
    }
    let (digest, token) = path
        .file_name()?
        .to_str()?
        .strip_prefix("restart-")?
        .strip_suffix(".bin")?
        .split_once('-')?;
    if digest.len() != 64 || token.len() != 16 || !token.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    // GENERIC_READ | DELETE, OPEN_REPARSE_POINT, no sharing. Consume this
    // exact handle only after authentication, bounded decoding and parsing.
    let mut file = fs::OpenOptions::new()
        .access_mode(0x80010000)
        .share_mode(0)
        .custom_flags(0x00200000)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file()
        || meta.file_attributes() & 0x400 != 0
        || meta.len() > MAX_HANDOFF as u64
        || meta.modified().ok()?.elapsed().ok()?.as_secs() > 600
    {
        return None;
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(MAX_HANDOFF as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_HANDOFF || rbu_core::update::sha256_bytes(&bytes) != digest {
        return None;
    }
    let json = rbu_win32::elevation::restart_envelope(&bytes, false).ok()?;
    let state = serde_json::from_slice(&json).ok()?;
    rbu_win32::consume_handoff(&file, path).ok()?;
    Some(state)
}

pub fn spawn_restart(
    program: &Path,
    state: &RestartState,
    elevation: &dyn ElevationService,
    lang: UiLanguage,
) -> Result<(), ElevationError> {
    let root = rbu_core::staging::staging_root().ok_or_else(|| {
        ElevationError::Failed(i18n::t(lang, TextKey::RestartCouldNotResolveLOCALAPPDATA).into())
    })?;
    spawn_restart_in(&root, program, state, elevation, lang)
}

/// The root-injectable half of [`spawn_restart`], so tests never touch the real
/// `%LOCALAPPDATA%`.
fn spawn_restart_in(
    root: &Path,
    program: &Path,
    state: &RestartState,
    elevation: &dyn ElevationService,
    lang: UiLanguage,
) -> Result<(), ElevationError> {
    let _ = strict_path_arg(root, "restart handoff root").map_err(ElevationError::Failed)?;
    let path = write_handoff(root, state, lang).map_err(ElevationError::Failed)?;
    let path_arg = match strict_path_arg(&path, "restart handoff path") {
        Ok(arg) => arg,
        Err(message) => {
            let _ = load_in(root, &path);
            return Err(ElevationError::Failed(message));
        }
    };
    let args = vec![RESTORE_FLAG.to_owned(), path_arg];
    match elevation.spawn_elevated(program, &args) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = load_in(root, &path);
            Err(error)
        }
    }
}

pub fn apply_pre_scan(
    state: &RestartState,
    tab: &mut Tab,
    theme: &mut ThemeSetting,
    model: &mut AppListModel,
    lang: UiLanguage,
) {
    *tab = state.tab;
    *theme = state.theme;
    model.filters = state.filters.clone();
    model.sort = state.sort.clone();
    model.set_search(state.search.clone(), lang);
}

pub fn apply_after_scan(
    model: &mut AppListModel,
    wizard: &mut WizardState,
    pending: &mut Option<RestartState>,
    lang: UiLanguage,
) -> Option<String> {
    let state = pending.take()?;

    for id in &state.selected {
        if model.app(id).is_some() {
            model.selected.insert(id.clone());
        }
    }
    if let Some(focused) = state.focused {
        if model.app(&focused).is_some() {
            model.focused = Some(focused);
        }
    }
    model.recompute(lang);

    let missing = state
        .selected
        .iter()
        .filter(|id| model.app(id).is_none())
        .count();
    let warning = (missing > 0).then(|| {
        i18n::fill(
            lang,
            TextKey::RestartSelectedAppsAreNoLongerAvailableReview,
            &[("missing", &missing.to_string())],
        )
    });
    let Some(resume) = state.wizard else {
        return warning;
    };
    let apps: Vec<_> = resume
        .app_ids
        .iter()
        .filter_map(|id| model.app(id).cloned())
        .collect();
    if apps.is_empty()
        || apps.len() != resume.app_ids.len()
        || apps.len() != resume.targets.len()
        || apps
            .iter()
            .zip(&resume.targets)
            .any(|(app, old)| model.is_protected(&app.id) || !app.matches_row(old))
    {
        return Some(
            i18n::t(
                lang,
                TextKey::RestartSelectionChangedMissingOrProtectedAfterElevation,
            )
            .into(),
        );
    }
    wizard.open_with_options(apps, resume.options);
    wizard.step = WizardStep::Review;
    warning
}

#[cfg(test)]
mod tests {
    use crate::i18n::UiLanguage;
    use std::sync::Mutex;

    use rbu_core::AppSource;

    use super::*;
    use crate::state::settings::Tab;
    use crate::state::sort::SortKey;

    fn app(name: &str) -> AppEntry {
        AppEntry::new(name, name, AppSource::Registry)
    }

    fn sample_state() -> RestartState {
        RestartState {
            tab: Tab::Startup,
            search: "alpha".into(),
            filters: Filters {
                hide_system: false,
                ..Filters::default()
            },
            sort: SortSpec {
                key: SortKey::Size,
                ascending: false,
            },
            theme: ThemeSetting::Dark,
            selected: vec!["a".into()],
            focused: Some("a".into()),
            wizard: Some(WizardResume {
                app_ids: vec!["a".into(), "b".into()],
                targets: vec![app("a"), app("b")],
                step: WizardStep::Options,
                options: WizardOptions {
                    quiet: false,
                    ..WizardOptions::default()
                },
            }),
        }
    }

    struct MockElevation {
        result: Result<(), ElevationError>,
        calls: Mutex<Vec<(PathBuf, Vec<String>)>>,
    }

    impl MockElevation {
        fn new(result: Result<(), ElevationError>) -> Self {
            Self {
                result,
                calls: Mutex::new(Vec::new()),
            }
        }
    }

    impl ElevationService for MockElevation {
        fn is_elevated(&self) -> bool {
            false
        }

        fn relaunch_elevated(&self, _: &Path, _: &[String]) -> Result<(), ElevationError> {
            unreachable!()
        }

        fn spawn_elevated(&self, program: &Path, args: &[String]) -> Result<(), ElevationError> {
            self.calls
                .lock()
                .unwrap()
                .push((program.to_path_buf(), args.to_vec()));
            self.result.clone()
        }
    }

    #[test]
    fn state_round_trips_through_json() {
        let state = sample_state();
        let json = serde_json::to_string(&state).unwrap();
        let decoded: RestartState = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, state);
    }

    #[test]
    fn restore_path_is_parsed_from_args() {
        let args = vec![
            OsString::from("--other"),
            OsString::from(RESTORE_FLAG),
            OsString::from(r"C:\tmp\state.json"),
        ];
        assert_eq!(
            restore_path_from_args(args),
            Some(PathBuf::from(r"C:\tmp\state.json"))
        );
        assert_eq!(
            restore_path_from_args(vec![OsString::from("--other")]),
            None
        );
        assert_eq!(
            restore_path_from_args(vec![OsString::from(RESTORE_FLAG)]),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn non_utf8_args_do_not_panic() {
        use std::os::windows::ffi::OsStringExt;

        let path = OsString::from_wide(&[0xD800]);
        let args = vec![OsString::from(RESTORE_FLAG), path.clone()];
        assert_eq!(restore_path_from_args(args), Some(PathBuf::from(path)));
    }

    #[test]
    fn load_once_preserves_unrelated_and_corrupt_files() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load_once(&dir.path().join("missing.json")), None);

        let path = dir.path().join("corrupt.json");
        fs::write(&path, b"not json").unwrap();
        assert_eq!(load_once(&path), None);
        assert!(path.exists());
    }

    #[test]
    fn load_once_returns_state_and_deletes_file() {
        let dir = tempfile::tempdir().unwrap();
        let state = sample_state();
        let path = write_handoff(dir.path(), &state, UiLanguage::En).unwrap();
        assert_eq!(load_in(&dir.path().join("other"), &path), None);
        assert!(path.exists());
        assert_eq!(load_in(dir.path(), &path), Some(state));
        assert!(!path.exists());
    }

    #[test]
    fn spawn_restart_writes_json_and_passes_flag() {
        let dir = tempfile::tempdir().unwrap();
        let elevation = MockElevation::new(Ok(()));
        let program = PathBuf::from(r"C:\Program Files\RBU\rbu-gui.exe");
        let state = sample_state();
        spawn_restart_in(dir.path(), &program, &state, &elevation, UiLanguage::En).unwrap();

        let calls = elevation.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        let (recorded_program, args) = &calls[0];
        assert_eq!(recorded_program, &program);
        assert_eq!(args.len(), 2);
        assert_eq!(args[0], RESTORE_FLAG);
        let path = PathBuf::from(&args[1]);
        assert!(
            path.starts_with(dir.path()),
            "handoff staged outside the private root: {}",
            path.display()
        );
        assert!(path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("restart-"));
        assert_eq!(load_in(dir.path(), &path), Some(state));
        drop(calls);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn spawn_restart_removes_file_when_elevation_fails() {
        let dir = tempfile::tempdir().unwrap();
        let elevation = MockElevation::new(Err(ElevationError::Cancelled));
        let program = PathBuf::from(r"C:\RBU\rbu-gui.exe");
        assert_eq!(
            spawn_restart_in(
                dir.path(),
                &program,
                &sample_state(),
                &elevation,
                UiLanguage::En
            ),
            Err(ElevationError::Cancelled)
        );

        let calls = elevation.calls.lock().unwrap();
        let path = PathBuf::from(&calls[0].1[1]);
        assert!(!path.exists());
    }

    #[test]
    fn post_scan_restores_selection_focus_and_wizard() {
        let mut model = AppListModel::default();
        model.set_apps(vec![app("a"), app("b"), app("c")], UiLanguage::En);
        let state = RestartState {
            tab: Tab::Startup,
            search: "a".into(),
            filters: Filters {
                hide_system: false,
                show_store: false,
                ..Filters::default()
            },
            sort: SortSpec {
                key: SortKey::Size,
                ascending: false,
            },
            theme: ThemeSetting::Dark,
            selected: vec!["a".into(), "b".into()],
            focused: Some("a".into()),
            wizard: Some(WizardResume {
                app_ids: vec!["a".into(), "c".into()],
                targets: vec![app("a"), app("c")],
                step: WizardStep::Options,
                options: WizardOptions {
                    quiet: false,
                    restore_point: false,
                    kill_locking: true,
                    backup_registry: false,
                    ..WizardOptions::default()
                },
            }),
        };
        let mut pending = Some(state);
        let mut wizard = WizardState::default();
        let mut tab = Tab::Applications;
        let mut theme = ThemeSetting::System;

        apply_pre_scan(
            pending.as_ref().unwrap(),
            &mut tab,
            &mut theme,
            &mut model,
            UiLanguage::En,
        );
        apply_after_scan(&mut model, &mut wizard, &mut pending, UiLanguage::En);

        assert_eq!(tab, Tab::Startup);
        assert_eq!(theme, ThemeSetting::Dark);
        assert_eq!(model.search, "a");
        assert!(!model.filters.hide_system);
        assert!(!model.filters.show_store);
        assert_eq!(
            model.sort,
            SortSpec {
                key: SortKey::Size,
                ascending: false
            }
        );
        assert_eq!(
            model
                .selected
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["a", "b"],
            "off-filter selection restored from the restart snapshot stays selected"
        );
        assert_eq!(model.focused.as_deref(), Some("a"));
        assert!(wizard.open);
        assert_eq!(wizard.step, WizardStep::Review);
        assert!(!wizard.options.quiet);
        // The elevated snapshot's per-run choices beat the fresh run's defaults.
        assert!(!wizard.options.restore_point);
        assert!(wizard.options.kill_locking);
        assert!(!wizard.options.backup_registry);
        assert_eq!(
            wizard
                .apps
                .iter()
                .map(|app| app.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "c"]
        );
        assert!(pending.is_none());
    }

    #[test]
    fn active_wizard_steps_clamp_to_review() {
        for step in [
            WizardStep::Running,
            WizardStep::Leftovers,
            WizardStep::Done,
            WizardStep::Review,
        ] {
            let mut model = AppListModel::default();
            model.set_apps(vec![app("a")], UiLanguage::En);
            let mut wizard = WizardState::default();
            let mut pending = Some(RestartState {
                wizard: Some(WizardResume {
                    app_ids: vec!["a".into()],
                    targets: vec![app("a")],
                    step,
                    ..WizardResume::default()
                }),
                ..RestartState::default()
            });
            apply_after_scan(&mut model, &mut wizard, &mut pending, UiLanguage::En);
            assert_eq!(wizard.step, WizardStep::Review);
        }
    }

    #[test]
    fn pending_restore_fires_only_once() {
        let mut model = AppListModel::default();
        model.set_apps(vec![app("a")], UiLanguage::En);
        let mut wizard = WizardState::default();
        let mut pending = Some(RestartState {
            wizard: Some(WizardResume {
                app_ids: vec!["a".into()],
                targets: vec![app("a")],
                step: WizardStep::Review,
                ..WizardResume::default()
            }),
            ..RestartState::default()
        });

        apply_after_scan(&mut model, &mut wizard, &mut pending, UiLanguage::En);
        assert!(wizard.open);
        wizard.close();
        apply_after_scan(&mut model, &mut wizard, &mut pending, UiLanguage::En);
        assert!(!wizard.open);
    }

    #[test]
    fn unmatched_wizard_ids_do_not_reopen() {
        let mut model = AppListModel::default();
        model.set_apps(vec![app("a")], UiLanguage::En);
        let mut wizard = WizardState::default();
        let mut pending = Some(RestartState {
            wizard: Some(WizardResume {
                app_ids: vec!["missing".into()],
                ..WizardResume::default()
            }),
            ..RestartState::default()
        });

        apply_after_scan(&mut model, &mut wizard, &mut pending, UiLanguage::En);
        assert!(!wizard.open);
        assert!(pending.is_none());
    }

    #[test]
    fn modified_restart_file_cannot_resume_or_delete_unrelated_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_handoff(dir.path(), &sample_state(), UiLanguage::En).unwrap();
        fs::write(&path, b"unrelated").unwrap();
        assert_eq!(load_in(dir.path(), &path), None);
        assert_eq!(fs::read(&path).unwrap(), b"unrelated");
    }

    #[test]
    fn changed_command_at_same_id_requires_new_selection() {
        let mut model = AppListModel::default();
        let mut changed = app("a");
        changed.quiet_uninstall_string = Some("changed.exe /S".into());
        model.set_apps(vec![changed, app("b")], UiLanguage::En);
        let mut wizard = WizardState::default();
        let warning = apply_after_scan(
            &mut model,
            &mut wizard,
            &mut Some(sample_state()),
            UiLanguage::En,
        );
        assert!(warning.is_some() && !wizard.open);
    }

    #[test]
    fn auto_elevate_respects_preference_guards_and_forwards_target_path() {
        struct ElevatedMock {
            elevated: bool,
            result: Result<(), ElevationError>,
            calls: Mutex<Vec<(PathBuf, Vec<String>)>>,
        }
        impl ElevationService for ElevatedMock {
            fn is_elevated(&self) -> bool {
                self.elevated
            }
            fn relaunch_elevated(&self, _: &Path, _: &[String]) -> Result<(), ElevationError> {
                unreachable!()
            }
            fn spawn_elevated(
                &self,
                program: &Path,
                args: &[String],
            ) -> Result<(), ElevationError> {
                self.calls
                    .lock()
                    .unwrap()
                    .push((program.to_path_buf(), args.to_vec()));
                self.result.clone()
            }
        }

        let program = PathBuf::from(r"C:\RBU\rbu-gui.exe");
        let plain = CliArgs::default();

        // Disabled preference -> NotNeeded.
        let mock = ElevatedMock {
            elevated: false,
            result: Ok(()),
            calls: Mutex::new(Vec::new()),
        };
        assert_eq!(
            try_auto_elevate(false, &plain, &program, &mock),
            AutoElevateOutcome::NotNeeded
        );
        assert!(mock.calls.lock().unwrap().is_empty());

        // Already elevated -> NotNeeded.
        let mock = ElevatedMock {
            elevated: true,
            result: Ok(()),
            calls: Mutex::new(Vec::new()),
        };
        assert_eq!(
            try_auto_elevate(true, &plain, &program, &mock),
            AutoElevateOutcome::NotNeeded
        );

        // --no-auto-elevate, --restore-state, --fixture, and --render-screens suppress relaunch.
        for suppressed in [
            CliArgs {
                no_auto_elevate: true,
                ..CliArgs::default()
            },
            CliArgs {
                restore_state: Some(PathBuf::from(r"C:\tmp\state.json")),
                ..CliArgs::default()
            },
            CliArgs {
                fixture: true,
                ..CliArgs::default()
            },
            CliArgs {
                render_screens: Some(PathBuf::from(r"C:\tmp\shots")),
                ..CliArgs::default()
            },
        ] {
            let mock = ElevatedMock {
                elevated: false,
                result: Ok(()),
                calls: Mutex::new(Vec::new()),
            };
            assert_eq!(
                try_auto_elevate(true, &suppressed, &program, &mock),
                AutoElevateOutcome::NotNeeded
            );
            assert!(mock.calls.lock().unwrap().is_empty());
        }

        // Enabled + unelevated with target path -> forwards both flags and returns Elevated.
        let with_target = CliArgs {
            target_path: Some(PathBuf::from(r"C:\Apps\Demo.exe")),
            ..CliArgs::default()
        };
        let mock = ElevatedMock {
            elevated: false,
            result: Ok(()),
            calls: Mutex::new(Vec::new()),
        };
        assert_eq!(
            try_auto_elevate(true, &with_target, &program, &mock),
            AutoElevateOutcome::Elevated
        );
        assert_eq!(
            mock.calls.lock().unwrap()[0].1,
            vec![
                NO_AUTO_ELEVATE_FLAG.to_owned(),
                TARGET_FLAG.to_owned(),
                r"C:\Apps\Demo.exe".to_owned()
            ]
        );

        // Cancelled UAC prompt -> Cancelled without panic.
        let mock = ElevatedMock {
            elevated: false,
            result: Err(ElevationError::Cancelled),
            calls: Mutex::new(Vec::new()),
        };
        assert_eq!(
            try_auto_elevate(true, &plain, &program, &mock),
            AutoElevateOutcome::Cancelled
        );

        // Other error -> Failed.
        let mock = ElevatedMock {
            elevated: false,
            result: Err(ElevationError::Failed("denied".into())),
            calls: Mutex::new(Vec::new()),
        };
        assert_eq!(
            try_auto_elevate(true, &plain, &program, &mock),
            AutoElevateOutcome::Failed("elevation failed: denied".into())
        );
    }

    #[cfg(windows)]
    #[test]
    fn v21_strict_path_forwarding_preserves_unicode_and_refuses_unpaired_surrogates() {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};

        let program = PathBuf::from(r"C:\RBU\rbu-gui.exe");

        // Valid Unicode including Cyrillic and a supplementary-plane emoji (UTF-16 surrogate pair)
        // must preserve exact UTF-16 code units without loss.
        let unicode_target = PathBuf::from(r"C:\Приложения\Тест 🚀\demo.exe");
        let with_unicode = CliArgs {
            target_path: Some(unicode_target.clone()),
            ..CliArgs::default()
        };
        let elevation = MockElevation::new(Ok(()));
        assert_eq!(
            try_auto_elevate(true, &with_unicode, &program, &elevation),
            AutoElevateOutcome::Elevated
        );
        let calls = elevation.calls.lock().unwrap();
        let forwarded_utf16: Vec<u16> = OsStr::new(&calls[0].1[2]).encode_wide().collect();
        let expected_utf16: Vec<u16> = unicode_target.as_os_str().encode_wide().collect();
        assert_eq!(forwarded_utf16, expected_utf16);
        drop(calls);

        // Ill-formed UTF-16 (unpaired surrogate) in --target-path must fail before spawning.
        let mut bad_wide: Vec<u16> = r"C:\Apps\".encode_utf16().collect();
        bad_wide.push(0xD800);
        let bad_target = PathBuf::from(OsString::from_wide(&bad_wide));
        let with_bad_target = CliArgs {
            target_path: Some(bad_target),
            ..CliArgs::default()
        };
        let elevation = MockElevation::new(Ok(()));
        assert!(matches!(
            try_auto_elevate(true, &with_bad_target, &program, &elevation),
            AutoElevateOutcome::Failed(_)
        ));
        assert!(
            elevation.calls.lock().unwrap().is_empty(),
            "ill-formed --target-path must not invoke spawn_elevated"
        );

        // Ill-formed UTF-16 in the restart handoff root must fail before writing or spawning.
        let temp = tempfile::tempdir().unwrap();
        let bad_root = temp.path().join(OsString::from_wide(&[0xD800]));
        let elevation = MockElevation::new(Ok(()));
        assert!(matches!(
            spawn_restart_in(
                &bad_root,
                &program,
                &sample_state(),
                &elevation,
                UiLanguage::En
            ),
            Err(ElevationError::Failed(_))
        ));
        assert!(
            elevation.calls.lock().unwrap().is_empty(),
            "ill-formed handoff path must not invoke spawn_elevated"
        );
    }
}
