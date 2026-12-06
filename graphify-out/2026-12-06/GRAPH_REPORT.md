# Graph Report - bcu-rs  (2026-12-06)

## Corpus Check
- 84 files · ~41,144 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 5 file(s) not represented in the graph (top: (none) 2, .nuspec 1, .acf 1)

## Summary
- 1406 nodes · 3843 edges · 76 communities (62 shown, 14 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 136 edges (avg confidence: 0.84)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `3fcb1ba1`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- junk/mod.rs
- providers/msi.rs
- providers/appx.rs
- steam.rs
- dedupe.rs
- bcu-win32/src/signature.rs
- RunnerError
- src/registry.rs
- orphan.rs
- providers/mod.rs
- providers/registry.rs
- RegistryKey
- backup.rs
- SystemPaths
- Shared
- heuristics.rs
- job.rs
- manifest.json
- opencode.json
- ConfidenceLevel
- bcu-core
- StartupEntry
- bcu-gui
- restart_manager.rs
- AppEntry
- KnownFolder
- DirEntryInfo
- QueueItemStatus
- junk/registry.rs
- tests/engine.rs
- QueueEvent
- chocolatey.rs
- CertificateStatus
- Win32Elevation
- events.rs
- FileSystem
- ElevationError
- path
- FileSystem
- appx_remover.rs
- RegistryValue
- shortcut.rs
- uninstall.rs
- RegistryHive
- Consent
- recycle.rs
- junk.rs
- src/msi.rs
- ProviderError
- cleanup.rs
- runner.rs
- ports.rs
- tasks.rs
- safety/mod.rs
- context.rs
- deps
- RestorePointService
- Win32Error
- CleanupStatus
- src/process.rs
- CommandError
- startup/registry.rs
- Command
- InstallerType
- .delete
- export.rs
- AppSource
- Context
- ExitStatus
- safety/registry.rs
- RealFileSystem
- QueueResult

## God Nodes (most connected - your core abstractions)
1. `AppEntry` - 113 edges
2. `FileSystem` - 69 edges
3. `RegistryKey` - 62 edges
4. `Win32Error` - 41 edges
5. `RegistryError` - 39 edges
6. `AppSource` - 38 edges
7. `Context` - 37 edges
8. `SystemPaths` - 35 edges
9. `RunnerError` - 35 edges
10. `RegistryReader` - 33 edges

## Surprising Connections (you probably didn't know these)
- `remaining_path_conflict()` --calls--> `paths_overlap()`  [INFERRED]
  crates/bcu-core/src/safety/shared.rs → crates/bcu-core/src/util.rs
- `parse_source()` --references--> `AppSource`  [EXTRACTED]
  crates/bcu-cli/src/cli.rs → crates/bcu-core/src/model.rs
- `csv_bytes()` --calls--> `installer_name()`  [INFERRED]
  crates/bcu-cli/src/commands/export.rs → crates/bcu-cli/src/commands/mod.rs
- `hive()` --references--> `RegistryHive`  [INFERRED]
  crates/bcu-core/src/junk/mod.rs → crates/bcu-core/src/ports.rs
- `finalize()` --references--> `RegistryKey`  [INFERRED]
  crates/bcu-core/src/junk/mod.rs → crates/bcu-core/src/ports.rs

## Import Cycles
- 1-file cycle: `crates/bcu-core/src/test_support.rs -> crates/bcu-core/src/test_support.rs`
- 2-file cycle: `crates/bcu-core/src/model.rs -> crates/bcu-core/src/ports.rs -> crates/bcu-core/src/model.rs`
- 2-file cycle: `crates/bcu-win32/src/startup/mod.rs -> crates/bcu-win32/src/startup/registry.rs -> crates/bcu-win32/src/startup/mod.rs`
- 2-file cycle: `crates/bcu-win32/src/startup/mod.rs -> crates/bcu-win32/src/startup/tasks.rs -> crates/bcu-win32/src/startup/mod.rs`
- 2-file cycle: `crates/bcu-core/src/command.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/command.rs`
- 2-file cycle: `crates/bcu-core/src/lib.rs -> crates/bcu-core/src/paths.rs -> crates/bcu-core/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/lib.rs -> crates/bcu-core/src/startup.rs -> crates/bcu-core/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/heuristics.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/heuristics.rs`
- 2-file cycle: `crates/bcu-core/src/junk/backup.rs -> crates/bcu-core/src/junk/mod.rs -> crates/bcu-core/src/junk/backup.rs`
- 2-file cycle: `crates/bcu-core/src/providers/chocolatey.rs -> crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/chocolatey.rs`
- 2-file cycle: `crates/bcu-win32/src/startup/folder.rs -> crates/bcu-win32/src/startup/mod.rs -> crates/bcu-win32/src/startup/folder.rs`
- 2-file cycle: `crates/bcu-core/src/providers/appx.rs -> crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/appx.rs`
- 2-file cycle: `crates/bcu-win32/src/elevation.rs -> crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/elevation.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/process.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/recycle.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/registry.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/restart_manager.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/signature.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/msi.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/winget.rs -> crates/bcu-core/src/providers/mod.rs`

## Communities (76 total, 14 thin omitted)

### Community 0 - "junk/mod.rs"
Cohesion: 0.11
Nodes (22): directory_size(), display_for(), finalize(), hive(), JunkScanner, merge(), reference_key(), registry_candidate() (+14 more)

### Community 1 - "providers/msi.rs"
Cohesion: 0.23
Nodes (10): MsiProduct, MsiProductSource, FakeProducts, maps_product_with_uninstall_strings(), MsiAppProvider, MsiProduct, normalize_product_code(), product_to_entry() (+2 more)

### Community 2 - "providers/appx.rs"
Cohesion: 0.30
Nodes (10): AppxPackageInfo, AppxPackageSource, AppxAppProvider, FakePackages, falls_back_for_resource_display_names(), includes_frameworks_when_requested(), maps_package(), package() (+2 more)

### Community 3 - "steam.rs"
Cohesion: 0.14
Nodes (19): accepts_v1_library_folders(), discovers_apps_across_libraries(), looks_like_windows_path(), manifest_entry(), missing_root_is_not_an_error(), parse_library_folders(), parses_fixture_manifest(), skips_not_fully_installed_apps() (+11 more)

### Community 5 - "dedupe.rs"
Cohesion: 0.14
Nodes (24): app(), dedupe(), does_not_merge_different_publishers(), fill(), find_braced_guid(), identity_merge_requires_publisher_and_version(), installer_priority(), is_braced_guid() (+16 more)

### Community 7 - "RunnerError"
Cohesion: 0.09
Nodes (16): ProcessOutcome, Exited, TimedOut, RunnerError, Appx, Launch, Locks, Message (+8 more)

### Community 8 - "src/registry.rs"
Cohesion: 0.06
Nodes (10): decode_value(), decodes_multi_string(), decodes_string_and_trims_terminator(), expand_environment(), multi_string(), split_key_path(), splits_only_direct_child_paths(), unknown_value_type_becomes_binary() (+2 more)

### Community 9 - "orphan.rs"
Cohesion: 0.33
Nodes (10): GENERIC_DIRECTORIES, is_generic_directory(), only_scans_two_levels_for_executables(), OrphanScanner, paths_overlap(), reports_unclaimed_directories_with_executables(), scanner(), skips_claimed_paths_and_their_children() (+2 more)

### Community 10 - "providers/mod.rs"
Cohesion: 0.16
Nodes (9): discovers_apps_from_custom_root(), ignores_apps_without_current_directory(), missing_root_is_not_an_error(), ScoopAppProvider, discovers_portable_packages(), missing_root_is_not_an_error(), portable_id(), strips_only_hex_hash_suffixes() (+1 more)

### Community 11 - "providers/registry.rs"
Cohesion: 0.20
Nodes (19): exports_utf16_reg_with_defaults_and_types(), helper_string_value_is_available(), entry_from_values(), expands_install_location(), flags_system_components(), is_system_component(), maps_typical_entry(), provider() (+11 more)

### Community 12 - "RegistryKey"
Cohesion: 0.13
Nodes (8): RegistryError, RegistryKey, RegistryValue, MockRegistry, MockRegistry, open_key(), reads_real_registry_value(), Win32Registry

### Community 13 - "backup.rs"
Cohesion: 0.14
Nodes (18): BackupEntry, BackupManifest, encode_reg(), escape_string(), expand_string_is_exported_as_hex_two(), export_tree(), hex_bytes(), hex_utf16() (+10 more)

### Community 14 - "SystemPaths"
Cohesion: 0.17
Nodes (16): is_publisher_parent(), target_belongs_to(), SystemPaths, critical_roots(), is_drive_root(), protected_path_reason(), shared_runtime_segment(), SHARED_RUNTIME_SEGMENTS (+8 more)

### Community 15 - "Shared"
Cohesion: 0.33
Nodes (8): finish_result(), lock(), run_appx(), run_one(), run_parallel(), run_process(), Shared, wait_before_retry()

### Community 16 - "heuristics.rs"
Cohesion: 0.06
Nodes (46): CommandArgument, Quoted, Raw, empty_input_has_no_program(), extension_boundary(), falls_back_to_extension_boundary_without_filesystem(), fs_with(), keeps_whole_existing_unquoted_path() (+38 more)

### Community 18 - "manifest.json"
Cohesion: 0.50
Nodes (3): description, homepage, version

### Community 20 - "ConfidenceLevel"
Cohesion: 0.13
Nodes (9): Cli, parse_confidence(), parse_source(), main(), ConfidenceLevel, Bad, Good, Questionable (+1 more)

### Community 22 - "bcu-core"
Cohesion: 1.00
Nodes (3): bcu-cli, bcu-core, bcu-win32

### Community 23 - "StartupEntry"
Cohesion: 0.07
Nodes (32): dry_run_never_calls_the_store(), entry(), finds_ids_case_insensitively_and_maps_access_denied(), lists_sorted_and_dedupes_preferring_enabled(), MemoryStore, StartupEntry, StartupError, StartupFailure (+24 more)

### Community 25 - "restart_manager.rs"
Cohesion: 0.11
Nodes (8): collect_dir(), collect_lock_candidates(), MAX_DEPTH, MAX_FILES, missing_path_has_no_locking_processes(), RmSession, terminating_invalid_pid_returns_error(), Win32ProcessControl

### Community 26 - "AppEntry"
Cohesion: 0.12
Nodes (11): CommandSpec, classify_exit(), command_for(), CONSENT_POLL, ExitKind, Cancelled, Reboot, Retryable (+3 more)

### Community 27 - "KnownFolder"
Cohesion: 0.09
Nodes (12): overlays_redirected_known_folders(), reports_failed_known_folders_and_keeps_fallback(), KnownFolder, Desktop, Documents, StartupCommon, StartupUser, KnownFolderError (+4 more)

### Community 29 - "QueueItemStatus"
Cohesion: 0.16
Nodes (13): QueueItemStatus, Cancelled, DryRun, Failed, Pending, RebootRequired, Running, Skipped (+5 more)

### Community 30 - "junk/registry.rs"
Cohesion: 0.15
Nodes (19): JunkFailure, app(), collect(), collect_app_keys(), collect_services(), finds_exact_uninstall_and_publisher_app_keys(), finds_services_pointing_inside_install_location(), ScannedRegistry (+11 more)

### Community 31 - "tests/engine.rs"
Cohesion: 0.15
Nodes (12): DiscoveryEngine, DiscoveryOptions, AppProvider, SignatureVerifier, SignatureVerification, CountingVerifier, FixedProvider, merges_duplicate_provider_results() (+4 more)

### Community 32 - "QueueEvent"
Cohesion: 0.15
Nodes (13): QueueEvent, AppAwaitingKillConsent, AppFinished, AppKillingProcesses, AppRetrying, AppSkipped, AppStarted, Finished (+5 more)

### Community 33 - "chocolatey.rs"
Cohesion: 0.33
Nodes (6): ChocolateyAppProvider, discovers_package_from_nuspec(), extracts_simple_tags(), falls_back_to_directory_name_without_nuspec_fields(), ignores_directories_without_nuspec(), xml_tag()

### Community 34 - "CertificateStatus"
Cohesion: 0.24
Nodes (8): CertificateStatus, Invalid, Unchecked, Unsigned, Valid, classifies_trust_statuses(), classify(), verify_file()

### Community 35 - "Win32Elevation"
Cohesion: 0.24
Nodes (5): elevation_check_does_not_panic(), OwnedHandle, quote_argument(), quotes_only_when_needed(), Win32Elevation

### Community 36 - "events.rs"
Cohesion: 0.31
Nodes (6): QueueControl, Abort, AllowKill, SkipApp, SkipCurrent, QueueEvents

### Community 37 - "FileSystem"
Cohesion: 0.28
Nodes (15): app(), appdata_candidates_match_app_and_publisher_children(), collect(), collect_appdata(), collect_shortcuts(), collect_tasks(), local_appdata_programs_is_scanned(), name_variants() (+7 more)

### Community 38 - "ElevationError"
Cohesion: 0.29
Nodes (5): ElevationError, Cancelled, ExitCode, Failed, ElevationService

### Community 39 - "path"
Cohesion: 0.25
Nodes (9): blocks_only_generic_names(), generic_registry_reason(), GENERIC_TOKENS, generic_tokens_only(), is_generic_only(), RegistryRole, AppKey, Other (+1 more)

### Community 40 - "FileSystem"
Cohesion: 0.11
Nodes (15): FileSystem, SteamAppProvider, PathRole, AppDataDirectory, InstallDirectory, Other, PublisherDirectory, Shortcut (+7 more)

### Community 42 - "RegistryValue"
Cohesion: 0.10
Nodes (15): RegistryData, Binary, Dword, MultiString, Qword, String, RegistryValueKind, Binary (+7 more)

### Community 43 - "shortcut.rs"
Cohesion: 0.11
Nodes (7): ShortcutError, TestShortcuts, with_sta(), resolve_sta(), to_shortcut_error(), to_wide(), Win32ShortcutResolver

### Community 44 - "uninstall.rs"
Cohesion: 0.14
Nodes (22): UninstallArgs, app(), can_run_noninteractive(), job_statuses(), junk_partition(), junk_partition_accepts_dry_run_only_in_dry_run(), junk_partition_keeps_only_completed_uninstalls(), noninteractive_allows_appx_without_quiet_string() (+14 more)

### Community 45 - "RegistryHive"
Cohesion: 0.15
Nodes (19): view_tag(), RegistryHive, Hkcu, Hklm, RegistryView, Native32, Native64, registry_error() (+11 more)

### Community 46 - "Consent"
Cohesion: 0.40
Nodes (5): Consent, Aborted, Allowed, Skipped, TimedOut

### Community 47 - "recycle.rs"
Cohesion: 0.10
Nodes (13): DeleteMode, Permanent, RecycleBin, RemoveError, RemoveOutcome, PermanentlyDeleted, Recycled, TestRemover (+5 more)

### Community 48 - "junk.rs"
Cohesion: 0.17
Nodes (10): FileWriter, app(), backup_failure_aborts_with_zero_deletions(), cleanup_writes_utf16_backup_before_deleting(), empty_publisher_folder_is_reported(), FailingWriter, fixture(), MemoryWriter (+2 more)

### Community 49 - "src/msi.rs"
Cohesion: 0.18
Nodes (5): product_info(), read_product(), to_wide(), wide_until_nul(), Win32MsiProducts

### Community 50 - "ProviderError"
Cohesion: 0.11
Nodes (11): ProviderError, Architecture, Arm64, Neutral, X64, X86, appx_error(), map_architecture() (+3 more)

### Community 51 - "cleanup.rs"
Cohesion: 0.26
Nodes (11): cleaned(), CleanupEngine, CleanupOptions, CleanupResult, failed(), skip(), JunkCandidate, resolve_steam_root() (+3 more)

### Community 52 - "runner.rs"
Cohesion: 0.16
Nodes (12): AppxRemover, LockingProcess, ProcessControl, ProcessLauncher, Sleeper, SystemSleeper, RunnerDeps, UninstallOptions (+4 more)

### Community 54 - "tasks.rs"
Cohesion: 0.14
Nodes (18): decode_xml_entities(), decodes_numeric_entities(), identifies_microsoft_folder(), ignores_non_startup_tasks(), is_microsoft_path(), is_startup_task(), MAX_DEPTH, MAX_ITEMS (+10 more)

### Community 55 - "safety/mod.rs"
Cohesion: 0.25
Nodes (10): AppEntry, app(), engine(), install_location_is_very_good(), SafetyAssessment, SafetyEngine, SafetyEngine<'a>, shared_install_location_is_blocked() (+2 more)

### Community 57 - "deps"
Cohesion: 0.39
Nodes (17): appx_package_is_removed_by_full_name(), base_options(), Exit, deps(), dry_run_spawns_nothing(), interactive_cancel_is_not_retried(), locking_process_is_terminated_when_allowed(), missing_uninstaller_is_skipped() (+9 more)

### Community 58 - "RestorePointService"
Cohesion: 0.14
Nodes (4): RestorePointError, RestorePointService, FakeRestore, Win32RestorePoint

### Community 59 - "Win32Error"
Cohesion: 0.24
Nodes (10): Win32Error, Io, Message, Windows, folder_folders(), folder_tasks(), get_folder(), startup_error() (+2 more)

### Community 61 - "CleanupStatus"
Cohesion: 0.33
Nodes (6): CleanupStatus, Cleaned, DryRun, Failed, Recycled, Skipped

### Community 62 - "src/process.rs"
Cohesion: 0.12
Nodes (8): launch(), OwnedHandle, resolve_program(), resolves_bare_executable_from_system32(), runs_process_and_reports_exit_code(), wide(), Win32ProcessLauncher, Win32RunningProcess

### Community 63 - "CommandError"
Cohesion: 0.17
Nodes (15): StartupArgs, StartupCommand, Delete, Disable, Enable, List, StartupListArgs, StartupMutateArgs (+7 more)

### Community 64 - "startup/registry.rs"
Cohesion: 0.22
Nodes (12): finds_location_by_entry_label(), Location, location_for(), locations(), missing_key(), quarantine_path(), quarantine_paths_are_separate(), registry_locations_are_unique_and_stable() (+4 more)

### Community 65 - "Command"
Cohesion: 0.20
Nodes (11): Command, Export, List, ScanJunk, Startup, Uninstall, ListArgs, run() (+3 more)

### Community 66 - "InstallerType"
Cohesion: 0.14
Nodes (14): InstallerType, AppX, Burn, Chocolatey, InnoSetup, InstallShield, Msi, Nsis (+6 more)

### Community 67 - ".delete"
Cohesion: 0.20
Nodes (9): collect_tasks(), connect(), failure(), folder_delete_task(), folder_get_task(), service_get_folder(), split_task_path(), splits_root_and_nested_task_paths() (+1 more)

### Community 68 - "export.rs"
Cohesion: 0.27
Nodes (9): ExportArgs, csv_bytes(), CSV_HEADER, path_text(), run(), escape(), escapes_commas_quotes_and_newlines(), joins_fields() (+1 more)

### Community 69 - "AppSource"
Cohesion: 0.18
Nodes (10): AppSource, AppX, Chocolatey, Msi, Orphaned, Registry, Scoop, Steam (+2 more)

### Community 70 - "Context"
Cohesion: 0.27
Nodes (3): ScanJunkArgs, run(), Context

### Community 71 - "ExitStatus"
Cohesion: 0.20
Nodes (6): ExitStatus, Failure, Partial, Reboot, Success, Usage

### Community 72 - "safety/registry.rs"
Cohesion: 0.42
Nodes (8): allows_only_the_exact_uninstall_key(), app(), blocks_critical_hives_and_windows_subtrees(), normalize_registry_path(), PROTECTED_PREFIXES, protected_registry_reason(), publisher_only_app_key_is_blocked(), UNINSTALL_ROOTS

## Knowledge Gaps
- **157 isolated node(s):** `List`, `Uninstall`, `ScanJunk`, `Startup`, `Export` (+152 more)
  These have ≤1 connection - possible missing edges. (Counts symbols only; 456 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **14 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppEntry` connect `safety/mod.rs` to `junk/mod.rs`, `providers/msi.rs`, `providers/appx.rs`, `steam.rs`, `dedupe.rs`, `orphan.rs`, `providers/mod.rs`, `providers/registry.rs`, `RegistryKey`, `SystemPaths`, `Shared`, `heuristics.rs`, `AppEntry`, `QueueItemStatus`, `junk/registry.rs`, `tests/engine.rs`, `chocolatey.rs`, `CertificateStatus`, `FileSystem`, `FileSystem`, `uninstall.rs`, `junk.rs`, `ProviderError`, `cleanup.rs`, `runner.rs`, `ports.rs`, `deps`, `InstallerType`, `AppSource`, `safety/registry.rs`?**
  _High betweenness centrality (0.161) - this node is a cross-community bridge._
- **Are the 2 inferred relationships involving `RegistryKey` (e.g. with `finalize()` and `registry_candidate()`) actually correct?**
  _`RegistryKey` has 2 INFERRED edges - model-reasoned connections that need verification._
- **What connects `List`, `Uninstall`, `ScanJunk` to the rest of the system?**
  _157 weakly-connected nodes found - possible missing edges._
- **Should `junk/mod.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.10837438423645321 - nodes in this community are weakly interconnected._
- **Why does `FileSystem` connect `FileSystem` to `junk/mod.rs`, `steam.rs`, `orphan.rs`, `providers/mod.rs`, `SystemPaths`, `heuristics.rs`, `AppEntry`, `DirEntryInfo`, `tests/engine.rs`, `chocolatey.rs`, `FileSystem`, `RegistryValue`, `cleanup.rs`, `runner.rs`, `ports.rs`, `safety/mod.rs`, `context.rs`, `Context`, `RealFileSystem`?**
  _High betweenness centrality (0.070) - this node is a cross-community bridge._
- **Should `steam.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13636363636363635 - nodes in this community are weakly interconnected._
- **Why does `RegistryKey` connect `RegistryKey` to `junk/mod.rs`, `startup/registry.rs`, `path`, `safety/registry.rs`, `FileSystem`, `RegistryValue`, `providers/registry.rs`, `src/registry.rs`, `backup.rs`, `RegistryHive`, `SystemPaths`, `junk.rs`, `cleanup.rs`, `ports.rs`, `safety/mod.rs`, `KnownFolder`, `junk/registry.rs`?**
  _High betweenness centrality (0.062) - this node is a cross-community bridge._