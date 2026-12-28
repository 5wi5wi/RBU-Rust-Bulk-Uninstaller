//! Depth-first scheduling of locked leftovers for deletion at the next reboot.
//!
//! `MoveFileExW(.., MOVEFILE_DELAY_UNTIL_REBOOT)` queues entries the kernel
//! replays in order, before the boot-time services start. A directory entry
//! only succeeds there once it is empty, so every child has to be queued
//! before its parent.
//!
//! The walk is an explicit heap-side post-order stack bounded by
//! [`MAX_DEPTH`] and [`MAX_ENTRIES`], so an unusual tree is reported as a
//! failure instead of exhausting the call stack or flooding the rename list.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::ports::{FileSystem, RebootDeleteErrorKind, RebootDeleter};
use crate::util::{normalize_path_key, path_is_within};

/// One path the platform refused to schedule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebootScheduleFailure {
    pub path: PathBuf,
    pub kind: RebootDeleteErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RebootScheduleReport {
    /// Paths registered for deletion, always a child before its parent.
    pub scheduled: Vec<PathBuf>,
    pub failures: Vec<RebootScheduleFailure>,
}

impl RebootScheduleReport {
    pub fn is_empty(&self) -> bool {
        self.scheduled.is_empty() && self.failures.is_empty()
    }

    /// True when every failure was the missing administrator token, which the
    /// caller reports once instead of per path.
    pub fn blocked_by_elevation(&self) -> bool {
        !self.failures.is_empty()
            && self
                .failures
                .iter()
                .all(|failure| failure.kind == RebootDeleteErrorKind::RequiresElevation)
    }
}

/// Paths one leftover may contribute to the boot-time rename list.
///
/// Windows replays that list from the registry before the boot-time services
/// start, and `junk::paths` stops its own tree walks at the same order of
/// magnitude. A locked leftover larger than this is reported instead of queued:
/// a partial half-empty tree would only look removed until the next boot.
const MAX_ENTRIES: usize = 2_000;

/// Directory levels below the locked root.
///
/// The walk is iterative, so this bounds work and the rename list rather than
/// the call stack; no install tree nests anywhere near this deep.
const MAX_DEPTH: usize = 64;

/// Expands a locked leftover into the ordered list of paths to schedule.
pub struct RebootScheduler {
    fs: Arc<dyn FileSystem>,
    deleter: Arc<dyn RebootDeleter>,
    allowed_roots: Vec<String>,
}

impl RebootScheduler {
    pub fn new(fs: Arc<dyn FileSystem>, deleter: Arc<dyn RebootDeleter>) -> Self {
        Self {
            fs,
            deleter,
            allowed_roots: program_files_roots(
                std::env::var_os("ProgramFiles"),
                std::env::var_os("ProgramFiles(x86)"),
            ),
        }
    }

    /// Restrict scheduling to admin-owned roots (the host's real Program
    /// Files folders, or their test equivalents).
    pub fn with_roots(mut self, roots: impl IntoIterator<Item = PathBuf>) -> Self {
        self.allowed_roots = roots
            .into_iter()
            .map(|root| normalize_path_key(&root))
            .filter(|root| !root.is_empty())
            .collect();
        self
    }

    /// Schedules `path` and, for a directory, every descendant first.
    ///
    /// A directory is queued only when every descendant was queued too: the
    /// kernel deletes it at boot only if it is empty by then, so queueing a
    /// half-filled parent would be a silent no-op.
    pub fn schedule(&self, path: &Path) -> RebootScheduleReport {
        let mut report = RebootScheduleReport::default();
        if let Some(reason) = crate::safety::lexical_path_reason(path) {
            report.failures.push(RebootScheduleFailure {
                path: path.to_path_buf(),
                kind: RebootDeleteErrorKind::InvalidPath,
                message: reason,
            });
            return report;
        }
        let key = normalize_path_key(path);
        if !self
            .allowed_roots
            .iter()
            .any(|root| path_is_within(&key, root) && key != *root)
        {
            report.failures.push(RebootScheduleFailure {
                path: path.to_path_buf(),
                kind: RebootDeleteErrorKind::InvalidPath,
                message: "deletion on reboot is only scheduled under an admin-controlled Program Files root".into(),
            });
            return report;
        }
        // Explicit post-order walk on the heap: a parent frame is pushed with
        // `expanded` set and pops only after every child below it, so no tree
        // depth can exhaust the call stack. `visited` bounds the work and the
        // size of the rename list the kernel would replay.
        let mut visited = 0usize;
        // `compromised[depth]` means a child of the frame at `depth` was not
        // queued, so that directory cannot be removed at boot either.
        let mut compromised: Vec<bool> = Vec::new();
        let mut stack: Vec<(PathBuf, usize, bool)> = vec![(path.to_path_buf(), 0, false)];
        while let Some((current, depth, expanded)) = stack.pop() {
            if expanded {
                if compromised.get(depth).copied().unwrap_or(false) {
                    mark_parent(&mut compromised, depth);
                    continue;
                }
                if !self.schedule_one(&current, &mut report) {
                    mark_parent(&mut compromised, depth);
                }
                continue;
            }
            // A reparse point is queued as a leaf and never expanded: the
            // kernel removes the link itself at boot, not the target tree.
            if self.fs.is_reparse_point(&current) {
                if !self.schedule_one(&current, &mut report) {
                    mark_parent(&mut compromised, depth);
                }
                continue;
            }
            let children = if self.fs.is_dir(&current) {
                match self.fs.read_dir_meta(&current) {
                    Ok(children) => children,
                    Err(error) => {
                        report.failures.push(RebootScheduleFailure {
                            path: current.clone(),
                            kind: RebootDeleteErrorKind::Io,
                            message: format!(
                                "failed to read directory {} for reboot scheduling: {error}",
                                current.display()
                            ),
                        });
                        mark_parent(&mut compromised, depth);
                        continue;
                    }
                }
            } else {
                Vec::new()
            };
            if children.is_empty() {
                if !self.schedule_one(&current, &mut report) {
                    mark_parent(&mut compromised, depth);
                }
                continue;
            }

            visited += children.len();
            let next_depth = depth + 1;
            let too_deep = next_depth > MAX_DEPTH;
            if too_deep || visited > MAX_ENTRIES {
                let limit = if too_deep {
                    format!("{MAX_DEPTH} directory levels")
                } else {
                    format!("{MAX_ENTRIES} paths")
                };
                let message = format!(
                    "refusing to schedule {} for deletion on reboot: the tree exceeds {limit}",
                    current.display()
                );
                report.failures.push(RebootScheduleFailure {
                    path: current,
                    kind: RebootDeleteErrorKind::TooLarge,
                    message,
                });
                mark_parent(&mut compromised, depth);
                continue;
            }

            // Fresh children: clear the flag a sibling subtree may have left.
            if compromised.len() <= depth {
                compromised.resize(depth + 1, false);
            }
            compromised[depth] = false;
            stack.push((current, depth, true));
            // Reversed so the children pop in their listing order.
            for entry in children.into_iter().rev() {
                stack.push((entry.path, next_depth, false));
            }
        }
        report
    }

    /// Queues one path; `false` when the platform refused it.
    fn schedule_one(&self, path: &Path, report: &mut RebootScheduleReport) -> bool {
        match self.deleter.schedule(path) {
            Ok(()) => {
                report.scheduled.push(path.to_path_buf());
                true
            }
            Err(error) => {
                report.failures.push(RebootScheduleFailure {
                    path: path.to_path_buf(),
                    kind: error.kind,
                    message: error.message,
                });
                false
            }
        }
    }
}

/// The host's Program Files roots. An unset variable, or one pointing into a
/// user-writable profile, falls back to the stock `C:` location; an empty one
/// contributes nothing, so nothing is allowed under it.
fn program_files_roots(
    program_files: Option<OsString>,
    program_files_x86: Option<OsString>,
) -> Vec<String> {
    let mut roots: Vec<String> = [
        (program_files, r"C:\Program Files"),
        (program_files_x86, r"C:\Program Files (x86)"),
    ]
    .into_iter()
    .map(|(value, default)| {
        let value = value
            .filter(|value| !is_user_writable(value))
            .unwrap_or_else(|| default.into());
        normalize_path_key(Path::new(&value))
    })
    .filter(|root| !root.is_empty())
    .collect();
    roots.sort();
    roots.dedup();
    roots
}

/// A profile folder an unprivileged user can write to, so never an admin root.
fn is_user_writable(value: &OsString) -> bool {
    let padded = format!(
        "{}\\",
        normalize_path_key(Path::new(value)).to_ascii_lowercase()
    );
    padded.contains(r"\users\") || padded.contains(r"\appdata\")
}

/// Records that the parent of the node at `depth` lost a child.
fn mark_parent(compromised: &mut Vec<bool>, depth: usize) {
    if depth == 0 {
        return;
    }
    if compromised.len() < depth {
        compromised.resize(depth, false);
    }
    compromised[depth - 1] = true;
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::ports::RebootDeleteError;
    use crate::test_support::InMemoryFileSystem;

    /// Records every path in the order the platform was asked to schedule it.
    #[derive(Default)]
    struct RecordingDeleter {
        scheduled: Mutex<Vec<PathBuf>>,
        blocked: bool,
    }

    impl RecordingDeleter {
        fn blocked() -> Self {
            Self {
                scheduled: Mutex::new(Vec::new()),
                blocked: true,
            }
        }

        fn order(&self) -> Vec<String> {
            self.scheduled
                .lock()
                .unwrap()
                .iter()
                .map(|path| {
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default()
                })
                .collect()
        }
    }

    impl RebootDeleter for RecordingDeleter {
        fn schedule(&self, path: &Path) -> Result<(), RebootDeleteError> {
            if self.blocked {
                return Err(RebootDeleteError::elevation_required());
            }
            self.scheduled.lock().unwrap().push(path.to_path_buf());
            Ok(())
        }
    }

    #[test]
    fn children_are_scheduled_before_their_parent() {
        let tree = r"C:\Program Files\Demo";
        let fs = InMemoryFileSystem::new()
            .with_dir(tree)
            .with_dir(r"C:\Program Files\Demo\plugins")
            .with_file(r"C:\Program Files\Demo\plugins\core.dll", b"dll")
            .with_file(r"C:\Program Files\Demo\demo.exe", b"exe");
        let deleter = Arc::new(RecordingDeleter::default());
        let scheduler = RebootScheduler::new(Arc::new(fs), deleter.clone());

        let report = scheduler.schedule(Path::new(tree));

        assert!(report.failures.is_empty());
        // `read_dir` sorts by full path, so `demo.exe` comes before `plugins`.
        assert_eq!(
            deleter.order(),
            vec!["demo.exe", "core.dll", "plugins", "Demo"]
        );
        assert_eq!(report.scheduled.len(), 4);
    }

    #[test]
    fn a_reparse_point_is_scheduled_itself_without_traversing_its_target() {
        let fs = InMemoryFileSystem::new()
            .with_dir(r"C:\Program Files\Demo")
            .with_reparse_point(r"C:\Program Files\Demo\linked")
            .with_file(r"C:\Program Files\Demo\linked\secret.txt", b"secret");
        let deleter = Arc::new(RecordingDeleter::default());

        let report = RebootScheduler::new(Arc::new(fs), deleter.clone())
            .schedule(Path::new(r"C:\Program Files\Demo"));

        assert!(report.failures.is_empty(), "{report:?}");
        assert_eq!(deleter.order(), vec!["linked", "Demo"]);
        assert!(
            !report
                .scheduled
                .iter()
                .any(|path| path.ends_with("secret.txt")),
            "nothing behind a reparse point may be queued: {report:?}"
        );
    }

    /// A directory chain `levels` deep below `root`, without the leaf file.
    fn chain(root: &str, levels: usize) -> String {
        let mut path = String::from(root);
        for level in 0..levels {
            path.push_str(&format!(r"\d{level}"));
        }
        path
    }

    #[test]
    fn a_tree_past_the_depth_cap_fails_cleanly_and_keeps_the_order() {
        let root = r"C:\Program Files\Demo";
        let deep = chain(root, MAX_DEPTH);
        let fs = InMemoryFileSystem::new()
            .with_dir(root)
            .with_file(format!(r"{root}\a-first.txt"), b"a")
            .with_reparse_point(format!(r"{root}\linked"))
            .with_file(format!(r"{deep}\leaf.exe"), b"exe")
            .with_file(format!(r"{root}\z-last.txt"), b"z");
        let deleter = Arc::new(RecordingDeleter::default());

        let report = RebootScheduler::new(Arc::new(fs), deleter.clone()).schedule(Path::new(root));

        let too_large: Vec<&RebootScheduleFailure> = report
            .failures
            .iter()
            .filter(|failure| failure.kind == RebootDeleteErrorKind::TooLarge)
            .collect();
        assert_eq!(too_large.len(), 1, "one subtree is refused: {report:?}");
        assert!(
            too_large[0].message.contains("directory levels"),
            "the message must name the limit: {}",
            too_large[0].message
        );
        // The reparse point is queued as a leaf, never expanded.
        assert!(report.scheduled.iter().any(|path| path.ends_with("linked")));
        // Nothing past the cap is queued, and the rest keeps the order.
        assert!(!report
            .scheduled
            .iter()
            .any(|path| path.ends_with("leaf.exe")));
        assert_eq!(deleter.order(), vec!["a-first.txt", "linked", "z-last.txt"]);
        // The root still holds the refused subtree, so it can never be empty
        // at boot: queueing it would be a silent no-op.
        assert!(!report.scheduled.iter().any(|path| path.ends_with("Demo")));
    }

    #[test]
    fn a_tree_exactly_at_the_depth_cap_is_still_scheduled() {
        let root = r"C:\Program Files\Demo";
        let legal = chain(root, MAX_DEPTH - 1);
        let fs = InMemoryFileSystem::new().with_file(format!(r"{legal}\leaf.exe"), b"exe");
        let deleter = Arc::new(RecordingDeleter::default());

        let report = RebootScheduler::new(Arc::new(fs), deleter.clone()).schedule(Path::new(root));

        assert!(report.failures.is_empty(), "{report:?}");
        assert_eq!(
            deleter.order().first().map(String::as_str),
            Some("leaf.exe"),
            "the deepest file is queued first"
        );
        assert_eq!(deleter.order().last().map(String::as_str), Some("Demo"));
    }

    #[test]
    fn a_tree_past_the_entry_cap_is_refused_instead_of_half_queued() {
        let root = r"C:\Program Files\Huge";
        let mut fs = InMemoryFileSystem::new().with_dir(root);
        for index in 0..=MAX_ENTRIES {
            fs = fs.with_file(format!(r"{root}\file-{index:05}.bin"), b"x");
        }
        let deleter = Arc::new(RecordingDeleter::default());

        let report = RebootScheduler::new(Arc::new(fs), deleter.clone()).schedule(Path::new(root));

        assert!(
            report.scheduled.is_empty(),
            "a tree past the cap is refused whole, never half-queued"
        );
        assert!(deleter.order().is_empty());
        let failure = report.failures.first().expect("an entry-cap failure");
        assert_eq!(failure.kind, RebootDeleteErrorKind::TooLarge);
        assert!(
            failure.message.contains("paths"),
            "the message must name the limit: {}",
            failure.message
        );
    }

    #[test]
    fn a_missing_administrator_token_is_reported_as_elevation_not_io() {
        let fs = InMemoryFileSystem::new().with_file(r"C:\Program Files\Demo\demo.exe", b"exe");
        let report = RebootScheduler::new(Arc::new(fs), Arc::new(RecordingDeleter::blocked()))
            .schedule(Path::new(r"C:\Program Files\Demo\demo.exe"));

        assert!(report.scheduled.is_empty());
        assert!(report.blocked_by_elevation());
    }

    /// Delegates to `inner` except `read_dir_meta` fails for one directory.
    struct FailingReadDirMetaFs {
        inner: InMemoryFileSystem,
        failing: PathBuf,
    }

    impl crate::ports::FileSystem for FailingReadDirMetaFs {
        fn read_dir(&self, path: &Path) -> std::io::Result<Vec<crate::ports::DirEntryInfo>> {
            self.inner.read_dir(path)
        }

        fn read_to_string(&self, path: &Path) -> std::io::Result<String> {
            self.inner.read_to_string(path)
        }

        fn read_prefix(&self, path: &Path, limit: usize) -> std::io::Result<Vec<u8>> {
            self.inner.read_prefix(path, limit)
        }

        fn exists(&self, path: &Path) -> bool {
            self.inner.exists(path)
        }

        fn is_dir(&self, path: &Path) -> bool {
            self.inner.is_dir(path)
        }

        fn file_size(&self, path: &Path) -> Option<u64> {
            self.inner.file_size(path)
        }

        fn is_reparse_point(&self, path: &Path) -> bool {
            self.inner.is_reparse_point(path)
        }

        fn read_dir_meta(&self, path: &Path) -> std::io::Result<Vec<crate::ports::DirEntryMeta>> {
            if path == self.failing {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "access denied reading directory",
                ));
            }
            self.inner.read_dir_meta(path)
        }
    }

    #[test]
    fn unreadable_directory_is_an_io_failure_and_compromises_its_parent() {
        let root = Path::new(r"C:\Program Files\Demo");
        let blocked = root.join("blocked");
        let readable = root.join("readable.txt");
        let inner = InMemoryFileSystem::new()
            .with_file(blocked.join("hidden.bin"), b"x")
            .with_file(&readable, b"y");
        let fs = FailingReadDirMetaFs {
            inner,
            failing: blocked.clone(),
        };
        let deleter = Arc::new(RecordingDeleter::default());

        let report = RebootScheduler::new(Arc::new(fs), deleter.clone()).schedule(root);

        assert!(
            report.failures.iter().any(|failure| {
                failure.path == blocked
                    && failure.kind == RebootDeleteErrorKind::Io
                    && failure.message.contains("access denied")
            }),
            "the unreadable directory must be an Io failure naming the error: {report:?}"
        );
        assert!(
            !report.scheduled.contains(&blocked),
            "the unreadable directory must not be scheduled: {report:?}"
        );
        assert!(
            !report.scheduled.contains(&root.to_path_buf()),
            "the parent cannot be empty at boot once a child failed: {report:?}"
        );
        assert!(
            !report
                .scheduled
                .iter()
                .any(|path| path.ends_with("hidden.bin")),
            "children of the unreadable directory are never descended into: {report:?}"
        );
        assert!(
            report.scheduled.contains(&readable),
            "a readable sibling is still scheduled: {report:?}"
        );
        assert!(!deleter.order().contains(&"blocked".to_owned()));
        assert!(!deleter.order().contains(&"Demo".to_owned()));
    }

    #[test]
    fn a_path_that_disappeared_is_still_offered_to_the_platform() {
        let fs = InMemoryFileSystem::new();
        let deleter = Arc::new(RecordingDeleter::default());
        let report = RebootScheduler::new(Arc::new(fs), deleter.clone())
            .schedule(Path::new(r"C:\Program Files\Gone"));

        // The platform decides; a vanished path survives as an ordinary
        // scheduling failure rather than being dropped silently.
        assert_eq!(deleter.order(), vec!["Gone"]);
        assert_eq!(report.scheduled.len(), 1);
    }

    fn key(path: &str) -> String {
        normalize_path_key(Path::new(path))
    }

    #[test]
    fn program_files_roots_use_the_environment_or_the_stock_defaults() {
        let unset = program_files_roots(None, None);
        assert!(unset.contains(&key(r"C:\Program Files")));
        assert!(unset.contains(&key(r"C:\Program Files (x86)")));

        let moved = program_files_roots(
            Some(OsString::from(r"D:\Apps")),
            Some(OsString::from(r"E:\Apps86")),
        );
        assert_eq!(moved.len(), 2);
        assert!(moved.contains(&key(r"D:\Apps")));
        assert!(moved.contains(&key(r"E:\Apps86")));
        assert!(!moved.contains(&key(r"C:\Program Files")));
    }

    #[test]
    fn program_files_roots_are_deduplicated_and_skip_empty_values() {
        let duplicate = program_files_roots(
            Some(OsString::from(r"C:\Program Files")),
            Some(OsString::from(r"C:\Program Files\")),
        );
        assert_eq!(duplicate, vec![key(r"C:\Program Files")]);

        let empty = program_files_roots(Some(OsString::new()), Some(OsString::from(r"E:\Apps86")));
        assert_eq!(empty, vec![key(r"E:\Apps86")]);
    }

    #[test]
    fn a_user_profile_override_falls_back_to_the_stock_roots() {
        let roots = program_files_roots(
            Some(OsString::from(r"C:\Users\me\AppData\Local")),
            Some(OsString::from(r"C:\Users")),
        );
        assert!(
            !roots.contains(&key(r"C:\Users\me\AppData\Local")),
            "{roots:?}"
        );
        assert!(!roots.contains(&key(r"C:\Users")), "{roots:?}");
        assert!(roots.contains(&key(r"C:\Program Files")));
        assert!(roots.contains(&key(r"C:\Program Files (x86)")));
    }

    #[test]
    fn appdata_stays_refused_under_any_program_files_root() {
        let roots = program_files_roots(Some(OsString::from(r"D:\Apps")), None);
        let scheduler = RebootScheduler::new(
            Arc::new(InMemoryFileSystem::new()),
            Arc::new(RecordingDeleter::default()),
        )
        .with_roots(roots.iter().map(PathBuf::from));
        let report = scheduler.schedule(Path::new(r"C:\Users\tester\AppData\Local\app.exe"));
        assert!(report.scheduled.is_empty(), "{report:?}");
    }
}
