# Fdera development rules

- This is an independent MIT-licensed, local-first Rust/Tauri project. No Blocchi code, credentials, or private data belong here.
- Read README.md, SECURITY.md and docs/architecture.md before making changes.
- Prefer native APIs and supported provider protocols over GUI/keyboard automation. Never claim session control from process detection alone.
- Keep destructive operations human-confirmed, revalidate identities, never execute arbitrary commands from MCP, never bypass provider permission prompts.
- Never auto-delete worktrees/volumes or merge/release. Add tests for each new action and explicit opt-in for risky capabilities.
- Do not claim successful tests that were not run. Preserve Windows support and keep OS-specific code behind adapters.
