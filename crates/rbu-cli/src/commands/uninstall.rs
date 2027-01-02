use std::collections::{HashMap, HashSet};
use std::path::Path;

use rbu_core::{
    CleanupEngine, CleanupOptions, CleanupReport, CleanupSummary, ConfidenceLevel, DeleteMode,
    JunkReport, QueueControl, QueueEvent, QueueEvents, QueueItemStatus, QueueResult, QueueSummary,
    RunnerDeps, UninstallOptions, UninstallQueue,
};
use serde::Serialize;

use crate::cli::UninstallArgs;
use crate::context::Context;
use crate::exit::{CommandError, ExitStatus};
use crate::output;

#[derive(Serialize)]
struct ActionPlan {
    app_id: String,
    requires_admin: bool,
    blocked: Option<String>,
    cleanup: Option<ConfidenceLevel>,
    include_app_data: bool,
    reboot_cleanup_requires_admin: bool,
}

#[derive(Serialize)]
struct UninstallOutput {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    plan: Vec<ActionPlan>,
    uninstall: QueueSummary,
    cleanup: Option<CleanupView>,
    junk: Option<JunkReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    preset: Option<PresetOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    quirks: Option<Vec<QuirkOutput>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize)]
struct QuirkOutput {
    app_id: String,
    #[serde(flatten)]
    info: rbu_core::QuirkInfo,
}

#[derive(Serialize)]
struct CleanupView {
    #[serde(flatten)]
    report: CleanupReport,
    summary: CleanupSummary,
}

#[derive(Serialize)]
struct PresetOutput {
    name: Option<String>,
    format: &'static str,
    matched: usize,
    missing: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ambiguous: Vec<rbu_core::AmbiguousPresetMatch>,
    unmatched_rules: Vec<String>,
    ignored_rules: Vec<rbu_core::BculIgnoredRule>,
    ignored_count: usize,
}

const AMBIGUOUS_PRESET_ERROR: &str =
    "preset contains ambiguous app references; no uninstall was started";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct PresetResolutionSummary {
    matched: usize,
    missing: usize,
    ambiguous: usize,
}

pub fn run(args: UninstallArgs, context: &Context) -> Result<ExitStatus, CommandError> {
    if args.targets.is_empty() && args.preset.is_none() {
        return Err(CommandError::fatal(
            "provide at least one APP_ID_OR_LIST_FILE or --preset <PATH>",
            args.json,
        ));
    }
    if args.preset.is_some() && !args.targets.is_empty() {
        return Err(CommandError::fatal(
            "--preset cannot be combined with explicit app targets",
            args.json,
        ));
    }
    let target_ids = if args.preset.is_none() {
        Some(resolve_targets(&args.targets, args.json)?)
    } else {
        None
    };
    let (include_windows_features, include_windows_updates) =
        uninstall_windows_component_scope(&args, target_ids.as_deref().unwrap_or(&[]));
    let portable = args.portable.folder_configs();
    let discovered = context
        .discovery_with_portable(&portable, include_windows_features, include_windows_updates)
        .discover();
    if context.scan_cancelled() {
        return Err(CommandError::fatal("Scan cancelled.", args.json));
    }
    for failure in &discovered.failures {
        output::diagnostic(format_args!(
            "warning: {}: {}",
            failure.provider, failure.message
        ));
    }

    if args.remove_junk.is_some() {
        discovered
            .check_owners()
            .map_err(|message| CommandError::fatal(message, args.json))?;
    }
    let mut preset_output = None;
    let mut preset_status = PresetResolutionSummary::default();
    let mut selected = if let Some(path) = args.preset.as_deref() {
        let loaded = load_preset_selection(path, &discovered.apps, args.json)?;
        if loaded.format == "bcul" {
            if !args.json {
                output::diagnostic(format_args!(
                    ".bcul import: {} installed app(s) matched",
                    loaded.selected.len()
                ));
                if !loaded.unmatched_rules.is_empty() {
                    output::diagnostic(format_args!(
                        "warning: .bcul rule(s) matched no installed app: {}",
                        loaded.unmatched_rules.join(", ")
                    ));
                }
                if !loaded.ignored_rules.is_empty() {
                    output::diagnostic(format_args!(
                        "info: {} command/unsupported .bcul rule(s) safely ignored; RBU only uses its own freshly discovered uninstall commands",
                        loaded.ignored_rules.len()
                    ));
                    for rule in &loaded.ignored_rules {
                        output::diagnostic(format_args!("  - {}: {}", rule.rule, rule.reason));
                    }
                }
            }
        } else if !loaded.missing.is_empty() && !args.json {
            output::diagnostic(format_args!(
                "warning: preset app(s) not installed: {}",
                loaded.missing.join(", ")
            ));
        }
        let ambiguous = !loaded.ambiguous.is_empty();
        if ambiguous && !args.json {
            print_ambiguous_preset(&loaded.ambiguous);
        }
        preset_status = loaded.resolution_summary();
        if ambiguous {
            if args.json {
                output::print_json(&blocked_preset_output(&loaded), true)?;
            }
            return Ok(ExitStatus::Failure);
        }
        preset_output = Some(loaded.output());
        loaded.selected
    } else {
        let target_ids = target_ids.expect("explicit targets resolved above");
        let by_id: HashMap<String, rbu_core::AppEntry> = discovered
            .apps
            .iter()
            .cloned()
            .map(|app| (app.id.to_ascii_lowercase(), app))
            .collect();
        let mut seen = HashSet::new();
        let mut selected = Vec::new();
        let mut unknown = Vec::new();
        for id in &target_ids {
            if !seen.insert(id.to_ascii_lowercase()) {
                continue;
            }
            match by_id.get(&id.to_ascii_lowercase()) {
                Some(app) => selected.push(app.clone()),
                None => unknown.push(id.clone()),
            }
        }
        if !unknown.is_empty() {
            return Err(CommandError::fatal(
                format!("application id(s) not found: {}", unknown.join(", ")),
                args.json,
            ));
        }
        selected
    };
    if let Some(source) = args.source {
        selected.retain(|app| app.source == source);
        if selected.is_empty() {
            return Err(CommandError::fatal(
                format!("no selected applications match source {source:?}"),
                args.json,
            ));
        }
    }

    let options = uninstall_options(&args);
    let dry_run_quirks = args.dry_run.then(|| quirk_outputs(&selected));
    let admin: HashSet<_> = selected
        .iter()
        .filter(|a| a.source.requires_elevation())
        .map(|a| a.id.clone())
        .collect();
    let summary = if selected.is_empty() {
        QueueSummary::default()
    } else {
        run_queue(selected, options, context.runner_deps(), args.json)?
    };
    let plan: Vec<_> = summary
        .results
        .iter()
        .map(|r| {
            let eligible = job_statuses(args.dry_run)(r.status);
            ActionPlan {
                app_id: r.app_id.clone(),
                requires_admin: admin.contains(&r.app_id),
                blocked: (r.status == QueueItemStatus::Skipped)
                    .then(|| r.message.clone())
                    .flatten(),
                cleanup: args.remove_junk.filter(|_| eligible),
                include_app_data: eligible && args.include_app_data,
                reboot_cleanup_requires_admin: eligible && args.delete_on_reboot,
            }
        })
        .collect();

    let mut cleanup_error: Option<String> = None;
    let cleanup = if let Some(level) = args.remove_junk {
        let current = if args.dry_run {
            Ok(None)
        } else {
            context
                .discovery_with_portable(
                    &portable,
                    include_windows_features,
                    include_windows_updates,
                )
                .discover()
                .into_owners()
                .map(Some)
                .map_err(|message| format!("Uninstall finished. Cleanup skipped. {message}"))
        };
        match current {
            Err(message) => {
                cleanup_error = Some(message);
                None
            }
            Ok(current) => {
                let (uninstalled, previous) =
                    junk_partition(&discovered.apps, &summary, args.dry_run);
                let mut remaining = current.unwrap_or(previous);
                for old in &uninstalled {
                    if let Some(live) = remaining.iter().find(|row| row.id == old.id) {
                        if !old.same_target(live)
                            || !rbu_core::is_dead_registry_entry(live, context.fs.as_ref())
                        {
                            cleanup_error = Some(format!(
                                "Cleanup skipped. {} is still registered or has changed. Scan again.",
                                old.display_name
                            ));
                            break;
                        }
                        remaining.retain(|a| a.id != old.id);
                    }
                }
                if cleanup_error.is_none() {
                    Some(run_cleanup(
                        level,
                        args.junk_depth,
                        args.dry_run,
                        args.delete_on_reboot,
                        args.include_app_data,
                        args.no_quarantine,
                        args.permanent,
                        &uninstalled,
                        &remaining,
                        context,
                    ))
                } else {
                    None
                }
            }
        }
    } else {
        None
    };
    let junk = cleanup.as_ref().map(|(_, report)| report.clone());
    let cleanup_report = cleanup.map(|(cleanup, _)| cleanup);

    let mut status = status_for(
        &summary,
        cleanup_report.as_ref(),
        args.dry_run,
        preset_status,
    );
    if cleanup_error.is_some() {
        status = if summary.succeeded() > 0 || summary.reboot_required() > 0 {
            ExitStatus::Partial
        } else {
            ExitStatus::Failure
        };
    }

    if args.json {
        output::print_json(
            &UninstallOutput {
                plan,
                uninstall: summary,
                cleanup: cleanup_report.map(|report| CleanupView {
                    summary: report.summary(),
                    report,
                }),
                junk,
                preset: preset_output,
                quirks: dry_run_quirks,
                error: cleanup_error,
            },
            true,
        )?;
    } else {
        for item in &plan {
            output::diagnostic(format_args!(
                "{}  admin={}  cleanup={}  app-data={}  reboot-cleanup-admin={}",
                output::cell(&item.app_id),
                item.requires_admin,
                item.cleanup.map_or("none", |level| level.label()),
                item.include_app_data,
                item.reboot_cleanup_requires_admin
            ));
        }
        print_text_summary(&summary, cleanup_report.as_ref(), dry_run_quirks.as_deref())?;
        if let Some(message) = cleanup_error {
            output::diagnostic(format_args!("error: {message}"));
        }
    }
    Ok(status)
}

fn ambiguous_preset_lines(ambiguous: &[rbu_core::AmbiguousPresetMatch]) -> Vec<String> {
    ambiguous
        .iter()
        .map(|item| {
            let label = if item.reference.name.trim().is_empty() {
                item.reference.id.as_str()
            } else {
                item.reference.name.as_str()
            };
            format!(
                "{} (preset id {:?}) matches multiple installed apps: {}",
                output::cell(label),
                item.reference.id,
                item.candidate_ids.join(", ")
            )
        })
        .collect()
}

fn print_ambiguous_preset(ambiguous: &[rbu_core::AmbiguousPresetMatch]) {
    output::diagnostic(format_args!("error: {AMBIGUOUS_PRESET_ERROR}:"));
    for line in ambiguous_preset_lines(ambiguous) {
        output::diagnostic(format_args!("  - {line}"));
    }
    output::diagnostic(format_args!(
        "Resolve each ambiguous entry with an exact installed app id and try again."
    ));
}

fn blocked_preset_output(loaded: &LoadedPresetSelection) -> UninstallOutput {
    UninstallOutput {
        plan: Vec::new(),
        uninstall: QueueSummary::default(),
        cleanup: None,
        junk: None,
        preset: Some(loaded.output()),
        quirks: None,
        error: Some(AMBIGUOUS_PRESET_ERROR.to_owned()),
    }
}

fn quirk_outputs(apps: &[rbu_core::AppEntry]) -> Vec<QuirkOutput> {
    apps.iter()
        .filter_map(|app| {
            rbu_core::resolve_quirk(app).map(|quirk| QuirkOutput {
                app_id: app.id.clone(),
                info: quirk.info(),
            })
        })
        .collect()
}

/// Which opt-in Windows component providers this uninstall must query.
///
/// Ordinary app uninstalls never pay WMI/CBS startup cost. A component
/// provider is requested only when `--source` names it, an explicit target id
/// uses its `winfeature:`/`winupdate:` prefix, or a preset/wildcard rule can
/// select it.
fn uninstall_windows_component_scope(args: &UninstallArgs, target_ids: &[String]) -> (bool, bool) {
    match args.source {
        Some(rbu_core::AppSource::WindowsFeature) => return (true, false),
        Some(rbu_core::AppSource::WindowsUpdate) => return (false, true),
        Some(_) => return (false, false),
        None => {}
    }

    let mut scope = (false, false);
    for id in target_ids {
        merge_component_scope(&mut scope, target_id_scope(id));
    }
    if let Some(path) = args.preset.as_deref() {
        merge_component_scope(&mut scope, preset_file_scope(path));
    }
    scope
}

fn merge_component_scope(target: &mut (bool, bool), source: (bool, bool)) {
    target.0 |= source.0;
    target.1 |= source.1;
}

fn target_id_scope(raw: &str) -> (bool, bool) {
    let value = raw.trim().to_ascii_lowercase();
    let mut features = value.starts_with("winfeature:");
    let mut updates = value.starts_with("winupdate:");
    if value.contains('*') || value.contains('?') {
        if value.contains("winfeature") {
            features = true;
        } else if value.contains("winupdate") {
            updates = true;
        } else {
            features = true;
            updates = true;
        }
    }
    (features, updates)
}

fn text_component_hint(raw: &str) -> (bool, bool) {
    let value = raw.to_ascii_lowercase();
    let features = value.contains("windows feature")
        || value.contains("windows-feature")
        || value.contains("winfeature:")
        || value.contains("windowsfeature");
    let updates = value.contains("windows update")
        || value.contains("windows-update")
        || value.contains("winupdate:")
        || value.contains("windowsupdate")
        || value.trim_start().starts_with("kb");
    (features, updates)
}

fn source_scope(raw: &str) -> (bool, bool) {
    let compact: String = raw
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    (compact == "windowsfeature", compact == "windowsupdate")
}

fn rbul_preset_scope(preset: &rbu_core::RbulPreset) -> (bool, bool) {
    let mut scope = (false, false);
    for reference in &preset.apps {
        if let Some(source) = reference.source.as_deref() {
            merge_component_scope(&mut scope, source_scope(source));
        }
        merge_component_scope(&mut scope, target_id_scope(&reference.id));
        merge_component_scope(&mut scope, text_component_hint(&reference.name));
    }
    let filters = &preset.filters;
    for source in &filters.sources {
        merge_component_scope(&mut scope, source_scope(source));
    }
    for id in &filters.ids {
        merge_component_scope(&mut scope, target_id_scope(id));
    }
    for name in filters.names.iter().chain(filters.publishers.iter()) {
        merge_component_scope(&mut scope, text_component_hint(name));
    }
    // Filter rules without a source/name/id restriction can match every app;
    // only a source/name hint above proves a Windows component is wanted.
    scope
}

fn preset_file_scope(path: &Path) -> (bool, bool) {
    let is_bcul = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("bcul"));
    let limit = if is_bcul {
        rbu_core::MAX_BCUL_BYTES
    } else {
        rbu_core::MAX_PRESET_BYTES
    };
    let Ok(bytes) = rbu_core::read_file_bounded(path, limit, "preset") else {
        return (false, false);
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return (false, false);
    };
    if is_bcul {
        return text_component_hint(&text);
    }
    rbu_core::parse_preset_json(&text).map_or((false, false), |preset| rbul_preset_scope(&preset))
}

fn resolve_targets(targets: &[String], json: bool) -> Result<Vec<String>, CommandError> {
    if targets.len() == 1 && Path::new(&targets[0]).is_file() {
        let bytes = rbu_core::read_file_bounded(
            Path::new(&targets[0]),
            rbu_core::MAX_PRESET_BYTES,
            &format!("target list {}", targets[0]),
        )
        .map_err(|error| CommandError::fatal(error, json))?;
        let text = String::from_utf8(bytes).map_err(|error| {
            CommandError::fatal(
                format!("failed to read target list {}: {error}", targets[0]),
                json,
            )
        })?;
        // `rbu_core::parse_app_id_list` is the reader the GUI's export is
        // tested against, so a list written by either surface always parses.
        let ids = rbu_core::parse_app_id_list(&text);
        if ids.is_empty() {
            return Err(CommandError::fatal(
                format!("target list is empty: {}", targets[0]),
                json,
            ));
        }
        return Ok(ids);
    }
    Ok(targets.to_vec())
}

fn select_preset_apps(
    preset: &rbu_core::RbulPreset,
    apps: &[rbu_core::AppEntry],
) -> (Vec<rbu_core::AppEntry>, rbu_core::PresetResolution) {
    let resolution = rbu_core::resolve_preset(preset, apps);
    let selected = resolution
        .selected
        .iter()
        .filter_map(|index| apps.get(*index))
        .cloned()
        .collect();
    (selected, resolution)
}

struct LoadedPresetSelection {
    name: Option<String>,
    format: &'static str,
    selected: Vec<rbu_core::AppEntry>,
    missing: Vec<String>,
    ambiguous: Vec<rbu_core::AmbiguousPresetMatch>,
    unmatched_rules: Vec<String>,
    ignored_rules: Vec<rbu_core::BculIgnoredRule>,
}

impl LoadedPresetSelection {
    fn output(&self) -> PresetOutput {
        PresetOutput {
            name: self.name.clone(),
            format: self.format,
            matched: self.selected.len(),
            missing: self.missing.clone(),
            ambiguous: self.ambiguous.clone(),
            unmatched_rules: self.unmatched_rules.clone(),
            ignored_rules: self.ignored_rules.clone(),
            ignored_count: self.ignored_rules.len(),
        }
    }

    fn resolution_summary(&self) -> PresetResolutionSummary {
        PresetResolutionSummary {
            matched: self.selected.len(),
            missing: self.missing.len(),
            ambiguous: self.ambiguous.len(),
        }
    }
}

fn load_preset_selection(
    path: &Path,
    apps: &[rbu_core::AppEntry],
    json: bool,
) -> Result<LoadedPresetSelection, CommandError> {
    let is_bcul = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("bcul"));
    if is_bcul {
        let bytes = rbu_core::read_file_bounded(
            path,
            rbu_core::MAX_BCUL_BYTES,
            &format!(".bcul list {}", path.display()),
        )
        .map_err(|error| CommandError::fatal(error, json))?;
        let result = rbu_core::import_bcul(&bytes, apps)
            .map_err(|error| CommandError::fatal(error, json))?;
        let selected: Vec<rbu_core::AppEntry> = result
            .matched_ids
            .iter()
            .filter_map(|id| apps.iter().find(|app| app.id == *id))
            .cloned()
            .collect();
        if selected.is_empty() {
            return Err(CommandError::fatal(
                "bcul list matched no installed applications",
                json,
            ));
        }
        return Ok(LoadedPresetSelection {
            name: path
                .file_name()
                .and_then(|name| name.to_str())
                .map(ToOwned::to_owned),
            format: "bcul",
            selected,
            missing: Vec::new(),
            ambiguous: Vec::new(),
            unmatched_rules: result.unmatched_rules,
            ignored_rules: result.ignored_rules,
        });
    }
    let bytes = rbu_core::read_file_bounded(
        path,
        rbu_core::MAX_PRESET_BYTES,
        &format!("preset {}", path.display()),
    )
    .map_err(|error| CommandError::fatal(error, json))?;
    let text = String::from_utf8(bytes).map_err(|error| {
        CommandError::fatal(
            format!("failed to read preset {}: {error}", path.display()),
            json,
        )
    })?;
    let preset =
        rbu_core::parse_preset_json(&text).map_err(|error| CommandError::fatal(error, json))?;
    let (selected, resolution) = select_preset_apps(&preset, apps);
    if selected.is_empty() && resolution.ambiguous.is_empty() {
        return Err(CommandError::fatal(
            "preset matched no installed applications",
            json,
        ));
    }
    Ok(LoadedPresetSelection {
        name: preset.name,
        format: "rbul",
        selected,
        missing: resolution.missing,
        ambiguous: resolution.ambiguous,
        unmatched_rules: Vec::new(),
        ignored_rules: Vec::new(),
    })
}

/// Translate the command-line flags into the queue options the core runner
/// understands. `--kill-locking` is the CLI spelling of the GUI's
/// `kill_locking` wizard option.
fn uninstall_options(args: &UninstallArgs) -> UninstallOptions {
    UninstallOptions {
        dry_run: args.dry_run,
        quiet: args.quiet || !args.interactive,
        silent_only: !args.interactive,
        create_restore_point: args.restore_point,
        auto_kill_locking_processes: args.kill_locking,
        ..UninstallOptions::default()
    }
}

fn run_queue(
    apps: Vec<rbu_core::AppEntry>,
    options: UninstallOptions,
    deps: RunnerDeps,
    json: bool,
) -> Result<QueueSummary, CommandError> {
    let (queue, events) = UninstallQueue::new(apps, options, deps);
    let handle = std::thread::Builder::new()
        .name("rbu-uninstall".into())
        .spawn(move || queue.run())
        .map_err(|error| {
            CommandError::fatal(format!("Could not start uninstall worker: {error}"), json)
        })?;
    let QueueEvents { events, control } = events;
    let mut finished = None;
    for event in events {
        if !json {
            print_progress(&event);
        }
        match event {
            QueueEvent::AppAwaitingKillConsent {
                app_id, request_id, ..
            } => {
                let _ = control.send(QueueControl::DenyKill { app_id, request_id });
                if !json {
                    output::diagnostic(format_args!(
                        "  locking processes detected; skipping (non-interactive)"
                    ));
                }
            }
            QueueEvent::Finished { summary } => {
                finished = Some(summary);
                break;
            }
            _ => {}
        }
    }
    let summary = handle
        .join()
        .map_err(|_| CommandError::fatal("uninstall worker panicked", json))?;
    Ok(finished.unwrap_or(summary))
}

fn print_progress(event: &QueueEvent) {
    match event {
        QueueEvent::Started { total, dry_run } => {
            output::diagnostic(format_args!(
                "{} application(s){}",
                total,
                if *dry_run { " (dry run)" } else { "" }
            ));
        }
        QueueEvent::RestorePointCreating => {
            output::diagnostic(format_args!("creating restore point"))
        }
        QueueEvent::RestorePointCreated => {
            output::diagnostic(format_args!("restore point created"))
        }
        QueueEvent::RestorePointFailed { message } => {
            output::diagnostic(format_args!("restore point failed: {message}"))
        }
        QueueEvent::AppStarted { display_name, .. } => {
            output::diagnostic(format_args!("uninstalling {display_name}"))
        }
        QueueEvent::AppRetrying {
            attempt,
            reason,
            delay_ms,
            ..
        } => output::diagnostic(format_args!(
            "  retry {attempt} after {delay_ms} ms: {reason}"
        )),
        QueueEvent::AppAwaitingKillConsent { .. } => {}
        QueueEvent::AppKillingProcesses { processes, .. } => {
            output::diagnostic(format_args!(
                "  terminating {} locking process(es)",
                processes.len()
            ));
        }
        QueueEvent::AppFinished { result } => {
            output::diagnostic(format_args!("{}", finished_line(result)))
        }
        QueueEvent::Finished { .. } => {}
    }
}

/// Progress line for one finished app. A skip carries its free-text reason on
/// the result, and printing it keeps the CLI from silently dropping why an app
/// was skipped.
fn finished_line(result: &QueueResult) -> String {
    let label = queue_status_label(result.status);
    let reason = match result.status {
        QueueItemStatus::Skipped => result
            .message
            .as_deref()
            .map(str::trim)
            .filter(|reason| !reason.is_empty()),
        _ => None,
    };
    match reason {
        Some(reason) => format!("  {}: {label} ({reason})", result.display_name),
        None => format!("  {}: {label}", result.display_name),
    }
}

fn queue_status_label(status: QueueItemStatus) -> &'static str {
    match status {
        QueueItemStatus::Pending => "pending",
        QueueItemStatus::Running => "running",
        QueueItemStatus::Succeeded => "succeeded",
        QueueItemStatus::Unconfirmed => "removal unconfirmed",
        QueueItemStatus::RebootRequired => "reboot required",
        QueueItemStatus::Failed => "failed",
        QueueItemStatus::TimedOut => "timed out",
        QueueItemStatus::Skipped => "skipped",
        QueueItemStatus::DryRun => "dry run",
        QueueItemStatus::Cancelled => "cancelled",
    }
}

fn cleanup_status_label(status: rbu_core::CleanupStatus) -> &'static str {
    match status {
        rbu_core::CleanupStatus::Cleaned => "cleaned",
        rbu_core::CleanupStatus::Recycled => "recycled",
        rbu_core::CleanupStatus::Quarantined => "quarantined",
        rbu_core::CleanupStatus::ScheduledOnReboot => "scheduled for reboot",
        rbu_core::CleanupStatus::Skipped => "skipped",
        rbu_core::CleanupStatus::Failed => "failed",
        rbu_core::CleanupStatus::DryRun => "dry run",
    }
}

fn job_statuses(dry_run: bool) -> impl Fn(QueueItemStatus) -> bool {
    move |status| {
        matches!(status, QueueItemStatus::Succeeded)
            || (dry_run && status == QueueItemStatus::DryRun)
    }
}

fn junk_partition(
    apps: &[rbu_core::AppEntry],
    summary: &QueueSummary,
    dry_run: bool,
) -> (Vec<rbu_core::AppEntry>, Vec<rbu_core::AppEntry>) {
    let accepted: HashSet<&str> = summary
        .results
        .iter()
        .filter(|result| job_statuses(dry_run)(result.status))
        .map(|result| result.app_id.as_str())
        .collect();
    let mut uninstalled = Vec::new();
    let mut remaining = Vec::new();
    for app in apps {
        if accepted.contains(app.id.as_str()) {
            uninstalled.push(app.clone());
        } else {
            remaining.push(app.clone());
        }
    }
    (uninstalled, remaining)
}

#[allow(clippy::too_many_arguments)]
fn run_cleanup(
    level: ConfidenceLevel,
    junk_depth: rbu_core::JunkScanDepth,
    dry_run: bool,
    delete_on_reboot: bool,
    include_app_data: bool,
    no_quarantine: bool,
    permanent: bool,
    uninstalled: &[rbu_core::AppEntry],
    remaining: &[rbu_core::AppEntry],
    context: &Context,
) -> (CleanupReport, JunkReport) {
    let junk = context
        .junk_scanner(junk_depth)
        .scan(uninstalled, remaining);

    let backup_root = context
        .paths
        .local_appdata
        .as_ref()
        .map(|root: &std::path::PathBuf| {
            rbu_core::footprint::backups_root_in(root)
                .join(format!("uninstall-{}", crate::commands::unix_seconds()))
        });
    let options = CleanupOptions {
        min_confidence: level,
        allow_questionable: level <= ConfidenceLevel::Questionable,
        delete_mode: if permanent {
            DeleteMode::Permanent
        } else {
            DeleteMode::RecycleBin
        },
        delete_on_reboot,
        include_app_data,
        reviewed_user_data: include_app_data,
        backup_root,
        dry_run,
        ..CleanupOptions::default()
    };
    let engine = CleanupEngine::new(
        context.fs.clone(),
        context.registry.clone(),
        context.registry_writer.clone(),
        context.remover.clone(),
        context.writer.clone(),
        context.paths.clone(),
        options,
    )
    .with_reboot_deleter(context.reboot_deleter());
    // Quarantine is the default disposal; --no-quarantine keeps the legacy
    // Recycle Bin path and --permanent bypasses both.
    let engine = if no_quarantine || permanent {
        engine
    } else {
        engine.with_quarantine(
            context.quarantine_mover.clone(),
            context.quarantine_platform.clone(),
        )
    };
    if let Some(notice) = engine.recovery_notice() {
        output::diagnostic(format_args!("{notice}"));
    }
    let cleanup = engine.run(&junk.candidates, uninstalled, remaining);
    (cleanup, junk)
}

fn status_for(
    summary: &QueueSummary,
    cleanup: Option<&CleanupReport>,
    dry_run: bool,
    preset: PresetResolutionSummary,
) -> ExitStatus {
    let cleanup_aborted = cleanup.is_some_and(|report| report.aborted);
    let cleanup_item_failed = cleanup.is_some_and(|report| {
        report
            .results
            .iter()
            .any(|result| result.status == rbu_core::CleanupStatus::Failed)
    });
    if preset.ambiguous > 0 || summary.aborted || cleanup_aborted {
        return ExitStatus::Failure;
    }
    if preset.missing > 0 && preset.matched == 0 {
        return ExitStatus::Failure;
    }
    let completed_some = summary.succeeded() > 0 || summary.reboot_required() > 0;
    if summary.failed() > 0 && !completed_some {
        return ExitStatus::Failure;
    }
    if (summary.failed() > 0 && completed_some) || cleanup_item_failed {
        return ExitStatus::Partial;
    }
    if !dry_run {
        // Nothing failed, but the machine is not clean until Windows restarts.
        if cleanup.is_some_and(rbu_core::CleanupReport::reboot_recommended)
            || summary.reboot_required() > 0
        {
            return ExitStatus::Reboot;
        }
    }
    if preset.missing > 0 {
        return ExitStatus::Partial;
    }
    if summary.skipped() > 0 {
        return ExitStatus::Partial;
    }
    ExitStatus::Success
}

fn print_text_summary(
    summary: &QueueSummary,
    cleanup: Option<&CleanupReport>,
    quirks: Option<&[QuirkOutput]>,
) -> Result<(), CommandError> {
    output::print_text(&render_text_summary(summary, cleanup, quirks))
}

fn render_text_summary(
    summary: &QueueSummary,
    cleanup: Option<&CleanupReport>,
    quirks: Option<&[QuirkOutput]>,
) -> String {
    let mut text = String::from("STATUS\tAPP_ID\tNAME\tMESSAGE\n");
    for result in &summary.results {
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            queue_status_label(result.status),
            output::cell(&result.app_id),
            output::cell(&result.display_name),
            output::cell(result.message.as_deref().unwrap_or("")),
        ));
    }
    if let Some(quirks) = quirks.filter(|quirks| !quirks.is_empty()) {
        text.push_str("\nQUIRK\tAPP_ID\tID\tLABEL\tNOTE\n");
        for quirk in quirks {
            text.push_str(&format!(
                "quirk\t{}\t{}\t{}\t{}\n",
                output::cell(&quirk.app_id),
                output::cell(&quirk.info.id),
                output::cell(&quirk.info.label),
                output::cell(quirk.info.user_note.as_deref().unwrap_or("")),
            ));
        }
    }
    if let Some(cleanup) = cleanup {
        text.push_str("\nCLEANUP\tKIND\tDISPLAY\tMESSAGE\n");
        for result in &cleanup.results {
            text.push_str(&format!(
                "{}\t{}\t{}\t{}\n",
                cleanup_status_label(result.status),
                result.kind.label(),
                output::cell(&result.display),
                output::cell(&result.message),
            ));
        }
        let kept = cleanup
            .results
            .iter()
            .filter(|item| item.message == "application data requires explicit selection")
            .count();
        if kept > 0 {
            text.push_str(&format!("Kept {kept} application data folder(s). Review their contents before using --include-app-data.\n"));
        }
        if cleanup.reboot_recommended() {
            text.push_str(&format!(
                "\n{} item(s) scheduled for deletion on reboot; restart Windows to complete removal (RBU will not reboot automatically)\n",
                cleanup.scheduled_on_reboot()
            ));
        }
        if let Some(directory) = &cleanup.backup_directory {
            text.push_str(&format!("\nregistry backup: {}\n", directory.display()));
        }
        if let Some(directory) = &cleanup.quarantine_directory {
            text.push_str(&format!("quarantine batch: {}\n", directory.display()));
        }
        if let Some(notice) = &cleanup.recovery_notice {
            text.push_str(&format!("\n{notice}\n"));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use rbu_core::AppEntry;

    fn app(id: &str) -> AppEntry {
        AppEntry::new(id, id, rbu_core::AppSource::Registry)
    }

    fn result(id: &str, status: QueueItemStatus) -> QueueResult {
        QueueResult::new(id, id, rbu_core::InstallerType::Unknown, status)
    }

    fn preset(refs: &[(&str, &str)]) -> rbu_core::RbulPreset {
        rbu_core::RbulPreset {
            version: 1,
            name: None,
            filters: rbu_core::PresetFilters::default(),
            apps: refs
                .iter()
                .map(|(id, name)| rbu_core::PresetApp {
                    id: (*id).into(),
                    name: (*name).into(),
                    publisher: None,
                    source: None,
                })
                .collect(),
        }
    }

    #[test]
    fn junk_partition_keeps_only_completed_uninstalls() {
        let apps = vec![app("ok"), app("reboot"), app("failed"), app("skipped")];
        let summary = QueueSummary {
            results: vec![
                result("ok", QueueItemStatus::Succeeded),
                result("reboot", QueueItemStatus::RebootRequired),
                result("failed", QueueItemStatus::Failed),
                result("skipped", QueueItemStatus::Skipped),
            ],
            aborted: false,
        };
        let (uninstalled, remaining) = junk_partition(&apps, &summary, false);
        assert_eq!(
            uninstalled
                .iter()
                .map(|app| app.id.as_str())
                .collect::<Vec<_>>(),
            ["ok"]
        );
        assert_eq!(
            remaining
                .iter()
                .map(|app| app.id.as_str())
                .collect::<Vec<_>>(),
            ["reboot", "failed", "skipped"]
        );
    }

    #[test]
    fn junk_partition_accepts_dry_run_only_in_dry_run() {
        let apps = vec![app("planned")];
        let summary = QueueSummary {
            results: vec![result("planned", QueueItemStatus::DryRun)],
            aborted: false,
        };
        assert!(junk_partition(&apps, &summary, false).0.is_empty());
        assert_eq!(junk_partition(&apps, &summary, true).0.len(), 1);
    }

    #[test]
    fn dry_run_quirks_are_rendered_in_text_and_json_only_when_matched() {
        let mut matched =
            rbu_core::AppEntry::new("inno-demo", "Inno Demo", rbu_core::AppSource::Registry);
        matched.uninstall_string = Some(r#""C:\Demo\unins000.exe""#.into());
        let plain = app("plain-demo");

        let quirks = quirk_outputs(&[matched.clone(), plain.clone()]);
        assert_eq!(quirks.len(), 1);
        assert_eq!(quirks[0].info.id, "inno-setup");
        assert_eq!(quirks[0].info.label, "Inno Setup");

        let summary = QueueSummary {
            results: vec![
                result("inno-demo", QueueItemStatus::DryRun),
                result("plain-demo", QueueItemStatus::DryRun),
            ],
            aborted: false,
        };
        let text = render_text_summary(&summary, None, Some(&quirks));
        assert!(text.contains("QUIRK\tAPP_ID\tID\tLABEL\tNOTE"));
        assert!(text.contains("inno-setup"), "{text}");
        assert!(text.contains("Inno Setup"), "{text}");
        assert!(
            text.contains("Inno Setup uninstaller: appends missing /VERYSILENT"),
            "{text}"
        );

        let json = serde_json::to_value(UninstallOutput {
            plan: Vec::new(),
            uninstall: summary,
            cleanup: None,
            junk: None,
            preset: None,
            quirks: Some(quirks),
            error: None,
        })
        .unwrap();
        assert_eq!(json["quirks"][0]["app_id"], "inno-demo");
        assert_eq!(json["quirks"][0]["id"], "inno-setup");
        assert_eq!(json["quirks"][0]["label"], "Inno Setup");
        assert!(json["quirks"][0]["user_note"]
            .as_str()
            .unwrap_or("")
            .contains("/VERYSILENT"));

        assert!(quirk_outputs(&[plain]).is_empty());
    }

    #[test]
    fn preview_counts_only_blocked_targets_as_skips() {
        let mut summary = QueueSummary {
            results: vec![result("ok", QueueItemStatus::DryRun)],
            aborted: false,
        };
        assert_eq!(summary.skipped(), 0);
        summary
            .results
            .push(result("astra_no_command", QueueItemStatus::Skipped));
        assert_eq!(summary.skipped(), 1);
        assert_eq!(
            status_for(&summary, None, true, PresetResolutionSummary::default()),
            ExitStatus::Partial
        );
    }

    #[test]
    fn skipped_only_run_is_partial_not_failure() {
        let summary = QueueSummary {
            results: vec![result("skipped", QueueItemStatus::Skipped)],
            aborted: false,
        };
        assert_eq!(
            status_for(&summary, None, false, PresetResolutionSummary::default()),
            ExitStatus::Partial
        );
    }

    #[test]
    fn skipped_finished_line_includes_the_reason() {
        let mut skipped = result("demo", QueueItemStatus::Skipped);
        skipped.display_name = "Demo App".into();
        skipped.message = Some("uninstaller executable missing".into());
        let line = finished_line(&skipped);
        assert!(line.contains("Demo App"), "{line}");
        assert!(line.contains("skipped"), "{line}");
        assert!(
            line.contains("uninstaller executable missing"),
            "users must see why the app was skipped: {line}"
        );
    }

    #[test]
    fn finished_line_only_shows_reasons_for_skips() {
        let mut blank = result("demo", QueueItemStatus::Skipped);
        blank.message = Some("   ".into());
        assert_eq!(finished_line(&blank), "  demo: skipped");

        let mut succeeded = result("demo", QueueItemStatus::Succeeded);
        succeeded.message = Some("uninstaller exited 0".into());
        assert_eq!(finished_line(&succeeded), "  demo: succeeded");
    }

    #[test]
    fn kill_locking_maps_onto_the_queue_option() {
        let mut args = UninstallArgs {
            yes: false,
            interactive: false,
            targets: vec!["app-1".into()],
            preset: None,
            source: None,
            quiet: false,
            remove_junk: None,
            junk_depth: Default::default(),
            include_app_data: false,
            restore_point: false,
            kill_locking: false,
            delete_on_reboot: false,
            no_quarantine: false,
            permanent: false,
            portable: Default::default(),
            dry_run: false,
            json: false,
        };
        assert!(!uninstall_options(&args).auto_kill_locking_processes);

        args.kill_locking = true;
        assert!(uninstall_options(&args).auto_kill_locking_processes);
    }

    #[test]
    fn output_and_preview_do_not_select_execution_mode() {
        let mut args = plain_uninstall_args();
        for interactive in [true, false] {
            for json in [true, false] {
                for dry_run in [true, false] {
                    args.interactive = interactive;
                    args.json = json;
                    args.dry_run = dry_run;
                    let options = uninstall_options(&args);
                    assert_eq!(options.quiet, !interactive);
                    assert_eq!(options.silent_only, !interactive);
                }
            }
        }
    }

    #[test]
    fn preset_resolution_selects_installed_apps_and_reports_missing() {
        let apps = vec![app("app-1"), app("app-2")];
        let preset = rbu_core::RbulPreset {
            version: 1,
            name: Some("Demo".into()),
            filters: rbu_core::PresetFilters::default(),
            apps: vec![
                rbu_core::PresetApp {
                    id: "app-2".into(),
                    name: "app-2".into(),
                    publisher: None,
                    source: None,
                },
                rbu_core::PresetApp {
                    id: "missing".into(),
                    name: "Missing App".into(),
                    publisher: None,
                    source: None,
                },
            ],
        };
        let (selected, resolution) = select_preset_apps(&preset, &apps);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].id, "app-2");
        assert_eq!(resolution.missing, vec!["Missing App".to_string()]);
    }

    #[test]
    fn preset_loader_handles_v1_filters_missing_apps_and_rejects_bad_files() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rbu-preset-cli-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let apps = vec![app("app-1"), app("app-2")];

        let path = dir.join("filter.rbul");
        std::fs::write(
            &path,
            r#"{"version":1,"name":"Filtered","filters":{"names":["app-2"]}}"#,
        )
        .unwrap();
        let loaded = load_preset_selection(&path, &apps, true).unwrap();
        assert_eq!(loaded.name.as_deref(), Some("Filtered"));
        assert_eq!(loaded.format, "rbul");
        assert_eq!(loaded.selected.len(), 1);
        assert_eq!(loaded.selected[0].id, "app-2");
        assert!(loaded.missing.is_empty());
        assert!(loaded.unmatched_rules.is_empty());
        assert!(loaded.ignored_rules.is_empty());

        // Unknown hook/command JSON fields are ignored, never executed.
        std::fs::write(
            &path,
            r#"{"version":1,"apps":[{"id":"app-1","name":"app-1"},{"id":"gone","name":"Gone"}],"hooks":{"pre":"calc.exe"}}"#,
        )
        .unwrap();
        let loaded = load_preset_selection(&path, &apps, true).unwrap();
        assert_eq!(loaded.selected[0].id, "app-1");
        assert_eq!(loaded.missing, vec!["Gone".to_string()]);

        for raw in [
            r#"{"version":2,"apps":[{"id":"app-1","name":"app-1"}]}"#,
            r#"{"version":0}"#,
            r#"not json"#,
        ] {
            std::fs::write(&path, raw).unwrap();
            assert!(
                load_preset_selection(&path, &apps, true).is_err(),
                "must reject {raw}"
            );
        }

        std::fs::write(
            &path,
            r#"{"version":1,"apps":[{"id":"gone","name":"Gone"}]}"#,
        )
        .unwrap();
        assert!(load_preset_selection(&path, &apps, true).is_err());
        assert!(load_preset_selection(&dir.join("missing.rbul"), &apps, true).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ambiguous_preset_blocks_execution_and_json_lists_both_candidates_in_both_orders() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rbu-ambiguous-preset-cli-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut apps = vec![
            AppEntry::new("a", "Acme Editor", rbu_core::AppSource::Registry),
            AppEntry::new("b", "Acme Editor", rbu_core::AppSource::Registry),
        ];
        let path = dir.join("ambiguous.rbul");
        std::fs::write(
            &path,
            r#"{"version":1,"apps":[{"id":"old","name":"Acme Editor"}]}"#,
        )
        .unwrap();

        let forward = load_preset_selection(&path, &apps, true).unwrap();
        apps.reverse();
        let reversed = load_preset_selection(&path, &apps, true).unwrap();

        assert!(forward.selected.is_empty());
        assert!(forward.missing.is_empty());
        assert_eq!(forward.ambiguous.len(), 1);
        assert_eq!(forward.ambiguous[0].reference.id, "old");
        assert_eq!(forward.ambiguous[0].reference.name, "Acme Editor");
        assert_eq!(forward.ambiguous[0].candidate_ids, vec!["a", "b"]);
        assert_eq!(forward.ambiguous, reversed.ambiguous);
        let human = ambiguous_preset_lines(&forward.ambiguous).join("\n");
        assert!(human.contains("Acme Editor"));
        assert!(human.contains("a, b"));

        let status = status_for(
            &QueueSummary::default(),
            None,
            false,
            forward.resolution_summary(),
        );
        assert_eq!(status, ExitStatus::Failure);
        assert_eq!(status.code(), 1);

        let json = serde_json::to_value(blocked_preset_output(&forward)).unwrap();
        assert_eq!(
            json["preset"]["ambiguous"][0]["candidate_ids"],
            serde_json::json!(["a", "b"])
        );
        assert_eq!(json["preset"]["ambiguous"][0]["reference"]["id"], "old");
        assert_eq!(
            json["preset"]["ambiguous"][0]["reference"]["name"],
            "Acme Editor"
        );
        assert_eq!(json["uninstall"]["results"].as_array().unwrap().len(), 0);
        assert!(json["error"].as_str().unwrap().contains("ambiguous"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_preset_exit_codes_cover_dry_run_success_and_precedence() {
        let apps = vec![app("app-1")];
        let mixed = preset(&[("app-1", "app-1"), ("gone", "gone")]);
        let complete = preset(&[("app-1", "app-1")]);
        let (mixed_selected, mixed_resolution) = select_preset_apps(&mixed, &apps);
        let (complete_selected, complete_resolution) = select_preset_apps(&complete, &apps);
        assert_eq!(mixed_selected.len(), 1);
        assert_eq!(mixed_resolution.missing, vec!["gone".to_string()]);
        let mixed_status = PresetResolutionSummary {
            matched: mixed_selected.len(),
            missing: mixed_resolution.missing.len(),
            ambiguous: mixed_resolution.ambiguous.len(),
        };
        let complete_status = PresetResolutionSummary {
            matched: complete_selected.len(),
            missing: complete_resolution.missing.len(),
            ambiguous: complete_resolution.ambiguous.len(),
        };

        let dry_run = QueueSummary {
            results: vec![result("app-1", QueueItemStatus::DryRun)],
            aborted: false,
        };
        assert_eq!(
            status_for(&dry_run, None, true, complete_status),
            ExitStatus::Success
        );
        assert_eq!(
            status_for(&dry_run, None, true, mixed_status),
            ExitStatus::Partial
        );

        let success = QueueSummary {
            results: vec![result("app-1", QueueItemStatus::Succeeded)],
            aborted: false,
        };
        assert_eq!(
            status_for(&success, None, false, complete_status),
            ExitStatus::Success
        );
        assert_eq!(
            status_for(&success, None, false, mixed_status),
            ExitStatus::Partial
        );

        let failure = QueueSummary {
            results: vec![result("app-1", QueueItemStatus::Failed)],
            aborted: false,
        };
        assert_eq!(
            status_for(&failure, None, false, mixed_status),
            ExitStatus::Failure
        );
        assert_eq!(status_for(&failure, None, false, mixed_status).code(), 1);
        let aborted = QueueSummary {
            results: vec![result("app-1", QueueItemStatus::Cancelled)],
            aborted: true,
        };
        assert_eq!(
            status_for(&aborted, None, false, mixed_status),
            ExitStatus::Failure
        );

        let reboot = QueueSummary {
            results: vec![result("app-1", QueueItemStatus::RebootRequired)],
            aborted: false,
        };
        assert_eq!(
            status_for(&reboot, None, false, mixed_status),
            ExitStatus::Reboot
        );
        assert_eq!(status_for(&reboot, None, false, mixed_status).code(), 4);

        let failure_and_reboot = QueueSummary {
            results: vec![
                result("app-1", QueueItemStatus::Failed),
                result("app-2", QueueItemStatus::RebootRequired),
            ],
            aborted: false,
        };
        assert_eq!(
            status_for(&failure_and_reboot, None, false, mixed_status),
            ExitStatus::Partial
        );
        assert_eq!(
            status_for(&failure_and_reboot, None, false, mixed_status).code(),
            3
        );
        let ambiguous = PresetResolutionSummary {
            ambiguous: 1,
            ..mixed_status
        };
        assert_eq!(
            status_for(&reboot, None, false, ambiguous),
            ExitStatus::Failure
        );
    }

    #[test]
    fn all_missing_preset_targets_never_return_success() {
        let apps = vec![app("app-1")];
        let missing_preset = preset(&[("gone", "Gone App")]);
        let (selected, resolution) = select_preset_apps(&missing_preset, &apps);
        assert!(selected.is_empty());
        assert_eq!(resolution.missing, vec!["Gone App".to_string()]);
        let status = PresetResolutionSummary {
            matched: selected.len(),
            missing: resolution.missing.len(),
            ambiguous: resolution.ambiguous.len(),
        };
        for dry_run in [true, false] {
            let exit = status_for(&QueueSummary::default(), None, dry_run, status);
            assert_eq!(exit, ExitStatus::Failure);
            assert_ne!(exit.code(), 0);
        }
    }

    #[test]
    fn non_ambiguous_preset_json_keeps_existing_fields_without_new_keys() {
        let loaded = LoadedPresetSelection {
            name: Some("Demo".into()),
            format: "rbul",
            selected: vec![app("app-1")],
            missing: vec!["Gone".into()],
            ambiguous: Vec::new(),
            unmatched_rules: Vec::new(),
            ignored_rules: Vec::new(),
        };
        let value = serde_json::to_value(loaded.output()).unwrap();
        assert_eq!(value["name"], "Demo");
        assert_eq!(value["format"], "rbul");
        assert_eq!(value["matched"], 1);
        assert_eq!(value["missing"][0], "Gone");
        assert_eq!(value["unmatched_rules"], serde_json::json!([]));
        assert_eq!(value["ignored_rules"], serde_json::json!([]));
        assert_eq!(value["ignored_count"], 0);
        assert!(value.get("ambiguous").is_none());
    }

    #[test]
    fn bcul_loader_accepts_safe_rules_reports_unmatched_and_ignores_commands() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rbu-bcul-cli-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let apps = vec![app("app-1"), app("app-2")];
        let path = dir.join("devices.bcul");
        let xml = "\u{feff}<?xml version=\"1.0\"?><UninstallList><Filters>\
            <Filter><Name>keep one</Name><Exclude>false</Exclude><ComparisonTargetId>RegistryKeyName</ComparisonTargetId><ComparisonMethod>Equals</ComparisonMethod><FilterText>app-1</FilterText></Filter>\
            <Filter><Name>missing rule</Name><ComparisonTargetId>DisplayName</ComparisonTargetId><ComparisonMethod>Contains</ComparisonMethod><FilterText>No Such App</FilterText></Filter>\
            <Filter><Name>danger</Name><ComparisonTargetId>UninstallString</ComparisonTargetId><ComparisonMethod>Contains</ComparisonMethod><FilterText>calc.exe</FilterText><Command>evil.exe</Command></Filter>\
            </Filters><UninstallString>calc.exe</UninstallString></UninstallList>";
        std::fs::write(&path, xml).unwrap();
        let loaded = load_preset_selection(&path, &apps, true).unwrap();
        assert_eq!(loaded.format, "bcul");
        assert_eq!(loaded.selected.len(), 1);
        assert_eq!(loaded.selected[0].id, "app-1");
        assert!(loaded.missing.is_empty());
        assert_eq!(loaded.unmatched_rules, vec!["missing rule".to_string()]);
        assert!(loaded.ignored_rules.iter().any(|rule| rule
            .reason
            .contains("UninstallString target skipped for safety")));
        assert!(loaded
            .ignored_rules
            .iter()
            .any(|rule| rule.reason.contains("Command field ignored for safety")));
        assert!(!format!("{:?}", loaded.ignored_rules).contains("evil.exe"));
        assert!(!format!("{:?}", loaded.ignored_rules).contains("calc.exe"));

        std::fs::write(
            &path,
            "<!DOCTYPE foo [<!ENTITY xxe SYSTEM \"file:///etc/passwd\">]><UninstallList/>",
        )
        .unwrap();
        assert!(load_preset_selection(&path, &apps, true).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cleanup_json_reports_scheduled_on_reboot_distinctly() {
        let paths = vec![
            std::path::PathBuf::from(r"C:\Program Files\Demo\demo.exe"),
            std::path::PathBuf::from(r"C:\Program Files\Demo"),
        ];
        let report = CleanupReport {
            results: vec![rbu_core::CleanupResult {
                candidate_id: "junk:locked".into(),
                kind: rbu_core::JunkKind::InstallDirectory,
                display: r"C:\Program Files\Demo".into(),
                status: rbu_core::CleanupStatus::ScheduledOnReboot,
                message: "locked; 2 path(s) scheduled for deletion on reboot".into(),
            }],
            scheduled_on_reboot_paths: paths.clone(),
            ..CleanupReport::default()
        };
        let view = CleanupView {
            summary: report.summary(),
            report,
        };
        let json = serde_json::to_value(&view).unwrap();

        assert_eq!(json["results"][0]["status"], "scheduled_on_reboot");
        assert_eq!(json["summary"]["deleted"], 0);
        assert_eq!(json["summary"]["failed"], 0);
        assert_eq!(json["summary"]["scheduled_on_reboot"]["count"], 1);
        assert_eq!(
            json["summary"]["scheduled_on_reboot"]["reboot_recommended"],
            true
        );
        assert_eq!(
            json["summary"]["scheduled_on_reboot"]["paths"]
                .as_array()
                .unwrap()
                .len(),
            paths.len()
        );
        assert_eq!(
            status_for(
                &QueueSummary::default(),
                Some(&view.report),
                false,
                PresetResolutionSummary::default()
            ),
            ExitStatus::Reboot
        );
    }

    #[test]
    fn cleanup_failure_precedence_over_partial_preset_missing() {
        let partial_preset = PresetResolutionSummary {
            matched: 1,
            missing: 1,
            ambiguous: 0,
        };
        let failed = CleanupReport {
            results: vec![rbu_core::CleanupResult {
                candidate_id: "junk:failed".into(),
                kind: rbu_core::JunkKind::InstallDirectory,
                display: r"C:\Program Files\Demo".into(),
                status: rbu_core::CleanupStatus::Failed,
                message: "cleanup failed".into(),
            }],
            ..CleanupReport::default()
        };
        assert_eq!(
            status_for(
                &QueueSummary::default(),
                Some(&failed),
                false,
                partial_preset
            ),
            ExitStatus::Partial
        );
        let aborted = CleanupReport {
            aborted: true,
            ..CleanupReport::default()
        };
        assert_eq!(
            status_for(
                &QueueSummary::default(),
                Some(&aborted),
                false,
                partial_preset
            ),
            ExitStatus::Failure
        );
    }

    #[test]
    fn status_for_separates_partial_and_total_uninstall_failures() {
        let complete = PresetResolutionSummary::default();

        let total_failure = QueueSummary {
            results: vec![result("app-1", QueueItemStatus::Failed)],
            aborted: false,
        };
        let exit = status_for(&total_failure, None, false, complete);
        assert_eq!(exit, ExitStatus::Failure);
        assert_eq!(exit.code(), 1);

        let mixed_success = QueueSummary {
            results: vec![
                result("app-1", QueueItemStatus::Succeeded),
                result("app-2", QueueItemStatus::Failed),
            ],
            aborted: false,
        };
        let exit = status_for(&mixed_success, None, false, complete);
        assert_eq!(exit, ExitStatus::Partial);
        assert_eq!(exit.code(), 3);

        let mixed_reboot = QueueSummary {
            results: vec![
                result("app-1", QueueItemStatus::RebootRequired),
                result("app-2", QueueItemStatus::Failed),
            ],
            aborted: false,
        };
        let exit = status_for(&mixed_reboot, None, false, complete);
        assert_eq!(exit, ExitStatus::Partial);
        assert_eq!(exit.code(), 3);

        let succeeded = QueueSummary {
            results: vec![result("app-1", QueueItemStatus::Succeeded)],
            aborted: false,
        };
        let cleanup_item_failed = CleanupReport {
            results: vec![rbu_core::CleanupResult {
                candidate_id: "junk:failed".into(),
                kind: rbu_core::JunkKind::InstallDirectory,
                display: r"C:\Program Files\Demo".into(),
                status: rbu_core::CleanupStatus::Failed,
                message: "cleanup failed".into(),
            }],
            ..CleanupReport::default()
        };
        let exit = status_for(&succeeded, Some(&cleanup_item_failed), false, complete);
        assert_eq!(exit, ExitStatus::Partial);
        assert_eq!(exit.code(), 3);

        let cleanup_aborted = CleanupReport {
            aborted: true,
            ..CleanupReport::default()
        };
        let exit = status_for(&succeeded, Some(&cleanup_aborted), false, complete);
        assert_eq!(exit, ExitStatus::Failure);
        assert_eq!(exit.code(), 1);
    }

    fn plain_uninstall_args() -> UninstallArgs {
        UninstallArgs {
            yes: false,
            interactive: false,
            targets: vec!["app-1".into()],
            preset: None,
            source: None,
            quiet: false,
            remove_junk: None,
            junk_depth: Default::default(),
            include_app_data: false,
            restore_point: false,
            kill_locking: false,
            delete_on_reboot: false,
            no_quarantine: false,
            permanent: false,
            portable: Default::default(),
            dry_run: false,
            json: false,
        }
    }

    #[test]
    fn uninstall_only_queries_windows_components_when_targeted() {
        let args = plain_uninstall_args();
        assert_eq!(
            uninstall_windows_component_scope(&args, &["app-1".into()]),
            (false, false)
        );

        assert_eq!(
            uninstall_windows_component_scope(&args, &["winfeature:NetFx3".into()]),
            (true, false)
        );
        assert_eq!(
            uninstall_windows_component_scope(&args, &["winupdate:KB5043076".into()]),
            (false, true)
        );
        assert_eq!(
            uninstall_windows_component_scope(&args, &["win*".into()]),
            (true, true)
        );

        let mut by_source = plain_uninstall_args();
        by_source.source = Some(rbu_core::AppSource::WindowsFeature);
        assert_eq!(
            uninstall_windows_component_scope(&by_source, &[]),
            (true, false)
        );

        let mut ordinary_source = plain_uninstall_args();
        ordinary_source.source = Some(rbu_core::AppSource::Registry);
        assert_eq!(
            uninstall_windows_component_scope(
                &ordinary_source,
                &["winfeature:NetFx3".into(), "winupdate:KB5043076".into()]
            ),
            (false, false)
        );
    }

    #[test]
    fn uninstall_preset_scope_detects_component_sources_and_ids() {
        let preset = |source: Option<&str>, ids: Vec<&str>| rbu_core::RbulPreset {
            version: 1,
            name: None,
            filters: rbu_core::PresetFilters {
                ids: ids.into_iter().map(str::to_owned).collect(),
                sources: source.map(str::to_owned).into_iter().collect(),
                ..rbu_core::PresetFilters::default()
            },
            apps: Vec::new(),
        };
        assert_eq!(
            rbul_preset_scope(&preset(None, vec!["app-1"])),
            (false, false)
        );
        assert_eq!(
            rbul_preset_scope(&preset(Some("windows-feature"), Vec::new())),
            (true, false)
        );
        assert_eq!(
            rbul_preset_scope(&preset(None, vec!["winupdate:KB5043076"])),
            (false, true)
        );
    }
}
