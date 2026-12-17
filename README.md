# Fdera

**Local development control plane for humans and AI coding agents.**

Fdera brings processes, Docker, Git worktrees, GitHub PRs and workflow status, and agent-to-agent delegation into one local-first workspace. It is Windows-first, with macOS as the next supported platform. No hosted account or cloud service is required by Fdera itself.

## Status: initial scaffold (0.1.0)

This is source code, not a tested binary or an installer. Rust and desktop dependencies still need to be resolved and the application built and smoke-tested on Windows. Do not use destructive controls against important workloads until those checks pass.

| Feature | Initial implementation |
| --- | --- |
| Agent discovery | Machine-wide Claude, Codex, Gemini, OpenCode, Aider process heuristics; not authoritative sessions |
| Runners | Candidate processes, PID, parent, CPU, memory, working directory where available |
| Stop process | Explicit desktop confirmation, process start-time revalidation, protected coordinator ancestry; Windows graceful stop is best-effort |
| Docker | Running containers, current local context, explicit stop by full ID; no pruning |
| Git | Worktree inventory and cached origin/main and origin/staging SHAs |
| GitHub | Open PRs, check/review status and recent main/staging workflow runs through authenticated `gh` |
| Human actions | Persistent local SQLite inbox with approve/reject |
| Cross-agent | MCP task proposals and explicit CLI execution in a **new** Claude/Codex session after approval |
| Not implemented | Existing session steering, hook events, automatic approvals, locks, orchestration daemon, managed worktrees, deployment health, multi-machine management |

## Windows prerequisites

- Rust stable with MSVC toolchain: https://rustup.rs/
- Visual Studio Build Tools: Desktop development with C++ and Windows SDK
- Microsoft Edge WebView2 runtime
- Node.js 22+, npm, Git, GitHub CLI (`gh auth login`)
- Docker Desktop/Engine (optional)
- Claude Code and/or Codex CLI (optional); use native executables on Windows. Set `FDERA_CLAUDE_BIN` or `FDERA_CODEX_BIN` to a native executable path if not on PATH.

See [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for platform dependencies. macOS source support is preliminary and not yet validated.

## Run locally

```powershell
# From the extracted Fdera directory
cargo test --workspace --exclude fdera-desktop
cargo build -p fdera-cli
.\target\debug\fdera.exe status C:\LocalProjects\blocchi

cd apps\desktop
npm install
npm run tauri -- dev
```

The dashboard starts with machine-wide discovery. Add local repositories or linked checkout paths with Add project. Worktrees groups all saved paths by shared Git directory and shows local changes, locks and detached checkouts. The selected project drives GitHub checks and PRs. Forget project removes only the saved path. The CLI accepts multiple paths with `fdera projects <repo> [repo ...]`. Missing optional tools or failed observations are reported; an empty result is not proof of an idle system. The desktop polls every 15 seconds (long scans do not overlap). Branch remote references are cached, not fetched automatically. The GitHub views use your existing CLI identity; no credentials are stored by Fdera.

On macOS, use `./target/debug/fdera` instead of the Windows executable, and install Xcode command line tools. The build is not yet certified for macOS.

## Connect Claude Code and Codex via MCP

Build `fdera-cli` first. Example commands below assume the extracted repo is `C:\LocalProjects\Fdera`; change both paths for your installation. These register a **repo-scoped stdio MCP server** and use no network listener.

```powershell
claude mcp add --transport stdio fdera -- C:\LocalProjects\Fdera\target\debug\fdera.exe mcp C:\LocalProjects\blocchi
codex mcp add fdera -- C:\LocalProjects\Fdera\target\debug\fdera.exe mcp C:\LocalProjects\blocchi
```

CLI syntax may vary by installed provider version. Check `claude mcp add --help` or `codex mcp add --help` if needed. The MCP tool surface:

| Tool | Behavior |
| --- | --- |
| `get_project_status` | Read-only observation of the configured repository and machine resources |
| `list_agents` | Detect agent processes (not live thread IDs) |
| `request_human_action` | Submit a request to the local inbox |
| `delegate_task` | Propose a new task for Claude or Codex; no immediate execution |

For example, ask Claude to call `delegate_task` with `target=codex`, a title, and a review prompt. Inspect the request in Fdera's Human actions view and approve it only if you trust the instructions. Then execute it explicitly:

```powershell
.\target\debug\fdera.exe run-request 1
```

This starts a **new** provider session in the approved repository, uses default Claude permissions or Codex read-only sandbox, and streams output to your terminal. It does not inject instructions into an existing desktop or terminal session, bypass permissions, or send results back to the originating agent yet. A CLI interruption can leave a request marked running; reconciliation is on the roadmap.

## Publish your new repository

From the extracted root, with `git` and authenticated `gh` installed:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\publish.ps1
```

This creates a public `Fdera` repository under your authenticated GitHub account and pushes an initial commit. Use `-Owner YOUR_ORG` for a specific organization. The script refuses to publish if an `origin` remote already exists. Review the source before publishing; no secrets or Blocchi source are included.

## Layout

```
crates/fdera-core       Shared Rust discovery, guarded actions, durable inbox
crates/fdera-cli        Status CLI and MCP stdio server
apps/desktop            Tauri 2 + React + TypeScript + Tailwind
.github/workflows       Initial Windows CI checks
scripts                 Repository publishing helper
docs                    Architecture, roadmap and security model
```

See [architecture](docs/architecture.md), [roadmap](docs/roadmap.md), [security](SECURITY.md), and [contributing](CONTRIBUTING.md). MIT licensed.

### Shared MCP inbox

Build with `cargo build -p fdera-cli`. Register the absolute path to the resulting
`fdera.exe` as the stdio command. Example arguments for Claude on Windows

```text
handoffs
claude
C:\LocalProjects\fdera\source
```

Choose the client label from `chatgpt`, `antigravity`, `claude`, or `codex`. These are
self-declared routing labels on a trusted local account. Each client needs local stdio
MCP support or a compatible bridge. The process does not steer existing sessions.

Call `propose_handoff` with target, title and body. Review it under Human actions
in Fdera. After approval the recipient polls `list_handoffs`, claims with
`acknowledge_handoff` (id), then calls `return_result` (id, result). The sender
polls the same list for results. Tasks and results are plaintext in Fdera's SQLite
database. Treat them as untrusted. Keep provider permissions enabled.
With Node 24 for the test harness only, run `node --test scripts/handoffs.test.mjs` from the repository root for an isolated test.
