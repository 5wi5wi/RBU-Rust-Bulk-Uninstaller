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
}

impl PersistService {
    pub fn spawn(path: PathBuf) -> Self {
        let (sender, receiver) = mpsc::channel();
        let (error_sender, errors) = mpsc::channel();
        thread::spawn(move || {
            while let Ok(message) = receiver.recv() {
                match message {
                    PersistMessage::Save(state) => {
                        if let Err(error) = save_state(&path, &state) {
                            let _ = error_sender.send(error);
                        }
                    }
                    PersistMessage::Shutdown => break,
                }
            }
        });
        Self { sender, errors }
    }

    pub fn save(&self, state: PersistedState) {
        let _ = self.sender.send(PersistMessage::Save(state));
    }

    pub fn poll_error(&self) -> Option<String> {
        self.errors.try_recv().ok()
    }
}
