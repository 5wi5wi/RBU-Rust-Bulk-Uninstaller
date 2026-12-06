# Graph Report - bcu-rs  (2026-12-06)

## Corpus Check
- 105 files · ~52,623 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 5 file(s) not represented in the graph (top: (none) 2, .nuspec 1, .acf 1)

## Summary
- 1814 nodes · 4956 edges · 96 communities (83 shown, 13 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 186 edges (avg confidence: 0.84)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `862e8e4a`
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
- src/startup.rs
- view_model.rs
- restart_manager.rs
- runner.rs
- context.rs
- worker/mod.rs
- icon.rs
- startup/registry.rs
- tests/engine.rs
- QueueEvent
- chocolatey.rs
- StartupError
- theme.rs
- sort.rs
- FileSystem
- runtime.rs
- RunnerError
- CommandError
- ProviderError
- RegistryValueKind
- tests/junk.rs
- uninstall.rs
- table.rs
- Consent
- recycle.rs
- show
- BcuApp
- Architecture
- settings.rs
- runtime.rs
- bcu-core/src/lib.rs
- tasks.rs
- safety/mod.rs
- GuiCommand
- icons.rs
- RestorePointService
- serialize
- wizard_ui.rs
- InstallerType
- src/msi.rs
- util.rs
- FileSystem
- ExitStatus
- AppProvider
- StartupListing
- ConfidenceLevel
- FakeLauncher
- app.rs
- safety/registry.rs
- filters.rs
- QueueItemStatus
- persist.rs
- RealFileSystem
- queue.rs
- .extract_display_icon
- export.rs
- QueueControl
- IconCache
- WizardStep
- AppSourceLabel
- Win32Elevation
- QueueSummary
- StartupSource
- image_from_icon
- Context
- regedit.rs
- ElevationError
- ExitKind
- IconResult
- NoSleep
- missing_file_is_unchecked_and_is_not_cached_as_invalid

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
- `remaining_path_conflict()` --calls--> `paths_overlap()`  [INFERRED]
  crates/bcu-core/src/safety/shared.rs → crates/bcu-core/src/util.rs
- `finalize()` --references--> `RegistryKey`  [INFERRED]
  crates/bcu-core/src/junk/mod.rs → crates/bcu-core/src/ports.rs
- `registry_candidate()` --references--> `RegistryKey`  [INFERRED]
  crates/bcu-core/src/junk/mod.rs → crates/bcu-core/src/ports.rs
- `hive()` --references--> `RegistryHive`  [INFERRED]
  crates/bcu-core/src/junk/mod.rs → crates/bcu-core/src/ports.rs
- `has_executable_work()` --references--> `AppEntry`  [EXTRACTED]
  crates/bcu-core/src/runner/queue.rs → crates/bcu-core/src/model.rs

## Import Cycles
- 1-file cycle: `crates/bcu-gui/src/state/settings.rs -> crates/bcu-gui/src/state/settings.rs`
- 1-file cycle: `crates/bcu-gui/src/state/view_model.rs -> crates/bcu-gui/src/state/view_model.rs`
- 1-file cycle: `crates/bcu-gui/src/state/wizard.rs -> crates/bcu-gui/src/state/wizard.rs`
- 1-file cycle: `crates/bcu-gui/src/worker/icons.rs -> crates/bcu-gui/src/worker/icons.rs`
- 1-file cycle: `crates/bcu-core/src/test_support.rs -> crates/bcu-core/src/test_support.rs`
- 1-file cycle: `crates/bcu-win32/src/regedit.rs -> crates/bcu-win32/src/regedit.rs`
- 1-file cycle: `crates/bcu-win32/src/icon.rs -> crates/bcu-win32/src/icon.rs`
- 1-file cycle: `crates/bcu-gui/src/state/sort.rs -> crates/bcu-gui/src/state/sort.rs`
- 1-file cycle: `crates/bcu-gui/src/state/filters.rs -> crates/bcu-gui/src/state/filters.rs`
- 1-file cycle: `crates/bcu-cli/src/commands/list.rs -> crates/bcu-cli/src/commands/list.rs`
- 2-file cycle: `crates/bcu-core/src/model.rs -> crates/bcu-core/src/ports.rs -> crates/bcu-core/src/model.rs`
- 2-file cycle: `crates/bcu-core/src/lib.rs -> crates/bcu-core/src/paths.rs -> crates/bcu-core/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/lib.rs -> crates/bcu-core/src/startup.rs -> crates/bcu-core/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/scoop.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/winget.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/registry.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/steam.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/command.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/command.rs`
- 2-file cycle: `crates/bcu-core/src/heuristics.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/heuristics.rs`
- 2-file cycle: `crates/bcu-core/src/providers/chocolatey.rs -> crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/chocolatey.rs`

## Communities (96 total, 13 thin omitted)

### Community 0 - "junk/mod.rs"
Cohesion: 0.09
Nodes (30): cleaned(), CleanupResult, CleanupStatus, Cleaned, DryRun, Failed, Recycled, Skipped (+22 more)

### Community 1 - "providers/msi.rs"
Cohesion: 0.25
Nodes (10): MsiProduct, MsiProductSource, FakeProducts, maps_product_with_uninstall_strings(), MsiAppProvider, MsiProduct, normalize_product_code(), product_to_entry() (+2 more)

### Community 2 - "providers/appx.rs"
Cohesion: 0.30
Nodes (10): AppxPackageInfo, AppxPackageSource, AppxAppProvider, FakePackages, falls_back_for_resource_display_names(), includes_frameworks_when_requested(), maps_package(), package() (+2 more)

### Community 3 - "steam.rs"
Cohesion: 0.13
Nodes (20): accepts_v1_library_folders(), discovers_apps_across_libraries(), looks_like_windows_path(), manifest_entry(), missing_root_is_not_an_error(), parse_library_folders(), parses_fixture_manifest(), skips_not_fully_installed_apps() (+12 more)

### Community 5 - "dedupe.rs"
Cohesion: 0.14
Nodes (24): app(), dedupe(), does_not_merge_different_publishers(), fill(), find_braced_guid(), identity_merge_requires_publisher_and_version(), installer_priority(), is_braced_guid() (+16 more)

### Community 6 - "bcu-win32/src/signature.rs"
Cohesion: 0.10
Nodes (3): classifies_trust_statuses(), classify(), verify_file()

### Community 7 - "RunnerError"
Cohesion: 0.10
Nodes (11): ProcessOutcome, Exited, TimedOut, RunningProcess, launch(), OwnedHandle, resolve_program(), resolves_bare_executable_from_system32() (+3 more)

### Community 8 - "src/registry.rs"
Cohesion: 0.06
Nodes (20): registry_error(), decode_value(), decodes_multi_string(), decodes_string_and_trims_terminator(), expand_environment(), hive_handle(), multi_string(), open_key_with_access() (+12 more)

### Community 9 - "orphan.rs"
Cohesion: 0.23
Nodes (16): compact_name(), GENERIC_DIRECTORIES, is_generic_directory(), is_generic_name_token(), matches_known_name(), name_tokens(), only_scans_two_levels_for_executables(), OrphanScanner (+8 more)

### Community 10 - "FileSystem"
Cohesion: 0.13
Nodes (9): discovers_apps_from_custom_root(), ignores_apps_without_current_directory(), missing_root_is_not_an_error(), ScoopAppProvider, discovers_portable_packages(), missing_root_is_not_an_error(), portable_id(), strips_only_hex_hash_suffixes() (+1 more)

### Community 11 - "providers/registry.rs"
Cohesion: 0.20
Nodes (19): exports_utf16_reg_with_defaults_and_types(), helper_string_value_is_available(), entry_from_values(), expands_install_location(), flags_system_components(), is_system_component(), maps_typical_entry(), provider() (+11 more)

### Community 12 - "RegistryKey"
Cohesion: 0.13
Nodes (9): RegistryError, RegistryKey, RegistryValue, MockRegistry, string_value(), MockRegistry, TestRegistryWriter, open_key() (+1 more)

### Community 13 - "backup.rs"
Cohesion: 0.14
Nodes (19): BackupEntry, BackupManifest, encode_reg(), escape_string(), expand_string_is_exported_as_hex_two(), export_tree(), hex_bytes(), hex_utf16() (+11 more)

### Community 14 - "SystemPaths"
Cohesion: 0.18
Nodes (14): is_publisher_parent(), SystemPaths, critical_roots(), is_drive_root(), protected_path_reason(), shared_runtime_segment(), SHARED_RUNTIME_SEGMENTS, shortcut_reason() (+6 more)

### Community 15 - "Shared"
Cohesion: 0.29
Nodes (8): command_for(), lock(), QueueResult, run_one(), run_parallel(), run_process(), Shared, wait_before_retry()

### Community 16 - "heuristics.rs"
Cohesion: 0.06
Nodes (46): CommandArgument, Quoted, Raw, CommandSpec, empty_input_has_no_program(), extension_boundary(), falls_back_to_extension_boundary_without_filesystem(), fs_with() (+38 more)

### Community 18 - "manifest.json"
Cohesion: 0.50
Nodes (3): description, homepage, version

### Community 20 - "WizardState"
Cohesion: 0.10
Nodes (11): app(), backup_off_keeps_registry_candidates(), finished_event_sets_summary(), is_selectable(), leftover_scan_inputs(), leftover_scan_only_uses_successful_apps(), manual_and_bad_candidates_are_not_selectable(), result() (+3 more)

### Community 22 - "bcu-core"
Cohesion: 0.83
Nodes (4): bcu-cli, bcu-core, bcu-gui, bcu-win32

### Community 23 - "src/startup.rs"
Cohesion: 0.29
Nodes (6): dry_run_never_calls_the_store(), entry(), finds_ids_case_insensitively_and_maps_access_denied(), lists_sorted_and_dedupes_preferring_enabled(), MemoryStore, toggles_and_deletes_only_when_needed()

### Community 24 - "view_model.rs"
Cohesion: 0.10
Nodes (11): source_label(), app(), AppListModel, diagnostics_narrow_the_table(), hides_system_components_by_default(), model(), notes_participate_in_search(), search_matches_name_and_terms() (+3 more)

### Community 25 - "restart_manager.rs"
Cohesion: 0.09
Nodes (8): TaskMemGuard, collect_dir(), collect_lock_candidates(), MAX_DEPTH, MAX_FILES, missing_path_has_no_locking_processes(), RmSession, terminating_invalid_pid_returns_error()

### Community 26 - "runner.rs"
Cohesion: 0.45
Nodes (17): appx_package_is_removed_by_full_name(), base_options(), Exit, deps(), dry_run_spawns_nothing(), interactive_cancel_is_not_retried(), locking_process_is_terminated_when_allowed(), missing_uninstaller_is_skipped() (+9 more)

### Community 27 - "context.rs"
Cohesion: 0.11
Nodes (11): overlays_redirected_known_folders(), reports_failed_known_folders_and_keeps_fallback(), KnownFolder, Desktop, Documents, StartupCommon, StartupUser, KnownFolderError (+3 more)

### Community 28 - "worker/mod.rs"
Cohesion: 0.19
Nodes (21): CleanupContext, emit(), finish_startup_mutation(), GuiEvent, AppsLoaded, CleanupFailed, CleanupFinished, CleanupStarted (+13 more)

### Community 29 - "icon.rs"
Cohesion: 0.09
Nodes (7): converts_bgra_and_mask_alpha(), IconSpec, keeps_commas_inside_paths(), keeps_real_alpha(), parse_icon_spec(), parses_signed_indices_and_quotes(), rgba_from_bgra()

### Community 30 - "startup/registry.rs"
Cohesion: 0.15
Nodes (20): RegistryHive, Hkcu, Hklm, RegistryView, Native32, Native64, delete_raw_value(), read_raw_value() (+12 more)

### Community 31 - "tests/engine.rs"
Cohesion: 0.14
Nodes (13): CertificateStatus, Invalid, Unchecked, Unsigned, Valid, CountingVerifier, FixedProvider, merges_duplicate_provider_results() (+5 more)

### Community 32 - "QueueEvent"
Cohesion: 0.15
Nodes (13): QueueEvent, AppAwaitingKillConsent, AppFinished, AppKillingProcesses, AppRetrying, AppSkipped, AppStarted, Finished (+5 more)

### Community 33 - "chocolatey.rs"
Cohesion: 0.33
Nodes (6): ChocolateyAppProvider, discovers_package_from_nuspec(), extracts_simple_tags(), falls_back_to_directory_name_without_nuspec_fields(), ignores_directories_without_nuspec(), xml_tag()

### Community 34 - "StartupError"
Cohesion: 0.12
Nodes (14): StartupEntry, StartupError, command_for(), disable_enable_and_delete_round_trip(), DISABLED_SUFFIX, folders(), io_error(), lists_enabled_and_disabled_files() (+6 more)

### Community 35 - "theme.rs"
Cohesion: 0.25
Nodes (11): accent(), apply(), danger(), muted(), palette(), success(), warning(), certificate_color() (+3 more)

### Community 36 - "sort.rs"
Cohesion: 0.14
Nodes (22): certificate_rank(), compare(), name_key(), none_sizes_sort_last(), note(), optional_text(), optional_value(), quiet_rank() (+14 more)

### Community 37 - "FileSystem"
Cohesion: 0.19
Nodes (25): JunkFailure, app(), appdata_candidates_match_app_and_publisher_children(), collect(), collect_appdata(), collect_shortcuts(), collect_tasks(), local_appdata_programs_is_scanned() (+17 more)

### Community 38 - "runtime.rs"
Cohesion: 0.14
Nodes (11): StartupManager, StartupStore, Win32AppxRemover, Win32AppxPackages, Win32MsiProducts, Win32ProcessLauncher, Win32Registry, Win32RegistryWriter (+3 more)

### Community 39 - "RunnerError"
Cohesion: 0.10
Nodes (13): LockingProcess, RunnerError, Appx, Launch, Locks, Message, Restore, Terminate (+5 more)

### Community 40 - "CommandError"
Cohesion: 0.23
Nodes (12): run(), run(), run(), mutate(), run(), print_text_summary(), resolve_targets(), run() (+4 more)

### Community 42 - "RegistryValueKind"
Cohesion: 0.25
Nodes (8): RegistryValueKind, Binary, Dword, ExpandString, MultiString, Other, Qword, String

### Community 43 - "tests/junk.rs"
Cohesion: 0.12
Nodes (15): RegistryData, Binary, Dword, MultiString, Qword, String, app(), backup_failure_aborts_with_zero_deletions() (+7 more)

### Community 44 - "uninstall.rs"
Cohesion: 0.16
Nodes (16): app(), can_run_noninteractive(), job_statuses(), junk_partition(), junk_partition_accepts_dry_run_only_in_dry_run(), junk_partition_keeps_only_completed_uninstalls(), noninteractive_allows_appx_without_quiet_string(), print_progress() (+8 more)

### Community 45 - "table.rs"
Cohesion: 0.13
Nodes (8): architecture_label(), installer_label(), empty_hint(), show(), show_delete_confirm(), StartupUiState, icon_cell(), name_cell()

### Community 46 - "Consent"
Cohesion: 0.40
Nodes (5): Consent, Aborted, Allowed, Skipped, TimedOut

### Community 47 - "recycle.rs"
Cohesion: 0.06
Nodes (16): DeleteMode, Permanent, RecycleBin, RemoveError, RemoveOutcome, PermanentlyDeleted, Recycled, ShortcutError (+8 more)

### Community 48 - "show"
Cohesion: 0.24
Nodes (12): format_date(), RowAction, CopyCommand, EditNote, OpenInstallDir, OpenRegedit, SelectOnly, Sort (+4 more)

### Community 50 - "Architecture"
Cohesion: 0.14
Nodes (7): Architecture, Arm64, Neutral, X64, X86, map_architecture(), package_info()

### Community 51 - "settings.rs"
Cohesion: 0.19
Nodes (16): corrupt_file_uses_defaults_with_warning(), future_version_uses_defaults(), load_state(), LoadOutcome, missing_file_uses_defaults(), PersistedState, round_trips_state(), save_state() (+8 more)

### Community 52 - "runtime.rs"
Cohesion: 0.10
Nodes (13): CleanupEngine, CleanupOptions, JunkScanner, resolve_steam_root(), FileRemover, FileWriter, RealFileWriter, RegistryReader (+5 more)

### Community 53 - "bcu-core/src/lib.rs"
Cohesion: 0.32
Nodes (8): AppxRemover, ProcessControl, ProcessLauncher, Sleeper, SystemSleeper, RunnerDeps, UninstallOptions, UninstallQueue

### Community 54 - "tasks.rs"
Cohesion: 0.10
Nodes (35): with_sta(), Win32Error, Io, Message, Windows, collect_tasks(), connect(), decode_xml_entities() (+27 more)

### Community 55 - "safety/mod.rs"
Cohesion: 0.13
Nodes (21): app(), engine(), install_location_is_very_good(), PathRole, AppDataDirectory, InstallDirectory, Other, PublisherDirectory (+13 more)

### Community 56 - "GuiCommand"
Cohesion: 0.14
Nodes (13): options_map_to_core_options(), WizardOptions, GuiCommand, Cleanup, DeleteStartup, LoadStartup, OpenInstallDir, OpenRegedit (+5 more)

### Community 57 - "icons.rs"
Cohesion: 0.21
Nodes (11): excludes_generic_launchers(), falls_back_to_quoted_uninstaller(), first_program(), handles_unquoted_exe_with_arguments(), icon_spec_for(), IconRequest, Load, Shutdown (+3 more)

### Community 58 - "RestorePointService"
Cohesion: 0.16
Nodes (3): RestorePointError, RestorePointService, Win32RestorePoint

### Community 59 - "serialize"
Cohesion: 0.23
Nodes (10): StartupArgs, StartupCommand, Delete, Disable, Enable, List, StartupListArgs, StartupMutateArgs (+2 more)

### Community 60 - "wizard_ui.rs"
Cohesion: 0.20
Nodes (15): format_size(), formats_sizes(), quiet_label(), badge(), cleanup_status_label(), status_label(), app_warnings(), done() (+7 more)

### Community 61 - "InstallerType"
Cohesion: 0.08
Nodes (25): parse_source(), AppSource, AppX, Chocolatey, Msi, Orphaned, Registry, Scoop (+17 more)

### Community 62 - "src/msi.rs"
Cohesion: 0.20
Nodes (5): is_hidden_system_component(), product_info(), read_product(), to_wide(), wide_until_nul()

### Community 63 - "util.rs"
Cohesion: 0.23
Nodes (9): expands_known_and_unknown_variables(), extracts_quoted_and_unquoted_exe_paths(), normalizes_paths(), parse_install_date(), parses_both_date_forms(), paths_overlap(), stable_hash(), stable_id() (+1 more)

### Community 64 - "FileSystem"
Cohesion: 0.20
Nodes (5): directory_size(), walk_size(), FileSystem, contains_reparse_point(), walk_for_reparse()

### Community 65 - "ExitStatus"
Cohesion: 0.16
Nodes (10): ListArgs, formats_human_readable_sizes(), human_size(), source_name(), ExitStatus, Failure, Partial, Reboot (+2 more)

### Community 66 - "AppProvider"
Cohesion: 0.30
Nodes (6): DiscoveryEngine, DiscoveryOptions, InstallerHeuristics, AppProvider, SignatureVerifier, SignatureVerification

### Community 68 - "StartupListing"
Cohesion: 0.24
Nodes (5): StartupFailure, StartupListing, merge(), failure(), TaskStartup

### Community 69 - "ConfidenceLevel"
Cohesion: 0.10
Nodes (16): Cli, Command, Export, List, ScanJunk, Startup, Uninstall, parse_confidence() (+8 more)

### Community 70 - "FakeLauncher"
Cohesion: 0.17
Nodes (5): Behavior, Timeout, FakeLauncher, FakeProcess, FakeRestore

### Community 71 - "app.rs"
Cohesion: 0.20
Nodes (3): StatusMessage, NoteEditor, show()

### Community 72 - "safety/registry.rs"
Cohesion: 0.16
Nodes (17): blocks_only_generic_names(), generic_registry_reason(), GENERIC_TOKENS, generic_tokens_only(), is_generic_only(), RegistryRole, AppKey, Other (+9 more)

### Community 73 - "filters.rs"
Cohesion: 0.20
Nodes (10): AppEntry, DiscoveryReport, ProviderFailure, app(), appx_without_command_is_not_invalid(), defaults_hide_system_but_show_categories(), diagnostic_filters_narrow(), Filters (+2 more)

### Community 74 - "QueueItemStatus"
Cohesion: 0.18
Nodes (10): QueueItemStatus, Cancelled, DryRun, Failed, Pending, RebootRequired, Running, Skipped (+2 more)

### Community 75 - "persist.rs"
Cohesion: 0.23
Nodes (4): PersistMessage, Save, Shutdown, PersistService

### Community 76 - "RealFileSystem"
Cohesion: 0.11
Nodes (4): DirEntryInfo, RealFileSystem, strip_verbatim_prefix(), AlwaysExists

### Community 77 - "queue.rs"
Cohesion: 0.16
Nodes (9): QueueResult, CONSENT_POLL, dry_run_result(), finish_result(), has_executable_work(), POLL_INTERVAL, result_for(), run_appx() (+1 more)

### Community 78 - ".extract_display_icon"
Cohesion: 0.27
Nodes (6): extract_icon(), is_ico(), load_ico(), OwnedIcon, wide(), Win32IconExtractor

### Community 79 - "export.rs"
Cohesion: 0.18
Nodes (10): ExportArgs, csv_bytes(), CSV_HEADER, path_text(), run(), installer_name(), escape(), escapes_commas_quotes_and_newlines() (+2 more)

### Community 80 - "QueueControl"
Cohesion: 0.27
Nodes (6): QueueControl, Abort, AllowKill, SkipApp, SkipCurrent, QueueEvents

### Community 81 - "IconCache"
Cohesion: 0.32
Nodes (4): IconCache, IconSlot, Failed, Ready

### Community 82 - "WizardStep"
Cohesion: 0.33
Nodes (6): WizardStep, Done, Leftovers, Options, Review, Running

### Community 84 - "Win32Elevation"
Cohesion: 0.36
Nodes (3): elevation_check_does_not_panic(), OwnedHandle, Win32Elevation

### Community 87 - "StartupSource"
Cohesion: 0.17
Nodes (8): StartupScope, Machine, User, StartupSource, Run, RunOnce, ScheduledTask, StartupFolder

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
- **197 isolated node(s):** `AppDataDirectory`, `AppRegistryKey`, `DesktopShortcut`, `InstallDirectory`, `PublisherDirectory` (+192 more)
  These have ≤1 connection - possible missing edges. (Counts symbols only; 555 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **13 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppEntry` connect `filters.rs` to `junk/mod.rs`, `providers/msi.rs`, `providers/appx.rs`, `steam.rs`, `dedupe.rs`, `orphan.rs`, `FileSystem`, `providers/registry.rs`, `RegistryKey`, `SystemPaths`, `Shared`, `heuristics.rs`, `WizardState`, `view_model.rs`, `runner.rs`, `worker/mod.rs`, `tests/engine.rs`, `chocolatey.rs`, `sort.rs`, `FileSystem`, `CommandError`, `ProviderError`, `tests/junk.rs`, `uninstall.rs`, `table.rs`, `Architecture`, `runtime.rs`, `bcu-core/src/lib.rs`, `safety/mod.rs`, `icons.rs`, `wizard_ui.rs`, `InstallerType`, `AppProvider`, `safety/registry.rs`, `queue.rs`, `QueueSummary`?**
  _High betweenness centrality (0.207) - this node is a cross-community bridge._
- **Are the 2 inferred relationships involving `RegistryKey` (e.g. with `finalize()` and `registry_candidate()`) actually correct?**
  _`RegistryKey` has 2 INFERRED edges - model-reasoned connections that need verification._
- **What connects `AppDataDirectory`, `AppRegistryKey`, `DesktopShortcut` to the rest of the system?**
  _197 weakly-connected nodes found - possible missing edges._
- **Should `junk/mod.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.08974358974358974 - nodes in this community are weakly interconnected._
- **Why does `RegistryKey` connect `RegistryKey` to `junk/mod.rs`, `FileSystem`, `safety/registry.rs`, `filters.rs`, `src/registry.rs`, `providers/registry.rs`, `uninstall.rs`, `backup.rs`, `SystemPaths`, `tests/junk.rs`, `runtime.rs`, `bcu-core/src/lib.rs`, `safety/mod.rs`, `src/msi.rs`, `regedit.rs`, `context.rs`, `startup/registry.rs`?**
  _High betweenness centrality (0.048) - this node is a cross-community bridge._
- **Should `steam.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13109243697478992 - nodes in this community are weakly interconnected._
- **Why does `QueueItemStatus` connect `QueueItemStatus` to `theme.rs`, `uninstall.rs`, `queue.rs`, `QueueControl`, `WizardState`, `bcu-core/src/lib.rs`, `QueueSummary`, `runner.rs`, `wizard_ui.rs`?**
  _High betweenness centrality (0.043) - this node is a cross-community bridge._