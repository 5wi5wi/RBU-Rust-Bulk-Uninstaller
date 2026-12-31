//! Read-only storage accounting for one inventory generation. This module
//! never supplies paths to uninstall, force removal or leftover cleanup.
use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rbu_core::ports::ElevationService;
use rbu_core::size::{plausible_bytes, MAX_PLAUSIBLE_BYTES};
use rbu_core::util::{
    exe_path_from_command, is_specific_install_root, normalize_path_key, path_is_within,
};
use rbu_core::{model::DiskUsage, paths::SystemPaths, AppEntry, AppSource};
use rbu_win32::plain_file::{read_bounded_file_with_elevation, write_atomic_file_with_elevation};
use rbu_win32::storage::{
    file_usage, has_seek_penalty, safe_local_dir, visit_directory, FileUsage, ListedEntry,
};
use rbu_win32::Win32Elevation;
use serde::{Deserialize, Serialize};

const MAX_ENTRIES: usize = 200_000;
const MAX_DEPTH: usize = 40;
const AUTO_APP_TIME_CAP: Duration = Duration::from_millis(1_500);
const INSPECTED_APP_TIME_CAP: Duration = Duration::from_millis(6_000);
const HEAD_START: Duration = Duration::from_millis(750);
const HEAD_START_STEP: Duration = Duration::from_millis(50);
const STORAGE_CACHE_VERSION: u32 = 1;
const STORAGE_CACHE_TTL_SECS: u64 = 7 * 24 * 60 * 60;
const STORAGE_CACHE_MAX_ENTRIES: usize = 1024;
const STORAGE_CACHE_MAX_BYTES: u64 = 1_048_576;
// shortcut: plans above this size skip per-file link counts, so lonely external
// hard links count as private; upgrade if a non-elevated bulk link API appears.
const EXACT_LINK_LIMIT: u64 = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Program,
    Data,
    Cache,
}

impl Kind {
    fn child(self, name: &std::ffi::OsStr) -> Self {
        match name.to_string_lossy().to_ascii_lowercase().as_str() {
            "cache"
            | "caches"
            | "code cache"
            | "gpucache"
            | "shadercache"
            | "cache_storage"
            | "cachestorage"
            | "dawncache"
            | "dawngraphitecache"
            | "dawnwebgpucache"
            | "grshadercache"
            | "graphitedawncache"
            | "gpupersistentcache"
            | "scriptcache"
            | "component_crx_cache"
            | "extensions_crx_cache"
            | "discord_asset_cache"
            | "http cache"
            | "webcache"
            | "cache2" => Self::Cache,
            // Store apps can keep redirected profiles in LocalCache.
            // Treat these and explicit data folders as data even inside a cache.
            "localcache" | "crashpad" => Self::Data,
            "user data" | "userdata" | "profiles" | "settings" | "saves" | "saved games"
            | "local storage" | "indexeddb" | "localstate" | "roamingstate" | "databases" => {
                Self::Data
            }
            _ => self,
        }
    }
}

#[derive(Default)]
struct Counter {
    usage: DiskUsage,
    // Linked files (and entries with links == 0 unknown) keep an identity
    // table; ordinary single-link files are streamed without a per-file entry.
    linked: HashMap<(u64, u128), (FileUsage, u32, Kind, bool)>,
}

impl Counter {
    fn add(&mut self, file: FileUsage, kind: Kind, shared_root: bool) {
        if plausible_bytes(file.allocated).is_none() || plausible_bytes(file.logical).is_none() {
            self.usage.partial = true;
            return;
        }
        if file.links == 1 {
            self.count(file, kind, shared_root);
            return;
        }
        let entry = self
            .linked
            .entry(file.id)
            .or_insert((file, 0, kind, shared_root));
        entry.1 += 1;
        entry.3 |= shared_root;
        if entry.0.links != file.links || entry.0.allocated != file.allocated {
            self.usage.partial = true;
            entry.3 = true;
        }
        // Treat mixed-use links as data before treating them as cache.
        if kind == Kind::Data || (kind == Kind::Program && entry.2 == Kind::Cache) {
            entry.2 = kind;
        }
    }

    fn count(&mut self, file: FileUsage, kind: Kind, shared: bool) {
        let (Some(allocated), Some(logical)) = (
            plausible_bytes(file.allocated),
            plausible_bytes(file.logical),
        ) else {
            self.usage.partial = true;
            return;
        };
        self.usage.files = self.usage.files.saturating_add(1);
        add_bounded(&mut self.usage.logical, logical, &mut self.usage.partial);
        if shared {
            add_bounded(&mut self.usage.shared, allocated, &mut self.usage.partial);
        } else {
            match kind {
                Kind::Program => {
                    add_bounded(&mut self.usage.program, allocated, &mut self.usage.partial)
                }
                Kind::Cache => {
                    add_bounded(&mut self.usage.cache, allocated, &mut self.usage.partial)
                }
                Kind::Data => add_bounded(&mut self.usage.data, allocated, &mut self.usage.partial),
            }
        }
    }

    fn finish(mut self) -> DiskUsage {
        for (file, seen, kind, shared) in std::mem::take(&mut self.linked).into_values() {
            // Unknown link counts still dedupe repeated IDs; external links
            // cannot be told apart from single links without a per-file open.
            let shared = if file.links == 0 {
                shared
            } else {
                shared || seen != file.links
            };
            self.count(file, kind, shared);
        }
        self.usage
    }
}

fn add_bounded(total: &mut u64, value: u64, partial: &mut bool) {
    let next = total.saturating_add(value);
    if next > MAX_PLAUSIBLE_BYTES {
        *total = MAX_PLAUSIBLE_BYTES;
        *partial = true;
    } else {
        *total = next;
    }
}

fn allowed_root(path: &Path, paths: &SystemPaths) -> bool {
    let key = normalize_path_key(path);
    if !is_specific_install_root(&key) || !path.is_absolute() {
        return false;
    }
    if paths
        .windows_dir
        .as_ref()
        .is_some_and(|p| path_is_within(&key, &normalize_path_key(p)))
    {
        return false;
    }
    let low = paths
        .user_profile
        .as_ref()
        .map(|p| p.join("AppData").join("LocalLow"));
    let programs = paths.local_appdata.as_ref().map(|p| p.join("Programs"));
    for protected in [
        &paths.program_files,
        &paths.program_files_x86,
        &paths.common_program_files,
        &paths.common_program_files_x86,
        &paths.local_appdata,
        &paths.appdata,
        &paths.program_data,
        &paths.user_profile,
        &paths.public_root,
        &paths.desktop_user,
        &paths.documents,
        &low,
        &programs,
    ]
    .into_iter()
    .flatten()
    {
        if path_is_within(&normalize_path_key(protected), &key) {
            return false;
        }
    }
    !matches!(
        key.rsplit('\\').next(),
        Some(
            "windowsapps"
                | "packages"
                | "programs"
                | "microsoft"
                | "steamapps"
                | "common"
                | "downloads"
                | "documents"
                | "desktop"
                | "temp"
                | "roaming"
                | "local"
                | "locallow"
        )
    )
}

fn app_stem(app: &AppEntry) -> String {
    let name = app.display_name.trim();
    let stem = app
        .version
        .as_deref()
        .filter(|v| !v.is_empty())
        .and_then(|v| name.strip_suffix(v))
        .filter(|s| s.ends_with(' '))
        .unwrap_or(name);
    stem.trim().to_ascii_lowercase()
}

fn main_folder(app: &AppEntry, paths: &SystemPaths) -> Option<PathBuf> {
    if let Some(root) = app.install_location.as_ref() {
        return allowed_root(root, paths).then(|| root.clone());
    }
    // Only infer a missing root from a matching product folder under a
    // known program container. Never measure an uninstaller's shared parent.
    let stem = app_stem(app);
    if stem.len() < 4 || stem.contains(['/', '\\', ':', '"']) || stem.starts_with('.') {
        return None;
    }
    let programs = paths.local_appdata.as_ref().map(|dir| dir.join("Programs"));
    for parent in [&paths.program_files, &paths.program_files_x86, &programs]
        .into_iter()
        .flatten()
    {
        let dir = parent.join(&stem);
        if !allowed_root(&dir, paths) {
            continue;
        }
        let known_exe = [&app.display_icon, &app.uninstall_string]
            .into_iter()
            .flatten()
            .filter_map(|cmd| exe_path_from_command(cmd))
            .any(|exe| {
                exe.parent()
                    .is_some_and(|p| normalize_path_key(p) == normalize_path_key(&dir))
            });
        if safe_local_dir(&dir)
            && (known_exe || file_usage(&dir.join(format!("{stem}.exe"))).is_ok())
        {
            return Some(dir);
        }
    }
    None
}

fn data_name_matches(stem: &str, leaf: &str) -> bool {
    if stem.len() < 4
        || matches!(
            stem,
            "microsoft"
                | "windows"
                | "common"
                | "programs"
                | "packages"
                | "temp"
                | "cache"
                | "user data"
                | "google"
                | "apple"
        )
    {
        return false;
    }
    if leaf == stem {
        return true;
    }
    // A reverse-domain folder is a hint, never a cleanup target. Reject
    // suffixes such as ".test" or "-backup" and ambiguous short names.
    let mut parts = leaf.split('.');
    stem.len() >= 6
        && matches!(
            parts.next(),
            Some("app" | "com" | "org" | "dev" | "io" | "net")
        )
        && matches!((parts.next(), parts.next()), (Some(vendor), Some(product))
            if (!vendor.is_empty() && product == stem) || (vendor == stem && product == "dev"))
        && parts.next().is_none()
}

// Only claim an identified browser profile, never the shared vendor folder.
fn browser_profile(stem: &str, publisher: Option<&str>) -> Option<&'static str> {
    let publisher = publisher?.trim().to_ascii_lowercase();
    let product = stem.split_once(" (").map_or(stem, |(name, _)| name);
    match (product, publisher.as_str()) {
        ("microsoft edge", "microsoft corporation") => Some(r"Microsoft\Edge\User Data"),
        ("google chrome", "google llc") => Some(r"Google\Chrome\User Data"),
        ("brave", "brave software inc") => Some(r"BraveSoftware\Brave-Browser\User Data"),
        ("mozilla firefox", "mozilla") => Some(r"Mozilla\Firefox"),
        ("zen browser", "zen oss team") => Some("zen"),
        _ => None,
    }
}

fn data_roots(paths: &SystemPaths, cancelled: &impl Fn() -> bool) -> Vec<(String, PathBuf)> {
    let low = paths
        .user_profile
        .as_ref()
        .map(|p| p.join("AppData").join("LocalLow"));
    let mut result = Vec::new();
    for dir in [
        &paths.local_appdata,
        &paths.appdata,
        &paths.program_data,
        &low,
    ]
    .into_iter()
    .flatten()
    {
        if cancelled() || !safe_local_dir(dir) {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(dir) {
            for item in entries.take(8192).flatten() {
                if cancelled() {
                    return result;
                }
                if item.file_type().is_ok_and(|t| t.is_dir()) {
                    result.push((
                        item.file_name().to_string_lossy().to_ascii_lowercase(),
                        item.path(),
                    ));
                }
            }
        }
    }
    result
}

#[derive(Clone)]
struct Plan {
    id: String,
    roots: Vec<(PathBuf, Kind)>,
}
type Owners = HashMap<String, Option<usize>>;

fn prune_overlapping_roots(roots: Vec<(PathBuf, Kind)>) -> Vec<(PathBuf, Kind)> {
    let keys: Vec<String> = roots
        .iter()
        .map(|(path, _)| normalize_path_key(path))
        .collect();
    let mut seen = HashSet::new();
    roots
        .into_iter()
        .enumerate()
        .filter_map(|(index, root)| {
            let key = &keys[index];
            if !seen.insert(key.clone()) {
                return None;
            }
            let redundant = keys.iter().enumerate().any(|(other, parent)| {
                other != index && parent != key && path_is_within(key, parent)
            });
            (!redundant).then_some(root)
        })
        .collect()
}

fn order_plans(mut plans: Vec<Plan>, priority: Option<&str>) -> Vec<Plan> {
    if let Some(id) = priority {
        if let Some(index) = plans.iter().position(|plan| plan.id == id) {
            let plan = plans.remove(index);
            plans.insert(0, plan);
        }
    }
    plans
}

fn plans(
    apps: &[AppEntry],
    paths: &SystemPaths,
    cancelled: &impl Fn() -> bool,
) -> (Vec<Plan>, Owners) {
    let data = data_roots(paths, cancelled);
    let mut plans = Vec::new();
    let mut owners = Owners::new();
    for app in apps.iter().filter(|a| !a.is_system_component) {
        if cancelled() {
            break;
        }
        let Some(root) = main_folder(app, paths) else {
            continue;
        };
        let mut roots = vec![(root, Kind::Program)];
        let stem = app_stem(app);
        if app.source == AppSource::AppX {
            let parts: Vec<_> = app.id.trim_start_matches("appx:").split('_').collect();
            if let (Some(local), [name, _, _, _, publisher]) =
                (&paths.local_appdata, parts.as_slice())
            {
                let folder = local.join("Packages").join(format!("{name}_{publisher}"));
                if !name.is_empty()
                    && !publisher.is_empty()
                    && !name.contains(['\\', '/', ':'])
                    && !publisher.contains(['\\', '/', ':'])
                    && safe_local_dir(&folder)
                {
                    roots.push((folder, Kind::Data));
                }
            }
        } else if !app.is_orphaned {
            if let Some(relative) = browser_profile(&stem, app.publisher.as_deref()) {
                for base in [&paths.local_appdata, &paths.appdata].into_iter().flatten() {
                    let folder = base.join(relative);
                    if allowed_root(&folder, paths) && safe_local_dir(&folder) {
                        roots.push((folder, Kind::Data));
                    }
                }
            }
            for (leaf, path) in &data {
                if data_name_matches(&stem, leaf) && allowed_root(path, paths) {
                    roots.push((path.clone(), Kind::Data));
                }
            }
        }
        let roots = prune_overlapping_roots(roots);
        let index = plans.len();
        for (path, _) in &roots {
            owners
                .entry(normalize_path_key(path))
                .and_modify(|owner| *owner = None)
                .or_insert(Some(index));
        }
        plans.push(Plan {
            id: app.id.clone(),
            roots,
        });
    }
    (plans, owners)
}

fn measure(plan: &Plan, owners: &Owners, cancelled: &impl Fn() -> bool) -> Option<DiskUsage> {
    measure_with_budget(plan, owners, cancelled, MAX_ENTRIES)
}

fn measure_with_budget(
    plan: &Plan,
    owners: &Owners,
    cancelled: &impl Fn() -> bool,
    budget: usize,
) -> Option<DiskUsage> {
    measure_with_limits(plan, owners, cancelled, budget, time_cap_for(false))
}

fn time_cap_for(inspected: bool) -> Duration {
    if inspected {
        INSPECTED_APP_TIME_CAP
    } else {
        AUTO_APP_TIME_CAP
    }
}

/// The deadline covers both the fast and exact-link passes for one app.
/// A stalled kernel call can delay the check, so this bounds work between
/// entries rather than preempting syscalls.
fn measure_with_limits(
    plan: &Plan,
    owners: &Owners,
    cancelled: &impl Fn() -> bool,
    budget: usize,
    time_cap: Duration,
) -> Option<DiskUsage> {
    let deadline = Instant::now() + time_cap;
    let (fast, time_capped) =
        measure_with_budget_mode(plan, owners, cancelled, budget, false, Some(deadline))?;
    if fast.files <= EXACT_LINK_LIMIT && !cancelled() && !time_capped {
        if Instant::now() >= deadline {
            let mut usage = fast;
            usage.partial = true;
            return (usage.files > 0).then_some(usage);
        }
        return measure_with_budget_mode(plan, owners, cancelled, budget, true, Some(deadline))
            .map(|(usage, _)| usage);
    }
    Some(fast)
}

fn measure_with_budget_mode(
    plan: &Plan,
    owners: &Owners,
    cancelled: &impl Fn() -> bool,
    mut budget: usize,
    exact_links: bool,
    deadline: Option<Instant>,
) -> Option<(DiskUsage, bool)> {
    if cancelled() {
        return None;
    }
    let mut count = Counter::default();
    if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
        return None;
    }

    for (index, (root, role)) in plan.roots.iter().enumerate() {
        if cancelled() {
            return None;
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            count.usage.partial = true;
            return finish_measurement(count, true);
        }
        let shared = owners
            .get(&normalize_path_key(root))
            .is_some_and(Option::is_none);
        let mut stack = vec![(root.clone(), *role, 0usize)];
        while let Some((dir, kind, depth)) = stack.pop() {
            if cancelled() {
                return None;
            }
            if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                count.usage.partial = true;
                return Some((count.finish(), true));
            }
            let valid = if depth == 0 {
                safe_local_dir(&dir)
            } else {
                depth <= MAX_DEPTH
            };
            if !valid {
                if index == 0 && depth == 0 {
                    return None;
                }
                count.usage.partial = true;
                continue;
            }
            if cancelled() {
                return None;
            }
            let mut cancel_hit = false;
            let mut budget_hit = false;
            let mut time_hit = false;
            let outcome = visit_directory(&dir, exact_links, |entry| {
                if cancelled() {
                    cancel_hit = true;
                    return ControlFlow::Break(());
                }
                if budget == 0 {
                    budget_hit = true;
                    return ControlFlow::Break(());
                }
                if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                    time_hit = true;
                    return ControlFlow::Break(());
                }
                budget -= 1;
                if budget.is_multiple_of(256) {
                    std::thread::yield_now();
                }
                match entry {
                    ListedEntry::Dir(name) => {
                        let path = dir.join(&name);
                        // A nested installation is measured with its own owner.
                        if !owners.contains_key(&normalize_path_key(&path)) {
                            stack.push((path, kind.child(std::ffi::OsStr::new(&name)), depth + 1));
                        }
                    }
                    ListedEntry::File(info) => count.add(info, kind, shared),
                    ListedEntry::Rejected => count.usage.partial = true,
                }
                ControlFlow::Continue(())
            });
            match outcome {
                Ok(partial) => count.usage.partial |= partial,
                Err(_) => {
                    if index == 0 && depth == 0 {
                        return None;
                    }
                    count.usage.partial = true;
                    continue;
                }
            }
            if cancel_hit || cancelled() {
                return None;
            }
            if time_hit {
                count.usage.partial = true;
                return finish_measurement(count, true);
            }
            if budget_hit {
                count.usage.partial = true;
                return finish_measurement(count, false);
            }
        }
    }
    finish_measurement(count, false)
}

fn finish_measurement(count: Counter, timed_out: bool) -> Option<(DiskUsage, bool)> {
    let usage = count.finish();
    (!usage.partial || usage.files > 0).then_some((usage, timed_out))
}

fn worker_count(plans: &[Plan]) -> usize {
    if plans.is_empty() {
        return 1;
    }
    let seek_penalty_free = plans
        .iter()
        .flat_map(|plan| plan.roots.iter())
        .all(|(root, _)| has_seek_penalty(root) == Some(false));
    if !seek_penalty_free {
        return 1;
    }
    std::thread::available_parallelism()
        .map_or(1, usize::from)
        .clamp(1, 4)
}

fn run_plans(
    plans: Vec<Plan>,
    owners: &Owners,
    workers: usize,
    priority: Option<&str>,
    cancelled: impl Fn() -> bool + Sync,
    mut deliver: impl FnMut(Vec<(String, DiskUsage)>),
) {
    let plans = order_plans(plans, priority);
    let mut batch = Vec::new();
    let mut last = Instant::now();
    let mut first = true;
    // Bound concurrency independently of the number of programs. Each app
    // owns its hard-link table, so no per-file synchronization is needed.
    let pending = std::sync::Mutex::new(VecDeque::from(plans));
    std::thread::scope(|scope| {
        let (send, receive) = std::sync::mpsc::channel();
        let pending = &pending;
        let cancelled = &cancelled;
        for _ in 0..workers.max(1) {
            let send = send.clone();
            scope.spawn(move || {
                while !cancelled() {
                    let next = {
                        let mut queue = pending
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        queue.pop_front()
                    };
                    let Some(plan) = next else {
                        break;
                    };
                    if cancelled() {
                        break;
                    }
                    if let Some(usage) = measure(&plan, owners, cancelled) {
                        if send.send((plan.id, usage)).is_err() {
                            break;
                        }
                    }
                }
            });
        }
        drop(send);
        while !cancelled() {
            let timeout = Duration::from_millis(150);
            let next = if batch.is_empty() {
                receive
                    .recv()
                    .map_err(|_| std::sync::mpsc::RecvTimeoutError::Disconnected)
            } else {
                receive.recv_timeout(timeout.saturating_sub(last.elapsed()))
            };
            match next {
                Ok(entry) => batch.push(entry),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
            if first || batch.len() >= 24 || last.elapsed() >= timeout {
                first = false;
                deliver(std::mem::take(&mut batch));
                last = Instant::now();
            }
        }
    });
    if !batch.is_empty() && !cancelled() {
        deliver(batch);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheFile {
    version: u32,
    entries: Vec<CacheEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntry {
    app_id: String,
    app_version: Option<String>,
    roots: Vec<CachedRoot>,
    owners_hash: u64,
    measured_at: u64,
    usage: DiskUsage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CachedRoot {
    path: String,
    role: u8,
    modified: u64,
}

fn role_code(kind: Kind) -> u8 {
    match kind {
        Kind::Program => 0,
        Kind::Data => 1,
        Kind::Cache => 2,
    }
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

fn metadata_is_reparse(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn root_modified_ns(path: &Path) -> Option<u64> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.is_dir() || metadata_is_reparse(&metadata) {
        return None;
    }
    let modified = metadata.modified().ok()?;
    let since = modified.duration_since(UNIX_EPOCH).ok()?;
    since
        .as_secs()
        .checked_mul(1_000_000_000)?
        .checked_add(u64::from(since.subsec_nanos()))
}

// shortcut: only each root directory's top-level mtime is checked, so
// in-place file edits below a root are bounded by the 7-day TTL; upgrade to
// per-file change tracking if sizes must stay fresher than that.
fn plan_cache_roots(plan: &Plan) -> Option<Vec<CachedRoot>> {
    if plan.roots.is_empty() {
        return None;
    }
    let mut roots = Vec::with_capacity(plan.roots.len());
    for (path, kind) in &plan.roots {
        roots.push(CachedRoot {
            path: normalize_path_key(path),
            role: role_code(*kind),
            modified: root_modified_ns(path)?,
        });
    }
    roots.sort_unstable_by(|left, right| {
        left.path.cmp(&right.path).then(left.role.cmp(&right.role))
    });
    if roots.windows(2).any(|pair| pair[0].path == pair[1].path) {
        return None;
    }
    Some(roots)
}

fn usage_plausible(usage: &DiskUsage) -> bool {
    [
        usage.program,
        usage.cache,
        usage.data,
        usage.shared,
        usage.logical,
    ]
    .into_iter()
    .all(|value| plausible_bytes(value).is_some())
}

fn owners_hash(owners: &Owners) -> u64 {
    let mut entries: Vec<(&str, bool)> = owners
        .iter()
        .map(|(path, owner)| (path.as_str(), owner.is_none()))
        .collect();
    entries.sort_unstable_by(|left, right| left.0.cmp(right.0));
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for (path, shared) in entries {
        for byte in path.bytes().chain([0, u8::from(shared)]) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

fn valid_cached_entry(
    entry: &CacheEntry,
    plan: &Plan,
    app_version: Option<&str>,
    owners_hash: u64,
    now: u64,
) -> bool {
    if entry.app_id != plan.id
        || entry.app_version.as_deref() != app_version
        || entry.owners_hash != owners_hash
        || !usage_plausible(&entry.usage)
    {
        return false;
    }
    if now
        .checked_sub(entry.measured_at)
        .is_none_or(|age| age > STORAGE_CACHE_TTL_SECS)
    {
        return false;
    }
    plan_cache_roots(plan).is_some_and(|roots| roots == entry.roots)
}

fn parse_cache(bytes: &[u8]) -> HashMap<String, CacheEntry> {
    let Ok(file) = serde_json::from_slice::<CacheFile>(bytes) else {
        return HashMap::new();
    };
    if file.version != STORAGE_CACHE_VERSION || file.entries.len() > STORAGE_CACHE_MAX_ENTRIES {
        return HashMap::new();
    }
    let mut cache = HashMap::with_capacity(file.entries.len());
    for entry in file.entries {
        if entry.app_id.is_empty()
            || entry.roots.is_empty()
            || !usage_plausible(&entry.usage)
            || entry.roots.iter().any(|root| root.role > 2)
            || entry
                .roots
                .windows(2)
                .any(|pair| pair[0].path >= pair[1].path)
        {
            return HashMap::new();
        }
        if cache.insert(entry.app_id.clone(), entry).is_some() {
            return HashMap::new();
        }
    }
    cache
}

fn load_cache_file_with_elevation(
    path: &Path,
    elevation: &dyn ElevationService,
) -> HashMap<String, CacheEntry> {
    read_bounded_file_with_elevation(path, STORAGE_CACHE_MAX_BYTES, elevation)
        .map(|bytes| parse_cache(&bytes))
        .unwrap_or_default()
}

fn load_cache_file(path: &Path) -> HashMap<String, CacheEntry> {
    load_cache_file_with_elevation(path, &Win32Elevation::new())
}

fn cache_temp_path(cache_path: &Path) -> PathBuf {
    cache_path.with_file_name(rbu_core::footprint::STORAGE_CACHE_TEMP_FILE)
}

fn scan_cache_path() -> Option<PathBuf> {
    #[cfg(test)]
    {
        None
    }
    #[cfg(not(test))]
    {
        rbu_core::footprint::storage_cache_path()
    }
}

fn save_cache_file(cache_path: &Path, entries: &HashMap<String, CacheEntry>) -> io::Result<()> {
    save_cache_file_with_elevation(cache_path, entries, &Win32Elevation::new())
}

fn save_cache_file_with_elevation(
    cache_path: &Path,
    entries: &HashMap<String, CacheEntry>,
    elevation: &dyn ElevationService,
) -> io::Result<()> {
    let mut list: Vec<CacheEntry> = entries.values().cloned().collect();
    list.sort_unstable_by(|left, right| {
        right
            .measured_at
            .cmp(&left.measured_at)
            .then_with(|| left.app_id.cmp(&right.app_id))
    });
    list.truncate(STORAGE_CACHE_MAX_ENTRIES);
    let mut file = CacheFile {
        version: STORAGE_CACHE_VERSION,
        entries: list,
    };
    loop {
        let bytes = serde_json::to_vec(&file)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if bytes.len() as u64 <= STORAGE_CACHE_MAX_BYTES {
            return write_atomic_file_with_elevation(
                cache_path,
                &cache_temp_path(cache_path),
                &bytes,
                elevation,
            );
        }
        if file.entries.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "cache entry exceeds the byte cap",
            ));
        }
        file.entries.pop();
    }
}

fn merge_cache_entry(cache: &mut HashMap<String, CacheEntry>, incoming: CacheEntry, force: bool) {
    if incoming.usage.partial && !force {
        if let Some(old) = cache.get(&incoming.app_id) {
            if !old.usage.partial
                && old.app_version == incoming.app_version
                && old.roots == incoming.roots
                && old.owners_hash == incoming.owners_hash
            {
                return;
            }
        }
    }
    cache.insert(incoming.app_id.clone(), incoming);
}

fn split_cached_plans(
    plans: Vec<Plan>,
    cache: &HashMap<String, CacheEntry>,
    versions: &HashMap<String, Option<String>>,
    owners_hash: u64,
    now: u64,
    force: bool,
) -> (Vec<(String, DiskUsage)>, Vec<Plan>) {
    let mut hits = Vec::new();
    let mut pending = Vec::new();
    for plan in plans {
        let version = versions
            .get(&plan.id)
            .and_then(|version| version.as_deref());
        if !force {
            if let Some(entry) = cache.get(&plan.id) {
                if valid_cached_entry(entry, &plan, version, owners_hash, now) {
                    hits.push((
                        plan.id.clone(),
                        DiskUsage {
                            cached_at: Some(entry.measured_at),
                            ..entry.usage
                        },
                    ));
                    // A partial cache hit is shown immediately but retried,
                    // never treated as a finished fresh measurement.
                    if !entry.usage.partial {
                        continue;
                    }
                }
            }
        }
        pending.push(plan);
    }
    (hits, pending)
}

pub(super) fn scan_with_options(
    apps: &[AppEntry],
    force: bool,
    cancelled: impl Fn() -> bool + Sync,
    mut deliver: impl FnMut(Vec<(String, DiskUsage)>),
) {
    if cancelled() {
        return;
    }
    let (all_plans, owners) = plans(apps, &SystemPaths::detect(), &cancelled);
    let current_ids: HashSet<String> = all_plans.iter().map(|plan| plan.id.clone()).collect();
    let owners_hash = owners_hash(&owners);
    let now = unix_now_secs();
    let cache_path = scan_cache_path();
    let mut cache = cache_path
        .as_deref()
        .map(load_cache_file)
        .unwrap_or_default();
    let versions: HashMap<String, Option<String>> = apps
        .iter()
        .map(|app| (app.id.clone(), app.version.clone()))
        .collect();
    let (hits, pending) = split_cached_plans(all_plans, &cache, &versions, owners_hash, now, force);
    if !hits.is_empty() {
        deliver(hits);
    }
    if pending.is_empty() {
        return;
    }
    let plan_meta: HashMap<String, (Option<String>, Option<Vec<CachedRoot>>)> = pending
        .iter()
        .map(|plan| {
            (
                plan.id.clone(),
                (
                    versions.get(&plan.id).cloned().unwrap_or(None),
                    plan_cache_roots(plan),
                ),
            )
        })
        .collect();
    let pending_lookup: HashMap<String, Plan> = pending
        .iter()
        .map(|plan| (plan.id.clone(), plan.clone()))
        .collect();
    if !force && !cancelled() {
        // Give the initial inventory and its icons a head start after the
        // cached rows are already on screen.
        let mut waited = Duration::ZERO;
        while waited < HEAD_START {
            if cancelled() {
                return;
            }
            let step = HEAD_START_STEP.min(HEAD_START - waited);
            std::thread::sleep(step);
            waited += step;
        }
    }
    if cancelled() {
        return;
    }
    let workers = worker_count(&pending);
    let cancelled_ref = &cancelled;
    run_plans(pending, &owners, workers, None, cancelled_ref, |batch| {
        for (id, usage) in &batch {
            let Some((version, Some(roots_before))) = plan_meta.get(id) else {
                continue;
            };
            let unchanged =
                pending_lookup.get(id).and_then(plan_cache_roots).as_ref() == Some(roots_before);
            if unchanged {
                merge_cache_entry(
                    &mut cache,
                    CacheEntry {
                        app_id: id.clone(),
                        app_version: version.clone(),
                        roots: roots_before.clone(),
                        owners_hash,
                        measured_at: unix_now_secs(),
                        usage: *usage,
                    },
                    force,
                );
            }
        }
        deliver(batch);
    });
    if !cancelled() {
        if let Some(path) = cache_path {
            cache.retain(|id, _| current_ids.contains(id));
            let _ = save_cache_file(&path, &cache);
        }
    }
}

pub(super) fn remeasure(
    apps: &[AppEntry],
    app_id: &str,
    cancelled: impl Fn() -> bool + Sync,
    mut deliver: impl FnMut(String, DiskUsage),
) {
    if cancelled() {
        return;
    }
    let (all_plans, owners) = plans(apps, &SystemPaths::detect(), &cancelled);
    let Some(plan) = all_plans.iter().find(|plan| plan.id == app_id) else {
        return;
    };
    let version = apps
        .iter()
        .find(|app| app.id == app_id)
        .and_then(|app| app.version.clone());
    let owners_hash = owners_hash(&owners);
    let roots_before = plan_cache_roots(plan);
    let Some(usage) =
        measure_with_limits(plan, &owners, &cancelled, MAX_ENTRIES, time_cap_for(true))
    else {
        return;
    };
    if cancelled() {
        return;
    }
    if let Some(path) = scan_cache_path() {
        let mut cache = load_cache_file(&path);
        let unchanged_roots = roots_before.and_then(|before| {
            (plan_cache_roots(plan).as_ref() == Some(&before)).then_some(before)
        });
        if let Some(roots) = unchanged_roots {
            merge_cache_entry(
                &mut cache,
                CacheEntry {
                    app_id: app_id.to_owned(),
                    app_version: version,
                    roots,
                    owners_hash,
                    measured_at: unix_now_secs(),
                    usage,
                },
                false,
            );
            let current_ids: HashSet<String> =
                all_plans.iter().map(|plan| plan.id.clone()).collect();
            cache.retain(|id, _| current_ids.contains(id));
            let _ = save_cache_file(&path, &cache);
        }
    }
    if !cancelled() {
        deliver(app_id.to_owned(), usage);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeElevation(bool);

    impl ElevationService for FakeElevation {
        fn is_elevated(&self) -> bool {
            self.0
        }

        fn relaunch_elevated(
            &self,
            _: &Path,
            _: &[String],
        ) -> Result<(), rbu_core::ElevationError> {
            unreachable!()
        }

        fn spawn_elevated(&self, _: &Path, _: &[String]) -> Result<(), rbu_core::ElevationError> {
            unreachable!()
        }
    }

    fn file(id: u128, links: u32) -> FileUsage {
        FileUsage {
            id: (1, id),
            links,
            allocated: 4096,
            logical: 1024,
        }
    }

    #[test]
    fn sparse_file_logical_bytes_do_not_inflate_private_storage() {
        let mut c = Counter::default();
        c.add(
            FileUsage {
                logical: 1024 * 1024 * 1024,
                ..file(1, 1)
            },
            Kind::Program,
            false,
        );
        let d = c.finish();
        assert_eq!(d.logical, 1024 * 1024 * 1024);
        assert_eq!(d.private(), 4096);
    }

    #[test]
    fn hard_links_are_deduplicated_and_outside_links_are_never_private() {
        let mut c = Counter::default();
        c.add(file(1, 2), Kind::Cache, false);
        c.add(file(1, 2), Kind::Data, false);
        c.add(file(2, 3), Kind::Program, false);
        c.add(file(2, 3), Kind::Program, false);
        c.add(file(3, 1), Kind::Cache, false);
        c.add(file(4, 1), Kind::Program, true);
        let d = c.finish();
        assert_eq!(d.files, 4);
        assert_eq!(d.logical, 4096);
        assert_eq!(d.shared, 8192);
        assert_eq!(d.private(), 8192);
        assert_eq!(d.program, 0);
        assert_eq!(d.data, 4096);
        assert_eq!(d.cache, 4096);
    }

    #[test]
    fn matches_whole_product_names_and_recognized_bundle_ids_only() {
        assert!(data_name_matches("sampletool", "com.sampletool.dev"));
        assert!(data_name_matches("exampleapp", "app.vendor.exampleapp"));
        assert!(!data_name_matches(
            "exampleapp",
            "app.vendor.exampleapp.test"
        ));
        assert!(!data_name_matches("sampletool", "sampletool-native-test"));
        assert!(!data_name_matches("packages", "packages"));
    }

    #[test]
    fn browser_profiles_require_matching_identity_and_exclude_sibling_products() {
        let publisher = Some("Microsoft Corporation");
        assert_eq!(
            browser_profile("microsoft edge", publisher),
            Some(r"Microsoft\Edge\User Data")
        );
        assert_eq!(
            browser_profile("microsoft edge webview2 runtime", publisher),
            None
        );
        assert_eq!(browser_profile("microsoft edge", Some("Other")), None);
        assert_eq!(
            browser_profile("zen browser (x64 en-us)", Some("Zen OSS Team")),
            Some("zen")
        );
    }

    #[test]
    fn categories_follow_folders_and_protect_user_data() {
        let child = |k: Kind, s: &str| k.child(std::ffi::OsStr::new(s));
        assert_eq!(child(Kind::Program, "cAcHe"), Kind::Cache);
        assert_eq!(child(Kind::Program, "CacheViewer"), Kind::Program);
        assert_eq!(child(Kind::Program, "User Data"), Kind::Data);
        assert_eq!(child(Kind::Data, "Code Cache"), Kind::Cache);
        assert_eq!(child(Kind::Data, "extensions"), Kind::Data);
        assert_eq!(child(Kind::Data, "LocalCache"), Kind::Data);
        assert_eq!(child(Kind::Cache, "Saves"), Kind::Data);
        assert_eq!(child(Kind::Cache, "Local Storage"), Kind::Data);
    }

    #[test]
    fn windows_scan_separates_cache_data_nested_apps_and_external_links() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Editor");
        let nested = root.join("Child");
        let data = temp.path().join("Data");
        let cache = root.join("Cache");
        for dir in [&nested, &cache, &data] {
            std::fs::create_dir_all(dir).unwrap();
        }
        for dir in [&root, &cache, &data, &nested] {
            std::fs::write(dir.join("test.bin"), vec![7u8; 16384]).unwrap();
        }
        std::fs::hard_link(data.join("test.bin"), temp.path().join("external.bin")).unwrap();
        std::fs::hard_link(root.join("test.bin"), root.join("another.bin")).unwrap();
        std::fs::write(data.join("save.bin"), vec![0u8; 16384]).unwrap();
        let owners = HashMap::from([
            (normalize_path_key(&root), Some(0)),
            (normalize_path_key(&nested), Some(1)),
        ]);
        let plan = Plan {
            id: "editor".into(),
            roots: vec![(root.clone(), Kind::Program), (data, Kind::Data)],
        };
        assert!(measure(&plan, &owners, &|| true).is_none());
        let limited = measure_with_budget(&plan, &owners, &|| false, 1).unwrap();
        assert!(limited.partial);
        let mut app = AppEntry::new("example", "Example", AppSource::Registry);
        app.estimated_size_bytes = Some(1_000_000);
        app.disk_usage = Some(limited);
        assert_eq!(app.footprint_bytes(), Some(1_000_000));
        let d = measure(&plan, &owners, &|| false).unwrap();
        assert_eq!(d.files, 4);
        assert_eq!(d.logical, 4 * 16384);
        assert_eq!(
            d.program,
            file_usage(&root.join("test.bin")).unwrap().allocated
        );
        assert!(d.cache > 0 && d.data > 0 && d.shared > 0);
        assert!(!d.partial);
        let shared = HashMap::from([(normalize_path_key(&root), None)]);
        let d = measure(
            &Plan {
                id: "dup".into(),
                roots: vec![(root, Kind::Program)],
            },
            &shared,
            &|| false,
        )
        .unwrap();
        assert_eq!(d.private(), 0);
        assert!(d.shared > 0);
    }

    #[test]
    fn multi_gigabyte_files_keep_full_precision() {
        let mut c = Counter::default();
        let mut large = file(1, 1);
        large.allocated = 9_048_948_736;
        large.logical = 9_048_948_736;
        c.add(large, Kind::Program, false);
        let d = c.finish();
        assert_eq!(d.program, 9_048_948_736);
        assert_eq!(d.logical, 9_048_948_736);
        assert!(!d.partial);
    }

    #[test]
    fn corrupt_allocation_is_never_counted() {
        let mut c = Counter::default();
        let mut corrupt = file(1, 1);
        corrupt.allocated = 3_900_244_152_489_963_379;
        corrupt.logical = 204;
        c.add(corrupt, Kind::Program, false);
        let d = c.finish();
        assert_eq!(d.private(), 0);
        assert_eq!(d.files, 0);
        assert!(d.partial);
    }

    #[test]
    fn overlapping_roots_are_pruned_and_counted_once() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("App");
        let sub = root.join("sub");
        let other = temp.path().join("Other");
        for dir in [&sub, &other] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(root.join("a.bin"), vec![4u8; 4096]).unwrap();
        std::fs::write(sub.join("b.bin"), vec![5u8; 4096]).unwrap();
        let pruned = prune_overlapping_roots(vec![
            (root.clone(), Kind::Program),
            (sub.clone(), Kind::Data),
            (sub, Kind::Cache),
            (other.clone(), Kind::Data),
        ]);
        assert_eq!(pruned.len(), 2);
        assert_eq!(pruned[0].0, root);
        assert_eq!(pruned[1].0, other);

        let owners = HashMap::new();
        let plan = Plan {
            id: "app".into(),
            roots: pruned,
        };
        let d = measure(&plan, &owners, &|| false).unwrap();
        assert_eq!(d.files, 2);
        assert_eq!(d.logical, 8192);
        assert_eq!(
            d.program,
            file_usage(&root.join("a.bin")).unwrap().allocated
                + file_usage(&root.join("sub").join("b.bin"))
                    .unwrap()
                    .allocated
        );
        assert!(!d.partial);
    }

    #[test]
    fn duplicated_roots_keep_one_copy() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("App");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.bin"), vec![4u8; 128]).unwrap();
        let pruned = prune_overlapping_roots(vec![
            (root.clone(), Kind::Program),
            (root.clone(), Kind::Data),
        ]);
        assert_eq!(pruned.len(), 1);
        assert_eq!(pruned[0].0, root);
        assert_eq!(pruned[0].1, Kind::Program);
        let d = measure(
            &Plan {
                id: "app".into(),
                roots: pruned,
            },
            &HashMap::new(),
            &|| false,
        )
        .unwrap();
        assert_eq!(d.files, 1);
        assert!(d.private() > 0);
        assert!(!d.partial);
    }

    #[test]
    fn one_registration_owner_measures_its_install_root() {
        let temp = tempfile::tempdir().unwrap();
        let paths = SystemPaths::for_test(temp.path());
        let root = paths.program_files.as_ref().unwrap().join("5KD App");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("app.bin"), vec![7u8; 8192]).unwrap();

        let mut app = AppEntry::new("reg:5kd", "5KD App", AppSource::Registry);
        app.install_location = Some(root.clone());

        let (single, owners) = plans(std::slice::from_ref(&app), &paths, &|| false);
        assert_eq!(single.len(), 1);
        assert_eq!(owners.get(&normalize_path_key(&root)), Some(&Some(0)));
        let usage = measure(&single[0], &owners, &|| false).unwrap();
        assert!(usage.private() > 0, "single owner must measure real size");

        let mut duplicate = app.clone();
        duplicate.id = "reg:5kd-native32".into();
        let (duplicated, owners) = plans(&[app, duplicate], &paths, &|| false);
        assert_eq!(duplicated.len(), 2);
        assert_eq!(owners.get(&normalize_path_key(&root)), Some(&None));
        let shared = measure(&duplicated[0], &owners, &|| false).unwrap();
        assert_eq!(
            shared.private(),
            0,
            "duplicate rows share the root and own nothing"
        );
    }

    #[test]
    fn streaming_measure_cancels_mid_directory() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("App");
        std::fs::create_dir_all(&root).unwrap();
        for index in 0..300 {
            std::fs::write(root.join(format!("f{index:03}.bin")), vec![1u8; 16]).unwrap();
        }
        let owners = HashMap::new();
        let plan = Plan {
            id: "app".into(),
            roots: vec![(root, Kind::Program)],
        };
        let calls = std::cell::Cell::new(0usize);
        let cancelled = || {
            calls.set(calls.get() + 1);
            calls.get() > 5
        };
        assert!(measure(&plan, &owners, &cancelled).is_none());
    }

    #[test]
    fn junction_canary_is_not_traversed() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("App");
        let canary = root.path().join("Canary");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&canary).unwrap();
        std::fs::write(app.join("real.bin"), vec![1u8; 5000]).unwrap();
        std::fs::write(canary.join("canary.bin"), vec![9u8; 2_000_000]).unwrap();
        let result = std::process::Command::new("cmd")
            .current_dir(&app)
            .args([
                "/D",
                "/C",
                "mklink",
                "/J",
                "redirect",
                canary.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        let owners = HashMap::new();
        let plan = Plan {
            id: "app".into(),
            roots: vec![(app.clone(), Kind::Program)],
        };
        let d = measure(&plan, &owners, &|| false).unwrap();
        assert_eq!(d.files, 1);
        assert_eq!(d.logical, 5000);
        assert_eq!(
            d.private(),
            file_usage(&app.join("real.bin")).unwrap().allocated
        );
        assert!(d.partial);
    }

    #[test]
    fn parallel_pool_prioritizes_and_dedupes_and_respects_cancellation() {
        let temp = tempfile::tempdir().unwrap();
        let a = temp.path().join("AppA");
        let b = temp.path().join("AppB");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        for index in 0..30 {
            std::fs::write(a.join(format!("a{index}.bin")), vec![2u8; 1000]).unwrap();
        }
        for index in 0..10 {
            std::fs::write(b.join(format!("b{index}.bin")), vec![3u8; 2000]).unwrap();
        }
        let expected_a = 30 * file_usage(&a.join("a0.bin")).unwrap().logical;
        let expected_b = 10 * file_usage(&b.join("b0.bin")).unwrap().logical;
        let owners = HashMap::new();
        let plans = || {
            vec![
                Plan {
                    id: "a".into(),
                    roots: vec![(a.clone(), Kind::Program)],
                },
                Plan {
                    id: "b".into(),
                    roots: vec![(b.clone(), Kind::Program)],
                },
            ]
        };

        let mut delivered = Vec::new();
        run_plans(
            plans(),
            &owners,
            4,
            None,
            || false,
            |batch| {
                delivered.extend(batch);
            },
        );
        let map: HashMap<_, _> = delivered.into_iter().collect();
        assert_eq!(map.len(), 2);
        assert_eq!(map["a"].files, 30);
        assert_eq!(map["a"].logical, expected_a);
        assert_eq!(map["b"].files, 10);
        assert_eq!(map["b"].logical, expected_b);

        let mut priority_order = Vec::new();
        run_plans(
            plans(),
            &owners,
            1,
            Some("b"),
            || false,
            |batch| {
                priority_order.extend(batch.into_iter().map(|(id, _)| id));
            },
        );
        assert_eq!(priority_order, vec!["b".to_string(), "a".to_string()]);

        let mut cancelled_deliveries = Vec::new();
        run_plans(
            plans(),
            &owners,
            4,
            Some("b"),
            || true,
            |batch| {
                cancelled_deliveries.push(batch);
            },
        );
        assert!(cancelled_deliveries.is_empty());
        assert!(measure(&plans()[0], &owners, &|| true).is_none());
    }

    #[test]
    fn batched_measure_matches_handle_sums_on_large_tree() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Big");
        let nested = root.join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        for index in 0..1100 {
            let name = if index % 53 == 0 {
                format!("u{index}_café_Ω_日本.bin")
            } else {
                format!("f{index:04}.bin")
            };
            std::fs::write(root.join(name), vec![index as u8; 128]).unwrap();
        }
        std::fs::write(nested.join("child.bin"), vec![7u8; 256]).unwrap();
        let mut expected_files = 0u64;
        let mut expected_logical = 0u64;
        let mut expected_allocated = 0u64;
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            for item in std::fs::read_dir(&dir).unwrap() {
                let item = item.unwrap();
                if item.file_type().unwrap().is_dir() {
                    stack.push(item.path());
                } else {
                    let usage = file_usage(&item.path()).unwrap();
                    expected_files += 1;
                    expected_logical += usage.logical;
                    expected_allocated += usage.allocated;
                }
            }
        }
        let owners = HashMap::new();
        let plan = Plan {
            id: "big".into(),
            roots: vec![(root, Kind::Program)],
        };
        let d = measure(&plan, &owners, &|| false).unwrap();
        assert_eq!(d.files, expected_files);
        assert_eq!(d.logical, expected_logical);
        assert_eq!(d.private(), expected_allocated);
        assert!(!d.partial);
    }

    #[test]
    fn cumulative_usage_is_capped_and_marked_partial() {
        let mut c = Counter::default();
        for id in 1..=2 {
            let mut huge = file(id, 1);
            huge.allocated = 10 * 1024 * 1024 * 1024 * 1024;
            huge.logical = huge.allocated;
            c.add(huge, Kind::Program, false);
        }
        let d = c.finish();
        assert_eq!(d.program, MAX_PLAUSIBLE_BYTES);
        assert_eq!(d.private(), MAX_PLAUSIBLE_BYTES);
        assert!(d.partial);
    }

    fn usage(program: u64) -> DiskUsage {
        DiskUsage {
            program,
            ..Default::default()
        }
    }

    fn cache_entry(
        plan: &Plan,
        version: Option<&str>,
        owners_hash: u64,
        measured_at: u64,
        usage: DiskUsage,
    ) -> CacheEntry {
        CacheEntry {
            app_id: plan.id.clone(),
            app_version: version.map(str::to_owned),
            roots: plan_cache_roots(plan).expect("cacheable roots"),
            owners_hash,
            measured_at,
            usage,
        }
    }

    fn root_plan(id: &str, root: &Path) -> Plan {
        Plan {
            id: id.to_owned(),
            roots: vec![(root.to_path_buf(), Kind::Program)],
        }
    }

    #[test]
    fn cache_round_trips_and_validates_identity_roots_mtime_and_ttl() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("App");
        std::fs::create_dir_all(&root).unwrap();
        let plan = root_plan("app", &root);
        let cache_path = temp.path().join("storage-cache.json");
        let hash = 7u64;
        let now = 2_000_000_000u64;
        let entry = cache_entry(&plan, Some("1.0"), hash, now, usage(4096));
        let cache = HashMap::from([("app".to_owned(), entry.clone())]);

        let elevation = FakeElevation(false);
        save_cache_file_with_elevation(&cache_path, &cache, &elevation).unwrap();
        let loaded = load_cache_file_with_elevation(&cache_path, &elevation);
        assert_eq!(loaded.len(), 1);
        let loaded = &loaded["app"];
        assert_eq!(loaded.app_version.as_deref(), Some("1.0"));
        assert_eq!(loaded.usage, usage(4096));
        assert!(valid_cached_entry(loaded, &plan, Some("1.0"), hash, now));
        assert!(valid_cached_entry(
            loaded,
            &plan,
            Some("1.0"),
            hash,
            now + STORAGE_CACHE_TTL_SECS
        ));
        assert!(!valid_cached_entry(
            loaded,
            &plan,
            Some("1.0"),
            hash,
            now + STORAGE_CACHE_TTL_SECS + 1
        ));
        assert!(!valid_cached_entry(loaded, &plan, Some("2.0"), hash, now));
        assert!(!valid_cached_entry(loaded, &plan, None, hash, now));
        assert!(!valid_cached_entry(
            loaded,
            &plan,
            Some("1.0"),
            hash + 1,
            now
        ));
        assert!(!valid_cached_entry(
            loaded,
            &plan,
            Some("1.0"),
            hash,
            now.saturating_sub(1)
        ));

        let mut stale = loaded.clone();
        stale.roots[0].modified = stale.roots[0].modified.wrapping_sub(1);
        assert!(!valid_cached_entry(&stale, &plan, Some("1.0"), hash, now));

        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(root.join("changed.bin"), b"x").unwrap();
        assert!(
            !valid_cached_entry(loaded, &plan, Some("1.0"), hash, now),
            "a top-level root change invalidates the cached measurement"
        );
    }

    #[test]
    fn cache_ignores_corrupt_stale_version_duplicate_and_oversized_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("App");
        std::fs::create_dir_all(&root).unwrap();
        let plan = root_plan("app", &root);
        let path = temp.path().join("storage-cache.json");
        let entry = cache_entry(&plan, None, 1, 100, usage(10));
        let elevation = FakeElevation(false);

        std::fs::write(&path, b"not json").unwrap();
        assert!(load_cache_file_with_elevation(&path, &elevation).is_empty());

        let stale = CacheFile {
            version: STORAGE_CACHE_VERSION + 1,
            entries: vec![entry.clone()],
        };
        std::fs::write(&path, serde_json::to_vec(&stale).unwrap()).unwrap();
        assert!(load_cache_file_with_elevation(&path, &elevation).is_empty());

        let duplicate = CacheFile {
            version: STORAGE_CACHE_VERSION,
            entries: vec![entry.clone(), entry],
        };
        std::fs::write(&path, serde_json::to_vec(&duplicate).unwrap()).unwrap();
        assert!(load_cache_file_with_elevation(&path, &elevation).is_empty());

        std::fs::write(&path, vec![b' '; STORAGE_CACHE_MAX_BYTES as usize + 1]).unwrap();
        assert!(load_cache_file_with_elevation(&path, &elevation).is_empty());

        let mut too_many = HashMap::new();
        for index in 0..=STORAGE_CACHE_MAX_ENTRIES {
            let mut item = cache_entry(&plan, None, 1, 100, usage(10));
            item.app_id = format!("app-{index}");
            too_many.insert(item.app_id.clone(), item);
        }
        save_cache_file_with_elevation(&path, &too_many, &elevation).unwrap();
        assert_eq!(
            load_cache_file_with_elevation(&path, &elevation).len(),
            STORAGE_CACHE_MAX_ENTRIES
        );
    }

    #[test]
    fn cache_io_is_refused_when_elevated() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("App");
        std::fs::create_dir_all(&root).unwrap();
        let plan = root_plan("app", &root);
        let cache_path = temp.path().join("storage-cache.json");
        let cache = HashMap::from([(
            "app".to_owned(),
            cache_entry(&plan, Some("1.0"), 7, 2_000_000_000, usage(4096)),
        )]);
        let elevation = FakeElevation(true);

        let error = save_cache_file_with_elevation(&cache_path, &cache, &elevation).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(
            load_cache_file_with_elevation(&cache_path, &elevation).is_empty(),
            "elevated reads must fail closed to an empty cache"
        );
        assert!(!cache_path.exists());
        assert!(!cache_temp_path(&cache_path).exists());
    }

    #[test]
    fn cache_force_refresh_bypasses_hits_and_partial_hits_are_retried() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("App");
        std::fs::create_dir_all(&root).unwrap();
        let plan = root_plan("app", &root);
        let now = unix_now_secs();
        let versions = HashMap::from([("app".to_owned(), Some("1.0".to_owned()))]);
        let complete = cache_entry(&plan, Some("1.0"), 3, now, usage(4096));
        let mut cache = HashMap::from([("app".to_owned(), complete)]);

        let (hits, pending) =
            split_cached_plans(vec![plan.clone()], &cache, &versions, 3, now, false);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].1.cached_at, Some(now));
        assert!(
            pending.is_empty(),
            "an unchanged complete entry is not re-walked"
        );

        let (hits, pending) =
            split_cached_plans(vec![plan.clone()], &cache, &versions, 3, now, true);
        assert!(hits.is_empty(), "F5 bypasses cached hits");
        assert_eq!(pending.len(), 1, "F5 re-measures every planned app");

        let partial = DiskUsage {
            partial: true,
            ..usage(100)
        };
        cache.insert(
            "app".to_owned(),
            cache_entry(&plan, Some("1.0"), 3, now, partial),
        );
        let (hits, pending) = split_cached_plans(vec![plan], &cache, &versions, 3, now, false);
        assert_eq!(hits.len(), 1, "a partial hit still paints immediately");
        assert_eq!(pending.len(), 1, "a partial hit is retried in background");
    }

    #[test]
    fn partial_measurement_never_replaces_an_unchanged_complete_entry() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("App");
        std::fs::create_dir_all(&root).unwrap();
        let plan = root_plan("app", &root);
        let hash = 5;
        let now = 100;
        let complete = cache_entry(&plan, Some("1.0"), hash, now, usage(100));
        let mut cache = HashMap::from([("app".to_owned(), complete.clone())]);
        let partial_usage = DiskUsage {
            partial: true,
            ..usage(50)
        };
        let partial = cache_entry(&plan, Some("1.0"), hash, now + 1, partial_usage);
        merge_cache_entry(&mut cache, partial.clone(), false);
        assert_eq!(cache["app"].usage, usage(100));
        assert!(!cache["app"].usage.partial);

        let mut changed = partial.clone();
        changed.roots[0].modified = changed.roots[0].modified.wrapping_add(1);
        merge_cache_entry(&mut cache, changed, false);
        assert_eq!(cache["app"].usage, partial_usage);

        cache.insert("app".to_owned(), complete);
        merge_cache_entry(&mut cache, partial, true);
        assert_eq!(cache["app"].usage, partial_usage);
    }

    #[test]
    fn ownership_and_roles_participate_in_cache_identity() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("App");
        std::fs::create_dir_all(&root).unwrap();
        let plan = root_plan("app", &root);
        let now = 100;
        let owners = HashMap::from([(normalize_path_key(&root), Some(0usize))]);
        let hash = owners_hash(&owners);
        let entry = cache_entry(&plan, None, hash, now, usage(100));
        assert!(valid_cached_entry(&entry, &plan, None, hash, now));

        let shared = HashMap::from([(normalize_path_key(&root), None)]);
        let shared_hash = owners_hash(&shared);
        assert_ne!(hash, shared_hash);
        assert!(!valid_cached_entry(&entry, &plan, None, shared_hash, now));

        let mut other_roots = entry.roots.clone();
        other_roots[0].role = role_code(Kind::Data);
        assert_ne!(other_roots, entry.roots);
    }

    #[test]
    fn wall_clock_caps_bound_background_and_deeper_inspection() {
        assert_eq!(time_cap_for(false), Duration::from_millis(1_500));
        assert_eq!(time_cap_for(true), Duration::from_millis(6_000));
        assert!(INSPECTED_APP_TIME_CAP > AUTO_APP_TIME_CAP);

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("App");
        std::fs::create_dir_all(&root).unwrap();
        for index in 0..64 {
            std::fs::write(root.join(format!("f{index}.bin")), b"x").unwrap();
        }
        let plan = root_plan("app", &root);
        let owners = HashMap::new();
        assert!(
            measure_with_limits(&plan, &owners, &|| false, MAX_ENTRIES, Duration::ZERO).is_none(),
            "an expired budget with no measurements is unknown, not zero bytes"
        );
        let partial = measure_with_budget(&plan, &owners, &|| false, 1).unwrap();
        assert!(partial.partial);
        assert!(partial.files > 0);
        let complete =
            measure_with_limits(&plan, &owners, &|| false, MAX_ENTRIES, time_cap_for(true))
                .unwrap();
        assert_eq!(complete.files, 64);
        assert!(!complete.partial);
    }

    #[test]
    fn unreadable_root_is_unknown_but_a_readable_empty_root_is_zero() {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("App");
        std::fs::create_dir_all(&app).unwrap();
        let empty_plan = root_plan("empty", &app);
        let owners = HashMap::new();
        let empty = measure(&empty_plan, &owners, &|| false).unwrap();
        assert_eq!(empty.files, 0);
        assert!(!empty.partial);
        assert_eq!(empty.private(), 0);

        let missing = temp.path().join("Missing");
        let mixed = Plan {
            id: "mixed".into(),
            roots: vec![(app, Kind::Program), (missing, Kind::Data)],
        };
        assert!(
            measure(&mixed, &owners, &|| false).is_none(),
            "an inaccessible root must not be reported as 0 B"
        );
    }

    #[cfg(windows)]
    #[test]
    fn cache_io_refuses_a_junctioned_rbu_directory() {
        let temp = tempfile::tempdir().unwrap();
        let outside = temp.path().join("Outside");
        std::fs::create_dir_all(&outside).unwrap();
        let root = temp.path().join("App");
        std::fs::create_dir_all(&root).unwrap();
        let plan = root_plan("app", &root);
        let valid = HashMap::from([(
            "app".to_owned(),
            cache_entry(&plan, None, 1, 100, usage(10)),
        )]);
        let elevation = FakeElevation(false);
        let outside_cache = outside.join("storage-cache.json");
        save_cache_file_with_elevation(&outside_cache, &valid, &elevation).unwrap();
        assert_eq!(
            load_cache_file_with_elevation(&outside_cache, &elevation).len(),
            1
        );

        let junction = temp.path().join("rbu");
        let status = std::process::Command::new("cmd")
            .current_dir(temp.path())
            .args(["/D", "/C", "mklink", "/J", "rbu", outside.to_str().unwrap()])
            .status()
            .unwrap();
        assert!(status.success(), "junction creation failed");
        let via_junction = junction.join("storage-cache.json");
        assert!(load_cache_file_with_elevation(&via_junction, &elevation).is_empty());
        assert!(save_cache_file_with_elevation(&via_junction, &valid, &elevation).is_err());
        assert_eq!(
            load_cache_file_with_elevation(&outside_cache, &elevation).len(),
            1
        );
        assert_eq!(
            std::fs::read_dir(&outside).unwrap().count(),
            1,
            "no temp debris or overwrite escaped through the junction"
        );
    }
}
