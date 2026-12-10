use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use crate::state::settings::{save_state, PersistedState};

pub enum PersistMessage {
    Save(PersistedState),
    Shutdown,
}

pub struct PersistService {
    pub sender: Sender<PersistMessage>,
    pub errors: Receiver<String>,
    path: PathBuf,
}

impl PersistService {
    pub fn spawn(path: PathBuf) -> Self {
        let (sender, receiver) = mpsc::channel();
        let (error_sender, errors) = mpsc::channel();
        let writer_path = path.clone();
        thread::spawn(move || {
            while let Ok(message) = receiver.recv() {
                match message {
                    PersistMessage::Save(state) => {
                        if let Err(error) = save_state(&writer_path, &state) {
                            let _ = error_sender.send(error);
                        }
                    }
                    PersistMessage::Shutdown => break,
                }
            }
        });
        Self {
            sender,
            errors,
            path,
        }
    }

    pub fn save(&self, state: PersistedState) {
        let _ = self.sender.send(PersistMessage::Save(state));
    }

    /// Synchronous write for the shutdown path, where the writer thread can be
    /// torn down before it drains the channel.
    pub fn save_now(&self, state: &PersistedState) -> Result<(), String> {
        save_state(&self.path, state)
    }

    pub fn poll_error(&self) -> Option<String> {
        self.errors.try_recv().ok()
    }
}
