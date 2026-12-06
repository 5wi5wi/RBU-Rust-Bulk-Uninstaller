---
description: Run workspace check, clippy, and tests, then fix any failures
---
Review the workspace verification output below and fix any compiler errors, clippy warnings, or failing tests:

!`cargo check --workspace && cargo clippy --workspace -- -D warnings && cargo test --workspace`