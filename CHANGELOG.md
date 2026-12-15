## [0.5.2] - 2026-12-15

### 🚀 Features

- *(gui)* Unify Startup Manager layout, icons, inspector, and shortcuts with Applications

### 🐛 Bug Fixes

- *(gui)* Make Startup Command column flex on resize and remove unused category_pill
- *(gui)* Decode UTF-16 task XML, harden updater, preserve wizard state, and block export modal shortcuts
- *(gui)* Move history/dead-registry I/O off UI thread, make settings save atomic, and reconcile startup confirm
## [0.5.0] - 2026-12-13

### 🚀 Features

- *(core,gui)* Add dead-registry removal, hidden apps tab, copy submenu, and saved window placement
- *(gui)* Redesign startup manager with column sorting, filters, and Fluent styling
- *(core,win32,gui)* Add SHA-256 verified in-app updater for installer and portable builds
- *(gui)* Redesign Fluent surface hierarchy, titlebar, table layout, and badges
- *(gui,win32,core)* Add table keyboard nav, triage actions, UAC updater handoff, and modal audit
- *(core,gui)* Add persistent uninstall history modal with reclaimed-space summary
- *(gui)* Persist all wizard options and harden settings flush (closes #2)

### ⚡ Performance

- *(core,gui,assets)* Cut hotpath allocations, frame scans, and icon size

### 🚜 Refactor

- *(gui)* Polish theme contrast, focus rings, UX, and split monoliths
## [0.3.0] - 2026-12-09

### 🚀 Features

- *(gui)* Preserve state across admin restart and add startup update checker
- *(core,gui,win32)* Add disk footprint treemap, tools menu, new icon, and UI fixes

### 🐛 Bug Fixes

- *(ci)* Resolve clippy 1.100 lint, workspace metadata, checkout v5, and untrack local agent files
- *(core,gui)* Handle unelevated quiet MSI failures and auto-rescan after uninstall
- *(gui)* Use sort_unstable_by_key in treemap to satisfy clippy

### ⚡ Performance

- *(core,win32)* Add tracing/benches, parallelize heuristics & AppX, index safety paths
- *(core,win32)* Parallelize registry/msi/orphan scans and cache signatures

### 🚜 Refactor

- Rebrand project, crates, CLI, assets, and docs to RBU - Rust Bulk Uninstaller

### 🎨 Styling

- *(gui)* Modernize rbu-gui with Fluent/Linear tokens, dividers, and ghost controls
- *(gui)* Modernize rbu-gui with Fluent/Linear tokens, dividers, and ghost controls
