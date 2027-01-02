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

    /// Map successful and failed mutation counts to the documented contract:
    /// no failures is success, every attempted action failing is failure, and
    /// a mix is partial. A run with no attempted actions is success.
    pub fn for_actions(succeeded: usize, failed: usize) -> Self {
        if failed == 0 {
            Self::Success
        } else if succeeded == 0 {
            Self::Failure
        } else {
            Self::Partial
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

    #[test]
    fn action_counts_map_to_failure_partial_and_success() {
        assert_eq!(ExitStatus::for_actions(0, 0), ExitStatus::Success);
        assert_eq!(ExitStatus::for_actions(3, 0), ExitStatus::Success);
        assert_eq!(ExitStatus::for_actions(0, 3), ExitStatus::Failure);
        assert_eq!(ExitStatus::for_actions(2, 3), ExitStatus::Partial);
        assert_eq!(ExitStatus::for_actions(3, 1), ExitStatus::Partial);
    }
}
