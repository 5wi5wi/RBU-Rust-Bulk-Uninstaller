//! COM apartment helpers.
//!
//! COM work runs on one lazily spawned STA thread. Callers send a closure over
//! a channel and block for the typed reply, so a burst of shortcut resolution
//! or Task Scheduler calls no longer pays a thread spawn/join per call. The
//! worker also owns the reused `IShellLinkW` instance and its scratch buffer.

use std::cell::RefCell;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, OnceLock};
use windows::Win32::Foundation::{HANDLE, WAIT_FAILED};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, INFINITE};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MsgWaitForMultipleObjectsEx, PeekMessageW, TranslateMessage, MSG,
    MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, WM_QUIT,
};

use windows::core::{IUnknown, Interface};
use windows::Win32::Foundation::{S_FALSE, S_OK};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_ALL,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

use crate::error::Win32Error;

/// Thread-affine, including when a job unwinds.
pub(crate) struct ApartmentGuard(std::marker::PhantomData<std::rc::Rc<()>>);

impl Drop for ApartmentGuard {
    fn drop(&mut self) {
        // SAFETY: this guard is only constructed after a successful
        // `CoInitializeEx` on this thread, and it is dropped on that same
        // thread exactly once, so the call is balanced.
        unsafe { CoUninitialize() };
    }
}

/// Initializes an STA on the calling (fresh) thread; the guard uninitializes.
pub(crate) fn init_apartment() -> Result<ApartmentGuard, Win32Error> {
    init_with(COINIT_APARTMENTTHREADED)
}
pub(crate) fn init_mta() -> Result<ApartmentGuard, Win32Error> {
    init_with(windows::Win32::System::Com::COINIT_MULTITHREADED)
}
fn init_with(mode: windows::Win32::System::Com::COINIT) -> Result<ApartmentGuard, Win32Error> {
    // SAFETY: callers use this only on a fresh thread that has not yet joined
    // an apartment, so `CoInitializeEx` cannot race a conflicting mode.
    let result = unsafe { CoInitializeEx(None, mode) };
    if result == S_OK || result == S_FALSE {
        return Ok(ApartmentGuard(std::marker::PhantomData));
    }
    Err(Win32Error::Windows {
        code: result.0,
        message: format!(
            "CoInitializeEx failed with HRESULT 0x{:08X}",
            result.0 as u32
        ),
    })
}

/// One unit of work executed on the STA thread. The closure captures its own
/// reply channel, so dropping it (panic or shutdown) unblocks the caller.
type Job = Box<dyn FnOnce() + Send + 'static>;

struct Worker {
    jobs: Sender<Job>,
    ready: Arc<OwnedHandle>,
}

fn pump_messages() -> bool {
    let mut msg = MSG::default();
    // Bound a batch so that a busy UI cannot starve the job queue.
    for _ in 0..64 {
        // SAFETY: messages are retrieved and dispatched on the owning STA.
        unsafe {
            if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                break;
            }
            if msg.message == WM_QUIT {
                return false;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    true
}

fn worker() -> Result<&'static Worker, Win32Error> {
    static WORKER: OnceLock<Result<Worker, String>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            let (sender, receiver) = mpsc::channel::<Job>();
            // SAFETY: transfer sole ownership of a new unnamed auto-reset event.
            let ready = Arc::new(unsafe {
                OwnedHandle::from_raw_handle(
                    CreateEventW(None, false, false, None)
                        .map_err(|e| e.to_string())?
                        .0,
                )
            });
            let event = ready.clone();
            std::thread::Builder::new()
                .name("rbu-com-sta".into())
                .spawn(move || {
                    let Ok(_guard) = init_apartment() else { return };
                    let handles = [HANDLE(event.as_raw_handle())];
                    while pump_messages() {
                        match receiver.try_recv() {
                            Ok(job) => {
                                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                            }
                            Err(mpsc::TryRecvError::Disconnected) => break,
                            Err(mpsc::TryRecvError::Empty) => {
                                // SAFETY: event remains alive and messages are pumped above.
                                let result = unsafe {
                                    MsgWaitForMultipleObjectsEx(
                                        Some(&handles),
                                        INFINITE,
                                        QS_ALLINPUT,
                                        MWMO_INPUTAVAILABLE,
                                    )
                                };
                                if result == WAIT_FAILED {
                                    break;
                                }
                            }
                        }
                    }
                    SHELL_LINK.with(|link| drop(link.take()));
                })
                .map_err(|e| e.to_string())?;
            Ok(Worker {
                jobs: sender,
                ready,
            })
        })
        .as_ref()
        .map_err(|message| Win32Error::Message(message.clone()))
}

/// Run `work` on the shared STA thread and return its result.
pub(crate) fn with_sta<T, F>(work: F) -> Result<T, Win32Error>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, Win32Error> + Send + 'static,
{
    let (reply, response) = mpsc::sync_channel(1);
    let job: Job = Box::new(move || {
        let _ = reply.send(work());
    });
    let worker = worker()?;
    worker
        .jobs
        .send(job)
        .map_err(|_| Win32Error::Message("COM STA thread is not running".into()))?;
    // SAFETY: the worker owns the event for its entire lifetime.
    unsafe {
        SetEvent(HANDLE(worker.ready.as_raw_handle()))?;
    }
    const STA_CALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
    response
        .recv_timeout(STA_CALL_TIMEOUT)
        .map_err(|error| match error {
            mpsc::RecvTimeoutError::Timeout => {
                Win32Error::Message("COM STA operation timed out after 30 seconds".into())
            }
            mpsc::RecvTimeoutError::Disconnected => {
                Win32Error::Message("COM STA work did not complete".into())
            }
        })?
}

/// Reused Shell Link instance and path buffer, owned by the STA worker thread.
struct ShellLinkState {
    link: IShellLinkW,
    persist: IPersistFile,
    buffer: Vec<u16>,
}

thread_local! {
    static SHELL_LINK: RefCell<Option<ShellLinkState>> = const { RefCell::new(None) };
}

/// Create (once) and use the STA thread's shared `IShellLinkW`.
///
/// Must be called from inside [`with_sta`]; the interface never leaves the
/// worker thread, which is the only thread in its apartment.
pub(crate) fn with_shell_link<R>(
    work: impl FnOnce(&IShellLinkW, &IPersistFile, &mut [u16]) -> Result<R, Win32Error>,
) -> Result<R, Win32Error> {
    SHELL_LINK.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            // SAFETY: standard COM activation of the documented ShellLink CLSID
            // on the STA worker thread; the returned interface is stored in
            // this thread's local state and released on that same thread.
            let link: IShellLinkW =
                unsafe { CoCreateInstance(&ShellLink, None::<&IUnknown>, CLSCTX_ALL)? };
            // SAFETY: `link` is a live interface and the cast is a documented
            // QueryInterface to its persistence interface.
            let persist: IPersistFile = link.cast()?;
            *slot = Some(ShellLinkState {
                link,
                persist,
                buffer: vec![0u16; 32_768],
            });
        }
        let state = slot.as_mut().expect("initialized above");
        work(&state.link, &state.persist, &mut state.buffer)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex};

    #[test]
    fn sta_worker_is_reused_across_concurrent_callers() {
        let threads = 8;
        let calls = 8;
        let ids = Arc::new(Mutex::new(HashSet::new()));
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                let ids = ids.clone();
                std::thread::spawn(move || {
                    for _ in 0..calls {
                        let id = with_sta(|| Ok(std::thread::current().id())).unwrap();
                        ids.lock().unwrap().insert(id);
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        let ids = ids.lock().unwrap();
        assert_eq!(
            ids.len(),
            1,
            "every COM call must run on the same STA worker thread, got {ids:?}"
        );
    }

    #[test]
    fn sta_worker_propagates_errors_and_keeps_running() {
        let error = with_sta(|| Err::<(), _>(Win32Error::Message("boom".into()))).unwrap_err();
        assert!(error.to_string().contains("boom"));
        assert_eq!(with_sta(|| Ok(7)).unwrap(), 7);
    }

    #[test]
    fn shell_link_state_is_created_once_and_reuses_its_buffer() {
        let first = with_sta(|| {
            with_shell_link(|_link, _persist, buffer| {
                buffer[0] = 42;
                Ok(buffer.as_ptr() as usize)
            })
        })
        .unwrap();
        let second = with_sta(|| {
            with_shell_link(|_link, _persist, buffer| {
                assert_eq!(buffer[0], 42, "the scratch buffer survived the first call");
                assert_eq!(buffer.len(), 32_768);
                Ok(buffer.as_ptr() as usize)
            })
        })
        .unwrap();
        assert_eq!(first, second, "the same buffer allocation is reused");
    }

    #[test]
    fn sta_pumps_messages_between_jobs() {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, PM_NOREMOVE, WM_APP};
        let posted = with_sta(|| {
            // SAFETY: post a private message without pointers to this STA only.
            unsafe {
                let id = windows::Win32::System::Threading::GetCurrentThreadId();
                PostThreadMessageW(id, WM_APP + 17, WPARAM(0), LPARAM(0))?;
            }
            Ok(true)
        })
        .unwrap();
        assert!(posted);
        assert!(with_sta(|| {
            let mut msg = MSG::default();
            // SAFETY: msg is a valid out parameter on this thread.
            Ok(
                !unsafe { PeekMessageW(&mut msg, None, WM_APP + 17, WM_APP + 17, PM_NOREMOVE) }
                    .as_bool(),
            )
        })
        .unwrap());
    }
}
