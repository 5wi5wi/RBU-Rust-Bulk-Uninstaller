# Contributing to RBU

Use a topic branch in your fork. Describe the affected operation, expected result and minimal reproduction. Follow [SECURITY.md](SECURITY.md) for private reports. Use synthetic app names and paths in fixtures.

## Windows checks

Use Windows 10 or 11 with the native x64 or ARM64 MSVC toolchain, Rust 1.92 or newer, Visual Studio C++ Build Tools, Windows SDK and PowerShell. Install rustfmt and Clippy. Run these checks from the workspace root on Windows.

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked --no-fail-fast
cargo build --workspace --locked
```

Include the tested Windows version, architecture, commands, results and any skipped checks in the PR. Add regression tests for changed behavior. Test deletion, elevation and installer changes only with disposable data and a recoverable Windows environment. Keep tests that touch a live registry or network opt-in. The hosted installer lifecycle script requires a fresh GitHub-hosted runner.

For performance changes, compare the same machine and build profile using the [frame probes](README.md#frame-measurements). For packaging changes, follow the [build instructions](README.md#building-from-source). Leave signing keys, generated packages and machine-specific settings out of commits.
