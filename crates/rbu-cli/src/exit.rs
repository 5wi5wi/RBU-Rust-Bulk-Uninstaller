//! Process exit statuses and command errors.
//!
//! Stable exit-code contract:
//! - `0` (`Success`): command completed with no failures or skipped targets.
//! - `1` (`Failure`): fatal error or every requested operation failed.
//! - `2` (`Usage`): invalid arguments or missing `--yes` confirmation.
//! - `3` (`Partial`): partial success (some items succeeded, others failed or were skipped).
//! - `4` (`Reboot`): completed with reboot required/scheduled.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitStatus {
    Success,
    Failure,
    Usage,
    Partial,
    Reboot,
}

impl ExitStatus {
    pub fn code(self) -> u8 {
        match self {
            Self::Success => 0,
            Self::Failure => 1,
            Self::Usage => 2,
            Self::Partial => 3,
            Self::Reboot => 4,
        }
    }
}

#[derive(Debug)]
pub struct CommandError {
    pub message: String,
    pub usage: bool,
    pub json: bool,
}

impl CommandError {
    pub fn fatal(message: impl Into<String>, json: bool) -> Self {
        Self {
            message: message.into(),
            usage: false,
            json,
        }
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            usage: true,
            json: false,
        }
    }

    pub fn usage_json(message: impl Into<String>, json: bool) -> Self {
        Self {
            message: message.into(),
            usage: true,
            json,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_are_stable() {
        assert_eq!(ExitStatus::Success.code(), 0);
        assert_eq!(ExitStatus::Failure.code(), 1);
        assert_eq!(ExitStatus::Usage.code(), 2);
        assert_eq!(ExitStatus::Partial.code(), 3);
        assert_eq!(ExitStatus::Reboot.code(), 4);
        let usage = CommandError::usage_json("bad args", true);
        assert!(usage.usage && usage.json);
    }
}
