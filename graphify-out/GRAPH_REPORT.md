# Graph Report - bcu-rs  (2026-12-06)

## Corpus Check
- 84 files · ~41,780 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 5 file(s) not represented in the graph (top: (none) 2, .nuspec 1, .acf 1)

## Summary
- 1434 nodes · 3886 edges · 69 communities (58 shown, 11 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 141 edges (avg confidence: 0.84)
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
- elevation.rs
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
- InMemoryFileSystem
- QueueItemStatus
- util.rs
- tests/engine.rs
- QueueEvent
- chocolatey.rs
- known_folders.rs
- FakeLauncher
- events.rs
- FileSystem
- QueueResult
- super
- PathRole
- ProviderError
- RegistryValue
- shortcut.rs
- uninstall.rs
- QueueSummary
- Consent
- recycle.rs
- junk.rs
- src/msi.rs
- ProviderError
- cleanup.rs
- runner.rs
- tasks.rs
- safety/mod.rs
- deps
- RestorePointService
- CommandError
- Command
- .delete
- export.rs
- Context
- ExitStatus
- safety/registry.rs
- RealFileSystem
- QueueResult

## God Nodes (most connected - your core abstractions)
1. `AppEntry` - 113 edges
2. `FileSystem` - 69 edges
3. `RegistryKey` - 61 edges
4. `Win32Error` - 41 edges
5. `RegistryError` - 39 edges
6. `AppSource` - 38 edges
7. `Context` - 37 edges
8. `SystemPaths` - 35 edges
9. `RunnerError` - 35 edges
10. `RegistryReader` - 34 edges

## Surprising Connections (you probably didn't know these)
- `parse_source()` --references--> `AppSource`  [EXTRACTED]
  crates/bcu-cli/src/cli.rs → crates/bcu-core/src/model.rs
- `run()` --calls--> `installer_name()`  [INFERRED]
  crates/bcu-cli/src/commands/list.rs → crates/bcu-cli/src/commands/mod.rs
- `hive()` --references--> `RegistryHive`  [INFERRED]
  crates/bcu-core/src/junk/mod.rs → crates/bcu-core/src/ports.rs
- `finalize()` --references--> `RegistryKey`  [INFERRED]
  crates/bcu-core/src/junk/mod.rs → crates/bcu-core/src/ports.rs
- `registry_candidate()` --references--> `RegistryKey`  [INFERRED]
  crates/bcu-core/src/junk/mod.rs → crates/bcu-core/src/ports.rs

## Import Cycles
- 1-file cycle: `crates/bcu-cli/src/commands/list.rs -> crates/bcu-cli/src/commands/list.rs`
- 1-file cycle: `crates/bcu-core/src/test_support.rs -> crates/bcu-core/src/test_support.rs`
- 2-file cycle: `crates/bcu-core/src/model.rs -> crates/bcu-core/src/ports.rs -> crates/bcu-core/src/model.rs`
- 2-file cycle: `crates/bcu-core/src/heuristics.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/heuristics.rs`
- 2-file cycle: `crates/bcu-core/src/lib.rs -> crates/bcu-core/src/paths.rs -> crates/bcu-core/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/lib.rs -> crates/bcu-core/src/startup.rs -> crates/bcu-core/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/junk/backup.rs -> crates/bcu-core/src/junk/mod.rs -> crates/bcu-core/src/junk/backup.rs`
- 2-file cycle: `crates/bcu-core/src/command.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/command.rs`
- 2-file cycle: `crates/bcu-core/src/providers/chocolatey.rs -> crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/chocolatey.rs`
- 2-file cycle: `crates/bcu-win32/src/startup/folder.rs -> crates/bcu-win32/src/startup/mod.rs -> crates/bcu-win32/src/startup/folder.rs`
- 2-file cycle: `crates/bcu-core/src/providers/appx.rs -> crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/appx.rs`
- 2-file cycle: `crates/bcu-win32/src/elevation.rs -> crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/elevation.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/scoop.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/winget.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/registry.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/steam.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/registry.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/restart_manager.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/recycle.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/signature.rs -> crates/bcu-win32/src/lib.rs`

## Communities (69 total, 11 thin omitted)

### Community 0 - "junk/mod.rs"
Cohesion: 0.10
Nodes (28): finalize(), hive(), merge(), reference_key(), registry_candidate(), JunkFailure, JunkKind, AppDataDirectory (+20 more)

### Community 1 - "providers/msi.rs"
Cohesion: 0.23
Nodes (10): MsiProduct, MsiProductSource, FakeProducts, maps_product_with_uninstall_strings(), MsiAppProvider, MsiProduct, normalize_product_code(), product_to_entry() (+2 more)

### Community 2 - "providers/appx.rs"
Cohesion: 0.30
Nodes (10): AppxPackageInfo, AppxPackageSource, AppxAppProvider, FakePackages, falls_back_for_resource_display_names(), includes_frameworks_when_requested(), maps_package(), package() (+2 more)

### Community 3 - "steam.rs"
Cohesion: 0.13
Nodes (20): accepts_v1_library_folders(), discovers_apps_across_libraries(), looks_like_windows_path(), manifest_entry(), missing_root_is_not_an_error(), parse_library_folders(), parses_fixture_manifest(), skips_not_fully_installed_apps() (+12 more)

### Community 4 - "elevation.rs"
Cohesion: 0.08
Nodes (10): ElevationError, Cancelled, ExitCode, Failed, ElevationService, elevation_check_does_not_panic(), OwnedHandle, quote_argument() (+2 more)

### Community 5 - "dedupe.rs"
Cohesion: 0.06
Nodes (48): app(), dedupe(), does_not_merge_different_publishers(), fill(), find_braced_guid(), identity_merge_requires_publisher_and_version(), installer_priority(), is_braced_guid() (+40 more)

### Community 6 - "bcu-win32/src/signature.rs"
Cohesion: 0.06
Nodes (16): DiscoveryEngine, DiscoveryOptions, CertificateStatus, Invalid, Unchecked, Unsigned, Valid, DiscoveryReport (+8 more)

### Community 7 - "RunnerError"
Cohesion: 0.07
Nodes (21): ProcessOutcome, Exited, TimedOut, RunnerError, Appx, Launch, Locks, Message (+13 more)

### Community 8 - "src/registry.rs"
Cohesion: 0.05
Nodes (23): registry_error(), decode_value(), decodes_multi_string(), decodes_string_and_trims_terminator(), delete_raw_value(), expand_environment(), hive_handle(), multi_string() (+15 more)

### Community 9 - "orphan.rs"
Cohesion: 0.21
Nodes (17): compact_name(), GENERIC_DIRECTORIES, is_generic_directory(), is_generic_name_token(), matches_known_name(), name_tokens(), only_scans_two_levels_for_executables(), OrphanScanner (+9 more)

### Community 10 - "providers/mod.rs"
Cohesion: 0.15
Nodes (10): AppProvider, discovers_apps_from_custom_root(), ignores_apps_without_current_directory(), missing_root_is_not_an_error(), ScoopAppProvider, discovers_portable_packages(), missing_root_is_not_an_error(), portable_id() (+2 more)

### Community 11 - "providers/registry.rs"
Cohesion: 0.18
Nodes (19): helper_string_value_is_available(), RegistryValue, entry_from_values(), expands_install_location(), flags_system_components(), is_system_component(), maps_typical_entry(), provider() (+11 more)

### Community 12 - "RegistryKey"
Cohesion: 0.12
Nodes (12): export_tree(), registry_path(), resolve_steam_root(), RegistryError, RegistryKey, RegistryReader, MockRegistry, MockRegistry (+4 more)

### Community 13 - "backup.rs"
Cohesion: 0.11
Nodes (21): encode_reg(), escape_string(), expand_string_is_exported_as_hex_two(), exports_utf16_reg_with_defaults_and_types(), hex_bytes(), hex_utf16(), hex_utf16_multi(), hive_tag() (+13 more)

### Community 14 - "SystemPaths"
Cohesion: 0.11
Nodes (14): directory_size(), walk_size(), FileSystem, contains_reparse_point(), critical_roots(), is_drive_root(), protected_path_reason(), shared_runtime_segment() (+6 more)

### Community 15 - "Shared"
Cohesion: 0.42
Nodes (6): lock(), run_one(), run_parallel(), run_process(), Shared, wait_before_retry()

### Community 16 - "heuristics.rs"
Cohesion: 0.08
Nodes (44): CommandArgument, Quoted, Raw, empty_input_has_no_program(), extension_boundary(), falls_back_to_extension_boundary_without_filesystem(), fs_with(), keeps_whole_existing_unquoted_path() (+36 more)

### Community 17 - "job.rs"
Cohesion: 0.09
Nodes (6): Win32Error, Io, Message, Windows, new_job_has_no_active_processes(), Win32Job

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
Cohesion: 0.06
Nodes (44): dry_run_never_calls_the_store(), entry(), finds_ids_case_insensitively_and_maps_access_denied(), lists_sorted_and_dedupes_preferring_enabled(), MemoryStore, StartupEntry, StartupError, StartupListing (+36 more)

### Community 25 - "restart_manager.rs"
Cohesion: 0.09
Nodes (10): Win32AppxRemover, collect_dir(), collect_lock_candidates(), MAX_DEPTH, MAX_FILES, missing_path_has_no_locking_processes(), RmSession, terminating_invalid_pid_returns_error() (+2 more)

### Community 26 - "AppEntry"
Cohesion: 0.12
Nodes (10): CommandSpec, classify_exit(), command_for(), CONSENT_POLL, ExitKind, Cancelled, Reboot, Retryable (+2 more)

### Community 27 - "KnownFolder"
Cohesion: 0.19
Nodes (10): overlays_redirected_known_folders(), reports_failed_known_folders_and_keeps_fallback(), KnownFolder, Desktop, Documents, StartupCommon, StartupUser, KnownFolderError (+2 more)

### Community 28 - "InMemoryFileSystem"
Cohesion: 0.11
Nodes (4): DirEntryInfo, in_memory_filesystem_reads_files_and_directories(), InMemoryFileSystem, AlwaysExists

### Community 29 - "QueueItemStatus"
Cohesion: 0.17
Nodes (10): QueueItemStatus, Cancelled, DryRun, Failed, Pending, RebootRequired, Running, Skipped (+2 more)

### Community 30 - "util.rs"
Cohesion: 0.27
Nodes (8): exe_path_from_command(), expand_env_vars(), expands_known_and_unknown_variables(), extracts_quoted_and_unquoted_exe_paths(), normalizes_paths(), stable_hash(), stable_id(), stable_ids_are_deterministic_and_separated()

### Community 31 - "tests/engine.rs"
Cohesion: 0.23
Nodes (7): CountingVerifier, FixedProvider, merges_duplicate_provider_results(), orphan_pass_excludes_claimed_locations(), reports_provider_failure_without_losing_other_results(), sorts_by_display_name_then_id(), verifies_uninstaller_signatures_after_dedupe()

### Community 32 - "QueueEvent"
Cohesion: 0.15
Nodes (13): QueueEvent, AppAwaitingKillConsent, AppFinished, AppKillingProcesses, AppRetrying, AppSkipped, AppStarted, Finished (+5 more)

### Community 33 - "chocolatey.rs"
Cohesion: 0.33
Nodes (6): ChocolateyAppProvider, discovers_package_from_nuspec(), extracts_simple_tags(), falls_back_to_directory_name_without_nuspec_fields(), ignores_directories_without_nuspec(), xml_tag()

### Community 35 - "FakeLauncher"
Cohesion: 0.15
Nodes (5): Behavior, Timeout, FakeAppx, FakeControl, FakeLauncher

### Community 36 - "events.rs"
Cohesion: 0.31
Nodes (6): QueueControl, Abort, AllowKill, SkipApp, SkipCurrent, QueueEvents

### Community 37 - "FileSystem"
Cohesion: 0.24
Nodes (18): JunkScanner, app(), appdata_candidates_match_app_and_publisher_children(), collect(), collect_appdata(), collect_shortcuts(), collect_tasks(), is_publisher_parent() (+10 more)

### Community 38 - "QueueResult"
Cohesion: 0.39
Nodes (5): QueueResult, dry_run_result(), finish_result(), result_for(), run_appx()

### Community 39 - "super"
Cohesion: 0.36
Nodes (4): escape(), escapes_commas_quotes_and_newlines(), joins_fields(), line()

### Community 40 - "PathRole"
Cohesion: 0.18
Nodes (16): PathRole, AppDataDirectory, InstallDirectory, Other, PublisherDirectory, Shortcut, content_risk(), ContentRisk (+8 more)

### Community 41 - "ProviderError"
Cohesion: 0.29
Nodes (3): ProviderError, appx_error(), Win32AppxPackages

### Community 42 - "RegistryValue"
Cohesion: 0.09
Nodes (15): RegistryData, Binary, Dword, MultiString, Qword, String, RegistryValueKind, Binary (+7 more)

### Community 43 - "shortcut.rs"
Cohesion: 0.12
Nodes (6): ShortcutError, with_sta(), resolve_sta(), to_shortcut_error(), to_wide(), Win32ShortcutResolver

### Community 44 - "uninstall.rs"
Cohesion: 0.16
Nodes (19): UninstallArgs, app(), can_run_noninteractive(), job_statuses(), junk_partition(), junk_partition_accepts_dry_run_only_in_dry_run(), junk_partition_keeps_only_completed_uninstalls(), noninteractive_allows_appx_without_quiet_string() (+11 more)

### Community 46 - "Consent"
Cohesion: 0.40
Nodes (5): Consent, Aborted, Allowed, Skipped, TimedOut

### Community 47 - "recycle.rs"
Cohesion: 0.10
Nodes (13): DeleteMode, Permanent, RecycleBin, RemoveError, RemoveOutcome, PermanentlyDeleted, Recycled, TestRemover (+5 more)

### Community 48 - "junk.rs"
Cohesion: 0.13
Nodes (11): FileWriter, RealFileWriter, app(), backup_failure_aborts_with_zero_deletions(), cleanup_writes_utf16_backup_before_deleting(), empty_publisher_folder_is_reported(), FailingWriter, fixture() (+3 more)

### Community 49 - "src/msi.rs"
Cohesion: 0.14
Nodes (8): parse_install_date(), parses_both_date_forms(), is_hidden_system_component(), product_info(), read_product(), to_wide(), wide_until_nul(), Win32MsiProducts

### Community 50 - "ProviderError"
Cohesion: 0.14
Nodes (7): Architecture, Arm64, Neutral, X64, X86, map_architecture(), package_info()

### Community 51 - "cleanup.rs"
Cohesion: 0.16
Nodes (20): BackupEntry, BackupManifest, RegistryBackup, cleaned(), CleanupEngine, CleanupOptions, CleanupReport, CleanupResult (+12 more)

### Community 52 - "runner.rs"
Cohesion: 0.23
Nodes (11): run_queue(), AppxRemover, LockingProcess, ProcessControl, ProcessLauncher, Sleeper, SystemSleeper, RunnerDeps (+3 more)

### Community 54 - "tasks.rs"
Cohesion: 0.12
Nodes (25): StartupFailure, decode_xml_entities(), decodes_numeric_entities(), failure(), folder_folders(), folder_tasks(), get_folder(), identifies_microsoft_folder() (+17 more)

### Community 55 - "safety/mod.rs"
Cohesion: 0.14
Nodes (18): blocks_only_generic_names(), generic_registry_reason(), GENERIC_TOKENS, generic_tokens_only(), is_generic_only(), app(), engine(), install_location_is_very_good() (+10 more)

### Community 57 - "deps"
Cohesion: 0.45
Nodes (17): appx_package_is_removed_by_full_name(), base_options(), Exit, deps(), dry_run_spawns_nothing(), interactive_cancel_is_not_retried(), locking_process_is_terminated_when_allowed(), missing_uninstaller_is_skipped() (+9 more)

### Community 58 - "RestorePointService"
Cohesion: 0.14
Nodes (4): RestorePointError, RestorePointService, FakeRestore, Win32RestorePoint

### Community 63 - "CommandError"
Cohesion: 0.15
Nodes (18): ScanJunkArgs, StartupArgs, StartupCommand, Delete, Disable, Enable, List, StartupListArgs (+10 more)

### Community 65 - "Command"
Cohesion: 0.19
Nodes (11): Command, Export, List, ScanJunk, Startup, Uninstall, ListArgs, formats_human_readable_sizes() (+3 more)

### Community 67 - ".delete"
Cohesion: 0.22
Nodes (8): collect_tasks(), connect(), folder_delete_task(), folder_get_task(), service_get_folder(), split_task_path(), splits_root_and_nested_task_paths(), TaskStartup

### Community 68 - "export.rs"
Cohesion: 0.33
Nodes (6): ExportArgs, csv_bytes(), CSV_HEADER, path_text(), run(), installer_name()

### Community 71 - "ExitStatus"
Cohesion: 0.29
Nodes (6): ExitStatus, Failure, Partial, Reboot, Success, Usage

### Community 72 - "safety/registry.rs"
Cohesion: 0.42
Nodes (8): allows_only_the_exact_uninstall_key(), app(), blocks_critical_hives_and_windows_subtrees(), normalize_registry_path(), PROTECTED_PREFIXES, protected_registry_reason(), publisher_only_app_key_is_blocked(), UNINSTALL_ROOTS

## Knowledge Gaps
- **157 isolated node(s):** `List`, `Uninstall`, `ScanJunk`, `Startup`, `Export` (+152 more)
  These have ≤1 connection - possible missing edges. (Counts symbols only; 472 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **11 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppEntry` connect `junk/mod.rs` to `providers/msi.rs`, `providers/appx.rs`, `steam.rs`, `dedupe.rs`, `bcu-win32/src/signature.rs`, `orphan.rs`, `providers/mod.rs`, `providers/registry.rs`, `RegistryKey`, `SystemPaths`, `Shared`, `heuristics.rs`, `AppEntry`, `util.rs`, `tests/engine.rs`, `chocolatey.rs`, `FileSystem`, `QueueResult`, `PathRole`, `RegistryValue`, `uninstall.rs`, `junk.rs`, `ProviderError`, `cleanup.rs`, `runner.rs`, `safety/mod.rs`, `deps`, `safety/registry.rs`?**
  _High betweenness centrality (0.117) - this node is a cross-community bridge._
- **Are the 2 inferred relationships involving `RegistryKey` (e.g. with `finalize()` and `registry_candidate()`) actually correct?**
  _`RegistryKey` has 2 INFERRED edges - model-reasoned connections that need verification._
- **What connects `List`, `Uninstall`, `ScanJunk` to the rest of the system?**
  _157 weakly-connected nodes found - possible missing edges._
- **Should `junk/mod.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.09915966386554621 - nodes in this community are weakly interconnected._
- **Why does `FileSystem` connect `SystemPaths` to `chocolatey.rs`, `steam.rs`, `FileSystem`, `Context`, `bcu-win32/src/signature.rs`, `PathRole`, `RealFileSystem`, `RegistryValue`, `orphan.rs`, `providers/mod.rs`, `heuristics.rs`, `cleanup.rs`, `runner.rs`, `safety/mod.rs`, `context.rs`, `AppEntry`, `InMemoryFileSystem`, `tests/engine.rs`?**
  _High betweenness centrality (0.068) - this node is a cross-community bridge._
- **Should `steam.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.1253968253968254 - nodes in this community are weakly interconnected._
- **Why does `RegistryKey` connect `RegistryKey` to `junk/mod.rs`, `safety/registry.rs`, `PathRole`, `RegistryValue`, `providers/registry.rs`, `src/registry.rs`, `backup.rs`, `junk.rs`, `cleanup.rs`, `runner.rs`, `safety/mod.rs`, `KnownFolder`?**
  _High betweenness centrality (0.066) - this node is a cross-community bridge._