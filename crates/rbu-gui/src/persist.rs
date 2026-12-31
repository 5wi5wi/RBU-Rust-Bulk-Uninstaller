use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;

use rbu_core::ports::ElevationService;

use crate::state::settings::{save_state_with_elevation, PersistedState};

pub enum PersistMessage {
    Save(PersistedState),
    /// Write this state now, after every earlier queued message, and report the
    /// result on the channel.
    Flush(PersistedState, Sender<Result<(), String>>),
    Shutdown,
}

pub struct PersistService {
    pub sender: Sender<PersistMessage>,
    pub errors: Receiver<String>,
}

impl PersistService {
    pub fn spawn(path: PathBuf) -> Self {
        Self::spawn_with_elevation(path, Arc::new(rbu_win32::Win32Elevation::new()))
    }

    pub fn spawn_with_elevation(path: PathBuf, elevation: Arc<dyn ElevationService>) -> Self {
        let (sender, receiver) = mpsc::channel();
        let (error_sender, errors) = mpsc::channel();
        let writer_path = path.clone();
        let startup_errors = error_sender.clone();
        if let Err(error) = thread::Builder::new()
            .name("rbu-settings".into())
            .spawn(move || {
                while let Ok(message) = receiver.recv() {
                    match message {
                        PersistMessage::Save(state) => {
                            if let Err(error) = save_state_with_elevation(
                                &writer_path,
                                &state,
                                elevation.as_ref(),
                                state.language,
                            ) {
                                let _ = error_sender.send(error);
                            }
                        }
                        PersistMessage::Flush(state, done) => {
                            let _ = done.send(save_state_with_elevation(
                                &writer_path,
                                &state,
                                elevation.as_ref(),
                                state.language,
                            ));
                        }
                        PersistMessage::Shutdown => break,
                    }
                }
            })
        {
            let _ = startup_errors.send(format!("Settings writer unavailable: {error}"));
        }
        Self { sender, errors }
    }

    pub fn save(&self, state: PersistedState) {
        let _ = self.sender.send(PersistMessage::Save(state));
    }

    /// Synchronous, ordered write for the shutdown path: the writer thread runs
    /// it after every earlier queued save, so a stale pending write can never
    /// land on disk after this one and revert the newest state.
    pub fn save_now(&self, state: &PersistedState) -> Result<(), String> {
        let (done_tx, done_rx) = mpsc::channel();
        self.sender
            .send(PersistMessage::Flush(state.clone(), done_tx))
            .map_err(|_| "the settings writer is not running".to_string())?;
        done_rx
            .recv()
            .unwrap_or_else(|_| Err("the settings writer stopped".to_string()))
    }

    pub fn poll_error(&self) -> Option<String> {
        self.errors.try_recv().ok()
    }
}
