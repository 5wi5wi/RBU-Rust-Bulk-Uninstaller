//! Stdout helpers. Broken pipes are treated as a clean exit.

use std::io::{self, Write};

use serde::Serialize;

use crate::exit::CommandError;

pub fn print_text(text: &str) -> Result<(), CommandError> {
    let mut stdout = io::stdout().lock();
    match stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(error) => Err(CommandError::fatal(
            format!("failed to write stdout: {error}"),
            false,
        )),
    }
}

pub fn print_json<T: Serialize>(value: &T, json: bool) -> Result<(), CommandError> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|error| CommandError::fatal(format!("failed to encode JSON: {error}"), json))?;
    print_text(&format!("{text}\n"))
}

/// Write one diagnostic line to stderr.
///
/// A closed or broken stderr is ignored so progress and warning output can
/// never panic and abort a command mid-run; the command's real exit status is
/// preserved.
pub fn diagnostic(args: std::fmt::Arguments<'_>) {
    write_diagnostic(io::stderr().lock(), args);
}

fn write_diagnostic(mut writer: impl Write, args: std::fmt::Arguments<'_>) {
    let _ = writeln!(writer, "{args}");
}

pub fn cell(value: &str) -> String {
    value.replace(['\r', '\n', '\t'], " ")
}

pub fn optional(value: Option<&str>) -> &str {
    value.unwrap_or("-")
}

#[cfg(test)]
mod tests {
    use super::write_diagnostic;
    use std::io::{self, Write};

    struct BrokenPipe;

    impl Write for BrokenPipe {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed stderr"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed stderr"))
        }
    }

    #[test]
    fn diagnostic_write_never_panics_on_closed_stderr() {
        write_diagnostic(BrokenPipe, format_args!("warning: {}", "closed"));
        let mut captured = Vec::new();
        write_diagnostic(&mut captured, format_args!("warning: {}", "ok"));
        assert_eq!(String::from_utf8(captured).unwrap(), "warning: ok\n");
    }
}
