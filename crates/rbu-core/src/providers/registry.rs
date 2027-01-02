use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use rayon::prelude::*;

use crate::error::ProviderError;
use crate::model::{AppEntry, AppSource, Architecture};
use crate::ports::{
    AppProvider, RegistryHive, RegistryKey, RegistryReader, RegistryValue, RegistryView,
};
use crate::util::{expand_env_vars, parse_install_date, stable_id};

const UNINSTALL_ROOT: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

/// Reads conventional uninstall entries from both registry views of HKLM and
/// the shared HKCU view. Keep visible entries when another root is unavailable.
pub struct RegistryAppProvider {
    registry: Arc<dyn RegistryReader>,
}

impl RegistryAppProvider {
    pub fn new(registry: Arc<dyn RegistryReader>) -> Self {
        Self { registry }
    }
}

impl AppProvider for RegistryAppProvider {
    fn name(&self) -> &'static str {
        "registry"
    }

    fn discover(&self) -> Result<Vec<AppEntry>, ProviderError> {
        Ok(self.discover_report().apps)
    }

    fn discover_report_cancellable(
        &self,
        cancel: &crate::runner::CancellationToken,
    ) -> crate::model::DiscoveryReport {
        if cancel.is_aborted() {
            return crate::model::DiscoveryReport::cancelled();
        }
        let unreadable = AtomicUsize::new(0);
        const ROOTS: [(&str, RegistryHive, &str, RegistryView); 3] = [
            ("hklm", RegistryHive::Hklm, "64", RegistryView::Native64),
            ("hklm", RegistryHive::Hklm, "32", RegistryView::Native32),
            ("hkcu", RegistryHive::Hkcu, "64", RegistryView::Native64),
        ];

        let root_results: Vec<Vec<AppEntry>> = ROOTS
            .par_iter()
            .map(|&(hive_tag, hive, view_tag, view)| {
                if cancel.is_aborted() {
                    return Vec::new();
                }
                let root = RegistryKey::new(hive, view, UNINSTALL_ROOT);
                let subkeys = match self.registry.subkeys(&root) {
                    Ok(subkeys) => subkeys,
                    Err(error) if error.is_not_found() => return Vec::new(),
                    Err(error) => {
                        tracing::warn!(path = %root.path, %error, "unreadable uninstall root");
                        unreadable.fetch_add(1, Ordering::Relaxed);
                        return Vec::new();
                    }
                };

                let apps: Vec<AppEntry> = subkeys
                    .par_iter()
                    .filter_map(|subkey| {
                        if cancel.is_aborted() {
                            return None;
                        }
                        let key = root.child(subkey);
                        match self.registry.values(&key) {
                            Ok(values) => {
                                let mut app = entry_from_values(&key, &values, hive_tag, view_tag)?;
                                if app.install_date.is_none() && !cancel.is_aborted() {
                                    app.install_date = self.registry.last_write_date(&key);
                                    app.install_date_estimated = app.install_date.is_some();
                                }
                                Some(app)
                            }
                            Err(error) => {
                                unreadable.fetch_add(1, Ordering::Relaxed);
                                tracing::warn!(path = %key.path, error = %error, "failed to read uninstall key");
                                None
                            }
                        }
                    })
                    .collect();
                apps
            })
            .collect();

        if cancel.is_aborted() {
            return crate::model::DiscoveryReport::cancelled();
        }

        let count = unreadable.into_inner();
        let mut report = crate::model::DiscoveryReport {
            apps: root_results.into_iter().flatten().collect(),
            failures: Vec::new(),
        };
        if count != 0 {
            report.failures.push(crate::model::ProviderFailure {
                provider: self.name().into(),
                message: format!(
                    "{count} unreadable uninstall roots or keys. Ownership cannot be verified."
                ),
            });
        }
        report
    }
}

/// Re-read the exact registry view without reusing derived quiet commands.
pub(crate) fn verify_registration(
    app: &AppEntry,
    reader: &dyn RegistryReader,
) -> Result<(), String> {
    let Some(key) = &app.registry_key else {
        return Ok(());
    };
    let old = app
        .owners()
        .iter()
        .find(|row| row.registry_key.as_ref() == Some(key))
        .ok_or("Missing original registration. Rescan Applications.")?;
    let values = reader.values(key).map_err(|error| error.to_string())?;
    let current = entry_from_values(key, &values, "", "")
        .ok_or("Uninstall registration disappeared. Rescan Applications.")?;
    if current.display_name != old.display_name
        || current.version != old.version
        || current.publisher != old.publisher
        || current.install_location != old.install_location
        || current.uninstall_string != old.uninstall_string
        || current.quiet_uninstall_string != old.quiet_uninstall_string
        || current.is_system_component != old.is_system_component
        || current.installer_type != old.installer_type
    {
        return Err("Uninstall registration changed. Rescan Applications.".into());
    }
    Ok(())
}

fn entry_from_values(
    key: &RegistryKey,
    values: &[RegistryValue],
    hive_tag: &str,
    view_tag: &str,
) -> Option<AppEntry> {
    let display_name = string_value(values, "DisplayName")?;
    let install_date = values
        .iter()
        .find(|v| v.name.eq_ignore_ascii_case("InstallDate"))
        .and_then(|v| {
            v.as_str()
                .and_then(parse_install_date)
                .or_else(|| parse_install_date(&v.as_u64()?.to_string()))
        });
    let install_location = string_value(values, "InstallLocation")
        .map(|location| {
            let path = location.trim();
            let path = path
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .unwrap_or(path);
            expand_env_vars(path)
        })
        .filter(|location| !location.is_empty())
        .map(PathBuf::from);
    let estimated_size_bytes = values
        .iter()
        .find(|value| value.name.eq_ignore_ascii_case("EstimatedSize"))
        .and_then(RegistryValue::as_u64)
        .and_then(|kilobytes| kilobytes.checked_mul(1024));

    let subkey_name = key.path.rsplit('\\').next().unwrap_or_default();
    let product_code = registry_guid(subkey_name);
    let windows_installer = values
        .iter()
        .find(|value| value.name.eq_ignore_ascii_case("WindowsInstaller"))
        .and_then(RegistryValue::as_u64)
        .is_some_and(|value| value != 0);

    let mut uninstall_string = string_value(values, "UninstallString");
    if uninstall_string.is_none() && windows_installer {
        if let Some(code) = &product_code {
            uninstall_string = Some(format!("msiexec.exe /x {code}"));
        }
    }
    let quiet_uninstall_string = string_value(values, "QuietUninstallString");
    let command_is_msi = [
        uninstall_string.as_deref(),
        quiet_uninstall_string.as_deref(),
    ]
    .into_iter()
    .flatten()
    .any(|command| command.to_ascii_lowercase().contains("msiexec"));

    let id = match key.hive {
        // HKCU\Software is shared across WOW64 views. Hash both views as
        // Native64 so existing v0.8.0 HKCU IDs stay stable.
        RegistryHive::Hkcu => stable_id("reg", &[hive_tag, "64", &key.path]),
        RegistryHive::Hklm => stable_id("reg", &[hive_tag, view_tag, &key.path]),
    };
    let mut app = AppEntry::new(id, display_name, AppSource::Registry);
    app.publisher = string_value(values, "Publisher");
    app.version = string_value(values, "DisplayVersion");
    app.install_date = install_date;
    app.install_location = install_location;
    app.uninstall_string = uninstall_string;
    app.quiet_uninstall_string = quiet_uninstall_string;
    app.estimated_size_bytes = estimated_size_bytes;
    app.installer_type = if windows_installer || command_is_msi {
        crate::model::InstallerType::Msi
    } else {
        crate::model::InstallerType::Unknown
    };
    app.architecture = match key.hive {
        // HKCU Uninstall is shared across WOW64 views, so without independent
        // binary metadata the hive alone cannot determine X64 vs X86.
        RegistryHive::Hkcu => Architecture::Neutral,
        RegistryHive::Hklm => match key.view {
            RegistryView::Native64 => Architecture::X64,
            RegistryView::Native32 => Architecture::X86,
        },
    };
    app.is_system_component = is_hidden_uninstall_entry(values);
    app.display_icon = string_value(values, "DisplayIcon");
    app.registry_key = Some(key.clone());
    Some(app)
}

fn string_value(values: &[RegistryValue], name: &str) -> Option<String> {
    values
        .iter()
        .find(|value| value.name.eq_ignore_ascii_case(name))
        .and_then(RegistryValue::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

/// Whether an Uninstall key represents a hidden component or servicing update.
///
/// Shared with the Win32 MSI adapter so registry and MSI discovery agree on
/// system-component visibility before dedupe merges them.
pub fn is_hidden_uninstall_entry(values: &[RegistryValue]) -> bool {
    let flag = values
        .iter()
        .find(|value| value.name.eq_ignore_ascii_case("SystemComponent"))
        .and_then(RegistryValue::as_u64)
        .is_some_and(|value| value != 0);
    if flag {
        return true;
    }
    if string_value(values, "ParentKeyName").is_some() {
        return true;
    }
    string_value(values, "ReleaseType").is_some_and(|release_type| {
        release_type
            .split(',')
            .map(|part| part.trim().to_lowercase())
            .any(|part| {
                matches!(
                    part.as_str(),
                    "update" | "hotfix" | "security update" | "service pack"
                )
            })
    })
}

/// Extract a braced GUID from an uninstall subkey name.
fn registry_guid(value: &str) -> Option<String> {
    let candidate = value.trim();
    let inner = candidate
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))?;
    let bytes = inner.as_bytes();
    if bytes.len() != 36 {
        return None;
    }
    let valid = bytes.iter().enumerate().all(|(index, byte)| match index {
        8 | 13 | 18 | 23 => *byte == b'-',
        _ => byte.is_ascii_hexdigit(),
    });
    valid.then(|| format!("{{{}}}", inner.to_ascii_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::{RegistryData, RegistryHive, RegistryValueKind, REG_EXPAND_SZ};
    use crate::test_support::{dword_value, string_value as value, EnvGuard, MockRegistry};

    fn root() -> RegistryKey {
        RegistryKey::new(RegistryHive::Hklm, RegistryView::Native64, UNINSTALL_ROOT)
    }

    fn provider(registry: MockRegistry) -> RegistryAppProvider {
        RegistryAppProvider::new(Arc::new(registry))
    }

    #[test]
    fn numeric_install_date_is_a_calendar_date() {
        let registry = MockRegistry::new().with_key(
            root().child("app"),
            vec![
                value("DisplayName", "App"),
                dword_value("InstallDate", 20240229),
            ],
        );
        let apps = provider(registry).discover().unwrap();
        assert_eq!(apps[0].install_date, parse_install_date("20240229"));
        assert!(!apps[0].install_date_estimated);
    }

    #[test]
    fn missing_declared_date_falls_back_to_estimated_last_write_date() {
        let key = root().child("NoDate");
        let expected = parse_install_date("20240506").unwrap();
        let registry = MockRegistry::new()
            .with_key(key.clone(), vec![value("DisplayName", "No Date")])
            .with_last_write_date(key, expected);
        let apps = provider(registry).discover().unwrap();
        assert_eq!(apps[0].install_date, Some(expected));
        assert!(apps[0].install_date_estimated);
    }

    #[test]
    fn maps_typical_entry() {
        let app_key = root().child("{11111111-2222-3333-4444-555555555555}");
        let registry = MockRegistry::new().with_key(
            app_key.clone(),
            vec![
                value("DisplayName", "Demo App"),
                value("Publisher", "Demo Corp"),
                value("DisplayVersion", "4.5.6"),
                value("InstallDate", "20240315"),
                value("InstallLocation", r"C:\Program Files\Demo"),
                value(
                    "UninstallString",
                    r#""C:\Program Files\Demo\uninstall.exe""#,
                ),
                value("DisplayIcon", r"C:\Program Files\Demo\icon.exe,0"),
                dword_value("EstimatedSize", 2048),
                dword_value("WindowsInstaller", 1),
            ],
        );

        let apps = provider(registry).discover().unwrap();
        assert_eq!(apps.len(), 1);
        let app = &apps[0];
        assert_eq!(app.display_name, "Demo App");
        assert_eq!(app.publisher.as_deref(), Some("Demo Corp"));
        assert_eq!(app.version.as_deref(), Some("4.5.6"));
        assert_eq!(app.install_date, parse_install_date("2024-03-15"));
        assert_eq!(
            app.install_location.as_deref(),
            Some(std::path::Path::new(r"C:\Program Files\Demo"))
        );
        assert_eq!(app.estimated_size_bytes, Some(2048 * 1024));
        assert_eq!(app.installer_type, crate::model::InstallerType::Msi);
        assert_eq!(app.architecture, Architecture::X64);
        assert_eq!(app.registry_key.as_ref(), Some(&app_key));
        assert_eq!(
            app.display_icon.as_deref(),
            Some(r"C:\Program Files\Demo\icon.exe,0")
        );
        assert!(app.id.starts_with("reg:"));
    }

    #[test]
    fn strips_install_location_quotes_before_filesystem_checks() {
        let registry = MockRegistry::new().with_key(
            root().child("Widget"),
            vec![
                value("DisplayName", "Widget"),
                value("InstallLocation", r#""C:\Program Files\Widget""#),
            ],
        );
        let apps = provider(registry).discover().unwrap();
        assert_eq!(
            apps[0].install_location,
            Some(PathBuf::from(r"C:\Program Files\Widget"))
        );
    }

    #[test]
    fn expands_install_location() {
        std::env::set_var("RBU_TEST_INSTALL_DIR", r"C:\Expanded");
        let app_key = root().child("Demo");
        let registry = MockRegistry::new().with_key(
            app_key,
            vec![
                value("DisplayName", "Demo"),
                value("InstallLocation", r"%RBU_TEST_INSTALL_DIR%\Demo"),
            ],
        );
        let apps = provider(registry).discover().unwrap();
        assert_eq!(
            apps[0].install_location.as_deref(),
            Some(std::path::Path::new(r"C:\Expanded\Demo"))
        );
    }

    #[test]
    fn expand_string_consumers_still_see_expanded_strings() {
        let variable = "RBU_TEST_REG_EXPAND_CONSUMER";
        let env = EnvGuard::set(variable, r"C:\Program Files\Acme");
        let raw_uninstall = expand_raw_bytes(&format!("\"%{variable}%\\uninstall.exe\" /S"));
        let raw_location = expand_raw_bytes(&format!("%{variable}%"));
        let raw_icon = expand_raw_bytes(&format!("%{variable}%\\app.exe,0"));
        let app_key = root().child("Demo");
        let registry = MockRegistry::new().with_key(
            app_key,
            vec![
                value("DisplayName", "Demo"),
                RegistryValue::from_raw("InstallLocation", REG_EXPAND_SZ, &raw_location),
                RegistryValue::from_raw("UninstallString", REG_EXPAND_SZ, &raw_uninstall),
                RegistryValue::from_raw("QuietUninstallString", REG_EXPAND_SZ, &raw_uninstall),
                RegistryValue::from_raw("DisplayIcon", REG_EXPAND_SZ, &raw_icon),
            ],
        );
        let apps = provider(registry).discover().unwrap();
        let app = &apps[0];
        assert_eq!(
            app.install_location.as_deref(),
            Some(std::path::Path::new(r"C:\Program Files\Acme"))
        );
        assert_eq!(
            app.uninstall_string.as_deref(),
            Some(r#""C:\Program Files\Acme\uninstall.exe" /S"#)
        );
        assert_eq!(
            app.quiet_uninstall_string.as_deref(),
            Some(r#""C:\Program Files\Acme\uninstall.exe" /S"#)
        );
        assert_eq!(
            app.display_icon.as_deref(),
            Some(r"C:\Program Files\Acme\app.exe,0")
        );

        let raw = RegistryValue::from_raw("Path", REG_EXPAND_SZ, &raw_location);
        drop(env);
        assert_eq!(raw.kind, RegistryValueKind::ExpandString);
        assert_eq!(
            raw.data,
            RegistryData::String(r"C:\Program Files\Acme".into())
        );
        assert_eq!(raw.raw_bytes, raw_location);
    }

    fn expand_raw_bytes(text: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        for unit in text.encode_utf16().chain(std::iter::once(0)) {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn syntheses_msi_uninstall_string() {
        let code = "{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}";
        let app_key = root().child(code);
        let registry = MockRegistry::new().with_key(
            app_key,
            vec![
                value("DisplayName", "Demo"),
                dword_value("WindowsInstaller", 1),
            ],
        );
        let apps = provider(registry).discover().unwrap();
        assert_eq!(
            apps[0].uninstall_string.as_deref(),
            Some(format!("msiexec.exe /x {code}").as_str())
        );
    }

    #[test]
    fn skips_entries_without_display_name() {
        let registry = MockRegistry::new()
            .with_key(root().child("NoName"), vec![value("Publisher", "Someone")]);
        assert!(provider(registry).discover().unwrap().is_empty());
    }

    #[test]
    fn flags_system_components() {
        let registry = MockRegistry::new()
            .with_key(
                root().child("One"),
                vec![
                    value("DisplayName", "One"),
                    dword_value("SystemComponent", 1),
                ],
            )
            .with_key(
                root().child("Two"),
                vec![
                    value("DisplayName", "Two"),
                    value("ParentKeyName", "Parent"),
                ],
            )
            .with_key(
                root().child("Three"),
                vec![
                    value("DisplayName", "Three"),
                    value("ReleaseType", "Security Update"),
                ],
            );
        let apps = provider(registry).discover().unwrap();
        assert_eq!(apps.len(), 3);
        assert!(apps.iter().all(|app| app.is_system_component));
    }

    #[test]
    fn reports_access_denied_roots_and_keys_without_losing_readable_rows() {
        let denied = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, UNINSTALL_ROOT);
        let registry = MockRegistry::new()
            .with_failure(denied, crate::ports::RegistryError::new(5, "denied"))
            .with_key(root().child("Good"), vec![value("DisplayName", "Good")])
            .with_key(root().child("Denied"), vec![value("DisplayName", "Denied")])
            .with_failure(
                root().child("Denied"),
                crate::ports::RegistryError::new(5, "denied"),
            )
            .with_failure(
                RegistryKey::new(RegistryHive::Hklm, RegistryView::Native32, UNINSTALL_ROOT),
                crate::ports::RegistryError::new(5, "denied"),
            );
        let report = provider(registry).discover_report();
        assert_eq!(report.apps.len(), 1);
        assert_eq!(report.apps[0].display_name, "Good");
        assert!(report.check_owners().unwrap_err().contains("registry"));
    }

    #[test]
    fn keeps_same_named_hklm_views_separate() {
        let registry = MockRegistry::new()
            .with_key(
                root().child("Shared"),
                vec![
                    value("DisplayName", "Shared App"),
                    value("InstallLocation", r"C:\Program Files\Shared"),
                ],
            )
            .with_key(
                RegistryKey::new(RegistryHive::Hklm, RegistryView::Native32, UNINSTALL_ROOT)
                    .child("Shared"),
                vec![
                    value("DisplayName", "Shared App"),
                    value("InstallLocation", r"C:\Program Files\Shared"),
                ],
            );
        let apps = crate::dedupe::dedupe(provider(registry).discover().unwrap());
        assert_eq!(apps.len(), 2);
        let ids: std::collections::HashSet<_> = apps.iter().map(|app| app.id.clone()).collect();
        assert_eq!(ids.len(), 2);
        assert!(apps.iter().any(|app| {
            app.architecture == Architecture::X64
                && app
                    .registry_key
                    .as_ref()
                    .is_some_and(|key| key.view == RegistryView::Native64)
        }));
        assert!(apps.iter().any(|app| {
            app.architecture == Architecture::X86
                && app
                    .registry_key
                    .as_ref()
                    .is_some_and(|key| key.view == RegistryView::Native32)
        }));
    }

    #[test]
    fn hkcu_shared_view_is_enumerated_once() {
        let path = format!(r"{UNINSTALL_ROOT}\5KD App");
        let native64 = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, &path);
        let native32 = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native32, &path);
        let values = vec![
            value("DisplayName", "5KD App"),
            value("InstallLocation", r"C:\Users\demo\AppData\Local\5KD"),
            value(
                "UninstallString",
                r#""C:\Users\demo\AppData\Local\5KD\uninstall.exe""#,
            ),
        ];
        let registry = MockRegistry::new()
            .with_key(native64.clone(), values.clone())
            .with_key(native32, values);

        let apps = crate::dedupe::dedupe(provider(registry).discover().unwrap());
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].registry_key.as_ref(), Some(&native64));
        assert_eq!(apps[0].architecture, Architecture::Neutral);
    }

    #[test]
    fn dedupe_collapses_two_hkcu_views_from_any_provider() {
        let path =
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{6BD1EEA2-34D4-4548-BE8D-F864B781FAF0}_is1"
                .to_owned();
        let values = vec![
            value("DisplayName", "5KD App"),
            value("InstallLocation", r"C:\Users\demo\AppData\Local\5KD"),
        ];
        let native64 = entry_from_values(
            &RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, &path),
            &values,
            "hkcu",
            "64",
        )
        .unwrap();
        let native32 = entry_from_values(
            &RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native32, &path),
            &values,
            "hkcu",
            "32",
        )
        .unwrap();

        assert_eq!(native64.id, native32.id);
        // v0.8.0 hashed the full key path with the Native64 view tag.
        assert_eq!(native64.id, stable_id("reg", &["hkcu", "64", &path]));
        assert_eq!(native64.id, "reg:4e8c36764f7150b8");
        assert_eq!(native64.architecture, Architecture::Neutral);
        assert_eq!(native32.architecture, Architecture::Neutral);
        let apps = crate::dedupe::dedupe(vec![native64, native32]);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].owners().len(), 2);
    }

    #[test]
    fn registry_guid_validation() {
        assert_eq!(
            registry_guid("{11111111-2222-3333-4444-555555555555}").as_deref(),
            Some("{11111111-2222-3333-4444-555555555555}")
        );
        assert!(registry_guid("not-a-guid").is_none());
    }

    #[test]
    fn does_not_classify_burn_bundle_as_msi_from_guid_key_name() {
        let key = RegistryKey::new(RegistryHive::Hkcu, RegistryView::Native64, UNINSTALL_ROOT)
            .child("{30059be3-c3e7-498c-86cb-425573924f5b}");
        let command = r#""C:\Users\alice\AppData\Local\Package Cache\{30059be3-c3e7-498c-86cb-425573924f5b}\Acme-1.11.0-windows-x64-setup.exe" /uninstall"#;
        let registry = MockRegistry::new().with_key(
            key,
            vec![
                value("DisplayName", "Acme"),
                value("Publisher", "Acme Corp"),
                value("DisplayVersion", "1.11.1055"),
                value("UninstallString", command),
            ],
        );
        let apps = provider(registry).discover().unwrap();
        assert_eq!(apps.len(), 1);
        let app = &apps[0];
        assert_eq!(app.uninstall_string.as_deref(), Some(command));
        assert_eq!(app.install_location, None);
        assert!(!app.is_system_component);
        assert_eq!(app.installer_type, crate::model::InstallerType::Unknown);
    }

    #[test]
    fn quiet_only_msiexec_command_still_classifies_as_msi() {
        let key = root().child("QuietOnly");
        let command = r"MsiExec.exe /X{11111111-2222-3333-4444-555555555555}";
        let registry = MockRegistry::new().with_key(
            key,
            vec![
                value("DisplayName", "Quiet MSI"),
                value("QuietUninstallString", command),
            ],
        );
        let apps = provider(registry).discover().unwrap();
        assert_eq!(apps.len(), 1);
        let app = &apps[0];
        assert_eq!(app.uninstall_string, None);
        assert_eq!(app.quiet_uninstall_string.as_deref(), Some(command));
        assert_eq!(app.installer_type, crate::model::InstallerType::Msi);
    }
}
