---
name: rust-gui-high-density-table
description: Architecture and UX patterns for building a fast, power-user desktop UI in `egui` / `eframe` for displaying and filtering hundreds of Windows applications.
---

# High-Density Rust GUI (`egui`) Guidelines

## 1. Never Block the UI Thread
- `eframe::App::update()` runs on the render thread. Never perform registry reads, filesystem walks, `WinVerifyTrust` calls, or process waits inside `update()`.
- Spawn a background worker (Tokio runtime or dedicated thread pool) communicating via `crossbeam_channel` or `tokio::sync::mpsc`.
- Call `ctx.request_repaint()` from the worker whenever new apps, icons, or uninstall progress events arrive so the UI updates immediately without polling at 60 FPS when idle.

## 2. Virtualized Tables
- Use `egui_extras::TableBuilder` with `.body(|body| body.rows(row_height, filtered_indices.len(), |mut row| { ... }))`.
- Never iterate over all rows to lay them out manually—only render visible rows so 1,000+ installed apps scroll at a locked 60+ FPS.
- Maintain a cached `filtered_indices: Vec<usize>` vector that only recomputes when the search query, filter chips, or sort column changes.

## 3. Icon Extraction & Texture Caching
- Extract Win32 `HICON` handles asynchronously from `DisplayIcon` or the main executable, convert to RGBA8 pixel buffers in `bcu-win32`, and upload to `egui::TextureHandle` lazily on the UI thread.
- Cache textures in a `HashMap<AppId, TextureHandle>` and fall back to a crisp built-in default icon while loading.

## 4. Visual Hierarchy & Accessibility
- Support **System**, **Light**, and **Dark** themes cleanly without harsh pure-black (`#000000`) / pure-white (`#FFFFFF`) contrast; use soft slate/neutral palettes.
- Color-code status badges subtly (e.g., green for Valid Certificate, amber for Unsigned/Orphaned, red for Invalid Uninstaller) and always pair colors with text labels or tooltips.
- Support standard desktop keyboard shortcuts: `Ctrl+F` (focus search), `F5` (rescan), `Ctrl+A` (select all filtered), `Delete` (open uninstall wizard for selected items, guarded by table focus check).