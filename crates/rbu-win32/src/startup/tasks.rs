use std::collections::HashSet;

use rbu_core::util::decode_xml_entities;
use rbu_core::{
    StartupEntry, StartupError, StartupFailure, StartupListing, StartupScope, StartupSource,
};
use windows::core::{BSTR, GUID};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::TaskScheduler::{
    IRegisteredTask, IRegisteredTaskCollection, ITaskFolder, ITaskFolderCollection, ITaskService,
    TASK_ENUM_HIDDEN,
};
use windows::Win32::System::Variant::{VARIANT, VT_I4};

use crate::com::with_sta;
use crate::error::Win32Error;

const TASK_SCHEDULER_CLSID: GUID = GUID::from_u128(0x0f87369f_a4e5_4cfc_bd3e_73e6154572dd);
const MAX_ITEMS: usize = 5000;
const MAX_DEPTH: usize = 3;

pub(super) struct TaskStartup;

impl TaskStartup {
    pub(super) fn new() -> Self {
        Self
    }

    pub(super) fn entries(&self) -> StartupListing {
        match with_sta(collect_tasks) {
            Ok(listing) => listing,
            Err(error) => StartupListing {
                entries: Vec::new(),
                failures: vec![failure(error.to_string())],
            },
        }
    }

    pub(super) fn set_enabled(
        &self,
        entry: &StartupEntry,
        enabled: bool,
    ) -> Result<(), StartupError> {
        let (folder_path, task_name) = split_task_path(&entry.location).ok_or_else(|| {
            StartupError::new(
                0,
                format!("invalid scheduled task path: {}", entry.location),
            )
        })?;
        with_sta(move || {
            let service = connect()?;
            let folder = service_get_folder(&service, &folder_path)?;
            let task = folder_get_task(&folder, &task_name)?;
            let value = windows::Win32::Foundation::VARIANT_BOOL(if enabled { -1 } else { 0 });
            // SAFETY: task is a live Task Scheduler COM object, and SetEnabled only changes the
            // enabled flag. The COM apartment is initialized by with_sta on this thread.
            unsafe { task.SetEnabled(value) }?;
            Ok(())
        })
        .map_err(startup_error)
    }

    pub(super) fn delete(&self, entry: &StartupEntry) -> Result<(), StartupError> {
        let (folder_path, task_name) = split_task_path(&entry.location).ok_or_else(|| {
            StartupError::new(
                0,
                format!("invalid scheduled task path: {}", entry.location),
            )
        })?;
        with_sta(move || {
            let service = connect()?;
            let folder = service_get_folder(&service, &folder_path)?;
            folder_delete_task(&folder, &task_name)?;
            Ok(())
        })
        .map_err(startup_error)
    }
}

fn connect() -> Result<ITaskService, Win32Error> {
    // SAFETY: CoCreateInstance is called with the documented Task Scheduler class id and the
    // in-process server context. The resulting interface is used only inside this COM apartment.
    let service: ITaskService =
        unsafe { CoCreateInstance(&TASK_SCHEDULER_CLSID, None, CLSCTX_INPROC_SERVER) }?;
    let empty = VARIANT::default();
    // SAFETY: all four VARIANT arguments are default empty variants, as required to connect to
    // the local Task Scheduler service.
    unsafe { service.Connect(&empty, &empty, &empty, &empty) }?;
    Ok(service)
}

fn collect_tasks() -> Result<StartupListing, Win32Error> {
    let service = connect()?;
    let root = service_get_folder(&service, "\\")?;
    let mut listing = StartupListing::default();
    let mut seen = HashSet::new();
    let mut visited = 0usize;
    walk_folder(
        &root,
        0,
        &mut visited,
        &mut seen,
        &mut listing.entries,
        &mut listing.failures,
    );
    Ok(listing)
}

fn walk_folder(
    folder: &ITaskFolder,
    depth: usize,
    visited: &mut usize,
    seen: &mut HashSet<String>,
    entries: &mut Vec<StartupEntry>,
    failures: &mut Vec<StartupFailure>,
) {
    if *visited >= MAX_ITEMS || depth > MAX_DEPTH {
        return;
    }

    match folder_tasks(folder) {
        Ok((tasks, count)) => {
            for index in 1..=count {
                if *visited >= MAX_ITEMS {
                    failures.push(failure(format!(
                        "scheduled task scan stopped after {MAX_ITEMS} items"
                    )));
                    return;
                }
                *visited += 1;
                if let Err(message) = read_task(&tasks, index, seen, entries) {
                    failures.push(failure(message));
                }
            }
        }
        Err(error) => failures.push(failure(error.to_string())),
    }

    if depth >= MAX_DEPTH {
        return;
    }

    match folder_folders(folder) {
        Ok((folders, count)) => {
            for index in 1..=count {
                if *visited >= MAX_ITEMS {
                    return;
                }
                *visited += 1;
                let subfolder = match get_folder(&folders, index) {
                    Ok(folder) => folder,
                    Err(error) => {
                        failures.push(failure(error.to_string()));
                        continue;
                    }
                };
                let path = match task_folder_path(&subfolder) {
                    Ok(path) => path,
                    Err(error) => {
                        failures.push(failure(error.to_string()));
                        continue;
                    }
                };
                if is_microsoft_path(&path) {
                    continue;
                }
                walk_folder(&subfolder, depth + 1, visited, seen, entries, failures);
            }
        }
        Err(error) => failures.push(failure(error.to_string())),
    }
}

fn folder_tasks(folder: &ITaskFolder) -> Result<(IRegisteredTaskCollection, i32), Win32Error> {
    // SAFETY: folder is a live Task Scheduler COM object from this apartment.
    let collection = unsafe { folder.GetTasks(TASK_ENUM_HIDDEN.0) }?;
    // SAFETY: the collection belongs to the live folder.
    let count = unsafe { collection.Count() }?;
    Ok((collection, count))
}

fn folder_folders(folder: &ITaskFolder) -> Result<(ITaskFolderCollection, i32), Win32Error> {
    // SAFETY: folder is a live Task Scheduler COM object from this apartment.
    let collection = unsafe { folder.GetFolders(0) }?;
    // SAFETY: the collection belongs to the live folder.
    let count = unsafe { collection.Count() }?;
    Ok((collection, count))
}

fn get_folder(collection: &ITaskFolderCollection, index: i32) -> Result<ITaskFolder, Win32Error> {
    let variant = variant_i32(index);
    // SAFETY: the collection was fetched by walk_folder and the index is within
    // its Count, so this is a direct item lookup rather than a fresh RPC.
    unsafe { collection.get_Item(&variant) }.map_err(Into::into)
}

fn read_task(
    collection: &IRegisteredTaskCollection,
    index: i32,
    seen: &mut HashSet<String>,
    entries: &mut Vec<StartupEntry>,
) -> Result<(), String> {
    let variant = variant_i32(index);
    // SAFETY: the collection was fetched by walk_folder and the index is within
    // its Count, so this is a direct item lookup rather than a fresh RPC.
    let task: IRegisteredTask =
        unsafe { collection.get_Item(&variant) }.map_err(|error| error.message())?;

    let name = task_name(&task).map_err(|error| error.to_string())?;
    let path = task_path(&task).map_err(|error| error.to_string())?;
    if is_microsoft_path(&path) || !seen.insert(path.clone()) {
        return Ok(());
    }

    let xml = task_xml(&task).map_err(|error| error.to_string())?;
    if !is_startup_task(&xml) {
        return Ok(());
    }

    let enabled = task_enabled(&task).map_err(|error| error.to_string())?;
    let command = parse_command(&xml);
    entries.push(StartupEntry::new(
        name,
        command,
        StartupSource::ScheduledTask,
        task_scope(&xml),
        enabled,
        path,
    ));
    Ok(())
}

/// Identities that make a scheduled task machine-wide regardless of who is
/// signed in: the service accounts, the Administrators/Users/Guest groups,
/// and Everyone.
const MACHINE_PRINCIPALS: &[&str] = &[
    "s-1-5-18",
    "s-1-5-19",
    "s-1-5-20",
    "s-1-5-32-544",
    "s-1-5-32-545",
    "s-1-5-32-546",
    "s-1-1-0",
    "nt authority\\system",
    "nt authority\\local service",
    "nt authority\\network service",
    "builtin\\administrators",
    "builtin\\users",
    "builtin\\guests",
    "everyone",
    "system",
];

/// Classify one scheduled task from its principal instead of assuming every
/// task is machine-wide.
///
/// `pub(super)` because [`crate::startup::scheduled_task_scope`] exposes the
/// same rule for callers that only have the definition file.
pub(super) fn task_scope(xml: &str) -> StartupScope {
    let current_user = std::env::var("USERNAME").ok();
    task_scope_with(xml, current_user.as_deref())
}

fn task_scope_with(xml: &str, current_user: Option<&str>) -> StartupScope {
    let Some(principal) = xml_tag(xml, "UserId").or_else(|| xml_tag(xml, "GroupId")) else {
        return StartupScope::Machine;
    };
    let principal = principal.trim();
    let lowered = principal.to_ascii_lowercase();
    if principal.is_empty() || MACHINE_PRINCIPALS.contains(&lowered.as_str()) {
        return StartupScope::Machine;
    }
    let Some(current_user) = current_user.map(str::trim).filter(|user| !user.is_empty()) else {
        return StartupScope::Machine;
    };
    if account_name(principal).eq_ignore_ascii_case(account_name(current_user)) {
        StartupScope::User
    } else {
        // Another user's task needs administrator rights just like a
        // machine-wide one.
        StartupScope::Machine
    }
}

/// The account part of `DOMAIN\user`; identities without a domain pass through.
fn account_name(identity: &str) -> &str {
    identity
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(identity)
        .trim()
}

fn variant_i32(value: i32) -> VARIANT {
    let mut variant = VARIANT::default();
    // SAFETY: VARIANT is a union-like struct. VT_I4 selects the lVal member, which is initialized
    // immediately below before the variant is passed to COM.
    unsafe {
        let inner = &mut *variant.Anonymous.Anonymous;
        inner.vt = VT_I4;
        inner.Anonymous.lVal = value;
    }
    variant
}

fn service_get_folder(service: &ITaskService, path: &str) -> Result<ITaskFolder, Win32Error> {
    let path = BSTR::from(path);
    // SAFETY: service is a live Task Scheduler COM object in this apartment.
    unsafe { service.GetFolder(&path) }.map_err(Into::into)
}

fn folder_get_task(folder: &ITaskFolder, name: &str) -> Result<IRegisteredTask, Win32Error> {
    let name = BSTR::from(name);
    // SAFETY: folder is a live Task Scheduler COM object in this apartment.
    unsafe { folder.GetTask(&name) }.map_err(Into::into)
}

fn folder_delete_task(folder: &ITaskFolder, name: &str) -> Result<(), Win32Error> {
    let name = BSTR::from(name);
    // SAFETY: folder is a live Task Scheduler COM object in this apartment.
    unsafe { folder.DeleteTask(&name, 0) }.map_err(Into::into)
}

fn task_folder_path(folder: &ITaskFolder) -> Result<String, Win32Error> {
    // SAFETY: folder is a live Task Scheduler COM object in this apartment.
    unsafe { folder.Path() }
        .map(|path| path.to_string())
        .map_err(Into::into)
}

fn task_name(task: &IRegisteredTask) -> Result<String, Win32Error> {
    // SAFETY: task is a live Task Scheduler COM object in this apartment.
    unsafe { task.Name() }
        .map(|name| name.to_string())
        .map_err(Into::into)
}

fn task_path(task: &IRegisteredTask) -> Result<String, Win32Error> {
    // SAFETY: task is a live Task Scheduler COM object in this apartment.
    unsafe { task.Path() }
        .map(|path| path.to_string())
        .map_err(Into::into)
}

fn task_xml(task: &IRegisteredTask) -> Result<String, Win32Error> {
    // SAFETY: task is a live Task Scheduler COM object in this apartment.
    unsafe { task.Xml() }
        .map(|xml| xml.to_string())
        .map_err(Into::into)
}

fn task_enabled(task: &IRegisteredTask) -> Result<bool, Win32Error> {
    // SAFETY: task is a live Task Scheduler COM object in this apartment.
    unsafe { task.Enabled() }
        .map(|enabled| enabled.0 != 0)
        .map_err(Into::into)
}

fn is_microsoft_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower == "\\microsoft" || lower.starts_with("\\microsoft\\")
}

fn is_startup_task(xml: &str) -> bool {
    ["<LogonTrigger", "<BootTrigger", "<RegistrationTrigger"]
        .iter()
        .any(|tag| xml.contains(tag))
}

fn parse_command(xml: &str) -> String {
    let command = xml_tag(xml, "Command").unwrap_or_default();
    let arguments = xml_tag(xml, "Arguments").unwrap_or_default();
    if arguments.trim().is_empty() {
        command
    } else {
        format!("{command} {arguments}")
    }
}

fn xml_tag(xml: &str, tag: &str) -> Option<String> {
    let start = format!("<{tag}>");
    let end = format!("</{tag}>");
    let value = xml.split_once(&start)?.1.split_once(&end)?.0;
    Some(decode_xml_entities(value.trim()))
}

fn split_task_path(path: &str) -> Option<(String, String)> {
    let trimmed = path.trim_end_matches('\\');
    let (parent, name) = trimmed.rsplit_once('\\')?;
    if name.is_empty() {
        return None;
    }
    let parent = if parent.is_empty() { "\\" } else { parent };
    Some((parent.to_string(), name.to_string()))
}

fn failure(message: String) -> StartupFailure {
    StartupFailure {
        source: StartupSource::ScheduledTask,
        message,
    }
}

fn startup_error(error: Win32Error) -> StartupError {
    StartupError::new(error.code(), error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_task_xml_command_and_entities() {
        let xml = r#"<Task><Triggers><LogonTrigger/></Triggers><Actions><Exec>
            <Command>&quot;C:\Program Files\App\app.exe&quot;</Command>
            <Arguments>--start &amp; --quiet</Arguments>
        </Exec></Actions></Task>"#;
        assert!(is_startup_task(xml));
        assert_eq!(
            parse_command(xml),
            "\"C:\\Program Files\\App\\app.exe\" --start & --quiet"
        );
    }

    #[test]
    fn ignores_non_startup_tasks() {
        assert!(!is_startup_task(
            "<Task><Triggers><TimeTrigger/></Triggers></Task>"
        ));
    }

    #[test]
    fn splits_root_and_nested_task_paths() {
        assert_eq!(
            split_task_path("\\Task"),
            Some(("\\".to_string(), "Task".to_string()))
        );
        assert_eq!(
            split_task_path("\\Folder\\Task"),
            Some(("\\Folder".to_string(), "Task".to_string()))
        );
        assert_eq!(split_task_path("Task"), None);
    }

    #[test]
    fn identifies_microsoft_folder() {
        assert!(is_microsoft_path("\\Microsoft\\Windows\\Defrag"));
        assert!(is_microsoft_path("\\microsoft"));
        assert!(!is_microsoft_path("\\Vendor\\Task"));
    }

    #[test]
    fn decodes_numeric_entities() {
        assert_eq!(decode_xml_entities("a&#x41;b&#66;c"), "aAbBc");
    }

    #[test]
    fn classifies_task_scope_from_the_principal() {
        let task = |tag: &str, value: &str| {
            format!("<Task><Principals><Principal><{tag}>{value}</{tag}></Principal></Principals></Task>")
        };

        assert_eq!(
            task_scope_with(&task("UserId", "DESKTOP\\alice"), Some("alice")),
            StartupScope::User
        );
        assert_eq!(
            task_scope_with(&task("UserId", "alice"), Some("alice")),
            StartupScope::User
        );
        assert_eq!(
            task_scope_with(&task("UserId", "S-1-5-18"), Some("alice")),
            StartupScope::Machine
        );
        assert_eq!(
            task_scope_with(&task("GroupId", "S-1-5-32-545"), Some("alice")),
            StartupScope::Machine
        );
        assert_eq!(
            task_scope_with(&task("UserId", "DESKTOP\\bob"), Some("alice")),
            StartupScope::Machine
        );
        assert_eq!(
            task_scope_with("<Task/>", Some("alice")),
            StartupScope::Machine
        );
    }
}
