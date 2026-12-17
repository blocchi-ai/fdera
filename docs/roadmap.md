# Roadmap

## M0 — Scaffold (included)
- [x] Rust workspace, desktop UI, CLI, shared local inbox, MIT license
- [x] OS process, Docker, Git and GitHub discovery code
- [x] Confirmed process/container stop controls; MCP task proposals
- [ ] Compile, test and smoke-test on Windows; validate both MCP clients
- [ ] Lock dependency versions and enable signed release packaging

## M1 — Reliable local observability
- Session/worktree correlation, process start/exit event tracking, CPU history and runner ownership
- PR pagination, check-level status, ahead/behind and dirty worktree indicators; separate GitHub sync frequency
- Explicit protected repositories, branches, Docker projects and processes; dry-run cleanup preview
- Independent daemon, single-instance UI, named pipe / Unix socket, tray notifications and audit log
- Add macOS validation and packaging; WSL discovery via separate adapter (never silently imply native discovery sees WSL)

## M2 — Agent-to-agent communication
- Claude hooks and session lifecycle; Codex app-server adapter with persistent managed thread IDs
- Provider capability matrix: passive, resumable, managed, steerable, interruptible
- `send_message`, `delegate_task`, `get_agent_status`, `handoff_task`, `report_completion`
- Approval UX and response delivery; explicit task provenance, event streaming and result correlation
- Only enable automated delegation for scoped, trusted workspaces; max depth, deadlines, loop protection, concurrency caps

## M3 — Development coordination
- Repository-scoped tasks with deduplication and lease-based `claim_task`
- Resource lock queue: full verification, builds, ports, Docker stacks, runners
- Project policy file; protect main/staging, draft-PR workflows, dirty worktrees and named environments
- Auto-detect orphan candidates; explicit confirmation for destructive actions; no automatic release
- Link GitHub issues, PRs, CI, deployment providers, agents, local processes and tasks

## M4 — Distribution and extensibility
- Signed Windows and macOS builds, upgrade/migration, documented provider adapters
- Optional authenticated remote control via explicit user setup; no cloud requirement
- Integration tests using disposable repos and containers; dogfood on real projects after safety gates
