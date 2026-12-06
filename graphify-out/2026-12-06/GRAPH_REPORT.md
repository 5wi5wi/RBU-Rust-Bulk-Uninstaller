# Graph Report - bcu-rs  (2026-12-06)

## Corpus Check
- 106 files · ~69,320 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 5 file(s) not represented in the graph (top: (none) 2, .nuspec 1, .acf 1)

## Summary
- 1809 nodes · 4980 edges · 86 communities (78 shown, 8 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 186 edges (avg confidence: 0.84)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `1053dd49`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- junk/mod.rs
- providers/msi.rs
- providers/appx.rs
- steam.rs
- elevation.rs
- dedupe.rs
- bcu-win32/src/signature.rs
- runner.rs
- src/registry.rs
- orphan.rs
- scoop.rs
- providers/registry.rs
- RegistryKey
- backup.rs
- SystemPaths
- Shared
- heuristics.rs
- job.rs
- manifest.json
- opencode.json
- WizardState
- bcu-core
- src/startup.rs
- view_model.rs
- restart_manager.rs
- RegistryHive
- context.rs
- worker/mod.rs
- icon.rs
- startup/registry.rs
- FileSystem
- QueueEvent
- chocolatey.rs
- StartupError
- theme.rs
- sort.rs
- FileSystem
- runtime.rs
- shortcut.rs
- Context
- ProviderError
- RegistryValueKind
- PathRole
- uninstall.rs
- GuiCommand
- Consent
- recycle.rs
- table.rs
- BcuApp
- Architecture
- settings.rs
- runtime.rs
- AppEntry
- tasks.rs
- safety/mod.rs
- winget.rs
- icons.rs
- toolbar.rs
- wizard_ui.rs
- InstallerType
- src/msi.rs
- util.rs
- CleanupStatus
- with_sta
- StartupListing
- ConfidenceLevel
- app.rs
- normalize_name_key
- filters.rs
- persist.rs
- ports.rs
- .extract_display_icon
- super
- AppSource
- IconCache
- WizardStep
- AppSourceLabel
- StartupScope
- image_from_icon
- regedit.rs
- ElevationError
- ExitKind
- IconResult

## God Nodes (most connected - your core abstractions)
1. `AppEntry` - 148 edges
2. `FileSystem` - 71 edges
3. `RegistryKey` - 66 edges
4. `Win32Error` - 49 edges
5. `AppSource` - 47 edges
6. `RegistryError` - 39 edges
7. `WizardState` - 38 edges
8. `SystemPaths` - 37 edges
9. `Context` - 37 edges
10. `RegistryReader` - 36 edges

## Surprising Connections (you probably didn't know these)
- `run_worker()` --calls--> `load_state()`  [INFERRED]
  crates/bcu-gui/src/worker/mod.rs → crates/bcu-gui/src/state/settings.rs
- `app()` --references--> `AppEntry`  [EXTRACTED]
  crates/bcu-gui/src/state/sort.rs → crates/bcu-core/src/model.rs
- `show()` --calls--> `format_size()`  [INFERRED]
  crates/bcu-gui/src/ui/table.rs → crates/bcu-gui/src/state/view_model.rs
- `show()` --calls--> `format_date()`  [INFERRED]
  crates/bcu-gui/src/ui/table.rs → crates/bcu-gui/src/state/view_model.rs
- `show()` --calls--> `certificate_label()`  [INFERRED]
  crates/bcu-gui/src/ui/table.rs → crates/bcu-gui/src/state/view_model.rs

## Import Cycles
- 1-file cycle: `crates/bcu-core/src/test_support.rs -> crates/bcu-core/src/test_support.rs`
- 1-file cycle: `crates/bcu-gui/src/state/settings.rs -> crates/bcu-gui/src/state/settings.rs`
- 1-file cycle: `crates/bcu-gui/src/state/view_model.rs -> crates/bcu-gui/src/state/view_model.rs`
- 1-file cycle: `crates/bcu-gui/src/state/wizard.rs -> crates/bcu-gui/src/state/wizard.rs`
- 1-file cycle: `crates/bcu-gui/src/worker/icons.rs -> crates/bcu-gui/src/worker/icons.rs`
- 1-file cycle: `crates/bcu-gui/src/state/filters.rs -> crates/bcu-gui/src/state/filters.rs`
- 1-file cycle: `crates/bcu-gui/src/state/sort.rs -> crates/bcu-gui/src/state/sort.rs`
- 1-file cycle: `crates/bcu-win32/src/icon.rs -> crates/bcu-win32/src/icon.rs`
- 1-file cycle: `crates/bcu-win32/src/regedit.rs -> crates/bcu-win32/src/regedit.rs`
- 1-file cycle: `crates/bcu-cli/src/commands/list.rs -> crates/bcu-cli/src/commands/list.rs`
- 2-file cycle: `crates/bcu-core/src/command.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/command.rs`
- 2-file cycle: `crates/bcu-core/src/lib.rs -> crates/bcu-core/src/paths.rs -> crates/bcu-core/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/lib.rs -> crates/bcu-core/src/startup.rs -> crates/bcu-core/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/heuristics.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/heuristics.rs`
- 2-file cycle: `crates/bcu-core/src/model.rs -> crates/bcu-core/src/ports.rs -> crates/bcu-core/src/model.rs`
- 2-file cycle: `crates/bcu-win32/src/startup/mod.rs -> crates/bcu-win32/src/startup/registry.rs -> crates/bcu-win32/src/startup/mod.rs`
- 2-file cycle: `crates/bcu-win32/src/startup/mod.rs -> crates/bcu-win32/src/startup/tasks.rs -> crates/bcu-win32/src/startup/mod.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/process.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/recycle.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/registry.rs -> crates/bcu-win32/src/lib.rs`

## Communities (86 total, 8 thin omitted)

### Community 0 - "junk/mod.rs"
Cohesion: 0.10
Nodes (27): cleaned(), CleanupResult, failed(), skip(), directory_size(), display_for(), finalize(), hive() (+19 more)

### Community 1 - "providers/msi.rs"
Cohesion: 0.25
Nodes (10): MsiProduct, MsiProductSource, FakeProducts, maps_product_with_uninstall_strings(), MsiAppProvider, MsiProduct, normalize_product_code(), product_to_entry() (+2 more)

### Community 2 - "providers/appx.rs"
Cohesion: 0.30
Nodes (10): AppxPackageInfo, AppxPackageSource, AppxAppProvider, FakePackages, falls_back_for_resource_display_names(), includes_frameworks_when_requested(), maps_package(), package() (+2 more)

### Community 3 - "steam.rs"
Cohesion: 0.13
Nodes (20): accepts_v1_library_folders(), discovers_apps_across_libraries(), looks_like_windows_path(), manifest_entry(), missing_root_is_not_an_error(), parse_library_folders(), parses_fixture_manifest(), skips_not_fully_installed_apps() (+12 more)

### Community 4 - "elevation.rs"
Cohesion: 0.10
Nodes (5): elevation_check_does_not_panic(), OwnedHandle, quote_argument(), quotes_only_when_needed(), Win32Elevation

### Community 5 - "dedupe.rs"
Cohesion: 0.14
Nodes (24): app(), dedupe(), does_not_merge_different_publishers(), fill(), find_braced_guid(), identity_merge_requires_publisher_and_version(), installer_priority(), is_braced_guid() (+16 more)

### Community 6 - "bcu-win32/src/signature.rs"
Cohesion: 0.08
Nodes (10): CertificateStatus, Invalid, Unchecked, Unsigned, Valid, certificate_label(), classifies_trust_statuses(), classify() (+2 more)

### Community 7 - "runner.rs"
Cohesion: 0.06
Nodes (47): AppxRemover, LockingProcess, ProcessOutcome, Exited, TimedOut, RunnerError, Appx, Launch (+39 more)

### Community 8 - "src/registry.rs"
Cohesion: 0.05
Nodes (11): decode_value(), decodes_multi_string(), decodes_string_and_trims_terminator(), expand_environment(), multi_string(), reads_real_registry_value(), split_key_path(), splits_only_direct_child_paths() (+3 more)

### Community 9 - "orphan.rs"
Cohesion: 0.29
Nodes (15): compact_name(), GENERIC_DIRECTORIES, is_generic_directory(), is_generic_name_token(), matches_known_name(), name_tokens(), only_scans_two_levels_for_executables(), paths_overlap() (+7 more)

### Community 10 - "scoop.rs"
Cohesion: 0.31
Nodes (4): discovers_apps_from_custom_root(), ignores_apps_without_current_directory(), missing_root_is_not_an_error(), ScoopAppProvider

### Community 11 - "providers/registry.rs"
Cohesion: 0.18
Nodes (20): helper_string_value_is_available(), entry_from_values(), expands_install_location(), flags_system_components(), is_system_component(), maps_typical_entry(), provider(), registry_guid() (+12 more)

### Community 12 - "RegistryKey"
Cohesion: 0.10
Nodes (15): RegistryError, RegistryKey, RegistryValue, MockRegistry, app(), backup_failure_aborts_with_zero_deletions(), cleanup_writes_utf16_backup_before_deleting(), empty_publisher_folder_is_reported() (+7 more)

### Community 13 - "backup.rs"
Cohesion: 0.14
Nodes (19): BackupEntry, BackupManifest, encode_reg(), escape_string(), expand_string_is_exported_as_hex_two(), export_tree(), exports_utf16_reg_with_defaults_and_types(), hex_bytes() (+11 more)

### Community 14 - "SystemPaths"
Cohesion: 0.14
Nodes (16): contains_reparse_point(), critical_roots(), is_drive_root(), protected_path_reason(), shared_runtime_segment(), SHARED_RUNTIME_SEGMENTS, shortcut_reason(), USER_DATA_FOLDERS (+8 more)

### Community 15 - "Shared"
Cohesion: 0.15
Nodes (17): CommandSpec, command_for(), CONSENT_POLL, dry_run_result(), finish_result(), has_executable_work(), lock(), POLL_INTERVAL (+9 more)

### Community 16 - "heuristics.rs"
Cohesion: 0.06
Nodes (46): CommandArgument, Quoted, Raw, empty_input_has_no_program(), extension_boundary(), falls_back_to_extension_boundary_without_filesystem(), fs_with(), keeps_whole_existing_unquoted_path() (+38 more)

### Community 18 - "manifest.json"
Cohesion: 0.50
Nodes (3): description, homepage, version

### Community 20 - "WizardState"
Cohesion: 0.09
Nodes (12): app(), backup_off_keeps_registry_candidates(), finished_event_sets_summary(), is_selectable(), leftover_scan_only_uses_successful_apps(), manual_and_bad_candidates_are_not_selectable(), options_map_to_core_options(), result() (+4 more)

### Community 22 - "bcu-core"
Cohesion: 0.83
Nodes (4): bcu-cli, bcu-core, bcu-gui, bcu-win32

### Community 23 - "src/startup.rs"
Cohesion: 0.23
Nodes (9): dry_run_never_calls_the_store(), entry(), finds_ids_case_insensitively_and_maps_access_denied(), lists_sorted_and_dedupes_preferring_enabled(), MemoryStore, StartupEntry, StartupManager, StartupStore (+1 more)

### Community 24 - "view_model.rs"
Cohesion: 0.12
Nodes (12): source_label(), app(), AppListModel, diagnostics_narrow_the_table(), format_date(), formats_sizes(), hides_system_components_by_default(), model() (+4 more)

### Community 25 - "restart_manager.rs"
Cohesion: 0.09
Nodes (8): TaskMemGuard, collect_dir(), collect_lock_candidates(), MAX_DEPTH, MAX_FILES, missing_path_has_no_locking_processes(), RmSession, terminating_invalid_pid_returns_error()

### Community 26 - "RegistryHive"
Cohesion: 0.13
Nodes (20): view_tag(), RegistryHive, Hkcu, Hklm, RegistryView, Native32, Native64, registry_error() (+12 more)

### Community 27 - "context.rs"
Cohesion: 0.10
Nodes (12): overlays_redirected_known_folders(), reports_failed_known_folders_and_keeps_fallback(), KnownFolder, Desktop, Documents, StartupCommon, StartupUser, KnownFolderError (+4 more)

### Community 28 - "worker/mod.rs"
Cohesion: 0.16
Nodes (23): leftover_scan_inputs(), ActiveQueue, CleanupContext, emit(), finish_startup_mutation(), GuiEvent, AppsLoaded, CleanupFailed (+15 more)

### Community 29 - "icon.rs"
Cohesion: 0.09
Nodes (7): converts_bgra_and_mask_alpha(), IconSpec, keeps_commas_inside_paths(), keeps_real_alpha(), parse_icon_spec(), parses_signed_indices_and_quotes(), rgba_from_bgra()

### Community 30 - "startup/registry.rs"
Cohesion: 0.14
Nodes (17): StartupSource, Run, RunOnce, ScheduledTask, StartupFolder, finds_location_by_entry_label(), Location, location_for() (+9 more)

### Community 31 - "FileSystem"
Cohesion: 0.07
Nodes (16): DiscoveryEngine, DiscoveryOptions, AppProvider, DirEntryInfo, FileSystem, SignatureVerifier, OrphanScanner, SignatureVerification (+8 more)

### Community 32 - "QueueEvent"
Cohesion: 0.10
Nodes (23): run_queue(), QueueControl, Abort, AllowKill, SkipApp, SkipCurrent, QueueEvent, AppAwaitingKillConsent (+15 more)

### Community 33 - "chocolatey.rs"
Cohesion: 0.33
Nodes (6): ChocolateyAppProvider, discovers_package_from_nuspec(), extracts_simple_tags(), falls_back_to_directory_name_without_nuspec_fields(), ignores_directories_without_nuspec(), xml_tag()

### Community 34 - "StartupError"
Cohesion: 0.20
Nodes (11): StartupError, command_for(), disable_enable_and_delete_round_trip(), DISABLED_SUFFIX, folders(), io_error(), lists_enabled_and_disabled_files(), rejects_path_traversal() (+3 more)

### Community 35 - "theme.rs"
Cohesion: 0.22
Nodes (14): accent(), apply(), danger(), muted(), palette(), success(), warning(), badge() (+6 more)

### Community 36 - "sort.rs"
Cohesion: 0.13
Nodes (23): app(), certificate_rank(), compare(), name_key(), none_sizes_sort_last(), note(), optional_text(), optional_value() (+15 more)

### Community 37 - "FileSystem"
Cohesion: 0.28
Nodes (16): JunkFailure, app(), appdata_candidates_match_app_and_publisher_children(), collect(), collect_appdata(), collect_shortcuts(), collect_tasks(), is_publisher_parent() (+8 more)

### Community 38 - "runtime.rs"
Cohesion: 0.10
Nodes (16): RealFileWriter, RestorePointService, ProcessControl, ProcessLauncher, Sleeper, SystemSleeper, Win32AppxRemover, Win32AppxPackages (+8 more)

### Community 39 - "shortcut.rs"
Cohesion: 0.13
Nodes (4): ShortcutError, resolve_sta(), to_shortcut_error(), to_wide()

### Community 40 - "Context"
Cohesion: 0.08
Nodes (39): ExportArgs, ListArgs, ScanJunkArgs, StartupArgs, StartupCommand, Delete, Disable, Enable (+31 more)

### Community 42 - "RegistryValueKind"
Cohesion: 0.25
Nodes (8): RegistryValueKind, Binary, Dword, ExpandString, MultiString, Other, Qword, String

### Community 43 - "PathRole"
Cohesion: 0.27
Nodes (11): PathRole, AppDataDirectory, InstallDirectory, Other, PublisherDirectory, Shortcut, content_risk(), ContentRisk (+3 more)

### Community 44 - "uninstall.rs"
Cohesion: 0.09
Nodes (28): app(), can_run_noninteractive(), job_statuses(), junk_partition(), junk_partition_accepts_dry_run_only_in_dry_run(), junk_partition_keeps_only_completed_uninstalls(), noninteractive_allows_appx_without_quiet_string(), print_progress() (+20 more)

### Community 45 - "GuiCommand"
Cohesion: 0.12
Nodes (15): empty_hint(), show(), show_delete_confirm(), StartupUiState, GuiCommand, Cleanup, DeleteStartup, LoadStartup (+7 more)

### Community 46 - "Consent"
Cohesion: 0.40
Nodes (5): Consent, Aborted, Allowed, Skipped, TimedOut

### Community 47 - "recycle.rs"
Cohesion: 0.10
Nodes (13): DeleteMode, Permanent, RecycleBin, RemoveError, RemoveOutcome, PermanentlyDeleted, Recycled, TestRemover (+5 more)

### Community 48 - "table.rs"
Cohesion: 0.16
Nodes (15): architecture_label(), installer_label(), icon_cell(), name_cell(), RowAction, CopyCommand, EditNote, OpenInstallDir (+7 more)

### Community 50 - "Architecture"
Cohesion: 0.13
Nodes (8): Architecture, Arm64, Neutral, X64, X86, map_architecture(), package_info(), initialize_mta()

### Community 51 - "settings.rs"
Cohesion: 0.23
Nodes (13): corrupt_file_uses_defaults_with_warning(), future_version_uses_defaults(), load_state(), LoadOutcome, missing_file_uses_defaults(), PersistedState, round_trips_state(), save_state() (+5 more)

### Community 52 - "runtime.rs"
Cohesion: 0.15
Nodes (13): CleanupEngine, CleanupOptions, JunkScanner, resolve_steam_root(), SystemPaths, FileRemover, FileWriter, RegistryReader (+5 more)

### Community 53 - "AppEntry"
Cohesion: 0.42
Nodes (8): app(), collect(), collect_app_keys(), collect_services(), finds_exact_uninstall_and_publisher_app_keys(), finds_services_pointing_inside_install_location(), ScannedRegistry, AppEntry

### Community 54 - "tasks.rs"
Cohesion: 0.10
Nodes (33): Win32Error, Io, Message, Windows, collect_tasks(), connect(), decode_xml_entities(), decodes_numeric_entities() (+25 more)

### Community 55 - "safety/mod.rs"
Cohesion: 0.15
Nodes (17): blocks_only_generic_names(), generic_registry_reason(), GENERIC_TOKENS, generic_tokens_only(), is_generic_only(), app(), engine(), install_location_is_very_good() (+9 more)

### Community 56 - "winget.rs"
Cohesion: 0.31
Nodes (5): discovers_portable_packages(), missing_root_is_not_an_error(), portable_id(), strips_only_hex_hash_suffixes(), WingetAppProvider

### Community 57 - "icons.rs"
Cohesion: 0.21
Nodes (11): excludes_generic_launchers(), falls_back_to_quoted_uninstaller(), first_program(), handles_unquoted_exe_with_arguments(), icon_spec_for(), IconRequest, Load, Shutdown (+3 more)

### Community 59 - "toolbar.rs"
Cohesion: 0.31
Nodes (3): NoteEditor, show(), show()

### Community 60 - "wizard_ui.rs"
Cohesion: 0.31
Nodes (11): format_size(), quiet_label(), status_label(), app_warnings(), leftovers(), options(), review(), running() (+3 more)

### Community 61 - "InstallerType"
Cohesion: 0.14
Nodes (14): InstallerType, AppX, Burn, Chocolatey, InnoSetup, InstallShield, Msi, Nsis (+6 more)

### Community 62 - "src/msi.rs"
Cohesion: 0.20
Nodes (5): is_hidden_system_component(), product_info(), read_product(), to_wide(), wide_until_nul()

### Community 63 - "util.rs"
Cohesion: 0.27
Nodes (7): exe_path_from_command(), expand_env_vars(), expands_known_and_unknown_variables(), extracts_quoted_and_unquoted_exe_paths(), normalizes_paths(), stable_hash(), stable_ids_are_deterministic_and_separated()

### Community 64 - "CleanupStatus"
Cohesion: 0.33
Nodes (6): CleanupStatus, Cleaned, DryRun, Failed, Recycled, Skipped

### Community 67 - "with_sta"
Cohesion: 0.15
Nodes (6): StartupFailure, with_sta(), failure(), split_task_path(), splits_root_and_nested_task_paths(), TaskStartup

### Community 68 - "StartupListing"
Cohesion: 0.29
Nodes (3): StartupListing, merge(), Win32StartupStore

### Community 69 - "ConfidenceLevel"
Cohesion: 0.10
Nodes (16): Cli, Command, Export, List, ScanJunk, Startup, Uninstall, parse_confidence() (+8 more)

### Community 71 - "app.rs"
Cohesion: 0.20
Nodes (4): StatusMessage, Tab, Applications, Startup

### Community 72 - "normalize_name_key"
Cohesion: 0.38
Nodes (9): allows_only_the_exact_uninstall_key(), app(), blocks_critical_hives_and_windows_subtrees(), normalize_registry_path(), PROTECTED_PREFIXES, protected_registry_reason(), publisher_only_app_key_is_blocked(), UNINSTALL_ROOTS (+1 more)

### Community 73 - "filters.rs"
Cohesion: 0.31
Nodes (6): app(), appx_without_command_is_not_invalid(), defaults_hide_system_but_show_categories(), diagnostic_filters_narrow(), Filters, invalid_uninstaller()

### Community 75 - "persist.rs"
Cohesion: 0.23
Nodes (4): PersistMessage, Save, Shutdown, PersistService

### Community 76 - "ports.rs"
Cohesion: 0.09
Nodes (9): RealFileSystem, RegistryData, Binary, Dword, MultiString, Qword, String, RestorePointError (+1 more)

### Community 78 - ".extract_display_icon"
Cohesion: 0.27
Nodes (6): extract_icon(), is_ico(), load_ico(), OwnedIcon, wide(), Win32IconExtractor

### Community 79 - "super"
Cohesion: 0.36
Nodes (4): escape(), escapes_commas_quotes_and_newlines(), joins_fields(), line()

### Community 80 - "AppSource"
Cohesion: 0.12
Nodes (12): AppSource, AppX, Chocolatey, Msi, Orphaned, Registry, Scoop, Steam (+4 more)

### Community 81 - "IconCache"
Cohesion: 0.32
Nodes (4): IconCache, IconSlot, Failed, Ready

### Community 82 - "WizardStep"
Cohesion: 0.33
Nodes (6): WizardStep, Done, Leftovers, Options, Review, Running

### Community 87 - "StartupScope"
Cohesion: 0.40
Nodes (3): StartupScope, Machine, User

### Community 88 - "image_from_icon"
Cohesion: 0.32
Nodes (4): image_from_icon(), OwnedBitmap, OwnedDc, read_pixels()

### Community 90 - "regedit.rs"
Cohesion: 0.43
Nodes (4): builds_full_last_key_path(), includes_wow6432node_for_32_bit_views(), last_key_path(), open_regedit_at()

### Community 91 - "ElevationError"
Cohesion: 0.29
Nodes (5): ElevationError, Cancelled, ExitCode, Failed, ElevationService

### Community 92 - "ExitKind"
Cohesion: 0.33
Nodes (6): classify_exit(), ExitKind, Cancelled, Reboot, Retryable, Success

### Community 93 - "IconResult"
Cohesion: 0.50
Nodes (4): IconResult, Failed, Loaded, IconImage

## Knowledge Gaps
- **197 isolated node(s):** `Shutdown`, `System`, `Light`, `Dark`, `Applications` (+192 more)
  These have ≤1 connection - possible missing edges. (Counts symbols only; 550 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **8 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppEntry` connect `AppEntry` to `junk/mod.rs`, `providers/msi.rs`, `providers/appx.rs`, `steam.rs`, `dedupe.rs`, `bcu-win32/src/signature.rs`, `runner.rs`, `orphan.rs`, `scoop.rs`, `providers/registry.rs`, `RegistryKey`, `SystemPaths`, `Shared`, `heuristics.rs`, `WizardState`, `view_model.rs`, `worker/mod.rs`, `FileSystem`, `QueueEvent`, `chocolatey.rs`, `sort.rs`, `FileSystem`, `ProviderError`, `PathRole`, `uninstall.rs`, `table.rs`, `Architecture`, `runtime.rs`, `safety/mod.rs`, `winget.rs`, `icons.rs`, `wizard_ui.rs`, `InstallerType`, `util.rs`, `normalize_name_key`, `filters.rs`, `ports.rs`, `AppSource`?**
  _High betweenness centrality (0.209) - this node is a cross-community bridge._
- **Are the 2 inferred relationships involving `RegistryKey` (e.g. with `finalize()` and `registry_candidate()`) actually correct?**
  _`RegistryKey` has 2 INFERRED edges - model-reasoned connections that need verification._
- **What connects `Shutdown`, `System`, `Light` to the rest of the system?**
  _197 weakly-connected nodes found - possible missing edges._
- **Should `junk/mod.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.09915966386554621 - nodes in this community are weakly interconnected._
- **Why does `QueueItemStatus` connect `uninstall.rs` to `QueueEvent`, `theme.rs`, `runner.rs`, `Shared`, `WizardState`, `runtime.rs`, `wizard_ui.rs`?**
  _High betweenness centrality (0.052) - this node is a cross-community bridge._
- **Should `steam.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.12605042016806722 - nodes in this community are weakly interconnected._
- **Why does `RegistryKey` connect `RegistryKey` to `junk/mod.rs`, `regedit.rs`, `normalize_name_key`, `src/registry.rs`, `providers/registry.rs`, `uninstall.rs`, `backup.rs`, `ports.rs`, `PathRole`, `AppSource`, `SystemPaths`, `runtime.rs`, `AppEntry`, `startup/registry.rs`, `safety/mod.rs`, `RegistryHive`, `context.rs`, `src/msi.rs`?**
  _High betweenness centrality (0.047) - this node is a cross-community bridge._