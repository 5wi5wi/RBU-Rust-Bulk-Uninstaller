# Graph Report - bcu-rs  (2026-12-06)

## Corpus Check
- cluster-only mode — file stats not available

## Summary
- 498 nodes · 1143 edges · 25 communities (19 shown, 6 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 41 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `6397ef7d`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- AppEntry
- ProviderError
- Architecture
- steam.rs
- elevation.rs
- dedupe.rs
- bcu-win32/src/signature.rs
- ports.rs
- src/registry.rs
- orphan.rs
- InstallerType
- providers/registry.rs
- RegistryKey
- RegistryHive
- RegistryValue
- RegistryValueKind
- registry_error
- Win32Error
- manifest.json
- opencode.json
- bcu-core
- bcu-cli
- bcu-gui

## God Nodes (most connected - your core abstractions)
1. `AppEntry` - 43 edges
2. `ProviderError` - 33 edges
3. `FileSystem` - 29 edges
4. `InstallerType` - 25 edges
5. `RegistryKey` - 24 edges
6. `AppSource` - 24 edges
7. `AppProvider` - 23 edges
8. `RegistryValue` - 20 edges
9. `Architecture` - 19 edges
10. `RegistryError` - 18 edges

## Surprising Connections (you probably didn't know these)
- `appx_error()` --references--> `ProviderError`  [EXTRACTED]
  crates/bcu-win32/src/appx.rs → crates/bcu-core/src/error.rs
- `entry_from_values()` --calls--> `parse_install_date()`  [INFERRED]
  crates/bcu-core/src/providers/registry.rs → crates/bcu-core/src/util.rs
- `maps_typical_entry()` --calls--> `parse_install_date()`  [INFERRED]
  crates/bcu-core/src/providers/registry.rs → crates/bcu-core/src/util.rs
- `entry_from_values()` --calls--> `expand_env_vars()`  [INFERRED]
  crates/bcu-core/src/providers/registry.rs → crates/bcu-core/src/util.rs
- `entry_from_values()` --calls--> `stable_id()`  [INFERRED]
  crates/bcu-core/src/providers/registry.rs → crates/bcu-core/src/util.rs

## Import Cycles
- 2-file cycle: `crates/bcu-core/src/model.rs -> crates/bcu-core/src/ports.rs -> crates/bcu-core/src/model.rs`
- 2-file cycle: `crates/bcu-core/src/providers/appx.rs -> crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/appx.rs`
- 2-file cycle: `crates/bcu-core/src/providers/chocolatey.rs -> crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/chocolatey.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/scoop.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/msi.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/winget.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/registry.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/steam.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/orphan.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/registry.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/signature.rs -> crates/bcu-win32/src/lib.rs`
- 2-file cycle: `crates/bcu-win32/src/elevation.rs -> crates/bcu-win32/src/lib.rs -> crates/bcu-win32/src/elevation.rs`
- 3-file cycle: `crates/bcu-core/src/dedupe.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/engine.rs -> crates/bcu-core/src/dedupe.rs`
- 3-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/steam.rs -> crates/bcu-core/src/providers/steam_vdf.rs -> crates/bcu-core/src/providers/mod.rs`
- 4-file cycle: `crates/bcu-core/src/engine.rs -> crates/bcu-core/src/signature.rs -> crates/bcu-core/src/util.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/engine.rs`
- 4-file cycle: `crates/bcu-core/src/engine.rs -> crates/bcu-core/src/providers/orphan.rs -> crates/bcu-core/src/util.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/engine.rs`
- 4-file cycle: `crates/bcu-core/src/dedupe.rs -> crates/bcu-core/src/util.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/engine.rs -> crates/bcu-core/src/dedupe.rs`

## Communities (25 total, 6 thin omitted)

### Community 0 - "AppEntry"
Cohesion: 0.06
Nodes (29): DiscoveryEngine, DiscoveryOptions, AppEntry, DiscoveryReport, ProviderFailure, AppProvider, DirEntryInfo, FileSystem (+21 more)

### Community 1 - "ProviderError"
Cohesion: 0.09
Nodes (18): ProviderError, MsiProduct, MsiProductSource, FakeProducts, maps_product_with_uninstall_strings(), MsiAppProvider, MsiProduct, normalize_product_code() (+10 more)

### Community 2 - "Architecture"
Cohesion: 0.10
Nodes (20): Architecture, Arm64, Neutral, X64, X86, AppxPackageInfo, AppxPackageSource, AppxAppProvider (+12 more)

### Community 3 - "steam.rs"
Cohesion: 0.12
Nodes (20): accepts_v1_library_folders(), discovers_apps_across_libraries(), looks_like_windows_path(), manifest_entry(), missing_root_is_not_an_error(), parse_library_folders(), parses_fixture_manifest(), skips_not_fully_installed_apps() (+12 more)

### Community 4 - "elevation.rs"
Cohesion: 0.07
Nodes (10): ElevationError, Cancelled, ExitCode, Failed, ElevationService, elevation_check_does_not_panic(), OwnedHandle, quote_argument() (+2 more)

### Community 5 - "dedupe.rs"
Cohesion: 0.11
Nodes (27): app(), dedupe(), does_not_merge_different_publishers(), fill(), find_braced_guid(), identity_merge_requires_publisher_and_version(), installer_priority(), is_braced_guid() (+19 more)

### Community 6 - "bcu-win32/src/signature.rs"
Cohesion: 0.09
Nodes (10): CertificateStatus, Invalid, Unchecked, Unsigned, Valid, classifies_trust_statuses(), classify(), missing_file_is_unchecked_and_is_not_cached_as_invalid() (+2 more)

### Community 7 - "ports.rs"
Cohesion: 0.09
Nodes (5): resolve_steam_root(), SystemPaths, RestorePointError, RestorePointService, Win32RestorePoint

### Community 8 - "src/registry.rs"
Cohesion: 0.09
Nodes (9): decode_value(), decodes_multi_string(), decodes_string_and_trims_terminator(), expand_environment(), multi_string(), read_value(), to_wide(), unknown_value_type_becomes_binary() (+1 more)

### Community 9 - "orphan.rs"
Cohesion: 0.15
Nodes (19): GENERIC_DIRECTORIES, is_generic_directory(), only_scans_two_levels_for_executables(), OrphanScanner, paths_overlap(), reports_unclaimed_directories_with_executables(), scanner(), skips_claimed_paths_and_their_children() (+11 more)

### Community 10 - "InstallerType"
Cohesion: 0.11
Nodes (19): InstallerType, AppX, Burn, Chocolatey, InnoSetup, InstallShield, Msi, Nsis (+11 more)

### Community 11 - "providers/registry.rs"
Cohesion: 0.23
Nodes (17): entry_from_values(), expands_install_location(), flags_system_components(), is_system_component(), maps_typical_entry(), provider(), registry_guid(), registry_guid_validation() (+9 more)

### Community 12 - "RegistryKey"
Cohesion: 0.25
Nodes (4): RegistryError, RegistryKey, RegistryReader, MockRegistry

### Community 13 - "RegistryHive"
Cohesion: 0.16
Nodes (10): RegistryHive, Hkcu, Hklm, RegistryView, Native32, Native64, hive_handle(), open_key() (+2 more)

### Community 14 - "RegistryValue"
Cohesion: 0.18
Nodes (8): RegistryData, Binary, Dword, MultiString, Qword, String, RegistryValue, string_value()

### Community 15 - "RegistryValueKind"
Cohesion: 0.25
Nodes (8): RegistryValueKind, Binary, Dword, ExpandString, MultiString, Other, Qword, String

### Community 16 - "registry_error"
Cohesion: 0.32
Nodes (3): registry_error(), reads_real_registry_value(), Win32Registry

### Community 17 - "Win32Error"
Cohesion: 0.40
Nodes (4): Win32Error, Io, Message, Windows

### Community 18 - "manifest.json"
Cohesion: 0.50
Nodes (3): description, homepage, version

## Knowledge Gaps
- **57 isolated node(s):** `MsiProduct`, `AppX`, `Burn`, `Chocolatey`, `InnoSetup` (+52 more)
  These have ≤1 connection - possible missing edges. (Counts symbols only; 178 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **6 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppEntry` connect `AppEntry` to `ProviderError`, `Architecture`, `steam.rs`, `dedupe.rs`, `bcu-win32/src/signature.rs`, `ports.rs`, `orphan.rs`, `InstallerType`, `providers/registry.rs`, `RegistryKey`?**
  _High betweenness centrality (0.130) - this node is a cross-community bridge._
- **What connects `MsiProduct`, `AppX`, `Burn` to the rest of the system?**
  _57 weakly-connected nodes found - possible missing edges._
- **Should `AppEntry` be split into smaller, more focused modules?**
  _Cohesion score 0.05669710806697108 - nodes in this community are weakly interconnected._
- **Why does `ProviderError` connect `ProviderError` to `AppEntry`, `Architecture`, `steam.rs`, `ports.rs`, `orphan.rs`, `InstallerType`, `providers/registry.rs`?**
  _High betweenness centrality (0.080) - this node is a cross-community bridge._
- **Should `ProviderError` be split into smaller, more focused modules?**
  _Cohesion score 0.09059233449477352 - nodes in this community are weakly interconnected._
- **Why does `RegistryKey` connect `RegistryKey` to `AppEntry`, `ports.rs`, `src/registry.rs`, `providers/registry.rs`, `RegistryHive`, `RegistryValue`, `registry_error`?**
  _High betweenness centrality (0.068) - this node is a cross-community bridge._
- **Should `Architecture` be split into smaller, more focused modules?**
  _Cohesion score 0.10384068278805121 - nodes in this community are weakly interconnected._