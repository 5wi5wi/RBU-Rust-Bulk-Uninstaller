use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use crate::ports::{
    RegistryData, RegistryError, RegistryKey, RegistryReader, RegistryValue, RegistryValueKind,
};

/// In-memory registry for deterministic provider tests.
#[derive(Clone, Default)]
pub struct MockRegistry {
    values: Arc<Mutex<HashMap<RegistryKey, Vec<RegistryValue>>>>,
    failures: Arc<Mutex<HashMap<RegistryKey, RegistryError>>>,
}

impl MockRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_key(self, key: RegistryKey, values: Vec<RegistryValue>) -> Self {
        self.values.lock().unwrap().insert(key, values);
        self
    }

    pub fn with_failure(self, key: RegistryKey, error: RegistryError) -> Self {
        self.failures.lock().unwrap().insert(key, error);
        self
    }
}

impl RegistryReader for MockRegistry {
    fn subkeys(&self, key: &RegistryKey) -> Result<Vec<String>, RegistryError> {
        if let Some(error) = self.failures.lock().unwrap().get(key) {
            return Err(error.clone());
        }
        let prefix = format!("{}\\", key.path).to_lowercase();
        let mut names = BTreeSet::new();
        for candidate in self.values.lock().unwrap().keys() {
            if candidate.hive != key.hive || candidate.view != key.view {
                continue;
            }
            let path = candidate.path.to_lowercase();
            if let Some(rest) = path.strip_prefix(&prefix) {
                if !rest.is_empty() && !rest.contains('\\') {
                    if let Some(name) = candidate.path.rsplit('\\').next() {
                        names.insert(name.to_string());
                    }
                }
            }
        }
        Ok(names.into_iter().collect())
    }

    fn values(&self, key: &RegistryKey) -> Result<Vec<RegistryValue>, RegistryError> {
        if let Some(error) = self.failures.lock().unwrap().get(key) {
            return Err(error.clone());
        }
        Ok(self
            .values
            .lock()
            .unwrap()
            .get(key)
            .cloned()
            .unwrap_or_default())
    }
}

pub fn string_value(name: &str, value: &str) -> RegistryValue {
    RegistryValue {
        name: name.to_string(),
        kind: RegistryValueKind::String,
        data: RegistryData::String(value.to_string()),
    }
}

pub fn dword_value(name: &str, value: u32) -> RegistryValue {
    RegistryValue {
        name: name.to_string(),
        kind: RegistryValueKind::Dword,
        data: RegistryData::Dword(value),
    }
}
