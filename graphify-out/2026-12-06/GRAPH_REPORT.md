# Graph Report - bcu-rs  (2026-12-06)

## Corpus Check
- 105 files · ~52,627 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 5 file(s) not represented in the graph (top: (none) 2, .nuspec 1, .acf 1)

## Summary
- 1813 nodes · 4966 edges · 90 communities (80 shown, 10 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 186 edges (avg confidence: 0.84)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `862e8e4a`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- JunkKind
- providers/msi.rs
- providers/appx.rs
- steam.rs
- elevation.rs
- dedupe.rs
- bcu-win32/src/signature.rs
- RunnerError
- src/registry.rs
- orphan.rs
- FileSystem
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
- StartupEntry
- view_model.rs
- restart_manager.rs
- runner.rs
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
- AppEntry
- super
- PathRole
- ProviderError
- RegistryValueKind
- tests/junk.rs
- uninstall.rs
- GuiCommand
- Consent
- recycle.rs
- table.rs
- BcuApp
- Architecture
- CleanupStatus
- runtime.rs
- bcu-core/src/lib.rs
- tasks.rs
- safety/mod.rs
- open_key_with_access
- icons.rs
- RestorePointService
- serialize
- wizard_ui.rs
- InstallerType
- src/msi.rs
- util.rs
- junk/mod.rs
- Context
- AppSource
- with_sta
- StartupListing
- ConfidenceLevel
- FakeLauncher
- steam.rs
- safety/registry.rs
- filters.rs
- QueueItemStatus
- AppEntry
- RealFileSystem
- queue.rs
- toolbar.rs
- export.rs
- QueueControl
- QuietSupport
- wizard.rs
- AppSourceLabel
- cleanup.rs
- QueueSummary
- StartupSource
- is_selectable

## God Nodes (most connected - your core abstractions)
1. `AppEntry` - 148 edges
2. `FileSystem` - 71 edges
3. `RegistryKey` - 66 edges
4. `Win32Error` - 49 edges
5. `AppSource` - 45 edges
6. `RegistryError` - 39 edges
7. `WizardState` - 38 edges
8. `SystemPaths` - 37 edges
9. `Context` - 37 edges
10. `RegistryReader` - 36 edges

## Surprising Connections (you probably didn't know these)
- `show()` --calls--> `certificate_label()`  [INFERRED]
  crates/bcu-gui/src/ui/table.rs → crates/bcu-gui/src/state/view_model.rs
- `show()` --calls--> `format_date()`  [INFERRED]
  crates/bcu-gui/src/ui/table.rs → crates/bcu-gui/src/state/view_model.rs
- `show()` --calls--> `format_size()`  [INFERRED]
  crates/bcu-gui/src/ui/table.rs → crates/bcu-gui/src/state/view_model.rs
- `show()` --calls--> `quiet_label()`  [INFERRED]
  crates/bcu-gui/src/ui/table.rs → crates/bcu-gui/src/state/view_model.rs
- `show()` --calls--> `badge()`  [INFERRED]
  crates/bcu-gui/src/ui/table.rs → crates/bcu-gui/src/ui/mod.rs

## Import Cycles
- 1-file cycle: `crates/bcu-gui/src/state/sort.rs -> crates/bcu-gui/src/state/sort.rs`
- 1-file cycle: `crates/bcu-gui/src/state/view_model.rs -> crates/bcu-gui/src/state/view_model.rs`
- 1-file cycle: `crates/bcu-gui/src/worker/icons.rs -> crates/bcu-gui/src/worker/icons.rs`
- 1-file cycle: `crates/bcu-gui/src/state/wizard.rs -> crates/bcu-gui/src/state/wizard.rs`
- 1-file cycle: `crates/bcu-core/src/test_support.rs -> crates/bcu-core/src/test_support.rs`
- 1-file cycle: `crates/bcu-win32/src/regedit.rs -> crates/bcu-win32/src/regedit.rs`
- 1-file cycle: `crates/bcu-gui/src/state/settings.rs -> crates/bcu-gui/src/state/settings.rs`
- 1-file cycle: `crates/bcu-gui/src/state/filters.rs -> crates/bcu-gui/src/state/filters.rs`
- 1-file cycle: `crates/bcu-win32/src/icon.rs -> crates/bcu-win32/src/icon.rs`
- 1-file cycle: `crates/bcu-cli/src/commands/list.rs -> crates/bcu-cli/src/commands/list.rs`
- 2-file cycle: `crates/bcu-core/src/model.rs -> crates/bcu-core/src/ports.rs -> crates/bcu-core/src/model.rs`
- 2-file cycle: `crates/bcu-core/src/lib.rs -> crates/bcu-core/src/startup.rs -> crates/bcu-core/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/lib.rs -> crates/bcu-core/src/paths.rs -> crates/bcu-core/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/winget.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/registry.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/steam.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/scoop.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/junk/backup.rs -> crates/bcu-core/src/junk/mod.rs -> crates/bcu-core/src/junk/backup.rs`
- 2-file cycle: `crates/bcu-core/src/heuristics.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/heuristics.rs`
- 2-file cycle: `crates/bcu-core/src/command.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/command.rs`

## Communities (90 total, 10 thin omitted)

### Community 0 - "JunkKind"
Cohesion: 0.14
Nodes (10): JunkKind, AppDataDirectory, AppRegistryKey, DesktopShortcut, InstallDirectory, PublisherDirectory, ScheduledTask, Service (+2 more)

### Community 1 - "providers/msi.rs"
Cohesion: 0.25
Nodes (10): MsiProduct, MsiProductSource, FakeProducts, maps_product_with_uninstall_strings(), MsiAppProvider, MsiProduct, normalize_product_code(), product_to_entry() (+2 more)

### Community 2 - "providers/appx.rs"
Cohesion: 0.30
Nodes (10): AppxPackageInfo, AppxPackageSource, AppxAppProvider, FakePackages, falls_back_for_resource_display_names(), includes_frameworks_when_requested(), maps_package(), package() (+2 more)

### Community 3 - "steam.rs"
Cohesion: 0.24
Nodes (10): object_get(), parse(), Parser, parses_bare_root_and_escapes(), parses_v1_library_folders(), parses_v2_library_folders_with_comments(), VdfError, VdfValue (+2 more)

### Community 4 - "elevation.rs"
Cohesion: 0.08
Nodes (10): ElevationError, Cancelled, ExitCode, Failed, ElevationService, elevation_check_does_not_panic(), OwnedHandle, quote_argument() (+2 more)

### Community 5 - "dedupe.rs"
Cohesion: 0.19
Nodes (17): app(), dedupe(), does_not_merge_different_publishers(), fill(), find_braced_guid(), identity_merge_requires_publisher_and_version(), installer_priority(), is_braced_guid() (+9 more)

### Community 6 - "bcu-win32/src/signature.rs"
Cohesion: 0.08
Nodes (11): CertificateStatus, Invalid, Unchecked, Unsigned, Valid, certificate_label(), classifies_trust_statuses(), classify() (+3 more)

### Community 7 - "RunnerError"
Cohesion: 0.08
Nodes (20): CommandSpec, ProcessOutcome, Exited, TimedOut, RunnerError, Appx, Launch, Locks (+12 more)

### Community 8 - "src/registry.rs"
Cohesion: 0.05
Nodes (16): RegistryData, Binary, Dword, MultiString, Qword, String, decode_value(), decodes_multi_string() (+8 more)

### Community 9 - "orphan.rs"
Cohesion: 0.29
Nodes (15): compact_name(), GENERIC_DIRECTORIES, is_generic_directory(), is_generic_name_token(), matches_known_name(), name_tokens(), only_scans_two_levels_for_executables(), paths_overlap() (+7 more)

### Community 10 - "FileSystem"
Cohesion: 0.11
Nodes (10): FileSystem, discovers_apps_from_custom_root(), ignores_apps_without_current_directory(), missing_root_is_not_an_error(), ScoopAppProvider, discovers_portable_packages(), missing_root_is_not_an_error(), portable_id() (+2 more)

### Community 11 - "providers/registry.rs"
Cohesion: 0.21
Nodes (18): helper_string_value_is_available(), entry_from_values(), expands_install_location(), flags_system_components(), is_system_component(), maps_typical_entry(), provider(), registry_guid() (+10 more)

### Community 12 - "RegistryKey"
Cohesion: 0.14
Nodes (9): RegistryKey, RegistryReader, RegistryValue, MockRegistry, MockRegistry, builds_full_last_key_path(), includes_wow6432node_for_32_bit_views(), last_key_path() (+1 more)

### Community 13 - "backup.rs"
Cohesion: 0.15
Nodes (17): encode_reg(), escape_string(), expand_string_is_exported_as_hex_two(), export_tree(), exports_utf16_reg_with_defaults_and_types(), hex_bytes(), hex_utf16(), hex_utf16_multi() (+9 more)

### Community 14 - "SystemPaths"
Cohesion: 0.13
Nodes (16): is_publisher_parent(), resolve_steam_root(), SystemPaths, contains_reparse_point(), critical_roots(), is_drive_root(), protected_path_reason(), shared_runtime_segment() (+8 more)

### Community 15 - "Shared"
Cohesion: 0.29
Nodes (9): finish_result(), lock(), QueueResult, run_appx(), run_one(), run_parallel(), run_process(), Shared (+1 more)

### Community 16 - "heuristics.rs"
Cohesion: 0.06
Nodes (46): CommandArgument, Quoted, Raw, empty_input_has_no_program(), extension_boundary(), falls_back_to_extension_boundary_without_filesystem(), fs_with(), keeps_whole_existing_unquoted_path() (+38 more)

### Community 18 - "manifest.json"
Cohesion: 0.50
Nodes (3): description, homepage, version

### Community 20 - "WizardState"
Cohesion: 0.13
Nodes (3): finished_event_sets_summary(), wizard_requires_apps_and_advances(), WizardState

### Community 22 - "bcu-core"
Cohesion: 0.83
Nodes (4): bcu-cli, bcu-core, bcu-gui, bcu-win32

### Community 23 - "StartupEntry"
Cohesion: 0.18
Nodes (12): dry_run_never_calls_the_store(), entry(), finds_ids_case_insensitively_and_maps_access_denied(), lists_sorted_and_dedupes_preferring_enabled(), MemoryStore, StartupEntry, StartupManager, StartupScope (+4 more)

### Community 24 - "view_model.rs"
Cohesion: 0.14
Nodes (7): AppListModel, diagnostics_narrow_the_table(), hides_system_components_by_default(), model(), notes_participate_in_search(), search_matches_name_and_terms(), sorting_and_selection_survive_refresh()

### Community 25 - "restart_manager.rs"
Cohesion: 0.10
Nodes (8): collect_dir(), collect_lock_candidates(), MAX_DEPTH, MAX_FILES, missing_path_has_no_locking_processes(), RmSession, terminating_invalid_pid_returns_error(), Win32ProcessControl

### Community 26 - "runner.rs"
Cohesion: 0.41
Nodes (17): appx_package_is_removed_by_full_name(), base_options(), Exit, deps(), dry_run_spawns_nothing(), interactive_cancel_is_not_retried(), locking_process_is_terminated_when_allowed(), missing_uninstaller_is_skipped() (+9 more)

### Community 27 - "context.rs"
Cohesion: 0.10
Nodes (12): overlays_redirected_known_folders(), reports_failed_known_folders_and_keeps_fallback(), KnownFolder, Desktop, Documents, StartupCommon, StartupUser, KnownFolderError (+4 more)

### Community 28 - "worker/mod.rs"
Cohesion: 0.08
Nodes (38): PersistMessage, Save, Shutdown, PersistService, corrupt_file_uses_defaults_with_warning(), future_version_uses_defaults(), load_state(), LoadOutcome (+30 more)

### Community 29 - "icon.rs"
Cohesion: 0.07
Nodes (17): converts_bgra_and_mask_alpha(), extract_icon(), IconSpec, image_from_icon(), is_ico(), keeps_commas_inside_paths(), keeps_real_alpha(), load_ico() (+9 more)

### Community 30 - "startup/registry.rs"
Cohesion: 0.15
Nodes (17): RegistryHive, Hkcu, Hklm, RegistryView, Native32, Native64, finds_location_by_entry_label(), Location (+9 more)

### Community 31 - "FileSystem"
Cohesion: 0.14
Nodes (13): DiscoveryEngine, DiscoveryOptions, AppProvider, SignatureVerifier, OrphanScanner, SignatureVerification, CountingVerifier, FixedProvider (+5 more)

### Community 32 - "QueueEvent"
Cohesion: 0.15
Nodes (13): QueueEvent, AppAwaitingKillConsent, AppFinished, AppKillingProcesses, AppRetrying, AppSkipped, AppStarted, Finished (+5 more)

### Community 33 - "chocolatey.rs"
Cohesion: 0.33
Nodes (6): ChocolateyAppProvider, discovers_package_from_nuspec(), extracts_simple_tags(), falls_back_to_directory_name_without_nuspec_fields(), ignores_directories_without_nuspec(), xml_tag()

### Community 34 - "StartupError"
Cohesion: 0.19
Nodes (11): StartupError, command_for(), disable_enable_and_delete_round_trip(), DISABLED_SUFFIX, folders(), io_error(), lists_enabled_and_disabled_files(), rejects_path_traversal() (+3 more)

### Community 35 - "theme.rs"
Cohesion: 0.23
Nodes (11): accent(), apply(), danger(), muted(), palette(), success(), warning(), certificate_color() (+3 more)

### Community 36 - "sort.rs"
Cohesion: 0.13
Nodes (22): app(), certificate_rank(), compare(), name_key(), none_sizes_sort_last(), note(), optional_text(), optional_value() (+14 more)

### Community 37 - "FileSystem"
Cohesion: 0.30
Nodes (15): JunkFailure, app(), appdata_candidates_match_app_and_publisher_children(), collect(), collect_appdata(), collect_shortcuts(), collect_tasks(), local_appdata_programs_is_scanned() (+7 more)

### Community 38 - "AppEntry"
Cohesion: 0.40
Nodes (8): app(), collect(), collect_app_keys(), collect_services(), finds_exact_uninstall_and_publisher_app_keys(), finds_services_pointing_inside_install_location(), ScannedRegistry, normalize_name_key()

### Community 39 - "super"
Cohesion: 0.36
Nodes (4): escape(), escapes_commas_quotes_and_newlines(), joins_fields(), line()

### Community 40 - "PathRole"
Cohesion: 0.22
Nodes (13): PathRole, AppDataDirectory, InstallDirectory, Other, PublisherDirectory, Shortcut, content_risk(), ContentRisk (+5 more)

### Community 42 - "RegistryValueKind"
Cohesion: 0.25
Nodes (8): RegistryValueKind, Binary, Dword, ExpandString, MultiString, Other, Qword, String

### Community 43 - "tests/junk.rs"
Cohesion: 0.15
Nodes (11): app(), backup_failure_aborts_with_zero_deletions(), cleanup_writes_utf16_backup_before_deleting(), empty_publisher_folder_is_reported(), FailingWriter, fixture(), MemoryWriter, scanner_finds_reversible_leftovers_and_blocks_shared_installs() (+3 more)

### Community 44 - "uninstall.rs"
Cohesion: 0.16
Nodes (21): UninstallArgs, app(), can_run_noninteractive(), job_statuses(), junk_partition(), junk_partition_accepts_dry_run_only_in_dry_run(), junk_partition_keeps_only_completed_uninstalls(), noninteractive_allows_appx_without_quiet_string() (+13 more)

### Community 45 - "GuiCommand"
Cohesion: 0.12
Nodes (15): empty_hint(), show(), show_delete_confirm(), StartupUiState, GuiCommand, Cleanup, DeleteStartup, LoadStartup (+7 more)

### Community 46 - "Consent"
Cohesion: 0.40
Nodes (5): Consent, Aborted, Allowed, Skipped, TimedOut

### Community 47 - "recycle.rs"
Cohesion: 0.06
Nodes (15): DeleteMode, Permanent, RecycleBin, RemoveError, RemoveOutcome, PermanentlyDeleted, Recycled, ShortcutError (+7 more)

### Community 48 - "table.rs"
Cohesion: 0.14
Nodes (16): architecture_label(), installer_label(), icon_cell(), name_cell(), RowAction, CopyCommand, EditNote, OpenInstallDir (+8 more)

### Community 49 - "BcuApp"
Cohesion: 0.11
Nodes (7): BcuApp, StatusMessage, Tab, Applications, Startup, NoteEditor, show()

### Community 50 - "Architecture"
Cohesion: 0.13
Nodes (8): Architecture, Arm64, Neutral, X64, X86, map_architecture(), package_info(), initialize_mta()

### Community 51 - "CleanupStatus"
Cohesion: 0.33
Nodes (6): CleanupStatus, Cleaned, DryRun, Failed, Recycled, Skipped

### Community 52 - "runtime.rs"
Cohesion: 0.07
Nodes (17): CleanupEngine, CleanupOptions, JunkScanner, FileRemover, FileWriter, RealFileWriter, RegistryWriter, ShortcutResolver (+9 more)

### Community 53 - "bcu-core/src/lib.rs"
Cohesion: 0.19
Nodes (10): AppxRemover, LockingProcess, ProcessControl, ProcessLauncher, Sleeper, SystemSleeper, RunnerDeps, UninstallOptions (+2 more)

### Community 54 - "tasks.rs"
Cohesion: 0.09
Nodes (35): Win32Error, Io, Message, Windows, collect_tasks(), connect(), decode_xml_entities(), decodes_numeric_entities() (+27 more)

### Community 55 - "safety/mod.rs"
Cohesion: 0.21
Nodes (10): app(), engine(), install_location_is_very_good(), SafetyAssessment, SafetyEngine, SafetyEngine<'a>, shared_install_location_is_blocked(), system_and_runtime_roots_are_blocked() (+2 more)

### Community 56 - "open_key_with_access"
Cohesion: 0.14
Nodes (16): RegistryError, registry_error(), delete_raw_value(), hive_handle(), open_key(), open_key_with_access(), OwnedHkey, RawRegistryValue (+8 more)

### Community 57 - "icons.rs"
Cohesion: 0.12
Nodes (18): excludes_generic_launchers(), falls_back_to_quoted_uninstaller(), first_program(), handles_unquoted_exe_with_arguments(), icon_spec_for(), IconRequest, Load, Shutdown (+10 more)

### Community 58 - "RestorePointService"
Cohesion: 0.16
Nodes (3): RestorePointError, RestorePointService, Win32RestorePoint

### Community 59 - "serialize"
Cohesion: 0.15
Nodes (9): StartupArgs, StartupCommand, Delete, Disable, Enable, List, StartupListArgs, StartupMutateArgs (+1 more)

### Community 60 - "wizard_ui.rs"
Cohesion: 0.21
Nodes (14): format_size(), quiet_label(), badge(), cleanup_status_label(), status_label(), app_warnings(), done(), leftovers() (+6 more)

### Community 61 - "InstallerType"
Cohesion: 0.14
Nodes (14): InstallerType, AppX, Burn, Chocolatey, InnoSetup, InstallShield, Msi, Nsis (+6 more)

### Community 62 - "src/msi.rs"
Cohesion: 0.18
Nodes (7): TaskMemGuard, is_hidden_system_component(), product_info(), read_product(), to_wide(), wide_until_nul(), Win32Registry

### Community 63 - "util.rs"
Cohesion: 0.22
Nodes (10): exe_path_from_command(), expand_env_vars(), expands_known_and_unknown_variables(), extracts_quoted_and_unquoted_exe_paths(), normalizes_paths(), parse_install_date(), parses_both_date_forms(), stable_hash() (+2 more)

### Community 64 - "junk/mod.rs"
Cohesion: 0.22
Nodes (14): BackupEntry, BackupManifest, RegistryBackup, directory_size(), display_for(), finalize(), hive(), merge() (+6 more)

### Community 65 - "Context"
Cohesion: 0.16
Nodes (20): ListArgs, run(), formats_human_readable_sizes(), human_size(), run(), run(), source_name(), list() (+12 more)

### Community 66 - "AppSource"
Cohesion: 0.13
Nodes (15): parse_source(), AppSource, AppX, Chocolatey, Msi, Orphaned, Registry, Scoop (+7 more)

### Community 68 - "StartupListing"
Cohesion: 0.22
Nodes (6): StartupFailure, StartupListing, merge(), Win32StartupStore, failure(), TaskStartup

### Community 69 - "ConfidenceLevel"
Cohesion: 0.10
Nodes (15): Cli, Command, Export, List, ScanJunk, Startup, Uninstall, parse_confidence() (+7 more)

### Community 70 - "FakeLauncher"
Cohesion: 0.13
Nodes (6): Behavior, Timeout, FakeAppx, FakeLauncher, FakeProcess, FakeRestore

### Community 71 - "steam.rs"
Cohesion: 0.24
Nodes (10): accepts_v1_library_folders(), discovers_apps_across_libraries(), looks_like_windows_path(), manifest_entry(), missing_root_is_not_an_error(), parse_library_folders(), parses_fixture_manifest(), skips_not_fully_installed_apps() (+2 more)

### Community 72 - "safety/registry.rs"
Cohesion: 0.18
Nodes (17): blocks_only_generic_names(), generic_registry_reason(), GENERIC_TOKENS, generic_tokens_only(), is_generic_only(), RegistryRole, AppKey, Other (+9 more)

### Community 73 - "filters.rs"
Cohesion: 0.27
Nodes (6): app(), appx_without_command_is_not_invalid(), defaults_hide_system_but_show_categories(), diagnostic_filters_narrow(), Filters, invalid_uninstaller()

### Community 74 - "QueueItemStatus"
Cohesion: 0.16
Nodes (13): QueueItemStatus, Cancelled, DryRun, Failed, Pending, RebootRequired, Running, Skipped (+5 more)

### Community 75 - "AppEntry"
Cohesion: 0.27
Nodes (6): AppEntry, DiscoveryReport, ProviderFailure, command_for(), has_executable_work(), app()

### Community 76 - "RealFileSystem"
Cohesion: 0.11
Nodes (4): DirEntryInfo, RealFileSystem, strip_verbatim_prefix(), AlwaysExists

### Community 77 - "queue.rs"
Cohesion: 0.15
Nodes (10): classify_exit(), CONSENT_POLL, ExitKind, Cancelled, Reboot, Retryable, Success, POLL_INTERVAL (+2 more)

### Community 79 - "export.rs"
Cohesion: 0.33
Nodes (6): ExportArgs, csv_bytes(), CSV_HEADER, path_text(), run(), installer_name()

### Community 80 - "QueueControl"
Cohesion: 0.31
Nodes (6): QueueControl, Abort, AllowKill, SkipApp, SkipCurrent, QueueEvents

### Community 81 - "QuietSupport"
Cohesion: 0.29
Nodes (8): merge_quiet_support(), quiet_support_rank(), QuietSupport, Supported, Uncertain, Unknown, Unsupported, quiet_rank()

### Community 82 - "wizard.rs"
Cohesion: 0.15
Nodes (13): app(), ConsentPrompt, leftover_scan_inputs(), leftover_scan_only_uses_successful_apps(), options_map_to_core_options(), result(), WizardOptions, WizardStep (+5 more)

### Community 84 - "cleanup.rs"
Cohesion: 0.57
Nodes (5): cleaned(), CleanupResult, failed(), skip(), JunkCandidate

### Community 87 - "StartupSource"
Cohesion: 0.29
Nodes (5): StartupSource, Run, RunOnce, ScheduledTask, StartupFolder

### Community 88 - "is_selectable"
Cohesion: 0.38
Nodes (4): backup_off_keeps_registry_candidates(), is_selectable(), manual_and_bad_candidates_are_not_selectable(), sample_candidate()

## Knowledge Gaps
- **197 isolated node(s):** `AppDataDirectory`, `AppRegistryKey`, `DesktopShortcut`, `InstallDirectory`, `PublisherDirectory` (+192 more)
  These have ≤1 connection - possible missing edges. (Counts symbols only; 554 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **10 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppEntry` connect `AppEntry` to `providers/msi.rs`, `providers/appx.rs`, `dedupe.rs`, `bcu-win32/src/signature.rs`, `orphan.rs`, `FileSystem`, `providers/registry.rs`, `RegistryKey`, `SystemPaths`, `Shared`, `heuristics.rs`, `WizardState`, `view_model.rs`, `runner.rs`, `context.rs`, `worker/mod.rs`, `FileSystem`, `chocolatey.rs`, `sort.rs`, `FileSystem`, `AppEntry`, `PathRole`, `ProviderError`, `tests/junk.rs`, `uninstall.rs`, `table.rs`, `Architecture`, `bcu-core/src/lib.rs`, `safety/mod.rs`, `icons.rs`, `wizard_ui.rs`, `InstallerType`, `util.rs`, `junk/mod.rs`, `AppSource`, `steam.rs`, `safety/registry.rs`, `filters.rs`, `QueueItemStatus`, `queue.rs`, `QuietSupport`, `wizard.rs`, `cleanup.rs`, `QueueSummary`?**
  _High betweenness centrality (0.241) - this node is a cross-community bridge._
- **Are the 2 inferred relationships involving `RegistryKey` (e.g. with `finalize()` and `registry_candidate()`) actually correct?**
  _`RegistryKey` has 2 INFERRED edges - model-reasoned connections that need verification._
- **What connects `AppDataDirectory`, `AppRegistryKey`, `DesktopShortcut` to the rest of the system?**
  _197 weakly-connected nodes found - possible missing edges._
- **Should `JunkKind` be split into smaller, more focused modules?**
  _Cohesion score 0.14285714285714285 - nodes in this community are weakly interconnected._
- **Why does `RegistryKey` connect `RegistryKey` to `junk/mod.rs`, `AppEntry`, `context.rs`, `safety/registry.rs`, `PathRole`, `AppEntry`, `providers/registry.rs`, `backup.rs`, `SystemPaths`, `tests/junk.rs`, `src/registry.rs`, `cleanup.rs`, `bcu-core/src/lib.rs`, `safety/mod.rs`, `open_key_with_access`, `src/msi.rs`, `serialize`, `startup/registry.rs`?**
  _High betweenness centrality (0.063) - this node is a cross-community bridge._
- **Should `elevation.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.07563025210084033 - nodes in this community are weakly interconnected._
- **Why does `FileSystem` connect `FileSystem` to `junk/mod.rs`, `Context`, `chocolatey.rs`, `FileSystem`, `steam.rs`, `PathRole`, `orphan.rs`, `RealFileSystem`, `queue.rs`, `SystemPaths`, `heuristics.rs`, `runtime.rs`, `cleanup.rs`, `bcu-core/src/lib.rs`, `safety/mod.rs`, `context.rs`, `FileSystem`?**
  _High betweenness centrality (0.046) - this node is a cross-community bridge._