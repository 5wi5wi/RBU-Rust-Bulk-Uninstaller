# Graph Report - bcu-rs  (2026-12-06)

## Corpus Check
- 50 files · ~23,439 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 5 file(s) not represented in the graph (top: (none) 2, .nuspec 1, .acf 1)

## Summary
- 823 nodes · 2058 edges · 47 communities (34 shown, 13 thin omitted)
- Extraction: 98% EXTRACTED · 2% INFERRED · 0% AMBIGUOUS · INFERRED: 50 edges (avg confidence: 0.84)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `75013a4c`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- arc
- ProviderError
- Architecture
- steam.rs
- dedupe.rs
- bcu-core/src/lib.rs
- src/registry.rs
- orphan.rs
- winget.rs
- providers/registry.rs
- RegistryKey
- RegistryHive
- ports.rs
- Shared
- heuristics.rs
- src/process.rs
- manifest.json
- opencode.json
- bcu-core
- bcu-cli
- bcu-gui
- restart_manager.rs
- AppEntry
- AppProvider
- FileSystem
- QueueItemStatus
- InMemoryFileSystem
- tests/engine.rs
- QueueEvent
- chocolatey.rs
- CertificateStatus
- Win32Elevation
- events.rs
- FileSystem
- ElevationError
- RealFileSystem
- RegistryValue
- appx_remover.rs
- RegistryValueKind
- RegistryData
- QueueSummary
- ExitKind
- Consent

## God Nodes (most connected - your core abstractions)
1. `AppEntry` - 67 edges
2. `FileSystem` - 41 edges
3. `RunnerError` - 35 edges
4. `ProviderError` - 33 edges
5. `InstallerType` - 33 edges
6. `AppSource` - 29 edges
7. `Shared` - 27 edges
8. `parse_command()` - 24 edges
9. `RegistryKey` - 24 edges
10. `AppProvider` - 23 edges

## Surprising Connections (you probably didn't know these)
- `parse_command()` --calls--> `expand_env_vars()`  [INFERRED]
  crates/bcu-core/src/command.rs → crates/bcu-core/src/util.rs
- `command_for()` --calls--> `parse_command()`  [INFERRED]
  crates/bcu-core/src/runner/queue.rs → crates/bcu-core/src/command.rs
- `mergeable_location()` --calls--> `normalize_path_key()`  [INFERRED]
  crates/bcu-core/src/dedupe.rs → crates/bcu-core/src/util.rs
- `string_value()` --references--> `RegistryValue`  [EXTRACTED]
  crates/bcu-core/src/test_support.rs → crates/bcu-core/src/ports.rs
- `entry_from_values()` --calls--> `expand_env_vars()`  [INFERRED]
  crates/bcu-core/src/providers/registry.rs → crates/bcu-core/src/util.rs

## Import Cycles
- 1-file cycle: `crates/bcu-core/src/test_support.rs -> crates/bcu-core/src/test_support.rs`
- 2-file cycle: `crates/bcu-core/src/command.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/command.rs`
- 2-file cycle: `crates/bcu-core/src/heuristics.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/heuristics.rs`
- 2-file cycle: `crates/bcu-core/src/model.rs -> crates/bcu-core/src/ports.rs -> crates/bcu-core/src/model.rs`
- 2-file cycle: `crates/bcu-core/src/providers/appx.rs -> crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/appx.rs`
- 2-file cycle: `crates/bcu-core/src/providers/chocolatey.rs -> crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/chocolatey.rs`
- 2-file cycle: `crates/bcu-win32/src/elevation.rs -> crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/elevation.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/msi.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/orphan.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/registry.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/scoop.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/steam.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/winget.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/process.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/registry.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/restart_manager.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/signature.rs -> crates/bcu-win32/src/lib.rs`
- 3-file cycle: `crates/bcu-core/src/command.rs -> crates/bcu-core/src/util.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/command.rs`
- 3-file cycle: `crates/bcu-core/src/dedupe.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/engine.rs -> crates/bcu-core/src/dedupe.rs`
- 3-file cycle: `crates/bcu-core/src/command.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/runner/process.rs -> crates/bcu-core/src/command.rs`

## Communities (47 total, 13 thin omitted)

### Community 0 - "arc"
Cohesion: 0.26
Nodes (5): DiscoveryEngine, DiscoveryOptions, DiscoveryReport, ProviderFailure, AppProvider

### Community 1 - "ProviderError"
Cohesion: 0.08
Nodes (26): MsiProduct, MsiProductSource, FakeProducts, maps_product_with_uninstall_strings(), MsiAppProvider, MsiProduct, normalize_product_code(), product_to_entry() (+18 more)

### Community 2 - "Architecture"
Cohesion: 0.12
Nodes (20): ProviderError, Architecture, Arm64, Neutral, X64, X86, AppxPackageInfo, AppxPackageSource (+12 more)

### Community 3 - "steam.rs"
Cohesion: 0.13
Nodes (20): accepts_v1_library_folders(), discovers_apps_across_libraries(), looks_like_windows_path(), manifest_entry(), missing_root_is_not_an_error(), parse_library_folders(), parses_fixture_manifest(), skips_not_fully_installed_apps() (+12 more)

### Community 5 - "dedupe.rs"
Cohesion: 0.05
Nodes (49): app(), dedupe(), does_not_merge_different_publishers(), fill(), find_braced_guid(), identity_merge_requires_publisher_and_version(), installer_priority(), is_braced_guid() (+41 more)

### Community 7 - "bcu-core/src/lib.rs"
Cohesion: 0.08
Nodes (47): RestorePointService, AppxRemover, LockingProcess, ProcessControl, ProcessLauncher, ProcessOutcome, Exited, TimedOut (+39 more)

### Community 8 - "src/registry.rs"
Cohesion: 0.09
Nodes (10): decode_value(), decodes_multi_string(), decodes_string_and_trims_terminator(), expand_environment(), hive_handle(), multi_string(), read_value(), to_wide() (+2 more)

### Community 9 - "orphan.rs"
Cohesion: 0.33
Nodes (10): GENERIC_DIRECTORIES, is_generic_directory(), only_scans_two_levels_for_executables(), OrphanScanner, paths_overlap(), reports_unclaimed_directories_with_executables(), scanner(), skips_claimed_paths_and_their_children() (+2 more)

### Community 10 - "winget.rs"
Cohesion: 0.29
Nodes (5): discovers_portable_packages(), missing_root_is_not_an_error(), portable_id(), strips_only_hex_hash_suffixes(), WingetAppProvider

### Community 11 - "providers/registry.rs"
Cohesion: 0.32
Nodes (13): expands_install_location(), flags_system_components(), maps_typical_entry(), provider(), registry_guid(), registry_guid_validation(), root(), scans_both_views() (+5 more)

### Community 12 - "RegistryKey"
Cohesion: 0.16
Nodes (8): RegistryError, RegistryKey, MockRegistry, registry_error(), open_key(), OwnedHkey, reads_real_registry_value(), Win32Registry

### Community 13 - "RegistryHive"
Cohesion: 0.22
Nodes (7): RegistryHive, Hkcu, Hklm, RegistryView, Native32, Native64, view_flags()

### Community 14 - "ports.rs"
Cohesion: 0.14
Nodes (5): resolve_steam_root(), SystemPaths, RegistryReader, RegistryAppProvider, string_value()

### Community 15 - "Shared"
Cohesion: 0.30
Nodes (9): finish_result(), lock(), QueueResult, run_appx(), run_one(), run_parallel(), run_process(), Shared (+1 more)

### Community 16 - "heuristics.rs"
Cohesion: 0.08
Nodes (45): CommandArgument, Quoted, Raw, CommandSpec, empty_input_has_no_program(), extension_boundary(), falls_back_to_extension_boundary_without_filesystem(), fs_with() (+37 more)

### Community 17 - "src/process.rs"
Cohesion: 0.06
Nodes (14): Win32Error, Io, Message, Windows, new_job_has_no_active_processes(), Win32Job, launch(), OwnedHandle (+6 more)

### Community 18 - "manifest.json"
Cohesion: 0.50
Nodes (3): description, homepage, version

### Community 25 - "restart_manager.rs"
Cohesion: 0.06
Nodes (10): RestorePointError, collect_dir(), collect_lock_candidates(), MAX_DEPTH, MAX_FILES, missing_path_has_no_locking_processes(), RmSession, terminating_invalid_pid_returns_error() (+2 more)

### Community 26 - "AppEntry"
Cohesion: 0.16
Nodes (8): AppEntry, command_for(), CONSENT_POLL, dry_run_result(), has_executable_work(), POLL_INTERVAL, result_for(), WithExit

### Community 27 - "AppProvider"
Cohesion: 0.33
Nodes (4): discovers_apps_from_custom_root(), ignores_apps_without_current_directory(), missing_root_is_not_an_error(), ScoopAppProvider

### Community 29 - "QueueItemStatus"
Cohesion: 0.17
Nodes (11): QueueItemStatus, Cancelled, DryRun, Failed, Pending, RebootRequired, Running, Skipped (+3 more)

### Community 31 - "tests/engine.rs"
Cohesion: 0.23
Nodes (7): CountingVerifier, FixedProvider, merges_duplicate_provider_results(), orphan_pass_excludes_claimed_locations(), reports_provider_failure_without_losing_other_results(), sorts_by_display_name_then_id(), verifies_uninstaller_signatures_after_dedupe()

### Community 32 - "QueueEvent"
Cohesion: 0.15
Nodes (13): QueueEvent, AppAwaitingKillConsent, AppFinished, AppKillingProcesses, AppRetrying, AppSkipped, AppStarted, Finished (+5 more)

### Community 33 - "chocolatey.rs"
Cohesion: 0.29
Nodes (6): ChocolateyAppProvider, discovers_package_from_nuspec(), extracts_simple_tags(), falls_back_to_directory_name_without_nuspec_fields(), ignores_directories_without_nuspec(), xml_tag()

### Community 34 - "CertificateStatus"
Cohesion: 0.19
Nodes (10): CertificateStatus, Invalid, Unchecked, Unsigned, Valid, classifies_trust_statuses(), classify(), missing_file_is_unchecked_and_is_not_cached_as_invalid() (+2 more)

### Community 35 - "Win32Elevation"
Cohesion: 0.27
Nodes (5): elevation_check_does_not_panic(), OwnedHandle, quote_argument(), quotes_only_when_needed(), Win32Elevation

### Community 36 - "events.rs"
Cohesion: 0.31
Nodes (6): QueueControl, Abort, AllowKill, SkipApp, SkipCurrent, QueueEvents

### Community 37 - "FileSystem"
Cohesion: 0.25
Nodes (3): FileSystem, SignatureVerifier, SignatureVerification

### Community 38 - "ElevationError"
Cohesion: 0.29
Nodes (5): ElevationError, Cancelled, ExitCode, Failed, ElevationService

### Community 40 - "RegistryValue"
Cohesion: 0.43
Nodes (4): RegistryValue, entry_from_values(), is_system_component(), string_value()

### Community 42 - "RegistryValueKind"
Cohesion: 0.25
Nodes (8): RegistryValueKind, Binary, Dword, ExpandString, MultiString, Other, Qword, String

### Community 43 - "RegistryData"
Cohesion: 0.33
Nodes (6): RegistryData, Binary, Dword, MultiString, Qword, String

### Community 45 - "ExitKind"
Cohesion: 0.33
Nodes (6): classify_exit(), ExitKind, Cancelled, Reboot, Retryable, Success

### Community 46 - "Consent"
Cohesion: 0.40
Nodes (5): Consent, Aborted, Allowed, Skipped, TimedOut

## Knowledge Gaps
- **104 isolated node(s):** `bcu-cli`, `bcu-core`, `Msi`, `InnoSetup`, `Nsis` (+99 more)
  These have ≤1 connection - possible missing edges. (Counts symbols only; 279 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **13 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppEntry` connect `AppEntry` to `arc`, `ProviderError`, `Architecture`, `steam.rs`, `dedupe.rs`, `bcu-core/src/lib.rs`, `orphan.rs`, `winget.rs`, `providers/registry.rs`, `RegistryKey`, `ports.rs`, `Shared`, `heuristics.rs`, `AppProvider`, `tests/engine.rs`, `chocolatey.rs`, `CertificateStatus`, `FileSystem`, `RegistryValue`?**
  _High betweenness centrality (0.145) - this node is a cross-community bridge._
- **What connects `bcu-cli`, `bcu-core`, `Msi` to the rest of the system?**
  _104 weakly-connected nodes found - possible missing edges._
- **Should `ProviderError` be split into smaller, more focused modules?**
  _Cohesion score 0.07955596669750231 - nodes in this community are weakly interconnected._
- **Why does `FileSystem` connect `FileSystem` to `chocolatey.rs`, `steam.rs`, `RealFileSystem`, `bcu-core/src/lib.rs`, `orphan.rs`, `winget.rs`, `ports.rs`, `heuristics.rs`, `AppEntry`, `AppProvider`, `FileSystem`, `InMemoryFileSystem`, `tests/engine.rs`?**
  _High betweenness centrality (0.073) - this node is a cross-community bridge._
- **Should `Architecture` be split into smaller, more focused modules?**
  _Cohesion score 0.12063492063492064 - nodes in this community are weakly interconnected._
- **Why does `RunnerError` connect `bcu-core/src/lib.rs` to `appx_remover.rs`, `Shared`, `src/process.rs`, `restart_manager.rs`, `AppEntry`?**
  _High betweenness centrality (0.055) - this node is a cross-community bridge._
- **Should `steam.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.1253968253968254 - nodes in this community are weakly interconnected._