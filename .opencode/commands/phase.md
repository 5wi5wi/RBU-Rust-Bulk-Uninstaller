---
description: Plan and execute a specific BCU-rs implementation phase
---
We are starting **Phase $1** from @AGENTS.md.

1. Load any relevant skills from `.opencode/skills/` for this phase before writing code.
2. Outline the exact files, traits, and tests you will create or modify.
3. Implement Phase $1 cleanly with mocked OS traits (no live host mutations).
4. Run `cargo check --workspace`, `cargo test --workspace`, and `cargo clippy --workspace -- -D warnings`, and fix all warnings before finishing.