# Contributing

Use a separate branch and a focused PR. Keep the desktop view separate from platform adapters and state transitions. Prefer read-only discovery, visible errors, and explicit permission boundaries. Tests that stop processes or containers must create disposable resources, never use the user's active workloads.

Before submitting: `cargo fmt --all`, `cargo test`, `cargo clippy -- -D warnings`, then `npm install` and `npm run build` in `apps/desktop`. On Windows, also run `npm run tauri -- dev` and exercise discovery with and without GitHub and Docker available. CI initially checks Windows; macOS validation is planned.
