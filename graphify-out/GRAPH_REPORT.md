# Graph Report - bcu-rs  (2026-12-06)

## Corpus Check
- 50 files · ~23,439 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 5 file(s) not represented in the graph (top: (none) 2, .nuspec 1, .acf 1)

## Summary
- 823 nodes · 2057 edges · 42 communities (31 shown, 11 thin omitted)
- Extraction: 98% EXTRACTED · 2% INFERRED · 0% AMBIGUOUS · INFERRED: 50 edges (avg confidence: 0.84)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `fcb162db`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- arc
- ProviderError
- Architecture
- steam.rs
- dedupe.rs
- bcu-win32/src/signature.rs
- runner.rs
- src/registry.rs
- orphan.rs
- winget.rs
- providers/registry.rs
- RegistryKey
- RegistryReader
- ports.rs
- AppEntry
- heuristics.rs
- src/process.rs
- manifest.json
- opencode.json
- bcu-core
- bcu-cli
- bcu-gui
- RunnerError
- bcu-core/src/lib.rs
- AppProvider
- FileSystem
- RunningProcess
- InMemoryFileSystem
- tests/engine.rs
- QueueEvent
- chocolatey.rs
- CertificateStatus
- Win32Elevation
- events.rs
- LockingProcess
- ElevationError
- RealFileSystem
- RegistryValue
- appx_remover.rs

## God Nodes (most connected - your core abstractions)
1. `AppEntry` - 67 edges
2. `FileSystem` - 41 edges
3. `RunnerError` - 35 edges
4. `InstallerType` - 33 edges
5. `ProviderError` - 33 edges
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
- `run()` --references--> `QueueSummary`  [INFERRED]
  crates/bcu-core/tests/runner.rs → crates/bcu-core/src/runner/events.rs

## Import Cycles
- 1-file cycle: `crates/bcu-core/src/test_support.rs -> crates/bcu-core/src/test_support.rs`
- 2-file cycle: `crates/bcu-core/src/command.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/command.rs`
- 2-file cycle: `crates/bcu-core/src/heuristics.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/heuristics.rs`
- 2-file cycle: `crates/bcu-core/src/model.rs -> crates/bcu-core/src/ports.rs -> crates/bcu-core/src/model.rs`
- 2-file cycle: `crates/bcu-core/src/providers/appx.rs -> crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/appx.rs`
- 2-file cycle: `crates/bcu-core/src/providers/chocolatey.rs -> crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/chocolatey.rs`
- 2-file cycle: `crates/bcu-win32/src/elevation.rs -> crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/elevation.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/process.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/registry.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/restart_manager.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/signature.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/scoop.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/msi.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/winget.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/registry.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/steam.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/orphan.rs -> crates/bcu-core/src/providers/mod.rs`
- 3-file cycle: `crates/bcu-core/src/command.rs -> crates/bcu-core/src/util.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/command.rs`
- 3-file cycle: `crates/bcu-core/src/dedupe.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/engine.rs -> crates/bcu-core/src/dedupe.rs`
- 3-file cycle: `crates/bcu-core/src/command.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/runner/process.rs -> crates/bcu-core/src/command.rs`

## Communities (42 total, 11 thin omitted)

### Community 0 - "arc"
Cohesion: 0.24
Nodes (6): DiscoveryEngine, DiscoveryOptions, DiscoveryReport, ProviderFailure, SignatureVerifier, SignatureVerification

### Community 1 - "ProviderError"
Cohesion: 0.06
Nodes (21): MsiProduct, MsiProductSource, FakeProducts, maps_product_with_uninstall_strings(), MsiAppProvider, MsiProduct, normalize_product_code(), product_to_entry() (+13 more)

### Community 2 - "Architecture"
Cohesion: 0.10
Nodes (21): ProviderError, Architecture, Arm64, Neutral, X64, X86, AppxPackageInfo, AppxPackageSource (+13 more)

### Community 3 - "steam.rs"
Cohesion: 0.12
Nodes (20): accepts_v1_library_folders(), discovers_apps_across_libraries(), looks_like_windows_path(), manifest_entry(), missing_root_is_not_an_error(), parse_library_folders(), parses_fixture_manifest(), skips_not_fully_installed_apps() (+12 more)

### Community 5 - "dedupe.rs"
Cohesion: 0.05
Nodes (49): app(), dedupe(), does_not_merge_different_publishers(), fill(), find_braced_guid(), identity_merge_requires_publisher_and_version(), installer_priority(), is_braced_guid() (+41 more)

### Community 7 - "runner.rs"
Cohesion: 0.11
Nodes (26): RestorePointError, RestorePointService, appx_package_is_removed_by_full_name(), base_options(), Behavior, Exit, Timeout, deps() (+18 more)

### Community 8 - "src/registry.rs"
Cohesion: 0.08
Nodes (13): decode_value(), decodes_multi_string(), decodes_string_and_trims_terminator(), expand_environment(), hive_handle(), multi_string(), open_key(), OwnedHkey (+5 more)

### Community 9 - "orphan.rs"
Cohesion: 0.16
Nodes (19): GENERIC_DIRECTORIES, is_generic_directory(), only_scans_two_levels_for_executables(), OrphanScanner, paths_overlap(), reports_unclaimed_directories_with_executables(), scanner(), skips_claimed_paths_and_their_children() (+11 more)

### Community 10 - "winget.rs"
Cohesion: 0.36
Nodes (4): discovers_portable_packages(), missing_root_is_not_an_error(), portable_id(), strips_only_hex_hash_suffixes()

### Community 11 - "providers/registry.rs"
Cohesion: 0.26
Nodes (14): expands_install_location(), flags_system_components(), maps_typical_entry(), provider(), registry_guid(), registry_guid_validation(), RegistryAppProvider, root() (+6 more)

### Community 12 - "RegistryKey"
Cohesion: 0.18
Nodes (6): RegistryError, RegistryKey, MockRegistry, registry_error(), reads_real_registry_value(), Win32Registry

### Community 13 - "RegistryReader"
Cohesion: 0.18
Nodes (9): resolve_steam_root(), SystemPaths, RegistryHive, Hkcu, Hklm, RegistryReader, RegistryView, Native32 (+1 more)

### Community 14 - "ports.rs"
Cohesion: 0.10
Nodes (15): RegistryData, Binary, Dword, MultiString, Qword, String, RegistryValueKind, Binary (+7 more)

### Community 15 - "AppEntry"
Cohesion: 0.07
Nodes (40): AppEntry, QueueItemStatus, Cancelled, DryRun, Failed, Pending, RebootRequired, Running (+32 more)

### Community 16 - "heuristics.rs"
Cohesion: 0.08
Nodes (45): CommandArgument, Quoted, Raw, CommandSpec, empty_input_has_no_program(), extension_boundary(), falls_back_to_extension_boundary_without_filesystem(), fs_with() (+37 more)

### Community 17 - "src/process.rs"
Cohesion: 0.07
Nodes (11): Win32Error, Io, Message, Windows, new_job_has_no_active_processes(), Win32Job, launch(), OwnedHandle (+3 more)

### Community 18 - "manifest.json"
Cohesion: 0.50
Nodes (3): description, homepage, version

### Community 25 - "RunnerError"
Cohesion: 0.12
Nodes (12): RunnerError, Appx, Launch, Locks, Message, Restore, Terminate, Wait (+4 more)

### Community 26 - "bcu-core/src/lib.rs"
Cohesion: 0.32
Nodes (8): AppxRemover, ProcessControl, ProcessLauncher, Sleeper, SystemSleeper, RunnerDeps, UninstallOptions, UninstallQueue

### Community 27 - "AppProvider"
Cohesion: 0.20
Nodes (6): AppProvider, discovers_apps_from_custom_root(), ignores_apps_without_current_directory(), missing_root_is_not_an_error(), ScoopAppProvider, WingetAppProvider

### Community 28 - "FileSystem"
Cohesion: 0.14
Nodes (3): DirEntryInfo, FileSystem, AlwaysExists

### Community 29 - "RunningProcess"
Cohesion: 0.15
Nodes (7): ProcessOutcome, Exited, TimedOut, RunningProcess, runs_process_and_reports_exit_code(), Win32ProcessLauncher, Win32RunningProcess

### Community 31 - "tests/engine.rs"
Cohesion: 0.21
Nodes (7): CountingVerifier, FixedProvider, merges_duplicate_provider_results(), orphan_pass_excludes_claimed_locations(), reports_provider_failure_without_losing_other_results(), sorts_by_display_name_then_id(), verifies_uninstaller_signatures_after_dedupe()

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
Cohesion: 0.27
Nodes (5): elevation_check_does_not_panic(), OwnedHandle, quote_argument(), quotes_only_when_needed(), Win32Elevation

### Community 36 - "events.rs"
Cohesion: 0.31
Nodes (6): QueueControl, Abort, AllowKill, SkipApp, SkipCurrent, QueueEvents

### Community 37 - "LockingProcess"
Cohesion: 0.25
Nodes (3): LockingProcess, FakeAppx, FakeControl

### Community 38 - "ElevationError"
Cohesion: 0.29
Nodes (5): ElevationError, Cancelled, ExitCode, Failed, ElevationService

### Community 40 - "RegistryValue"
Cohesion: 0.43
Nodes (4): RegistryValue, entry_from_values(), is_system_component(), string_value()

## Knowledge Gaps
- **104 isolated node(s):** `Msi`, `InnoSetup`, `Nsis`, `InstallShield`, `Squirrel` (+99 more)
  These have ≤1 connection - possible missing edges. (Counts symbols only; 279 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **11 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppEntry` connect `AppEntry` to `arc`, `chocolatey.rs`, `Architecture`, `CertificateStatus`, `ProviderError`, `dedupe.rs`, `steam.rs`, `runner.rs`, `RegistryValue`, `orphan.rs`, `winget.rs`, `providers/registry.rs`, `RegistryKey`, `ports.rs`, `heuristics.rs`, `bcu-core/src/lib.rs`, `AppProvider`, `tests/engine.rs`?**
  _High betweenness centrality (0.146) - this node is a cross-community bridge._
- **What connects `Msi`, `InnoSetup`, `Nsis` to the rest of the system?**
  _104 weakly-connected nodes found - possible missing edges._
- **Should `ProviderError` be split into smaller, more focused modules?**
  _Cohesion score 0.06313497822931785 - nodes in this community are weakly interconnected._
- **Why does `FileSystem` connect `FileSystem` to `arc`, `chocolatey.rs`, `steam.rs`, `RealFileSystem`, `orphan.rs`, `winget.rs`, `RegistryReader`, `ports.rs`, `AppEntry`, `heuristics.rs`, `bcu-core/src/lib.rs`, `AppProvider`, `InMemoryFileSystem`, `tests/engine.rs`?**
  _High betweenness centrality (0.073) - this node is a cross-community bridge._
- **Should `Architecture` be split into smaller, more focused modules?**
  _Cohesion score 0.1 - nodes in this community are weakly interconnected._
- **Why does `RunnerError` connect `RunnerError` to `ProviderError`, `LockingProcess`, `runner.rs`, `appx_remover.rs`, `AppEntry`, `src/process.rs`, `bcu-core/src/lib.rs`, `RunningProcess`?**
  _High betweenness centrality (0.055) - this node is a cross-community bridge._
- **Should `steam.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.12012012012012012 - nodes in this community are weakly interconnected._