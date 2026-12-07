use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::state::filters::Filters;
use crate::state::sort::SortSpec;

pub const STATE_VERSION: u32 = 1;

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
pub enum Tab {
    #[default]
    Applications,
    Startup,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedState {
    pub version: u32,
    pub theme: ThemeSetting,
    pub filters: Filters,
    pub sort: SortSpec,
    pub notes: BTreeMap<String, String>,
    pub last_tab: Tab,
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
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadOutcome {
    pub state: PersistedState,
    pub warning: Option<String>,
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
    // shortcut: remove-then-rename is not fully atomic on Windows, upgrade to
    // ReplaceFileW if settings corruption becomes a real risk.
    if path.exists() {
        fs::remove_file(path).map_err(|error| error.to_string())?;
    }
    fs::rename(&temporary, path).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{load_state, save_state, PersistedState, ThemeSetting};
    use crate::state::filters::Filters;
    use std::collections::BTreeMap;

    #[test]
    fn round_trips_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gui-state.json");
        let mut state = PersistedState {
            theme: ThemeSetting::Dark,
            filters: Filters {
                invalid_only: true,
                ..Filters::default()
            },
            ..PersistedState::default()
        };
        state.notes.insert("app".into(), "note".into());
        save_state(&path, &state).unwrap();
        let loaded = load_state(&path);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.state, state);
    }

    #[test]
    fn missing_file_uses_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let loaded = load_state(&dir.path().join("missing.json"));
        assert_eq!(loaded.state, PersistedState::default());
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
