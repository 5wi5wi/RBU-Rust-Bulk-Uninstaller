# Graph Report - bcu-rs  (2026-12-06)

## Corpus Check
- 67 files · ~33,082 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 5 file(s) not represented in the graph (top: (none) 2, .nuspec 1, .acf 1)

## Summary
- 1119 nodes · 2989 edges · 62 communities (48 shown, 14 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 105 edges (avg confidence: 0.84)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `def39539`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- junk/mod.rs
- providers/msi.rs
- providers/appx.rs
- steam.rs
- dedupe.rs
- bcu-core/src/lib.rs
- src/registry.rs
- orphan.rs
- winget.rs
- providers/registry.rs
- RegistryKey
- backup.rs
- SystemPaths
- Shared
- heuristics.rs
- manifest.json
- opencode.json
- bcu-core
- bcu-cli
- bcu-gui
- restart_manager.rs
- AppEntry
- AppProvider
- RealFileSystem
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
- safety/registry.rs
- normalize_path_key
- appx_remover.rs
- RegistryValue
- shortcut.rs
- QueueSummary
- ExitKind
- Consent
- recycle.rs
- junk.rs
- src/msi.rs
- ProviderError
- cleanup.rs
- JunkKind
- ports.rs
- DeleteMode
- safety/mod.rs
- FileWriter
- Win32Job
- Win32Error
- CleanupStatus

## God Nodes (most connected - your core abstractions)
1. `AppEntry` - 107 edges
2. `FileSystem` - 67 edges
3. `RegistryKey` - 61 edges
4. `AppSource` - 35 edges
5. `RunnerError` - 35 edges
6. `ProviderError` - 33 edges
7. `InstallerType` - 33 edges
8. `RegistryError` - 32 edges
9. `SystemPaths` - 30 edges
10. `RegistryReader` - 30 edges

## Surprising Connections (you probably didn't know these)
- `helper_string_value_is_available()` --calls--> `string_value()`  [INFERRED]
  crates/bcu-core/src/junk/registry.rs → crates/bcu-core/src/providers/registry.rs
- `remaining_path_conflict()` --calls--> `paths_overlap()`  [INFERRED]
  crates/bcu-core/src/safety/shared.rs → crates/bcu-core/src/util.rs
- `exports_utf16_reg_with_defaults_and_types()` --calls--> `string_value()`  [INFERRED]
  crates/bcu-core/src/junk/backup.rs → crates/bcu-core/src/providers/registry.rs
- `exports_utf16_reg_with_defaults_and_types()` --calls--> `dword_value()`  [INFERRED]
  crates/bcu-core/src/junk/backup.rs → crates/bcu-core/src/test_support.rs
- `registry_candidate()` --references--> `RegistryKey`  [INFERRED]
  crates/bcu-core/src/junk/mod.rs → crates/bcu-core/src/ports.rs

## Import Cycles
- 1-file cycle: `crates/bcu-core/src/test_support.rs -> crates/bcu-core/src/test_support.rs`
- 2-file cycle: `crates/bcu-core/src/junk/backup.rs -> crates/bcu-core/src/junk/mod.rs -> crates/bcu-core/src/junk/backup.rs`
- 2-file cycle: `crates/bcu-core/src/model.rs -> crates/bcu-core/src/ports.rs -> crates/bcu-core/src/model.rs`
- 2-file cycle: `crates/bcu-core/src/command.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/command.rs`
- 2-file cycle: `crates/bcu-core/src/heuristics.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/heuristics.rs`
- 2-file cycle: `crates/bcu-core/src/providers/chocolatey.rs -> crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/chocolatey.rs`
- 2-file cycle: `crates/bcu-core/src/providers/appx.rs -> crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/appx.rs`
- 2-file cycle: `crates/bcu-win32/src/elevation.rs -> crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/elevation.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/process.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/recycle.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/registry.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/restart_manager.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/signature.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/msi.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/winget.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/registry.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/scoop.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/steam.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/orphan.rs -> crates/bcu-core/src/providers/mod.rs`
- 3-file cycle: `crates/bcu-core/src/junk/backup.rs -> crates/bcu-core/src/junk/mod.rs -> crates/bcu-core/src/junk/cleanup.rs -> crates/bcu-core/src/junk/backup.rs`

## Communities (62 total, 14 thin omitted)

### Community 0 - "junk/mod.rs"
Cohesion: 0.15
Nodes (20): directory_size(), display_for(), finalize(), hive(), JunkScanner, merge(), reference_key(), registry_candidate() (+12 more)

### Community 1 - "providers/msi.rs"
Cohesion: 0.23
Nodes (10): MsiProduct, MsiProductSource, FakeProducts, maps_product_with_uninstall_strings(), MsiAppProvider, MsiProduct, normalize_product_code(), product_to_entry() (+2 more)

### Community 2 - "providers/appx.rs"
Cohesion: 0.30
Nodes (10): AppxPackageInfo, AppxPackageSource, AppxAppProvider, FakePackages, falls_back_for_resource_display_names(), includes_frameworks_when_requested(), maps_package(), package() (+2 more)

### Community 3 - "steam.rs"
Cohesion: 0.12
Nodes (20): accepts_v1_library_folders(), discovers_apps_across_libraries(), looks_like_windows_path(), manifest_entry(), missing_root_is_not_an_error(), parse_library_folders(), parses_fixture_manifest(), skips_not_fully_installed_apps() (+12 more)

### Community 5 - "dedupe.rs"
Cohesion: 0.06
Nodes (48): app(), dedupe(), does_not_merge_different_publishers(), fill(), find_braced_guid(), identity_merge_requires_publisher_and_version(), installer_priority(), is_braced_guid() (+40 more)

### Community 7 - "bcu-core/src/lib.rs"
Cohesion: 0.05
Nodes (57): CommandSpec, RestorePointError, RestorePointService, AppxRemover, LockingProcess, ProcessControl, ProcessLauncher, ProcessOutcome (+49 more)

### Community 8 - "src/registry.rs"
Cohesion: 0.06
Nodes (18): registry_error(), decode_value(), decodes_multi_string(), decodes_string_and_trims_terminator(), expand_environment(), hive_handle(), multi_string(), open_key_with_access() (+10 more)

### Community 9 - "orphan.rs"
Cohesion: 0.33
Nodes (10): GENERIC_DIRECTORIES, is_generic_directory(), only_scans_two_levels_for_executables(), OrphanScanner, paths_overlap(), reports_unclaimed_directories_with_executables(), scanner(), skips_claimed_paths_and_their_children() (+2 more)

### Community 10 - "winget.rs"
Cohesion: 0.31
Nodes (5): discovers_portable_packages(), missing_root_is_not_an_error(), portable_id(), strips_only_hex_hash_suffixes(), WingetAppProvider

### Community 11 - "providers/registry.rs"
Cohesion: 0.23
Nodes (17): entry_from_values(), expands_install_location(), flags_system_components(), is_system_component(), maps_typical_entry(), provider(), registry_guid(), registry_guid_validation() (+9 more)

### Community 12 - "RegistryKey"
Cohesion: 0.16
Nodes (8): RegistryError, RegistryKey, RegistryReader, MockRegistry, MockRegistry, open_key(), reads_real_registry_value(), Win32Registry

### Community 13 - "backup.rs"
Cohesion: 0.11
Nodes (26): BackupEntry, BackupManifest, encode_reg(), escape_string(), expand_string_is_exported_as_hex_two(), export_tree(), exports_utf16_reg_with_defaults_and_types(), hex_bytes() (+18 more)

### Community 14 - "SystemPaths"
Cohesion: 0.18
Nodes (10): resolve_steam_root(), SystemPaths, critical_roots(), is_drive_root(), protected_path_reason(), shared_runtime_segment(), SHARED_RUNTIME_SEGMENTS, shortcut_reason() (+2 more)

### Community 15 - "Shared"
Cohesion: 0.29
Nodes (9): finish_result(), lock(), QueueResult, run_appx(), run_one(), run_parallel(), run_process(), Shared (+1 more)

### Community 16 - "heuristics.rs"
Cohesion: 0.06
Nodes (46): CommandArgument, Quoted, Raw, empty_input_has_no_program(), extension_boundary(), falls_back_to_extension_boundary_without_filesystem(), fs_with(), keeps_whole_existing_unquoted_path() (+38 more)

### Community 18 - "manifest.json"
Cohesion: 0.50
Nodes (3): description, homepage, version

### Community 25 - "restart_manager.rs"
Cohesion: 0.10
Nodes (8): collect_dir(), collect_lock_candidates(), MAX_DEPTH, MAX_FILES, missing_path_has_no_locking_processes(), RmSession, terminating_invalid_pid_returns_error(), Win32ProcessControl

### Community 26 - "AppEntry"
Cohesion: 0.16
Nodes (7): AppEntry, command_for(), CONSENT_POLL, has_executable_work(), POLL_INTERVAL, UninstallQueue, WithExit

### Community 27 - "AppProvider"
Cohesion: 0.33
Nodes (4): discovers_apps_from_custom_root(), ignores_apps_without_current_directory(), missing_root_is_not_an_error(), ScoopAppProvider

### Community 28 - "RealFileSystem"
Cohesion: 0.11
Nodes (4): DirEntryInfo, RealFileSystem, strip_verbatim_prefix(), AlwaysExists

### Community 29 - "QueueItemStatus"
Cohesion: 0.16
Nodes (13): QueueItemStatus, Cancelled, DryRun, Failed, Pending, RebootRequired, Running, Skipped (+5 more)

### Community 30 - "junk/registry.rs"
Cohesion: 0.14
Nodes (20): JunkFailure, app(), collect(), collect_app_keys(), collect_services(), finds_exact_uninstall_and_publisher_app_keys(), finds_services_pointing_inside_install_location(), helper_string_value_is_available() (+12 more)

### Community 31 - "tests/engine.rs"
Cohesion: 0.13
Nodes (14): DiscoveryEngine, DiscoveryOptions, DiscoveryReport, ProviderFailure, AppProvider, SignatureVerifier, SignatureVerification, CountingVerifier (+6 more)

### Community 32 - "QueueEvent"
Cohesion: 0.15
Nodes (13): QueueEvent, AppAwaitingKillConsent, AppFinished, AppKillingProcesses, AppRetrying, AppSkipped, AppStarted, Finished (+5 more)

### Community 33 - "chocolatey.rs"
Cohesion: 0.33
Nodes (6): ChocolateyAppProvider, discovers_package_from_nuspec(), extracts_simple_tags(), falls_back_to_directory_name_without_nuspec_fields(), ignores_directories_without_nuspec(), xml_tag()

### Community 34 - "CertificateStatus"
Cohesion: 0.18
Nodes (10): CertificateStatus, Invalid, Unchecked, Unsigned, Valid, classifies_trust_statuses(), classify(), missing_file_is_unchecked_and_is_not_cached_as_invalid() (+2 more)

### Community 35 - "Win32Elevation"
Cohesion: 0.27
Nodes (5): elevation_check_does_not_panic(), OwnedHandle, quote_argument(), quotes_only_when_needed(), Win32Elevation

### Community 36 - "events.rs"
Cohesion: 0.31
Nodes (6): QueueControl, Abort, AllowKill, SkipApp, SkipCurrent, QueueEvents

### Community 37 - "FileSystem"
Cohesion: 0.14
Nodes (19): app(), appdata_candidates_match_app_and_publisher_children(), collect(), collect_appdata(), collect_shortcuts(), collect_tasks(), is_publisher_parent(), local_appdata_programs_is_scanned() (+11 more)

### Community 38 - "ElevationError"
Cohesion: 0.29
Nodes (5): ElevationError, Cancelled, ExitCode, Failed, ElevationService

### Community 39 - "safety/registry.rs"
Cohesion: 0.16
Nodes (18): blocks_only_generic_names(), generic_registry_reason(), GENERIC_TOKENS, generic_tokens_only(), is_generic_only(), RegistryRole, AppKey, Other (+10 more)

### Community 40 - "normalize_path_key"
Cohesion: 0.19
Nodes (17): PathRole, AppDataDirectory, InstallDirectory, Other, PublisherDirectory, Shortcut, content_risk(), ContentRisk (+9 more)

### Community 42 - "RegistryValue"
Cohesion: 0.09
Nodes (16): RegistryData, Binary, Dword, MultiString, Qword, String, RegistryValue, RegistryValueKind (+8 more)

### Community 43 - "shortcut.rs"
Cohesion: 0.13
Nodes (6): ShortcutError, with_sta(), resolve_sta(), to_shortcut_error(), to_wide(), Win32ShortcutResolver

### Community 45 - "ExitKind"
Cohesion: 0.33
Nodes (6): classify_exit(), ExitKind, Cancelled, Reboot, Retryable, Success

### Community 46 - "Consent"
Cohesion: 0.40
Nodes (5): Consent, Aborted, Allowed, Skipped, TimedOut

### Community 47 - "recycle.rs"
Cohesion: 0.12
Nodes (3): recycle(), to_wide(), Win32FileRemover

### Community 48 - "junk.rs"
Cohesion: 0.18
Nodes (10): app(), backup_failure_aborts_with_zero_deletions(), cleanup_writes_utf16_backup_before_deleting(), empty_publisher_folder_is_reported(), fixture(), MemoryWriter, scanner_finds_reversible_leftovers_and_blocks_shared_installs(), TestRegistryWriter (+2 more)

### Community 49 - "src/msi.rs"
Cohesion: 0.20
Nodes (5): product_info(), read_product(), to_wide(), wide_until_nul(), Win32MsiProducts

### Community 50 - "ProviderError"
Cohesion: 0.20
Nodes (5): ProviderError, appx_error(), map_architecture(), package_info(), Win32AppxPackages

### Community 51 - "cleanup.rs"
Cohesion: 0.31
Nodes (9): cleaned(), CleanupEngine, CleanupOptions, CleanupReport, CleanupResult, failed(), skip(), FileRemover (+1 more)

### Community 52 - "JunkKind"
Cohesion: 0.14
Nodes (10): JunkKind, AppDataDirectory, AppRegistryKey, DesktopShortcut, InstallDirectory, PublisherDirectory, ScheduledTask, Service (+2 more)

### Community 53 - "ports.rs"
Cohesion: 0.22
Nodes (5): Architecture, Arm64, Neutral, X64, X86

### Community 54 - "DeleteMode"
Cohesion: 0.23
Nodes (9): DeleteMode, Permanent, RecycleBin, RemoveError, RemoveOutcome, PermanentlyDeleted, Recycled, remove_permanent() (+1 more)

### Community 55 - "safety/mod.rs"
Cohesion: 0.33
Nodes (7): app(), engine(), install_location_is_very_good(), SafetyEngine, SafetyEngine<'a>, shared_install_location_is_blocked(), system_and_runtime_roots_are_blocked()

### Community 56 - "FileWriter"
Cohesion: 0.22
Nodes (3): FileWriter, RealFileWriter, FailingWriter

### Community 59 - "Win32Error"
Cohesion: 0.38
Nodes (4): Win32Error, Io, Message, Windows

### Community 61 - "CleanupStatus"
Cohesion: 0.33
Nodes (6): CleanupStatus, Cleaned, DryRun, Failed, Recycled, Skipped

## Knowledge Gaps
- **136 isolated node(s):** `Cleaned`, `Recycled`, `Skipped`, `Failed`, `DryRun` (+131 more)
  These have ≤1 connection - possible missing edges. (Counts symbols only; 373 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **14 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppEntry` connect `AppEntry` to `junk/mod.rs`, `providers/msi.rs`, `providers/appx.rs`, `steam.rs`, `dedupe.rs`, `bcu-core/src/lib.rs`, `orphan.rs`, `winget.rs`, `providers/registry.rs`, `RegistryKey`, `SystemPaths`, `Shared`, `heuristics.rs`, `AppProvider`, `QueueItemStatus`, `junk/registry.rs`, `tests/engine.rs`, `chocolatey.rs`, `CertificateStatus`, `FileSystem`, `safety/registry.rs`, `normalize_path_key`, `junk.rs`, `cleanup.rs`, `ports.rs`, `safety/mod.rs`?**
  _High betweenness centrality (0.182) - this node is a cross-community bridge._
- **Are the 2 inferred relationships involving `RegistryKey` (e.g. with `finalize()` and `registry_candidate()`) actually correct?**
  _`RegistryKey` has 2 INFERRED edges - model-reasoned connections that need verification._
- **What connects `Cleaned`, `Recycled`, `Skipped` to the rest of the system?**
  _136 weakly-connected nodes found - possible missing edges._
- **Should `steam.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.12312312312312312 - nodes in this community are weakly interconnected._
- **Why does `RegistryKey` connect `RegistryKey` to `junk/mod.rs`, `bcu-core/src/lib.rs`, `safety/registry.rs`, `normalize_path_key`, `RegistryValue`, `providers/registry.rs`, `src/registry.rs`, `backup.rs`, `SystemPaths`, `junk.rs`, `cleanup.rs`, `ports.rs`, `safety/mod.rs`, `AppEntry`, `junk/registry.rs`?**
  _High betweenness centrality (0.083) - this node is a cross-community bridge._
- **Should `elevation.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.125 - nodes in this community are weakly interconnected._
- **Why does `FileSystem` connect `FileSystem` to `junk/mod.rs`, `chocolatey.rs`, `steam.rs`, `bcu-core/src/lib.rs`, `normalize_path_key`, `orphan.rs`, `winget.rs`, `RegistryValue`, `SystemPaths`, `heuristics.rs`, `cleanup.rs`, `ports.rs`, `safety/mod.rs`, `AppEntry`, `AppProvider`, `RealFileSystem`, `tests/engine.rs`?**
  _High betweenness centrality (0.076) - this node is a cross-community bridge._