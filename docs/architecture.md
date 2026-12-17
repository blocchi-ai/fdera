# Architecture

## Current (0.1)

The Rust workspace has one reusable library, a CLI/MCP stdio executable and a Tauri desktop. Both use the local SQLite inbox and the same observation adapters. There is not yet a background daemon. Closing the desktop stops its polling; a running MCP subprocess can still answer requests.

```
Claude Code ─┐
Codex ───────┼─ MCP stdio ─── fdera-cli ───┐
Other clients┘                             │
                                           ├─ fdera-core ── OS / Git / gh / Docker
React ── Tauri IPC ── fdera-desktop ────────┘      │
                                             SQLite inbox
```

Observers distinguish availability from activity: a process can be running but idle, and a missing working directory does not prove lack of a project. GitHub workflow results do not prove a production deployment is healthy. Each tool failure should surface independently.

## Target architecture

- `fdera-daemon`: independent per-user daemon with authenticated OS-local named pipe (Windows) and Unix socket (macOS); event bus, reconciliation and durable state.
- Provider trait boundaries for discovery, session identity, capability reporting, launch/resume, send/steer, stop, approval events, and transcript access. Capabilities must be explicit; never claim passive process discovery grants session control.
- Claude Code: use supported hooks, stream-json and resume mechanisms where available. Codex: use official app-server protocol for managed threads, turns, approvals and steering. Avoid UI automation unless an explicitly opted-in fallback is justified. Retain provider-native authentication.
- Git/worktree adapter: stable repository and worktree IDs, branch/PR mapping, dirty/unmerged protection, configurable protected branches. Cross-agent write coordination requires explicit resource claims.
- Docker and runner adapters: ownership correlation, container labels, process ancestry, Windows Job Objects or macOS process groups, local-only context by default, cleanup dry-run.
- Human-action center: source, actor, risk, deadline, decision and immutable audit events. Never treat a PR review requirement as a provider permission request.
- Policy engine: enforce only operations under Fdera control; external tools are advisory unless participating. No auto merge, release, cleanup or permission bypass by default.
- MCP tools call the same policy-checked service as the UI. No arbitrary shell command, unbounded delegation loop or silent destructive action.

## Data model to evolve

Project → repository → worktree → task → agent session → execution → process/container. PRs, checks, resource leases, approvals and events are linked by stable IDs. Keep observed facts separate from inferred links with confidence and freshness. Current process identity is PID + start time, not a durable session identifier.

## Acceptance gates before beta

Windows native build; MCP client interoperability; PID-reuse and cancellation tests; Docker context-switch and stop tests; GitHub rate-limit and authentication errors; SQLite concurrent requests; clear user confirmation; secrets never printed by discovery; no deletion or merge operations; safe behavior when provider or OS information is incomplete.
