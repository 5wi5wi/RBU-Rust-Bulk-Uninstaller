//! Measures RBU GUI startup: time to first visible window, memory, and idle CPU.
//!
//! Build and run in release:
//! `cargo build --release -p rbu-gui --example perf_measure --locked`
//! `target/release/examples/perf_measure.exe --idle-ms 1500`

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::time::Duration;

use rbu_win32::{measure_gui_startup, ProbeConfig};

const HELP: &str = "\
Usage: perf_measure [OPTIONS]

Launches an RBU GUI executable in a kill-on-close Job Object and reports:
  first_window_ms   milliseconds until WaitForInputIdle + a visible top-level window
  working_set_mb    working set after the idle window
  private_mb        private commit after the idle window
  idle_cpu_ms       kernel + user CPU time consumed over the idle window
  idle_window_ms    actual idle sample window

Options:
  --exe <path>        GUI executable to launch (default: target/release/rbu-gui.exe)
  --idle-ms <ms>      Idle sample window after the first visible window (default: 5000)
  --timeout-ms <ms>   Deadline for the first visible window (default: 30000)
  --arg <value>       Argument appended to the GUI command line (repeatable)
  -h, --help          Show this help";

struct Config {
    exe: PathBuf,
    args: Vec<String>,
    idle_ms: u64,
    timeout_ms: u32,
}

fn default_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("release")
        .join("rbu-gui.exe")
}

fn next_value(args: &[String], index: &mut usize, flag: &str) -> Result<String, String> {
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| format!("{flag} needs a value"))
}

fn parse_args(args: &[String]) -> Result<Option<Config>, String> {
    let mut config = Config {
        exe: default_exe(),
        args: Vec::new(),
        idle_ms: 5_000,
        timeout_ms: 30_000,
    };
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(None);
            }
            "--exe" => config.exe = PathBuf::from(next_value(args, &mut index, "--exe")?),
            "--idle-ms" => {
                let value = next_value(args, &mut index, "--idle-ms")?;
                config.idle_ms = value.parse().map_err(|_| {
                    format!("--idle-ms needs a non-negative integer, got {value:?}")
                })?;
            }
            "--timeout-ms" => {
                let value = next_value(args, &mut index, "--timeout-ms")?;
                let parsed: u32 = value
                    .parse()
                    .map_err(|_| format!("--timeout-ms needs a positive integer, got {value:?}"))?;
                if parsed == 0 {
                    return Err("--timeout-ms must be greater than zero".to_owned());
                }
                config.timeout_ms = parsed;
            }
            "--arg" => config.args.push(next_value(args, &mut index, "--arg")?),
            other => return Err(format!("unknown argument {other:?} (try --help)")),
        }
        index += 1;
    }
    Ok(Some(config))
}

fn run(config: &Config) -> Result<(), String> {
    if !config.exe.is_file() {
        return Err(format!(
            "GUI executable not found at {} (build it first or pass --exe <path>)",
            config.exe.display()
        ));
    }
    let probe = measure_gui_startup(&ProbeConfig {
        exe: config.exe.clone(),
        args: config.args.clone(),
        idle: Duration::from_millis(config.idle_ms),
        timeout: Duration::from_millis(u64::from(config.timeout_ms)),
    })
    .map_err(|error| error.to_string())?;

    let mb = 1024.0 * 1024.0;
    println!("first_window_ms\t{:.3}", probe.first_window_ms);
    println!("working_set_mb\t{:.2}", probe.working_set_bytes as f64 / mb);
    println!("private_mb\t{:.2}", probe.private_bytes as f64 / mb);
    println!("idle_cpu_ms\t{:.3}", probe.idle_cpu_ms);
    println!("idle_window_ms\t{:.3}", probe.idle_window_ms);
    println!("exe\t{}", config.exe.display());
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match parse_args(&args) {
        Ok(Some(config)) => run(&config),
        Ok(None) => return,
        Err(message) => Err(message),
    };
    if let Err(message) = result {
        eprintln!("perf_measure: {message}");
        std::process::exit(1);
    }
}
