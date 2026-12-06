# Graph Report - bcu-rs  (2026-12-06)

## Corpus Check
- 106 files · ~73,691 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 5 file(s) not represented in the graph (top: (none) 2, .nuspec 1, .acf 1)

## Summary
- 1876 nodes · 5216 edges · 88 communities (79 shown, 9 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 221 edges (avg confidence: 0.84)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `1053dd49`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- junk/mod.rs
- runner.rs
- deps
- steam.rs
- dedupe.rs
- bcu-win32/src/signature.rs
- RunnerError
- src/registry.rs
- orphan.rs
- QueueItemStatus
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
- FileSystem
- StartupError
- theme.rs
- sort.rs
- FileSystem
- runtime.rs
- shortcut.rs
- CommandError
- src/process.rs
- RegistryValueKind
- PathRole
- uninstall.rs
- GuiCommand
- Consent
- recycle.rs
- table.rs
- BcuApp
- ProviderError
- UninstallQueue
- runtime.rs
- ExitStatus
- tasks.rs
- safety/mod.rs
- commands/startup.rs
- icons.rs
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
- normalize_name_key
- filters.rs
- RegistryData
- StepState
- RealFileSystem
- .extract_display_icon
- export.rs
- AppSource
- IconResult
- WizardStep
- AppSourceLabel
- StartupScope
- image_from_icon
- ElevationError
- queue.rs

## God Nodes (most connected - your core abstractions)
1. `AppEntry` - 148 edges
2. `FileSystem` - 71 edges
3. `RegistryKey` - 66 edges
4. `Win32Error` - 49 edges
5. `AppSource` - 45 edges
6. `RegistryError` - 39 edges
7. `WizardState` - 38 edges
8. `tokens()` - 37 edges
9. `Context` - 37 edges
10. `SystemPaths` - 37 edges

## Surprising Connections (you probably didn't know these)
- `show()` --calls--> `badge()`  [INFERRED]
  crates/bcu-gui/src/ui/table.rs → crates/bcu-gui/src/ui/mod.rs
- `done()` --calls--> `badge()`  [INFERRED]
  crates/bcu-gui/src/ui/wizard_ui.rs → crates/bcu-gui/src/ui/mod.rs
- `leftovers()` --calls--> `badge()`  [INFERRED]
  crates/bcu-gui/src/ui/wizard_ui.rs → crates/bcu-gui/src/ui/mod.rs
- `running()` --calls--> `badge()`  [INFERRED]
  crates/bcu-gui/src/ui/wizard_ui.rs → crates/bcu-gui/src/ui/mod.rs
- `step_indicator()` --calls--> `badge()`  [INFERRED]
  crates/bcu-gui/src/ui/wizard_ui.rs → crates/bcu-gui/src/ui/mod.rs

## Import Cycles
- 1-file cycle: `crates/bcu-gui/src/state/settings.rs -> crates/bcu-gui/src/state/settings.rs`
- 1-file cycle: `crates/bcu-gui/src/state/view_model.rs -> crates/bcu-gui/src/state/view_model.rs`
- 1-file cycle: `crates/bcu-gui/src/state/wizard.rs -> crates/bcu-gui/src/state/wizard.rs`
- 1-file cycle: `crates/bcu-gui/src/worker/icons.rs -> crates/bcu-gui/src/worker/icons.rs`
- 1-file cycle: `crates/bcu-gui/src/ui/wizard_ui.rs -> crates/bcu-gui/src/ui/wizard_ui.rs`
- 1-file cycle: `crates/bcu-gui/src/state/sort.rs -> crates/bcu-gui/src/state/sort.rs`
- 1-file cycle: `crates/bcu-gui/src/state/filters.rs -> crates/bcu-gui/src/state/filters.rs`
- 1-file cycle: `crates/bcu-core/src/test_support.rs -> crates/bcu-core/src/test_support.rs`
- 1-file cycle: `crates/bcu-win32/src/regedit.rs -> crates/bcu-win32/src/regedit.rs`
- 1-file cycle: `crates/bcu-cli/src/commands/list.rs -> crates/bcu-cli/src/commands/list.rs`
- 1-file cycle: `crates/bcu-win32/src/icon.rs -> crates/bcu-win32/src/icon.rs`
- 2-file cycle: `crates/bcu-core/src/model.rs -> crates/bcu-core/src/ports.rs -> crates/bcu-core/src/model.rs`
- 2-file cycle: `crates/bcu-core/src/lib.rs -> crates/bcu-core/src/startup.rs -> crates/bcu-core/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/lib.rs -> crates/bcu-core/src/paths.rs -> crates/bcu-core/src/lib.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/scoop.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/registry.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/steam.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/providers/mod.rs -> crates/bcu-core/src/providers/winget.rs -> crates/bcu-core/src/providers/mod.rs`
- 2-file cycle: `crates/bcu-core/src/junk/backup.rs -> crates/bcu-core/src/junk/mod.rs -> crates/bcu-core/src/junk/backup.rs`
- 2-file cycle: `crates/bcu-core/src/heuristics.rs -> crates/bcu-core/src/lib.rs -> crates/bcu-core/src/heuristics.rs`

## Communities (88 total, 9 thin omitted)

### Community 0 - "junk/mod.rs"
Cohesion: 0.08
Nodes (30): cleaned(), CleanupResult, failed(), skip(), directory_size(), display_for(), finalize(), hive() (+22 more)

### Community 1 - "runner.rs"
Cohesion: 0.12
Nodes (9): UninstallOptions, Behavior, Timeout, FakeAppx, FakeControl, FakeLauncher, FakeProcess, FakeRestore (+1 more)

### Community 2 - "deps"
Cohesion: 0.39
Nodes (17): appx_package_is_removed_by_full_name(), base_options(), Exit, deps(), dry_run_spawns_nothing(), interactive_cancel_is_not_retried(), locking_process_is_terminated_when_allowed(), missing_uninstaller_is_skipped() (+9 more)

### Community 3 - "steam.rs"
Cohesion: 0.22
Nodes (10): object_get(), parse(), Parser, parses_bare_root_and_escapes(), parses_v1_library_folders(), parses_v2_library_folders_with_comments(), VdfError, VdfValue (+2 more)

### Community 5 - "dedupe.rs"
Cohesion: 0.19
Nodes (17): app(), dedupe(), does_not_merge_different_publishers(), fill(), find_braced_guid(), identity_merge_requires_publisher_and_version(), installer_priority(), is_braced_guid() (+9 more)

### Community 7 - "RunnerError"
Cohesion: 0.10
Nodes (14): ProcessOutcome, Exited, TimedOut, RunnerError, Appx, Launch, Locks, Message (+6 more)

### Community 8 - "src/registry.rs"
Cohesion: 0.06
Nodes (13): decode_value(), decodes_multi_string(), decodes_string_and_trims_terminator(), expand_environment(), multi_string(), RawRegistryValue, read_raw_value_from(), read_value() (+5 more)

### Community 9 - "orphan.rs"
Cohesion: 0.27
Nodes (15): compact_name(), GENERIC_DIRECTORIES, is_generic_directory(), is_generic_name_token(), matches_known_name(), name_tokens(), only_scans_two_levels_for_executables(), paths_overlap() (+7 more)

### Community 10 - "QueueItemStatus"
Cohesion: 0.14
Nodes (11): QueueItemStatus, Cancelled, DryRun, Failed, Pending, RebootRequired, Running, Skipped (+3 more)

### Community 11 - "providers/registry.rs"
Cohesion: 0.15
Nodes (22): helper_string_value_is_available(), RegistryValue, entry_from_values(), expands_install_location(), flags_system_components(), is_system_component(), maps_typical_entry(), provider() (+14 more)

### Community 12 - "RegistryKey"
Cohesion: 0.16
Nodes (5): RegistryError, RegistryKey, MockRegistry, MockRegistry, open_key()

### Community 13 - "backup.rs"
Cohesion: 0.14
Nodes (19): BackupEntry, BackupManifest, encode_reg(), escape_string(), expand_string_is_exported_as_hex_two(), export_tree(), exports_utf16_reg_with_defaults_and_types(), hex_bytes() (+11 more)

### Community 14 - "SystemPaths"
Cohesion: 0.15
Nodes (15): contains_reparse_point(), critical_roots(), is_drive_root(), protected_path_reason(), shared_runtime_segment(), SHARED_RUNTIME_SEGMENTS, shortcut_reason(), USER_DATA_FOLDERS (+7 more)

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
Cohesion: 0.10
Nodes (11): LockingProcess, app(), ConsentPrompt, finished_event_sets_summary(), leftover_scan_inputs(), leftover_scan_only_uses_successful_apps(), options_map_to_core_options(), result() (+3 more)

### Community 22 - "bcu-core"
Cohesion: 0.83
Nodes (4): bcu-cli, bcu-core, bcu-gui, bcu-win32

### Community 23 - "src/startup.rs"
Cohesion: 0.23
Nodes (9): dry_run_never_calls_the_store(), entry(), finds_ids_case_insensitively_and_maps_access_denied(), lists_sorted_and_dedupes_preferring_enabled(), MemoryStore, StartupEntry, StartupManager, StartupStore (+1 more)

### Community 24 - "view_model.rs"
Cohesion: 0.14
Nodes (7): AppListModel, diagnostics_narrow_the_table(), hides_system_components_by_default(), model(), notes_participate_in_search(), search_matches_name_and_terms(), sorting_and_selection_survive_refresh()

### Community 25 - "restart_manager.rs"
Cohesion: 0.10
Nodes (7): collect_dir(), collect_lock_candidates(), MAX_DEPTH, MAX_FILES, missing_path_has_no_locking_processes(), RmSession, terminating_invalid_pid_returns_error()

### Community 26 - "RegistryHive"
Cohesion: 0.13
Nodes (19): view_tag(), RegistryHive, Hkcu, Hklm, RegistryView, Native32, Native64, registry_error() (+11 more)

### Community 27 - "context.rs"
Cohesion: 0.10
Nodes (12): overlays_redirected_known_folders(), reports_failed_known_folders_and_keeps_fallback(), resolve_steam_root(), KnownFolder, Desktop, Documents, StartupCommon, StartupUser (+4 more)

### Community 28 - "worker/mod.rs"
Cohesion: 0.08
Nodes (38): PersistMessage, Save, Shutdown, PersistService, corrupt_file_uses_defaults_with_warning(), future_version_uses_defaults(), load_state(), LoadOutcome (+30 more)

### Community 29 - "icon.rs"
Cohesion: 0.09
Nodes (7): converts_bgra_and_mask_alpha(), IconSpec, keeps_commas_inside_paths(), keeps_real_alpha(), parse_icon_spec(), parses_signed_indices_and_quotes(), rgba_from_bgra()

### Community 30 - "startup/registry.rs"
Cohesion: 0.14
Nodes (18): StartupSource, Run, RunOnce, ScheduledTask, StartupFolder, read_raw_value(), finds_location_by_entry_label(), Location (+10 more)

### Community 31 - "FileSystem"
Cohesion: 0.15
Nodes (13): DiscoveryEngine, DiscoveryOptions, AppProvider, SignatureVerifier, OrphanScanner, SignatureVerification, CountingVerifier, FixedProvider (+5 more)

### Community 32 - "QueueEvent"
Cohesion: 0.15
Nodes (13): QueueEvent, AppAwaitingKillConsent, AppFinished, AppKillingProcesses, AppRetrying, AppSkipped, AppStarted, Finished (+5 more)

### Community 33 - "FileSystem"
Cohesion: 0.07
Nodes (26): FileSystem, ChocolateyAppProvider, discovers_package_from_nuspec(), extracts_simple_tags(), falls_back_to_directory_name_without_nuspec_fields(), ignores_directories_without_nuspec(), xml_tag(), discovers_apps_from_custom_root() (+18 more)

### Community 34 - "StartupError"
Cohesion: 0.20
Nodes (11): StartupError, command_for(), disable_enable_and_delete_round_trip(), DISABLED_SUFFIX, folders(), io_error(), lists_enabled_and_disabled_files(), rejects_path_traversal() (+3 more)

### Community 35 - "theme.rs"
Cohesion: 0.13
Nodes (24): accent(), accent_fill(), apply(), assert_contrast(), channel(), contrast(), danger(), DARK (+16 more)

### Community 36 - "sort.rs"
Cohesion: 0.13
Nodes (23): app(), certificate_rank(), compare(), name_key(), none_sizes_sort_last(), note(), optional_text(), optional_value() (+15 more)

### Community 37 - "FileSystem"
Cohesion: 0.29
Nodes (15): app(), appdata_candidates_match_app_and_publisher_children(), collect(), collect_appdata(), collect_shortcuts(), collect_tasks(), is_publisher_parent(), local_appdata_programs_is_scanned() (+7 more)

### Community 38 - "runtime.rs"
Cohesion: 0.09
Nodes (19): RealFileWriter, RestorePointError, RestorePointService, AppxRemover, ProcessControl, ProcessLauncher, Sleeper, SystemSleeper (+11 more)

### Community 39 - "shortcut.rs"
Cohesion: 0.13
Nodes (4): ShortcutError, resolve_sta(), to_shortcut_error(), to_wide()

### Community 40 - "CommandError"
Cohesion: 0.23
Nodes (12): run(), run(), run(), mutate(), run(), print_text_summary(), resolve_targets(), run() (+4 more)

### Community 41 - "src/process.rs"
Cohesion: 0.17
Nodes (5): launch(), OwnedHandle, resolve_program(), resolves_bare_executable_from_system32(), wide()

### Community 42 - "RegistryValueKind"
Cohesion: 0.25
Nodes (8): RegistryValueKind, Binary, Dword, ExpandString, MultiString, Other, Qword, String

### Community 43 - "PathRole"
Cohesion: 0.26
Nodes (12): PathRole, AppDataDirectory, InstallDirectory, Other, PublisherDirectory, Shortcut, content_risk(), ContentRisk (+4 more)

### Community 44 - "uninstall.rs"
Cohesion: 0.16
Nodes (16): app(), can_run_noninteractive(), job_statuses(), junk_partition(), junk_partition_accepts_dry_run_only_in_dry_run(), junk_partition_keeps_only_completed_uninstalls(), noninteractive_allows_appx_without_quiet_string(), print_progress() (+8 more)

### Community 45 - "GuiCommand"
Cohesion: 0.16
Nodes (7): NoteEditor, show(), empty_hint(), scope_label(), show(), show_delete_confirm(), StartupUiState

### Community 46 - "Consent"
Cohesion: 0.40
Nodes (5): Consent, Aborted, Allowed, Skipped, TimedOut

### Community 47 - "recycle.rs"
Cohesion: 0.10
Nodes (13): DeleteMode, Permanent, RecycleBin, RemoveError, RemoveOutcome, PermanentlyDeleted, Recycled, TestRemover (+5 more)

### Community 48 - "table.rs"
Cohesion: 0.11
Nodes (19): architecture_label(), installer_label(), certificate_tone(), quiet_tone(), icon_cell(), mono(), name_cell(), RowAction (+11 more)

### Community 49 - "BcuApp"
Cohesion: 0.11
Nodes (5): BcuApp, StatusMessage, Tab, Applications, Startup

### Community 50 - "ProviderError"
Cohesion: 0.07
Nodes (31): ProviderError, Architecture, Arm64, Neutral, X64, X86, AppxPackageInfo, AppxPackageSource (+23 more)

### Community 51 - "UninstallQueue"
Cohesion: 0.17
Nodes (8): QueueControl, Abort, AllowKill, SkipApp, SkipCurrent, QueueEvents, UninstallQueue, ActiveQueue

### Community 52 - "runtime.rs"
Cohesion: 0.08
Nodes (21): CleanupEngine, CleanupOptions, JunkScanner, SystemPaths, FileRemover, FileWriter, RegistryWriter, ShortcutResolver (+13 more)

### Community 53 - "ExitStatus"
Cohesion: 0.16
Nodes (10): ListArgs, formats_human_readable_sizes(), human_size(), source_name(), ExitStatus, Failure, Partial, Reboot (+2 more)

### Community 54 - "tasks.rs"
Cohesion: 0.11
Nodes (29): Win32Error, Io, Message, Windows, decode_xml_entities(), decodes_numeric_entities(), folder_folders(), folder_get_task() (+21 more)

### Community 55 - "safety/mod.rs"
Cohesion: 0.15
Nodes (17): blocks_only_generic_names(), generic_registry_reason(), GENERIC_TOKENS, generic_tokens_only(), is_generic_only(), app(), engine(), install_location_is_very_good() (+9 more)

### Community 56 - "commands/startup.rs"
Cohesion: 0.23
Nodes (10): StartupArgs, StartupCommand, Delete, Disable, Enable, List, StartupListArgs, StartupMutateArgs (+2 more)

### Community 57 - "icons.rs"
Cohesion: 0.24
Nodes (11): excludes_generic_launchers(), falls_back_to_quoted_uninstaller(), first_program(), handles_unquoted_exe_with_arguments(), icon_spec_for(), IconRequest, Load, Shutdown (+3 more)

### Community 59 - "ElevationService"
Cohesion: 0.21
Nodes (6): ElevationService, elevation_check_does_not_panic(), OwnedHandle, quote_argument(), quotes_only_when_needed(), Win32Elevation

### Community 60 - "wizard_ui.rs"
Cohesion: 0.18
Nodes (27): format_size(), quiet_label(), semibold(), cleanup_status_label(), confidence_tone(), danger_button(), ghost_button(), primary_button() (+19 more)

### Community 61 - "InstallerType"
Cohesion: 0.13
Nodes (15): InstallerType, AppX, Burn, Chocolatey, InnoSetup, InstallShield, Msi, Nsis (+7 more)

### Community 62 - "src/msi.rs"
Cohesion: 0.17
Nodes (7): TaskMemGuard, is_hidden_system_component(), product_info(), read_product(), to_wide(), reads_real_registry_value(), Win32Registry

### Community 63 - "junk/registry.rs"
Cohesion: 0.19
Nodes (16): JunkFailure, app(), collect(), collect_app_keys(), collect_services(), finds_exact_uninstall_and_publisher_app_keys(), finds_services_pointing_inside_install_location(), ScannedRegistry (+8 more)

### Community 64 - "ui/mod.rs"
Cohesion: 0.11
Nodes (20): CleanupStatus, Cleaned, DryRun, Failed, Recycled, Skipped, badge(), card_frame() (+12 more)

### Community 65 - "CertificateStatus"
Cohesion: 0.22
Nodes (9): CertificateStatus, Invalid, Unchecked, Unsigned, Valid, certificate_label(), classifies_trust_statuses(), classify() (+1 more)

### Community 66 - "GuiCommand"
Cohesion: 0.18
Nodes (11): GuiCommand, Cleanup, DeleteStartup, LoadStartup, OpenInstallDir, OpenRegedit, QueueControl, Rescan (+3 more)

### Community 67 - "with_sta"
Cohesion: 0.17
Nodes (7): with_sta(), collect_tasks(), connect(), folder_delete_task(), service_get_folder(), split_task_path(), splits_root_and_nested_task_paths()

### Community 68 - "StartupListing"
Cohesion: 0.20
Nodes (6): StartupFailure, StartupListing, merge(), Win32StartupStore, failure(), TaskStartup

### Community 69 - "ConfidenceLevel"
Cohesion: 0.10
Nodes (16): Cli, Command, Export, List, ScanJunk, Startup, Uninstall, parse_confidence() (+8 more)

### Community 71 - "QuietSupport"
Cohesion: 0.33
Nodes (7): merge_quiet_support(), quiet_support_rank(), QuietSupport, Supported, Uncertain, Unknown, Unsupported

### Community 72 - "normalize_name_key"
Cohesion: 0.38
Nodes (9): allows_only_the_exact_uninstall_key(), app(), blocks_critical_hives_and_windows_subtrees(), normalize_registry_path(), PROTECTED_PREFIXES, protected_registry_reason(), publisher_only_app_key_is_blocked(), UNINSTALL_ROOTS (+1 more)

### Community 73 - "filters.rs"
Cohesion: 0.19
Nodes (10): AppEntry, DiscoveryReport, ProviderFailure, has_executable_work(), app(), appx_without_command_is_not_invalid(), defaults_hide_system_but_show_categories(), diagnostic_filters_narrow() (+2 more)

### Community 74 - "RegistryData"
Cohesion: 0.33
Nodes (6): RegistryData, Binary, Dword, MultiString, Qword, String

### Community 75 - "StepState"
Cohesion: 0.50
Nodes (4): StepState, Complete, Current, Upcoming

### Community 76 - "RealFileSystem"
Cohesion: 0.11
Nodes (4): DirEntryInfo, RealFileSystem, strip_verbatim_prefix(), AlwaysExists

### Community 78 - ".extract_display_icon"
Cohesion: 0.27
Nodes (6): extract_icon(), is_ico(), load_ico(), OwnedIcon, wide(), Win32IconExtractor

### Community 79 - "export.rs"
Cohesion: 0.18
Nodes (10): ExportArgs, csv_bytes(), CSV_HEADER, path_text(), run(), installer_name(), escape(), escapes_commas_quotes_and_newlines() (+2 more)

### Community 80 - "AppSource"
Cohesion: 0.13
Nodes (15): parse_source(), AppSource, AppX, Chocolatey, Msi, Orphaned, Registry, Scoop (+7 more)

### Community 81 - "IconResult"
Cohesion: 0.17
Nodes (7): IconResult, Failed, Loaded, IconSlot, Failed, Ready, IconImage

### Community 82 - "WizardStep"
Cohesion: 0.29
Nodes (7): WizardStep, Done, Leftovers, Options, Review, Running, STEPS

### Community 87 - "StartupScope"
Cohesion: 0.40
Nodes (3): StartupScope, Machine, User

### Community 88 - "image_from_icon"
Cohesion: 0.32
Nodes (4): image_from_icon(), OwnedBitmap, OwnedDc, read_pixels()

### Community 91 - "ElevationError"
Cohesion: 0.40
Nodes (4): ElevationError, Cancelled, ExitCode, Failed

### Community 92 - "queue.rs"
Cohesion: 0.15
Nodes (14): CommandSpec, QueueResult, classify_exit(), command_for(), CONSENT_POLL, dry_run_result(), ExitKind, Cancelled (+6 more)

## Knowledge Gaps
- **205 isolated node(s):** `Neutral`, `Accent`, `Success`, `Warning`, `Danger` (+200 more)
  These have ≤1 connection - possible missing edges. (Counts symbols only; 563 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **9 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppEntry` connect `filters.rs` to `junk/mod.rs`, `runner.rs`, `deps`, `dedupe.rs`, `orphan.rs`, `providers/registry.rs`, `RegistryKey`, `SystemPaths`, `Shared`, `heuristics.rs`, `WizardState`, `view_model.rs`, `context.rs`, `worker/mod.rs`, `FileSystem`, `FileSystem`, `sort.rs`, `FileSystem`, `runtime.rs`, `CommandError`, `PathRole`, `uninstall.rs`, `table.rs`, `ProviderError`, `UninstallQueue`, `runtime.rs`, `safety/mod.rs`, `icons.rs`, `wizard_ui.rs`, `InstallerType`, `junk/registry.rs`, `CertificateStatus`, `QuietSupport`, `normalize_name_key`, `AppSource`, `queue.rs`?**
  _High betweenness centrality (0.217) - this node is a cross-community bridge._
- **Are the 2 inferred relationships involving `RegistryKey` (e.g. with `finalize()` and `registry_candidate()`) actually correct?**
  _`RegistryKey` has 2 INFERRED edges - model-reasoned connections that need verification._
- **What connects `Neutral`, `Accent`, `Success` to the rest of the system?**
  _205 weakly-connected nodes found - possible missing edges._
- **Should `junk/mod.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.08478513356562137 - nodes in this community are weakly interconnected._
- **Why does `RegistryKey` connect `RegistryKey` to `junk/mod.rs`, `runtime.rs`, `normalize_name_key`, `filters.rs`, `src/registry.rs`, `providers/registry.rs`, `uninstall.rs`, `backup.rs`, `PathRole`, `SystemPaths`, `runtime.rs`, `startup/registry.rs`, `safety/mod.rs`, `RegistryHive`, `context.rs`, `src/msi.rs`, `junk/registry.rs`?**
  _High betweenness centrality (0.063) - this node is a cross-community bridge._
- **Should `runner.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.11857707509881422 - nodes in this community are weakly interconnected._
- **Why does `RunnerError` connect `RunnerError` to `runner.rs`, `runtime.rs`, `src/process.rs`, `Shared`, `ProviderError`, `WizardState`, `restart_manager.rs`, `queue.rs`?**
  _High betweenness centrality (0.042) - this node is a cross-community bridge._