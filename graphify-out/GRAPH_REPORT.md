# Graph Report - bcu-rs  (2026-12-07)

## Corpus Check
- 112 files · ~75,626 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 10 file(s) not represented in the graph (top: (none) 4, .toml 1, .manifest 1)

## Summary
- 1975 nodes · 5295 edges · 99 communities (83 shown, 16 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 221 edges (avg confidence: 0.84)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `22e4a1af`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- junk/mod.rs
- runner/mod.rs
- deps
- steam.rs
- elevation.rs
- dedupe.rs
- RunnerError
- src/registry.rs
- orphan.rs
- QueueItemStatus
- providers/registry.rs
- RegistryKey
- backup.rs
- SystemPaths
- queue.rs
- heuristics.rs
- job.rs
- manifest.json
- opencode.json
- WizardState
- bcu-core
- src/startup.rs
- view_model.rs
- restart_manager.rs
- RegistryError
- context.rs
- worker/mod.rs
- icon.rs
- startup/registry.rs
- FileSystem
- QueueEvent
- AppProvider
- StartupError
- theme.rs
- sort.rs
- FileSystem
- with
- CommandError
- cleanup.rs
- ci.yml
- src/appx.rs
- uninstall.rs
- GuiCommand
- Consent
- recycle.rs
- table.rs
- BcuApp
- ProviderError
- ActiveQueue
- tests/junk.rs
- Command
- tasks.rs
- AppEntry
- commands/startup.rs
- icons.rs
- RestorePointService
- ElevationService
- wizard_ui.rs
- InstallerType
- src/msi.rs
- junk/registry.rs
- ui/mod.rs
- CertificateStatus
- GuiCommand
- with_sta
- StartupListing
- ConfidenceLevel
- Context
- QuietSupport
- safety/registry.rs
- filters.rs
- settings.rs
- StepState
- RealFileSystem
- providers/appx.rs
- .extract_display_icon
- export.rs
- AppSource
- IconResult
- known_folders.rs
- AppSourceLabel
- bcu-core/src/lib.rs
- ports.rs
- steam.rs
- image_from_icon
- chocolatey.rs
- ExitStatus
- ElevationError
- persist.rs
- regedit.rs
- make-icon.ps1
- bcu-cli/build.rs
- bcu-gui/build.rs
- .backup_root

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
- `hive()` --references--> `RegistryHive`  [INFERRED]
  crates/bcu-core/src/junk/mod.rs → crates/bcu-core/src/ports.rs
- `finalize()` --references--> `RegistryKey`  [INFERRED]
  crates/bcu-core/src/junk/mod.rs → crates/bcu-core/src/ports.rs
- `registry_candidate()` --references--> `RegistryKey`  [INFERRED]
  crates/bcu-core/src/junk/mod.rs → crates/bcu-core/src/ports.rs
- `string_value()` --references--> `RegistryValue`  [EXTRACTED]
  crates/bcu-core/src/test_support.rs → crates/bcu-core/src/ports.rs

## Import Cycles
- 1-file cycle: `crates/bcu-win32/src/regedit.rs -> crates/bcu-win32/src/regedit.rs`
- 1-file cycle: `crates/bcu-core/src/test_support.rs -> crates/bcu-core/src/test_support.rs`
- 1-file cycle: `crates/bcu-gui/src/state/settings.rs -> crates/bcu-gui/src/state/settings.rs`
- 1-file cycle: `crates/bcu-gui/src/state/view_model.rs -> crates/bcu-gui/src/state/view_model.rs`
- 1-file cycle: `crates/bcu-gui/src/state/wizard.rs -> crates/bcu-gui/src/state/wizard.rs`
- 1-file cycle: `crates/bcu-gui/src/worker/icons.rs -> crates/bcu-gui/src/worker/icons.rs`
- 1-file cycle: `crates/bcu-gui/src/ui/wizard_ui.rs -> crates/bcu-gui/src/ui/wizard_ui.rs`
- 1-file cycle: `crates/bcu-gui/src/state/sort.rs -> crates/bcu-gui/src/state/sort.rs`
- 1-file cycle: `crates/bcu-cli/src/commands/list.rs -> crates/bcu-cli/src/commands/list.rs`
- 1-file cycle: `crates/bcu-win32/src/icon.rs -> crates/bcu-win32/src/icon.rs`
- 1-file cycle: `crates/bcu-gui/src/state/filters.rs -> crates/bcu-gui/src/state/filters.rs`
- 2-file cycle: `crates/bcu-core/src/model.rs -> crates/bcu-core/src/ports.rs -> crates/bcu-core/src/model.rs`
- 2-file cycle: `crates/bcu-core/src/junk/backup.rs -> crates/bcu-core/src/junk/mod.rs -> crates/bcu-core/src/junk/backup.rs`
- 2-file cycle: `crates/bcu-core/src/lib.rs -> crates/bcu-core/src/startup.rs -> crates/bcu-core/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/lib.rs -> crates/bcu-core/src/paths.rs -> crates/bcu-core/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/command.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/command.rs`
- 2-file cycle: `crates/bcu-core/src/heuristics.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/heuristics.rs`
- 2-file cycle: `crates/bcu-core/src/providers/chocolatey.rs -> crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/chocolatey.rs`
- 2-file cycle: `crates/bcu-win32/src/startup/folder.rs -> crates/bcu-win32/src/startup/mod.rs -> crates/bcu-win32/src/startup/folder.rs`
- 2-file cycle: `crates/bcu-core/src/providers/appx.rs -> crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/appx.rs`

## Communities (99 total, 16 thin omitted)

### Community 0 - "junk/mod.rs"
Cohesion: 0.11
Nodes (22): directory_size(), display_for(), finalize(), hive(), JunkScanner, merge(), reference_key(), registry_candidate() (+14 more)

### Community 1 - "runner/mod.rs"
Cohesion: 0.14
Nodes (12): AppxRemover, LockingProcess, ProcessControl, ProcessLauncher, Sleeper, SystemSleeper, RunnerDeps, FakeAppx (+4 more)

### Community 2 - "deps"
Cohesion: 0.37
Nodes (19): appx_package_is_removed_by_full_name(), base_options(), Behavior, Exit, Timeout, deps(), dry_run_spawns_nothing(), interactive_cancel_is_not_retried() (+11 more)

### Community 3 - "steam.rs"
Cohesion: 0.22
Nodes (10): object_get(), parse(), Parser, parses_bare_root_and_escapes(), parses_v1_library_folders(), parses_v2_library_folders_with_comments(), VdfError, VdfValue (+2 more)

### Community 5 - "dedupe.rs"
Cohesion: 0.19
Nodes (17): app(), dedupe(), does_not_merge_different_publishers(), fill(), find_braced_guid(), identity_merge_requires_publisher_and_version(), installer_priority(), is_braced_guid() (+9 more)

### Community 7 - "RunnerError"
Cohesion: 0.07
Nodes (22): CommandSpec, ProcessOutcome, Exited, TimedOut, RunnerError, Appx, Launch, Locks (+14 more)

### Community 8 - "src/registry.rs"
Cohesion: 0.05
Nodes (17): RegistryData, Binary, Dword, MultiString, Qword, String, decode_value(), decodes_multi_string() (+9 more)

### Community 9 - "orphan.rs"
Cohesion: 0.22
Nodes (17): compact_name(), GENERIC_DIRECTORIES, is_generic_directory(), is_generic_name_token(), matches_known_name(), name_tokens(), only_scans_two_levels_for_executables(), OrphanScanner (+9 more)

### Community 10 - "QueueItemStatus"
Cohesion: 0.17
Nodes (10): QueueItemStatus, Cancelled, DryRun, Failed, Pending, RebootRequired, Running, Skipped (+2 more)

### Community 11 - "providers/registry.rs"
Cohesion: 0.17
Nodes (21): exports_utf16_reg_with_defaults_and_types(), helper_string_value_is_available(), entry_from_values(), expands_install_location(), flags_system_components(), is_system_component(), maps_typical_entry(), provider() (+13 more)

### Community 12 - "RegistryKey"
Cohesion: 0.17
Nodes (4): RegistryKey, RegistryValue, MockRegistry, MockRegistry

### Community 13 - "backup.rs"
Cohesion: 0.11
Nodes (25): BackupEntry, BackupManifest, encode_reg(), escape_string(), expand_string_is_exported_as_hex_two(), export_tree(), hex_bytes(), hex_utf16() (+17 more)

### Community 14 - "SystemPaths"
Cohesion: 0.17
Nodes (15): is_publisher_parent(), target_belongs_to(), SystemPaths, contains_reparse_point(), critical_roots(), is_drive_root(), protected_path_reason(), shared_runtime_segment() (+7 more)

### Community 15 - "queue.rs"
Cohesion: 0.11
Nodes (25): QueueResult, classify_exit(), command_for(), CONSENT_POLL, dry_run_result(), ExitKind, Cancelled, Reboot (+17 more)

### Community 16 - "heuristics.rs"
Cohesion: 0.06
Nodes (45): CommandArgument, Quoted, Raw, empty_input_has_no_program(), extension_boundary(), falls_back_to_extension_boundary_without_filesystem(), fs_with(), keeps_whole_existing_unquoted_path() (+37 more)

### Community 18 - "manifest.json"
Cohesion: 0.50
Nodes (3): description, homepage, version

### Community 20 - "WizardState"
Cohesion: 0.09
Nodes (13): app(), backup_off_keeps_registry_candidates(), finished_event_sets_summary(), is_selectable(), leftover_scan_inputs(), leftover_scan_only_uses_successful_apps(), manual_and_bad_candidates_are_not_selectable(), options_map_to_core_options() (+5 more)

### Community 22 - "bcu-core"
Cohesion: 0.83
Nodes (4): bcu-cli, bcu-core, bcu-gui, bcu-win32

### Community 23 - "src/startup.rs"
Cohesion: 0.18
Nodes (9): dry_run_never_calls_the_store(), entry(), finds_ids_case_insensitively_and_maps_access_denied(), lists_sorted_and_dedupes_preferring_enabled(), MemoryStore, StartupEntry, StartupManager, StartupStore (+1 more)

### Community 24 - "view_model.rs"
Cohesion: 0.14
Nodes (7): AppListModel, diagnostics_narrow_the_table(), hides_system_components_by_default(), model(), notes_participate_in_search(), search_matches_name_and_terms(), sorting_and_selection_survive_refresh()

### Community 25 - "restart_manager.rs"
Cohesion: 0.11
Nodes (8): collect_dir(), collect_lock_candidates(), MAX_DEPTH, MAX_FILES, missing_path_has_no_locking_processes(), RmSession, terminating_invalid_pid_returns_error(), Win32ProcessControl

### Community 26 - "RegistryError"
Cohesion: 0.18
Nodes (14): RegistryError, registry_error(), delete_raw_value(), hive_handle(), open_key(), open_key_with_access(), OwnedHkey, RawRegistryValue (+6 more)

### Community 27 - "context.rs"
Cohesion: 0.17
Nodes (11): overlays_redirected_known_folders(), reports_failed_known_folders_and_keeps_fallback(), KnownFolder, Desktop, Documents, StartupCommon, StartupUser, KnownFolderError (+3 more)

### Community 28 - "worker/mod.rs"
Cohesion: 0.13
Nodes (22): CleanupContext, emit(), finish_startup_mutation(), GuiEvent, AppsLoaded, CleanupFailed, CleanupFinished, CleanupStarted (+14 more)

### Community 29 - "icon.rs"
Cohesion: 0.09
Nodes (7): converts_bgra_and_mask_alpha(), IconSpec, keeps_commas_inside_paths(), keeps_real_alpha(), parse_icon_spec(), parses_signed_indices_and_quotes(), rgba_from_bgra()

### Community 30 - "startup/registry.rs"
Cohesion: 0.11
Nodes (19): StartupScope, Machine, User, StartupSource, Run, RunOnce, ScheduledTask, StartupFolder (+11 more)

### Community 31 - "FileSystem"
Cohesion: 0.18
Nodes (9): SignatureVerifier, SignatureVerification, CountingVerifier, FixedProvider, merges_duplicate_provider_results(), orphan_pass_excludes_claimed_locations(), reports_provider_failure_without_losing_other_results(), sorts_by_display_name_then_id() (+1 more)

### Community 32 - "QueueEvent"
Cohesion: 0.11
Nodes (19): QueueControl, Abort, AllowKill, SkipApp, SkipCurrent, QueueEvent, AppAwaitingKillConsent, AppFinished (+11 more)

### Community 33 - "AppProvider"
Cohesion: 0.14
Nodes (11): AppProvider, discovers_apps_from_custom_root(), ignores_apps_without_current_directory(), missing_root_is_not_an_error(), ScoopAppProvider, SteamAppProvider, discovers_portable_packages(), missing_root_is_not_an_error() (+3 more)

### Community 34 - "StartupError"
Cohesion: 0.20
Nodes (11): StartupError, command_for(), disable_enable_and_delete_round_trip(), DISABLED_SUFFIX, folders(), io_error(), lists_enabled_and_disabled_files(), rejects_path_traversal() (+3 more)

### Community 35 - "theme.rs"
Cohesion: 0.15
Nodes (23): accent(), accent_fill(), apply(), assert_contrast(), channel(), contrast(), danger(), DARK (+15 more)

### Community 36 - "sort.rs"
Cohesion: 0.12
Nodes (23): app(), certificate_rank(), compare(), name_key(), none_sizes_sort_last(), note(), optional_text(), optional_value() (+15 more)

### Community 37 - "FileSystem"
Cohesion: 0.17
Nodes (16): JunkFailure, app(), appdata_candidates_match_app_and_publisher_children(), collect(), collect_appdata(), collect_shortcuts(), collect_tasks(), local_appdata_programs_is_scanned() (+8 more)

### Community 39 - "with"
Cohesion: 0.06
Nodes (39): env, CARGO_TERM_COLOR, GH_TOKEN, os, target, jobs, package, quality (+31 more)

### Community 40 - "CommandError"
Cohesion: 0.22
Nodes (12): ScanJunkArgs, run(), run(), run(), list(), print_text_summary(), resolve_targets(), run() (+4 more)

### Community 41 - "cleanup.rs"
Cohesion: 0.16
Nodes (10): cleaned(), CleanupEngine, CleanupOptions, CleanupResult, failed(), skip(), JunkCandidate, FileRemover (+2 more)

### Community 42 - "ci.yml"
Cohesion: 0.10
Nodes (22): runs-on, steps, env, CARGO_TERM_COLOR, jobs, arm64-check, quality, name (+14 more)

### Community 43 - "src/appx.rs"
Cohesion: 0.13
Nodes (6): appx_error(), map_architecture(), package_info(), Win32AppxRemover, Win32AppxPackages, initialize_mta()

### Community 44 - "uninstall.rs"
Cohesion: 0.15
Nodes (17): app(), can_run_noninteractive(), job_statuses(), junk_partition(), junk_partition_accepts_dry_run_only_in_dry_run(), junk_partition_keeps_only_completed_uninstalls(), noninteractive_allows_appx_without_quiet_string(), print_progress() (+9 more)

### Community 45 - "GuiCommand"
Cohesion: 0.18
Nodes (7): semibold(), semibold_family(), empty_hint(), scope_label(), show(), show_delete_confirm(), StartupUiState

### Community 46 - "Consent"
Cohesion: 0.40
Nodes (5): Consent, Aborted, Allowed, Skipped, TimedOut

### Community 47 - "recycle.rs"
Cohesion: 0.05
Nodes (19): DeleteMode, Permanent, RecycleBin, RemoveError, RemoveOutcome, PermanentlyDeleted, Recycled, ShortcutError (+11 more)

### Community 48 - "table.rs"
Cohesion: 0.11
Nodes (18): architecture_label(), installer_label(), quiet_label(), certificate_tone(), quiet_tone(), mono(), name_cell(), RowAction (+10 more)

### Community 50 - "ProviderError"
Cohesion: 0.18
Nodes (11): ProviderError, MsiProduct, MsiProductSource, FakeProducts, maps_product_with_uninstall_strings(), MsiAppProvider, MsiProduct, normalize_product_code() (+3 more)

### Community 52 - "tests/junk.rs"
Cohesion: 0.09
Nodes (19): FileWriter, RegistryValueKind, Binary, Dword, ExpandString, MultiString, Other, Qword (+11 more)

### Community 53 - "Command"
Cohesion: 0.16
Nodes (11): Command, Export, List, ScanJunk, Startup, Uninstall, ListArgs, UninstallArgs (+3 more)

### Community 54 - "tasks.rs"
Cohesion: 0.11
Nodes (29): Win32Error, Io, Message, Windows, decode_xml_entities(), decodes_numeric_entities(), folder_folders(), folder_get_task() (+21 more)

### Community 55 - "AppEntry"
Cohesion: 0.13
Nodes (24): AppEntry, app(), engine(), install_location_is_very_good(), PathRole, AppDataDirectory, InstallDirectory, Other (+16 more)

### Community 56 - "commands/startup.rs"
Cohesion: 0.18
Nodes (11): StartupArgs, StartupCommand, Delete, Disable, Enable, List, StartupListArgs, StartupMutateArgs (+3 more)

### Community 57 - "icons.rs"
Cohesion: 0.21
Nodes (11): excludes_generic_launchers(), falls_back_to_quoted_uninstaller(), first_program(), handles_unquoted_exe_with_arguments(), icon_spec_for(), IconRequest, Load, Shutdown (+3 more)

### Community 58 - "RestorePointService"
Cohesion: 0.14
Nodes (4): RestorePointError, RestorePointService, FakeRestore, Win32RestorePoint

### Community 59 - "ElevationService"
Cohesion: 0.29
Nodes (4): elevation_check_does_not_panic(), OwnedHandle, run_as(), Win32Elevation

### Community 60 - "wizard_ui.rs"
Cohesion: 0.13
Nodes (31): format_size(), WizardStep, Done, Leftovers, Options, Review, Running, danger_button() (+23 more)

### Community 61 - "InstallerType"
Cohesion: 0.14
Nodes (14): InstallerType, AppX, Burn, Chocolatey, InnoSetup, InstallShield, Msi, Nsis (+6 more)

### Community 62 - "src/msi.rs"
Cohesion: 0.15
Nodes (8): is_hidden_system_component(), product_info(), read_product(), to_wide(), wide_until_nul(), Win32MsiProducts, reads_real_registry_value(), Win32Registry

### Community 63 - "junk/registry.rs"
Cohesion: 0.14
Nodes (18): app(), collect(), collect_app_keys(), collect_services(), finds_exact_uninstall_and_publisher_app_keys(), finds_services_pointing_inside_install_location(), ScannedRegistry, resolve_steam_root() (+10 more)

### Community 64 - "ui/mod.rs"
Cohesion: 0.10
Nodes (23): CleanupStatus, Cleaned, DryRun, Failed, Recycled, Skipped, badge(), card_frame() (+15 more)

### Community 65 - "CertificateStatus"
Cohesion: 0.16
Nodes (11): CertificateStatus, Invalid, Unchecked, Unsigned, Valid, certificate_label(), classifies_trust_statuses(), classify() (+3 more)

### Community 66 - "GuiCommand"
Cohesion: 0.17
Nodes (12): GuiCommand, Cleanup, DeleteStartup, LoadStartup, OpenInstallDir, OpenRegedit, QueueControl, Rescan (+4 more)

### Community 67 - "with_sta"
Cohesion: 0.17
Nodes (7): with_sta(), collect_tasks(), connect(), folder_delete_task(), service_get_folder(), split_task_path(), splits_root_and_nested_task_paths()

### Community 68 - "StartupListing"
Cohesion: 0.27
Nodes (7): StartupFailure, StartupListing, merge(), Win32StartupStore, RegistryStartup, failure(), TaskStartup

### Community 69 - "ConfidenceLevel"
Cohesion: 0.25
Nodes (6): parse_confidence(), ConfidenceLevel, Bad, Good, Questionable, VeryGood

### Community 70 - "Context"
Cohesion: 0.22
Nodes (3): Cli, Context, main()

### Community 71 - "QuietSupport"
Cohesion: 0.33
Nodes (7): merge_quiet_support(), quiet_support_rank(), QuietSupport, Supported, Uncertain, Unknown, Unsupported

### Community 72 - "safety/registry.rs"
Cohesion: 0.18
Nodes (17): blocks_only_generic_names(), generic_registry_reason(), GENERIC_TOKENS, generic_tokens_only(), is_generic_only(), RegistryRole, AppKey, Other (+9 more)

### Community 73 - "filters.rs"
Cohesion: 0.31
Nodes (6): app(), appx_without_command_is_not_invalid(), defaults_hide_system_but_show_categories(), diagnostic_filters_narrow(), Filters, invalid_uninstaller()

### Community 74 - "settings.rs"
Cohesion: 0.17
Nodes (16): corrupt_file_uses_defaults_with_warning(), future_version_uses_defaults(), load_state(), LoadOutcome, missing_file_uses_defaults(), PersistedState, round_trips_state(), save_state() (+8 more)

### Community 75 - "StepState"
Cohesion: 0.50
Nodes (4): StepState, Complete, Current, Upcoming

### Community 76 - "RealFileSystem"
Cohesion: 0.12
Nodes (4): DirEntryInfo, RealFileSystem, strip_verbatim_prefix(), AlwaysExists

### Community 77 - "providers/appx.rs"
Cohesion: 0.30
Nodes (10): AppxPackageInfo, AppxPackageSource, AppxAppProvider, FakePackages, falls_back_for_resource_display_names(), includes_frameworks_when_requested(), maps_package(), package() (+2 more)

### Community 78 - ".extract_display_icon"
Cohesion: 0.47
Nodes (4): extract_icon(), load_ico(), OwnedIcon, wide()

### Community 79 - "export.rs"
Cohesion: 0.23
Nodes (10): ExportArgs, csv_bytes(), CSV_HEADER, path_text(), run(), installer_name(), escape(), escapes_commas_quotes_and_newlines() (+2 more)

### Community 80 - "AppSource"
Cohesion: 0.12
Nodes (16): parse_source(), AppSource, AppX, Chocolatey, Msi, Orphaned, Registry, Scoop (+8 more)

### Community 81 - "IconResult"
Cohesion: 0.18
Nodes (8): icon_cell(), IconCache, IconResult, Failed, Loaded, IconSlot, Failed, Ready

### Community 84 - "bcu-core/src/lib.rs"
Cohesion: 0.25
Nodes (6): DiscoveryEngine, DiscoveryOptions, InstallerHeuristics, DiscoveryReport, ProviderFailure, RealFileWriter

### Community 86 - "ports.rs"
Cohesion: 0.22
Nodes (5): Architecture, Arm64, Neutral, X64, X86

### Community 87 - "steam.rs"
Cohesion: 0.26
Nodes (9): accepts_v1_library_folders(), discovers_apps_across_libraries(), looks_like_windows_path(), manifest_entry(), missing_root_is_not_an_error(), parse_library_folders(), parses_fixture_manifest(), skips_not_fully_installed_apps() (+1 more)

### Community 88 - "image_from_icon"
Cohesion: 0.24
Nodes (6): IconImage, image_from_icon(), is_ico(), OwnedBitmap, OwnedDc, read_pixels()

### Community 89 - "chocolatey.rs"
Cohesion: 0.33
Nodes (6): ChocolateyAppProvider, discovers_package_from_nuspec(), extracts_simple_tags(), falls_back_to_directory_name_without_nuspec_fields(), ignores_directories_without_nuspec(), xml_tag()

### Community 90 - "ExitStatus"
Cohesion: 0.20
Nodes (6): ExitStatus, Failure, Partial, Reboot, Success, Usage

### Community 91 - "ElevationError"
Cohesion: 0.29
Nodes (5): ElevationError, Cancelled, ExitCode, Failed, ElevationService

### Community 92 - "persist.rs"
Cohesion: 0.29
Nodes (4): PersistMessage, Save, Shutdown, PersistService

### Community 93 - "regedit.rs"
Cohesion: 0.43
Nodes (4): builds_full_last_key_path(), includes_wow6432node_for_32_bit_views(), last_key_path(), open_regedit_at()

## Knowledge Gaps
- **207 isolated node(s):** `Hklm`, `Hkcu`, `Native64`, `Native32`, `String` (+202 more)
  These have ≤1 connection - possible missing edges. (Counts symbols only; 615 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **16 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppEntry` connect `AppEntry` to `junk/mod.rs`, `deps`, `dedupe.rs`, `orphan.rs`, `providers/registry.rs`, `RegistryKey`, `SystemPaths`, `queue.rs`, `heuristics.rs`, `WizardState`, `view_model.rs`, `worker/mod.rs`, `FileSystem`, `AppProvider`, `sort.rs`, `FileSystem`, `CommandError`, `cleanup.rs`, `uninstall.rs`, `table.rs`, `ProviderError`, `ActiveQueue`, `tests/junk.rs`, `icons.rs`, `wizard_ui.rs`, `InstallerType`, `junk/registry.rs`, `CertificateStatus`, `QuietSupport`, `safety/registry.rs`, `filters.rs`, `providers/appx.rs`, `AppSource`, `IconResult`, `bcu-core/src/lib.rs`, `ports.rs`, `steam.rs`, `chocolatey.rs`?**
  _High betweenness centrality (0.187) - this node is a cross-community bridge._
- **Are the 2 inferred relationships involving `RegistryKey` (e.g. with `finalize()` and `registry_candidate()`) actually correct?**
  _`RegistryKey` has 2 INFERRED edges - model-reasoned connections that need verification._
- **What connects `Hklm`, `Hkcu`, `Native64` to the rest of the system?**
  _207 weakly-connected nodes found - possible missing edges._
- **Should `junk/mod.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.10837438423645321 - nodes in this community are weakly interconnected._
- **Why does `BcuApp` connect `BcuApp` to `GuiCommand`, `settings.rs`, `GuiCommand`, `wizard_ui.rs`, `worker/mod.rs`, `IconResult`, `bcu-core/src/lib.rs`, `WizardState`, `view_model.rs`, `icons.rs`, `persist.rs`?**
  _High betweenness centrality (0.048) - this node is a cross-community bridge._
- **Should `runner/mod.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13768115942028986 - nodes in this community are weakly interconnected._
- **Why does `AppSource` connect `AppSource` to `deps`, `dedupe.rs`, `orphan.rs`, `providers/registry.rs`, `SystemPaths`, `queue.rs`, `heuristics.rs`, `WizardState`, `FileSystem`, `AppProvider`, `sort.rs`, `FileSystem`, `ProviderError`, `tests/junk.rs`, `Command`, `AppEntry`, `commands/startup.rs`, `icons.rs`, `junk/registry.rs`, `safety/registry.rs`, `filters.rs`, `providers/appx.rs`, `bcu-core/src/lib.rs`, `ports.rs`, `steam.rs`, `chocolatey.rs`?**
  _High betweenness centrality (0.047) - this node is a cross-community bridge._