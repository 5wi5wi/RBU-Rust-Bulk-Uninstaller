---
name: rust-desktop-gui
description: Production Rust desktop GUI application development with Tauri v2, Iced, egui/eframe, Slint, or GPUI. Use when selecting a Rust GUI framework, designing non-blocking UI architectures, configuring Tauri v2 capabilities and CSP, integrating AccessKit accessibility, testing GUI state/IPC, or signing and notarizing macOS/Windows/Linux installers.
license: MIT
metadata:
  author: kerryhatcher
  repository: https://github.com/kerryhatcher/rusty-dev
---

# Rust Desktop GUI Applications

Build responsive, secure, accessible, and properly signed cross-platform desktop applications in Rust. Pair with `rust-dev` for general Cargo, lint, MSRV, testing, and supply-chain standards.

## Framework Selection

Evaluate platform targets, licensing (verify with `cargo-deny`), and accessibility before scaffolding:

| Framework | Architecture | Best fit | Key trade-offs |
|-----------|--------------|----------|----------------|
| **Tauri v2** | Rust backend + system webview frontend | Consumer desktop & mobile apps | Small binaries, full web ecosystem, granular IPC capabilities. |
| **Iced** | Pure-Rust retained mode (Elm architecture) on `wgpu` | Native cross-platform desktop apps | Type-safe `Message`/`update` loop; powers System76 COSMIC. |
| **egui** (`eframe`) | Pure-Rust immediate mode on `wgpu` or `glow` | Dev tools, debuggers, internal dashboards | Fast iteration; `eframe` enables AccessKit accessibility by default; immediate-mode layout is quick but less flexible. |
| **Slint** | Declarative `.slint` UI language compiled to Rust | Commercial desktop & embedded GUIs | Clean UI/logic split; triple licensed: GPLv3, royalty-free (proprietary desktop/mobile/web apps with attribution, no embedded), or commercial license. |
| **GPUI** | Pure-Rust GPU-accelerated retained/immediate hybrid | High-frame-rate editors & power-user tools | Built for Zed; smaller general widget ecosystem. |

`cargo-deny` note: Slint crates declare the expression `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0`. The `LicenseRef-Slint-*` identifiers are not in the SPDX license list, so `cargo-deny` only accepts them when you list them explicitly: either allow `GPL-3.0-only` (which satisfies the whole expression) or add the `LicenseRef-Slint-*` identifier you select to the `allow` list (or a per-crate `[[licenses.exceptions]]` entry). A `[[licenses.clarify]]` entry only corrects the expression `cargo-deny` detects for a crate; it is still checked against `allow`, so clarify alone does not permit anything. See the [Slint license documentation](https://github.com/slint-ui/slint/blob/master/LICENSE.md).

## Architecture and Thread Safety

Never block the UI thread with disk I/O, network requests, or heavy computation (blocking freezes redraws and triggers OS "not responding" dialogs).

- **Separate domain logic**: Keep domain state, persistence, and business rules in a dedicated library crate with **zero dependency on GUI crates**.
- **Offload I/O and work**: Run background tasks on a `tokio` runtime or worker thread pool and send results back to the UI thread via typed messages, commands, or async channels.
- **Standard OS paths**: Store user config, cache, and data using the `directories` crate instead of hardcoded paths.

## Security Controls

Desktop apps run with the local user's full privileges—apply least privilege at every boundary.

### Tauri v2 Capabilities and CSP

Define granular capability files in `src-tauri/capabilities/`, granting each window only the commands and plugin permissions it actually requires:

```json
{
  "$schema": "../gen/schemas/desktop-schema.json",
  "identifier": "default",
  "description": "Permissions for the main window",
  "windows": ["main"],
  "permissions": [
    "core:default"
  ]
}
```

- Set a strict **Content Security Policy (CSP)** in `tauri.conf.json` to block XSS in the webview. Tauri applies the CSP only when `app.security.csp` is set; without it, the webview has no policy protection. Tauri appends nonces and hashes for its own bundled scripts automatically:

  ```json
  {
    "app": {
      "security": {
        "csp": {
          "default-src": "'self'",
          "script-src": "'self' 'wasm-unsafe-eval'",
          "connect-src": "'self' ipc: http://ipc.localhost"
        }
      }
    }
  }
  ```

  WebAssembly frontends need `'wasm-unsafe-eval'` in `script-src`; IPC needs `ipc:` and `http://ipc.localhost` in `connect-src`.
- Never expose arbitrary filesystem or shell execution commands to the frontend.
- Validate every IPC command argument on the Rust side.

### Secrets, TLS, and Auto-Updates

- Store tokens and credentials in the **OS keychain**, never in plain-text config files.
- Sign auto-update packages with an **offline signing key** and verify signatures before installing (in Tauri v2, use `tauri-plugin-updater` with a pinned public key).
- Prefer pure-Rust TLS (`rustls`). Since reqwest 0.13, `rustls` is the default TLS backend and verifies server certificates with `rustls-platform-verifier`, so the OS trust store is used by default. To restrict a client to an explicit enterprise CA bundle, call `tls_certs_only` with your roots. `rustls` with bundled public roots alone does not trust enterprise proxy CAs installed only in the OS store.

## Accessibility

Support keyboard navigation, high-contrast themes, and screen readers from day one:

- **Webview apps (Tauri)**: Inherit browser accessibility trees via semantic HTML and ARIA attributes.
- **Native Rust toolkits**: Integrate **AccessKit** to map Rust UI trees to Windows UI Automation, macOS NSAccessibility, and Linux AT-SPI. `eframe` enables its AccessKit integration by default (the `accesskit` feature is in the default feature set), and Slint exposes the OS accessibility APIs through its default `accessibility` feature. For raw `winit` applications you integrate AccessKit yourself.
- Give every interactive widget an accessible name; an unnamed widget is invisible to screen readers and to automated tests that query the accessibility tree.
- Verify keyboard focus order and screen reader announcements on every target OS.

## Testing Strategy

Split tests into fast headless tests and focused UI tests:

1. **Core logic**: Test domain state, state transitions, and persistence in the GUI-free library crate with `cargo nextest run --locked`.
2. **Elm-architecture apps (Iced)**: Unit-test `update` by dispatching `Message` values and asserting on the resulting model state.
3. **Headless widget tests**: Use [`iced_test`](https://docs.rs/iced_test) to simulate clicks and key presses against an iced program, and [`egui_kittest`](https://docs.rs/egui_kittest) for egui harness tests. `egui_kittest` supports snapshot testing and checks that every input widget has an accessible name through AccessKit.
4. **Tauri apps**: Enable the `test` feature (`tauri = { version = "2", features = ["test"] }` in `[dev-dependencies]`), build the app with `tauri::test::mock_builder()`, and run IPC commands with `tauri::test::get_ipc_response`. Mock `invoke` calls in frontend tests with the `mockIPC` helper from `@tauri-apps/api/mocks`. For end-to-end tests, drive the app over WebDriver with `tauri-driver` (Windows and Linux) or the WebdriverIO Tauri service (all desktop platforms).
5. **Cross-platform CI**: Run builds on Linux, macOS, and Windows runners in CI to catch linker and system-library issues early.

## Packaging, Code Signing, and Notarization

Automate packaging and signing in release workflows so operating systems do not warn or block installation:

| Platform | Formats | Signing & verification requirement |
|----------|---------|------------------------------------|
| **macOS** | `.app`, `.dmg` | Sign with a Developer ID Application certificate (`codesign`) and notarize with Apple (`notarytool`). |
| **Windows** | `.msi`, NSIS `.exe`, MSIX | Sign with an Authenticode certificate in a cloud HSM such as Azure Artifact Signing (formerly Azure Trusted Signing), or ship MSIX through the Microsoft Store, which signs the package. SmartScreen gives no immediate reputation bypass for OV or EV certificates; [reputation accumulates](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) over download volume and time. |
| **Linux** | `.deb`, `.rpm`, AppImage, Flatpak | Sign package repositories or publish GPG signatures and SHA-256 checksums. |

- Store signing certificates and Apple API keys in protected CI secrets with environment approval gates.
- Publish SHA-256 checksums, SBOMs, and SLSA provenance attestations for every installer.
