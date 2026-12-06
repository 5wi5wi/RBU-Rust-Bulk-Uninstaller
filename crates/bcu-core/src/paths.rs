use std::path::{Path, PathBuf};

use crate::ports::{RegistryHive, RegistryKey, RegistryReader, RegistryView};

/// Well-known filesystem roots used by discovery providers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemPaths {
    pub program_files: Option<PathBuf>,
    pub program_files_x86: Option<PathBuf>,
    pub common_program_files: Option<PathBuf>,
    pub common_program_files_x86: Option<PathBuf>,
    pub local_appdata: Option<PathBuf>,
    pub appdata: Option<PathBuf>,
    pub program_data: Option<PathBuf>,
    pub user_profile: Option<PathBuf>,
    pub public_root: Option<PathBuf>,
    pub start_menu_user: Option<PathBuf>,
    pub start_menu_common: Option<PathBuf>,
    pub desktop_user: Option<PathBuf>,
    pub desktop_public: Option<PathBuf>,
    pub windows_dir: Option<PathBuf>,
    pub scoop_root: Option<PathBuf>,
    pub steam_root: Option<PathBuf>,
    pub winget_packages: Option<PathBuf>,
    pub chocolatey_lib: Option<PathBuf>,
}

impl SystemPaths {
    /// Detect roots from environment variables, with conventional fallbacks.
    pub fn detect() -> Self {
        let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let system_drive = env("SystemDrive").unwrap_or_else(|| PathBuf::from("C:"));
        let user_profile = env("USERPROFILE");
        let local_appdata = env("LOCALAPPDATA").or_else(|| {
            user_profile
                .as_ref()
                .map(|profile| profile.join(r"AppData\Local"))
        });
        let appdata = env("APPDATA").or_else(|| {
            user_profile
                .as_ref()
                .map(|profile| profile.join(r"AppData\Roaming"))
        });
        let program_data = env("PROGRAMDATA").or_else(|| Some(system_drive.join("ProgramData")));
        let public_root = Some(system_drive.join(r"Users\Public"));
        let scoop_root =
            env("SCOOP").or_else(|| user_profile.as_ref().map(|profile| profile.join("scoop")));
        let start_menu_user = appdata
            .as_ref()
            .map(|root| root.join(r"Microsoft\Windows\Start Menu\Programs"));
        let start_menu_common = program_data
            .as_ref()
            .map(|root| root.join(r"Microsoft\Windows\Start Menu\Programs"));
        let desktop_user = user_profile.as_ref().map(|profile| profile.join("Desktop"));
        let desktop_public = public_root.as_ref().map(|root| root.join("Desktop"));

        Self {
            program_files: env("ProgramFiles").or_else(|| Some(system_drive.join("Program Files"))),
            program_files_x86: env("ProgramFiles(x86)")
                .or_else(|| Some(system_drive.join("Program Files (x86)"))),
            common_program_files: env("CommonProgramFiles")
                .or_else(|| Some(system_drive.join(r"Program Files\Common Files"))),
            common_program_files_x86: env("CommonProgramFiles(x86)")
                .or_else(|| Some(system_drive.join(r"Program Files (x86)\Common Files"))),
            winget_packages: local_appdata
                .as_ref()
                .map(|root| root.join(r"Microsoft\WinGet\Packages")),
            chocolatey_lib: program_data
                .as_ref()
                .map(|root| root.join(r"chocolatey\lib")),
            local_appdata,
            appdata,
            program_data,
            user_profile,
            public_root,
            start_menu_user,
            start_menu_common,
            desktop_user,
            desktop_public,
            windows_dir: env("SystemRoot").or_else(|| Some(system_drive.join("Windows"))),
            scoop_root,
            steam_root: None,
        }
    }

    /// Detect environment roots and resolve the Steam installation via registry.
    pub fn detect_with_registry(registry: &dyn RegistryReader) -> Self {
        let mut paths = Self::detect();
        paths.steam_root = resolve_steam_root(registry);
        paths
    }

    /// Deterministic layout rooted at a temporary directory for tests.
    pub fn for_test(root: &Path) -> Self {
        Self {
            program_files: Some(root.join("Program Files")),
            program_files_x86: Some(root.join("Program Files (x86)")),
            common_program_files: Some(root.join(r"Program Files\Common Files")),
            common_program_files_x86: Some(root.join(r"Program Files (x86)\Common Files")),
            local_appdata: Some(root.join("LocalAppData")),
            appdata: Some(root.join("AppData")),
            program_data: Some(root.join("ProgramData")),
            user_profile: Some(root.join("User")),
            public_root: Some(root.join(r"Users\Public")),
            start_menu_user: Some(root.join(r"AppData\Microsoft\Windows\Start Menu\Programs")),
            start_menu_common: Some(
                root.join(r"ProgramData\Microsoft\Windows\Start Menu\Programs"),
            ),
            desktop_user: Some(root.join(r"User\Desktop")),
            desktop_public: Some(root.join(r"Users\Public\Desktop")),
            windows_dir: Some(root.join("Windows")),
            scoop_root: Some(root.join("scoop")),
            steam_root: Some(root.join("Steam")),
            winget_packages: Some(root.join(r"LocalAppData\Microsoft\WinGet\Packages")),
            chocolatey_lib: Some(root.join(r"ProgramData\chocolatey\lib")),
        }
    }
}

/// Resolve Steam's install directory from the registry, trying both views.
pub fn resolve_steam_root(registry: &dyn RegistryReader) -> Option<PathBuf> {
    let attempts = [
        (
            RegistryHive::Hkcu,
            RegistryView::Native64,
            r"Software\Valve\Steam",
            "SteamPath",
        ),
        (
            RegistryHive::Hkcu,
            RegistryView::Native32,
            r"Software\Valve\Steam",
            "SteamPath",
        ),
        (
            RegistryHive::Hklm,
            RegistryView::Native64,
            r"SOFTWARE\WOW6432Node\Valve\Steam",
            "InstallPath",
        ),
        (
            RegistryHive::Hklm,
            RegistryView::Native32,
            r"SOFTWARE\Valve\Steam",
            "InstallPath",
        ),
    ];

    for (hive, view, path, value_name) in attempts {
        let key = RegistryKey::new(hive, view, path);
        let Ok(values) = registry.values(&key) else {
            continue;
        };
        if let Some(value) = values
            .iter()
            .find(|value| value.name.eq_ignore_ascii_case(value_name))
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            return Some(PathBuf::from(value));
        }
    }

    None
}
