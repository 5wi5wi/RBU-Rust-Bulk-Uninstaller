use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rbu_core::SystemPaths;
use serde::{Deserialize, Serialize};

use crate::state::filters::Filters;
use crate::state::sort::SortSpec;

pub const STATE_VERSION: u32 = 1;

const MIN_WINDOW_WIDTH: f32 = 960.0;
const MIN_WINDOW_HEIGHT: f32 = 600.0;
/// Windows clamps the virtual desktop to ±32767; keep a wide margin so a stale
/// placement from a disconnected monitor cannot restore an unreachable window.
const SAFE_WINDOW_COORD: f32 = 16_384.0;
/// At least this much of the window must land inside the safe coordinate range.
const MIN_VISIBLE_COORD: f32 = 120.0;
/// Windows reports roughly -32000 for a minimized window.
const MINIMIZED_WINDOW_COORD: f32 = -30_000.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeSetting {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TreemapScale {
    #[default]
    Linear,
    Balanced,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tab {
    #[default]
    Applications,
    Startup,
    Hidden,
}

/// Last window rectangle in egui points: `x`/`y` are the outer top-left corner,
/// `width`/`height` the inner (content) size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowPlacement {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl WindowPlacement {
    /// `None` when the saved rectangle cannot describe a reachable window:
    /// NaN/infinite values, the Windows minimized sentinel, out-of-range sizes,
    /// or a position that leaves almost nothing inside the virtual desktop.
    /// A structurally valid rectangle that sits on no active monitor (its
    /// monitor was disconnected) is recentered on the primary monitor.
    #[must_use]
    pub fn sanitized(self) -> Option<Self> {
        self.sanitized_with(
            rbu_win32::monitor::rect_is_on_any_monitor,
            rbu_win32::monitor::primary_work_area,
        )
    }

    /// `sanitized` with the monitor facts injected, so tests never depend on
    /// the machine's actual monitor layout. The monitor queries only run
    /// after the structural checks pass.
    fn sanitized_with(
        self,
        on_any_monitor: impl FnOnce(rbu_win32::monitor::ScreenRect) -> bool,
        primary_work_area: impl FnOnce() -> Option<rbu_win32::monitor::ScreenRect>,
    ) -> Option<Self> {
        let finite = [self.x, self.y, self.width, self.height]
            .iter()
            .all(|value| value.is_finite());
        if !finite
            || self.x <= MINIMIZED_WINDOW_COORD
            || self.y <= MINIMIZED_WINDOW_COORD
            || !(MIN_WINDOW_WIDTH..=SAFE_WINDOW_COORD).contains(&self.width)
            || !(MIN_WINDOW_HEIGHT..=SAFE_WINDOW_COORD).contains(&self.height)
        {
            return None;
        }
        let visible_width =
            (self.x + self.width).min(SAFE_WINDOW_COORD) - self.x.max(-SAFE_WINDOW_COORD);
        let visible_height =
            (self.y + self.height).min(SAFE_WINDOW_COORD) - self.y.max(-SAFE_WINDOW_COORD);
        if visible_width < MIN_VISIBLE_COORD || visible_height < MIN_VISIBLE_COORD {
            return None;
        }
        // Values are already within ±SAFE_WINDOW_COORD and capped sizes, so
        // the i32 conversion cannot overflow; `from_xywh` saturates anyway.
        let rect = rbu_win32::monitor::ScreenRect::from_xywh(
            self.x as i32,
            self.y as i32,
            self.width as i32,
            self.height as i32,
        );
        if on_any_monitor(rect) {
            return Some(self);
        }
        let work = primary_work_area()?;
        if work.width() <= 0 || work.height() <= 0 {
            return None;
        }
        let width = self.width.min(work.width() as f32);
        let height = self.height.min(work.height() as f32);
        let (x, y) = rbu_win32::monitor::centered_position(work, width as i32, height as i32);
        // Keep `maximized`: the viewport builder applies the position and
        // size as the restore geometry alongside the maximized flag, so a
        // maximized window lands on the primary monitor and unmaximizes
        // back to this centered rectangle.
        Some(Self {
            x: x as f32,
            y: y as f32,
            width,
            height,
            maximized: self.maximized,
        })
    }
}

/// Older settings files predate the restore-point preference, and creating one
/// stays the safe default until the user turns it off on purpose.
fn default_create_restore_point() -> bool {
    true
}

/// Older settings files predate the process-termination preference; killing
/// locked apps automatically stays off until the user opts in.
fn default_kill_locking() -> bool {
    false
}

/// Older settings files predate the quiet-mode preference, which has always
/// defaulted to on.
fn default_quiet() -> bool {
    true
}

/// Older settings files predate the registry-backup preference; requiring a
/// `.reg` backup stays the safe default.
fn default_backup_registry() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedState {
    pub version: u32,
    pub theme: ThemeSetting,
    pub filters: Filters,
    pub sort: SortSpec,
    pub notes: BTreeMap<String, String>,
    pub last_tab: Tab,
    pub show_treemap: bool,
    pub treemap_scale: TreemapScale,
    pub treemap_hide_games: bool,
    /// The per-run default for the wizard's Safety card: a new uninstall session
    /// starts with "Create restore point" matching this preference.
    #[serde(default = "default_create_restore_point")]
    pub create_restore_point: bool,
    /// The per-run default for the wizard's "Automatically end locking
    /// processes" option.
    #[serde(default = "default_kill_locking")]
    pub kill_locking: bool,
    /// The per-run default for the wizard's "Quiet mode" option.
    #[serde(default = "default_quiet")]
    pub quiet: bool,
    /// The per-run default for "Back up registry leftovers before cleanup".
    /// The safety engine still refuses to delete registry leftovers without a
    /// `.reg` backup; this only remembers the user's choice.
    #[serde(default = "default_backup_registry")]
    pub backup_registry: bool,
    /// Apps the user chose to keep out of the main list; pruned only by the user.
    #[serde(default)]
    pub hidden_app_ids: BTreeSet<String>,
    /// Apps the user marked as protected: excluded from bulk selection and from
    /// every uninstall queue until explicitly unprotected.
    #[serde(default)]
    pub protected_ids: BTreeSet<String>,
    /// User-supplied silent flags per stable app id, appended to the resolved
    /// uninstaller in quiet mode. Kept as text so validation stays in core.
    #[serde(default)]
    pub quiet_overrides: BTreeMap<String, String>,
    #[serde(default)]
    pub window: Option<WindowPlacement>,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            version: STATE_VERSION,
            theme: ThemeSetting::default(),
            filters: Filters::default(),
            sort: SortSpec::default(),
            notes: BTreeMap::new(),
            last_tab: Tab::default(),
            show_treemap: true,
            treemap_scale: TreemapScale::default(),
            treemap_hide_games: false,
            create_restore_point: true,
            kill_locking: false,
            quiet: true,
            backup_registry: true,
            hidden_app_ids: BTreeSet::new(),
            protected_ids: BTreeSet::new(),
            quiet_overrides: BTreeMap::new(),
            window: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadOutcome {
    pub state: PersistedState,
    pub warning: Option<String>,
}

/// `%APPDATA%\rbu\gui-state.json`, the same location the engine worker saves to.
/// Resolved from the environment so window placement can be read before the GUI
/// starts and before the engine graph exists.
pub fn state_path() -> PathBuf {
    let SystemPaths {
        appdata,
        local_appdata,
        ..
    } = SystemPaths::detect();
    appdata
        .or(local_appdata)
        .unwrap_or_else(std::env::temp_dir)
        .join("rbu")
        .join("gui-state.json")
}

pub fn load_state(path: &Path) -> LoadOutcome {
    match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<PersistedState>(&text) {
            Ok(state) if state.version <= STATE_VERSION => LoadOutcome {
                state,
                warning: None,
            },
            Ok(state) => LoadOutcome {
                state: PersistedState::default(),
                warning: Some(format!(
                    "GUI state version {} is newer than supported version {}; using defaults",
                    state.version, STATE_VERSION
                )),
            },
            Err(error) => LoadOutcome {
                state: PersistedState::default(),
                warning: Some(format!("Could not parse GUI settings: {error}")),
            },
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => LoadOutcome {
            state: PersistedState::default(),
            warning: None,
        },
        Err(error) => LoadOutcome {
            state: PersistedState::default(),
            warning: Some(format!("Could not read GUI settings: {error}")),
        },
    }
}

pub fn save_state(path: &Path, state: &PersistedState) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "GUI state path has no parent directory".to_string())?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let json = serde_json::to_vec_pretty(state).map_err(|error| error.to_string())?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, json).map_err(|error| error.to_string())?;
    if let Err(error) = fs::rename(&temporary, path) {
        // A reader that still holds the file open can block the replace; fall
        // back to remove-then-rename so the state is at least persisted.
        let _ = fs::remove_file(path);
        if let Err(fallback) = fs::rename(&temporary, path) {
            let _ = fs::remove_file(&temporary);
            return Err(format!("{error} ({fallback})"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        load_state, save_state, PersistedState, ThemeSetting, TreemapScale, WindowPlacement,
    };
    use crate::state::filters::Filters;
    use rbu_win32::monitor::ScreenRect;
    use std::collections::{BTreeMap, BTreeSet};

    fn placement() -> WindowPlacement {
        WindowPlacement {
            x: 240.0,
            y: 160.0,
            width: 1280.0,
            height: 800.0,
            maximized: false,
        }
    }

    fn on_any_monitor(_rect: ScreenRect) -> bool {
        true
    }

    fn off_any_monitor(_rect: ScreenRect) -> bool {
        false
    }

    fn no_primary_work_area() -> Option<ScreenRect> {
        None
    }

    fn primary_work_1920x1040() -> Option<ScreenRect> {
        Some(ScreenRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        })
    }

    #[test]
    fn round_trips_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        let mut state = PersistedState {
            theme: ThemeSetting::Dark,
            show_treemap: false,
            treemap_scale: TreemapScale::Balanced,
            treemap_hide_games: true,
            filters: Filters {
                invalid_only: true,
                ..Filters::default()
            },
            hidden_app_ids: BTreeSet::from(["Beta".to_string(), "Gamma".to_string()]),
            protected_ids: BTreeSet::from(["Alpha".to_string()]),
            quiet_overrides: BTreeMap::from([("Alpha".to_string(), "/VERYSILENT".to_string())]),
            window: Some(WindowPlacement {
                maximized: true,
                ..placement()
            }),
            ..PersistedState::default()
        };
        state.notes.insert("app".into(), "note".into());
        save_state(&path, &state).unwrap();
        let loaded = load_state(&path);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.state, state);
        assert_eq!(loaded.state.hidden_app_ids.len(), 2);
        assert!(loaded.state.window.is_some_and(|window| window.maximized));
    }

    #[test]
    fn overwrites_existing_settings_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        save_state(&path, &PersistedState::default()).unwrap();
        let second = PersistedState {
            theme: ThemeSetting::Dark,
            show_treemap: false,
            ..PersistedState::default()
        };
        save_state(&path, &second).unwrap();
        let loaded = load_state(&path);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.state, second);
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn round_trips_protected_ids_and_quiet_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        let state = PersistedState {
            protected_ids: BTreeSet::from(["Keep::1".to_string(), "Keep::2".to_string()]),
            quiet_overrides: BTreeMap::from([
                ("Dark::1".to_string(), "/S /NORESTART".to_string()),
                ("Dark::2".to_string(), r#"/DIR="C:\Demo""#.to_string()),
            ]),
            ..PersistedState::default()
        };
        save_state(&path, &state).unwrap();
        let loaded = load_state(&path);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.state.protected_ids, state.protected_ids);
        assert_eq!(loaded.state.quiet_overrides, state.quiet_overrides);
        assert_eq!(
            loaded
                .state
                .quiet_overrides
                .get("Dark::2")
                .map(String::as_str),
            Some(r#"/DIR="C:\Demo""#)
        );
    }

    #[test]
    fn legacy_state_defaults_protected_ids_and_quiet_overrides_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        std::fs::write(&path, r#"{"version":1,"theme":"light"}"#).unwrap();
        let loaded = load_state(&path);
        assert!(loaded.warning.is_none());
        assert!(loaded.state.protected_ids.is_empty());
        assert!(loaded.state.quiet_overrides.is_empty());
    }

    #[test]
    fn legacy_state_keeps_new_treemap_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        std::fs::write(&path, r#"{"version":1,"theme":"system"}"#).unwrap();
        let loaded = load_state(&path);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.state.treemap_scale, TreemapScale::Linear);
        assert!(!loaded.state.treemap_hide_games);
    }

    #[test]
    fn round_trips_the_restore_point_preference() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        let state = PersistedState {
            create_restore_point: false,
            ..PersistedState::default()
        };
        save_state(&path, &state).unwrap();
        let loaded = load_state(&path);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.state, state);
        assert!(!loaded.state.create_restore_point);
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("\"create_restore_point\": false"));
    }

    #[test]
    fn legacy_state_defaults_the_restore_point_preference_on() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        // A file written before the preference existed must not read as "off":
        // `bool::default()` is false, so the field carries its own serde default.
        std::fs::write(&path, r#"{"version":1,"theme":"dark"}"#).unwrap();
        let loaded = load_state(&path);
        assert!(loaded.warning.is_none());
        assert!(loaded.state.create_restore_point);
        assert!(PersistedState::default().create_restore_point);
    }

    #[test]
    fn round_trips_the_kill_locking_preference() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        let state = PersistedState {
            kill_locking: true,
            ..PersistedState::default()
        };
        save_state(&path, &state).unwrap();
        let loaded = load_state(&path);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.state, state);
        assert!(loaded.state.kill_locking);
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("\"kill_locking\": true"));
    }

    #[test]
    fn legacy_state_defaults_the_kill_locking_preference_off() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        std::fs::write(&path, r#"{"version":1,"theme":"dark"}"#).unwrap();
        let loaded = load_state(&path);
        assert!(loaded.warning.is_none());
        // The built-in default stays off; a legacy file must not opt the user in.
        assert!(!loaded.state.kill_locking);
        assert!(!PersistedState::default().kill_locking);
    }

    #[test]
    fn round_trips_all_four_wizard_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        let state = PersistedState {
            quiet: false,
            kill_locking: true,
            create_restore_point: false,
            backup_registry: false,
            ..PersistedState::default()
        };
        save_state(&path, &state).unwrap();
        let loaded = load_state(&path);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.state, state);
        assert!(!loaded.state.quiet);
        assert!(loaded.state.kill_locking);
        assert!(!loaded.state.create_restore_point);
        assert!(!loaded.state.backup_registry);
        let json = std::fs::read_to_string(&path).unwrap();
        for key in [
            "\"quiet\": false",
            "\"kill_locking\": true",
            "\"create_restore_point\": false",
            "\"backup_registry\": false",
        ] {
            assert!(json.contains(key), "{key} missing from {json}");
        }
    }

    #[test]
    fn legacy_state_defaults_all_four_wizard_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        std::fs::write(&path, r#"{"version":1}"#).unwrap();
        let loaded = load_state(&path);
        assert!(loaded.warning.is_none());
        assert!(loaded.state.quiet);
        assert!(!loaded.state.kill_locking);
        assert!(loaded.state.create_restore_point);
        assert!(loaded.state.backup_registry);
        // Every field, not just the four, still matches a fresh install.
        assert_eq!(loaded.state, PersistedState::default());
    }

    #[test]
    fn legacy_state_without_hidden_or_window_fields_uses_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        std::fs::write(
            &path,
            r#"{"version":1,"theme":"dark","show_treemap":false,"last_tab":"applications"}"#,
        )
        .unwrap();
        let loaded = load_state(&path);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.state.theme, ThemeSetting::Dark);
        assert!(!loaded.state.show_treemap);
        assert!(loaded.state.hidden_app_ids.is_empty());
        assert!(loaded.state.window.is_none());
    }

    #[test]
    fn window_placement_accepts_a_reachable_rect() {
        assert_eq!(
            placement().sanitized_with(on_any_monitor, no_primary_work_area),
            Some(placement())
        );
        let maximized = WindowPlacement {
            maximized: true,
            ..placement()
        };
        assert_eq!(
            maximized.sanitized_with(on_any_monitor, no_primary_work_area),
            Some(maximized)
        );
    }

    #[test]
    fn window_placement_rejects_the_minimized_sentinel() {
        for (x, y) in [(-32000.0, 100.0), (100.0, -32000.0), (-32000.0, -32000.0)] {
            let minimized = WindowPlacement {
                x,
                y,
                ..placement()
            };
            assert_eq!(minimized.sanitized(), None, "{x},{y}");
        }
    }

    #[test]
    fn window_placement_rejects_non_finite_values() {
        for (x, y, width, height) in [
            (f32::NAN, 100.0, 1280.0, 800.0),
            (100.0, f32::NAN, 1280.0, 800.0),
            (100.0, 100.0, f32::INFINITY, 800.0),
            (100.0, 100.0, 1280.0, f32::NEG_INFINITY),
        ] {
            let broken = WindowPlacement {
                x,
                y,
                width,
                height,
                maximized: false,
            };
            assert_eq!(broken.sanitized(), None, "{x},{y},{width},{height}");
        }
    }

    #[test]
    fn window_placement_rejects_undersized_and_oversized_dimensions() {
        let too_small = WindowPlacement {
            width: 959.0,
            height: 600.0,
            ..placement()
        };
        assert_eq!(too_small.sanitized(), None);
        let too_short = WindowPlacement {
            width: 1280.0,
            height: 599.0,
            ..placement()
        };
        assert_eq!(too_short.sanitized(), None);
        let too_large = WindowPlacement {
            width: 20_000.0,
            height: 800.0,
            ..placement()
        };
        assert_eq!(too_large.sanitized(), None);
    }

    #[test]
    fn window_placement_rejects_positions_off_the_virtual_desktop() {
        // A monitor that is gone leaves the window past the safe coordinate range.
        let off_screen = WindowPlacement {
            x: 20_000.0,
            y: 200.0,
            ..placement()
        };
        assert_eq!(off_screen.sanitized(), None);
        let below = WindowPlacement {
            x: 200.0,
            y: 20_000.0,
            ..placement()
        };
        assert_eq!(below.sanitized(), None);
        // A window that legitimately hangs off the left edge stays usable.
        let partly_off = WindowPlacement {
            x: -600.0,
            y: 0.0,
            ..placement()
        };
        assert_eq!(
            partly_off.sanitized_with(on_any_monitor, no_primary_work_area),
            Some(partly_off)
        );
    }

    #[test]
    fn window_placement_on_a_disconnected_monitor_recenters_on_the_primary() {
        let stale = WindowPlacement {
            x: 2500.0,
            y: 200.0,
            width: 1280.0,
            height: 800.0,
            maximized: false,
        };
        let recentered = stale.sanitized_with(
            |rect| {
                assert_eq!(
                    rect,
                    ScreenRect {
                        left: 2500,
                        top: 200,
                        right: 3780,
                        bottom: 1000,
                    }
                );
                false
            },
            primary_work_1920x1040,
        );
        assert_eq!(
            recentered,
            Some(WindowPlacement {
                x: 320.0,
                y: 120.0,
                width: 1280.0,
                height: 800.0,
                maximized: false,
            })
        );
        // The maximized preference survives the rescue: the centered rect
        // becomes the restore geometry on the primary monitor.
        let stale_maximized = WindowPlacement {
            maximized: true,
            ..stale
        };
        assert_eq!(
            stale_maximized.sanitized_with(off_any_monitor, primary_work_1920x1040),
            Some(WindowPlacement {
                x: 320.0,
                y: 120.0,
                width: 1280.0,
                height: 800.0,
                maximized: true,
            })
        );
    }

    #[test]
    fn window_placement_larger_than_the_primary_work_area_is_clamped() {
        let oversized = WindowPlacement {
            x: 2500.0,
            y: 200.0,
            width: 2560.0,
            height: 1200.0,
            maximized: false,
        };
        assert_eq!(
            oversized.sanitized_with(off_any_monitor, primary_work_1920x1040),
            Some(WindowPlacement {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1040.0,
                maximized: false,
            })
        );
        // Clamping centers on a work area with a nonzero origin, too.
        assert_eq!(
            oversized.sanitized_with(off_any_monitor, || {
                Some(ScreenRect {
                    left: 100,
                    top: 50,
                    right: 2020,
                    bottom: 1090,
                })
            }),
            Some(WindowPlacement {
                x: 100.0,
                y: 50.0,
                width: 1920.0,
                height: 1040.0,
                maximized: false,
            })
        );
    }

    #[test]
    fn window_placement_off_every_monitor_without_a_primary_is_rejected() {
        let stale = WindowPlacement {
            x: 2500.0,
            y: 200.0,
            ..placement()
        };
        assert_eq!(
            stale.sanitized_with(off_any_monitor, no_primary_work_area),
            None
        );
    }

    #[test]
    fn window_placement_structural_rejections_never_consult_the_monitors() {
        // Even a predicate that would accept the rect must not rescue a
        // structurally invalid placement, and the monitor facts must not
        // even be queried (the panic closures fail the test if called).
        let invalid = [
            WindowPlacement {
                x: -32000.0,
                ..placement()
            },
            WindowPlacement {
                x: f32::NAN,
                ..placement()
            },
            WindowPlacement {
                width: 959.0,
                ..placement()
            },
            WindowPlacement {
                width: 20_000.0,
                ..placement()
            },
            WindowPlacement {
                x: 20_000.0,
                ..placement()
            },
        ];
        for broken in invalid {
            assert_eq!(
                broken.sanitized_with(
                    |_| panic!("monitor predicate must not run for invalid placements"),
                    || panic!("primary work area must not be queried for invalid placements"),
                ),
                None
            );
        }
    }

    #[test]
    fn missing_file_uses_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let loaded = load_state(&dir.path().join("missing.json"));
        assert_eq!(loaded.state, PersistedState::default());
        assert!(loaded.state.show_treemap);
        assert!(loaded.warning.is_none());
    }

    #[test]
    fn corrupt_file_uses_defaults_with_warning() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        std::fs::write(&path, "{not json").unwrap();
        let loaded = load_state(&path);
        assert_eq!(loaded.state, PersistedState::default());
        assert!(loaded.warning.is_some());
    }

    #[test]
    fn future_version_uses_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        let state = PersistedState {
            version: 99,
            notes: BTreeMap::from([("x".into(), "y".into())]),
            ..PersistedState::default()
        };
        save_state(&path, &state).unwrap();
        let loaded = load_state(&path);
        assert!(loaded.warning.is_some());
        assert!(loaded.state.notes.is_empty());
    }
}
