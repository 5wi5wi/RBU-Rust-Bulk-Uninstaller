//! COM apartment helpers.
//!
//! COM work runs on one lazily spawned STA thread. Callers send a closure over
//! a channel and block for the typed reply, so a burst of shortcut resolution
//! or Task Scheduler calls no longer pays a thread spawn/join per call. The
//! worker also owns the reused `IShellLinkW` instance and its scratch buffer.

use std::cell::RefCell;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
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

const JOB_QUEUED: u8 = 0;
const JOB_STARTED: u8 = 1;
const JOB_CANCELLED: u8 = 2;
const JOB_FINISHED: u8 = 3;

/// One unit of work executed on the STA thread. The closure captures its own
/// reply channel, so dropping it (panic or shutdown) unblocks the caller.
/// State lets a timed-out caller cancel a still-queued job before it starts.
struct Job {
    state: Arc<AtomicU8>,
    run: Box<dyn FnOnce() + Send + 'static>,
}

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
                                let Job { state, run } = job;
                                if state
                                    .compare_exchange(
                                        JOB_QUEUED,
                                        JOB_STARTED,
                                        Ordering::AcqRel,
                                        Ordering::Acquire,
                                    )
                                    .is_ok()
                                {
                                    let _ =
                                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
                                    state.store(JOB_FINISHED, Ordering::Release);
                                }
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

/// Why a COM STA call did not return a value.
pub(crate) enum StaCallError {
    /// The timeout expired before the queued job started; the job was
    /// cancelled and will never execute.
    TimedOutBeforeStart,
    /// The timeout expired after the job had already started. The operation
    /// may still complete; callers must not blindly retry a side effect.
    TimedOutRunning,
    Failed(Win32Error),
}

const STA_CALL_TIMEOUT: Duration = Duration::from_secs(30);

/// Run `work` on the shared STA thread and return its result.
pub(crate) fn with_sta<T, F>(work: F) -> Result<T, Win32Error>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, Win32Error> + Send + 'static,
{
    sta_result(with_sta_timeout(work, STA_CALL_TIMEOUT))
}

/// Mutations have a queue deadline, but once started only the actual result
/// can tell the caller whether it is safe to retry.
pub(crate) fn with_sta_mutation<T, F>(work: F) -> Result<T, Win32Error>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, Win32Error> + Send + 'static,
{
    sta_result(run_sta(work, STA_CALL_TIMEOUT, true))
}

fn sta_result<T>(result: Result<Result<T, Win32Error>, StaCallError>) -> Result<T, Win32Error> {
    match result {
        Ok(result) => result,
        Err(StaCallError::TimedOutBeforeStart) => Err(Win32Error::Message(
            "COM STA operation timed out after 30 seconds before it started".into(),
        )),
        Err(StaCallError::TimedOutRunning) => Err(Win32Error::Message(
            "COM STA operation is still running after 30 seconds".into(),
        )),
        Err(StaCallError::Failed(error)) => Err(error),
    }
}

/// Read-only calls can return early even after work has started.
fn with_sta_timeout<T, F>(work: F, timeout: Duration) -> Result<Result<T, Win32Error>, StaCallError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, Win32Error> + Send + 'static,
{
    run_sta(work, timeout, false)
}

fn run_sta<T, F>(
    work: F,
    timeout: Duration,
    await_started: bool,
) -> Result<Result<T, Win32Error>, StaCallError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, Win32Error> + Send + 'static,
{
    let (reply, response) = mpsc::sync_channel(1);
    let state = Arc::new(AtomicU8::new(JOB_QUEUED));
    let job = Job {
        state: state.clone(),
        run: Box::new(move || {
            let _ = reply.send(work());
        }),
    };
    let worker = worker().map_err(StaCallError::Failed)?;
    worker.jobs.send(job).map_err(|_| {
        StaCallError::Failed(Win32Error::Message("COM STA thread is not running".into()))
    })?;
    // SAFETY: the worker owns the event for its entire lifetime.
    unsafe {
        SetEvent(HANDLE(worker.ready.as_raw_handle()))
            .map_err(Win32Error::from)
            .map_err(StaCallError::Failed)?;
    }
    match response.recv_timeout(timeout) {
        Ok(result) => Ok(result),
        Err(mpsc::RecvTimeoutError::Timeout) => {
            if state
                .compare_exchange(
                    JOB_QUEUED,
                    JOB_CANCELLED,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_ok()
            {
                Err(StaCallError::TimedOutBeforeStart)
            } else if await_started {
                response.recv().map_err(|_| {
                    StaCallError::Failed(Win32Error::Message(
                        "COM STA worker lost the mutation result".into(),
                    ))
                })
            } else if let Ok(result) = response.try_recv() {
                Ok(result)
            } else {
                Err(StaCallError::TimedOutRunning)
            }
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(StaCallError::Failed(
            Win32Error::Message("COM STA work did not complete".into()),
        )),
    }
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
    use std::sync::atomic::{AtomicBool, AtomicUsize};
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

    // These tests deliberately occupy the same process-wide STA.
    static TIMING: Mutex<()> = Mutex::new(());

    #[test]
    fn timeout_cancels_a_queued_job_before_it_starts() {
        let _timing = TIMING.lock().unwrap();
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let blocker = std::thread::spawn(move || {
            with_sta(move || {
                let _ = started_tx.send(());
                let _ = release_rx.recv();
                Ok(())
            })
        });
        started_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("blocker started");
        let ran = Arc::new(AtomicBool::new(false));
        let ran_in_job = ran.clone();
        let result = with_sta_timeout(
            move || {
                ran_in_job.store(true, Ordering::SeqCst);
                Ok(())
            },
            Duration::from_millis(50),
        );
        assert!(matches!(result, Err(StaCallError::TimedOutBeforeStart)));
        let _ = release_tx.send(());
        blocker.join().unwrap().unwrap();
        // Queue a sentinel so the canceled job is dequeued before asserting.
        with_sta(|| Ok(())).unwrap();
        assert!(!ran.load(Ordering::SeqCst), "canceled job must not execute");
    }

    #[test]
    fn timeout_reports_a_started_job_and_does_not_run_it_twice() {
        let _timing = TIMING.lock().unwrap();
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let runs = Arc::new(AtomicUsize::new(0));
        let runs_in_job = runs.clone();
        let result = with_sta_timeout(
            move || {
                runs_in_job.fetch_add(1, Ordering::SeqCst);
                let _ = started_tx.send(());
                let _ = release_rx.recv();
                Ok(7)
            },
            Duration::from_millis(500),
        );
        assert!(matches!(result, Err(StaCallError::TimedOutRunning)));
        assert!(started_rx.try_recv().is_ok(), "job started before timeout");
        let _ = release_tx.send(());
        with_sta(|| Ok(())).unwrap();
        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn mutation_waits_for_the_original_result_after_deadline() {
        let _timing = TIMING.lock().unwrap();
        let runs = Arc::new(AtomicUsize::new(0));
        let counter = runs.clone();
        let result = run_sta(
            move || {
                counter.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(650));
                Ok(42)
            },
            Duration::from_millis(500),
            true,
        );
        assert!(matches!(result, Ok(Ok(42))));
        assert_eq!(runs.load(Ordering::SeqCst), 1);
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
