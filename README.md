# Fdera

See the [Windows coordination guide](docs/coordination-guide.md) for recent sessions, local work items, resource queues, validation workflows, project policy and operating limits.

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

## Work board (Windows preview)

The native Windows dashboard opens in Work board. Add local Git checkout paths in Edit projects. Select a project or All Work board, or switch to All worktrees / Inbox. The board reads open GitHub issues and PRs, uses explicit closing-issue links (scoped by repository), matches same-repository PR head branches to local worktrees, and shows process-to-checkout evidence where available. Labels beginning with `area:`, `team:`, or `component:` identify workstreams; other items are Unclassified. Unlinked local branches are listed separately. A process count is not an agent assignment.

Click a work item to view its evidence and optionally queue a read-only review for Claude or Codex. On a selected project, **Plan deploy** creates a read-only staging or production release assessment. Both use the existing approval inbox and polling MCP handoff protocol: approve the request, then the selected provider must poll and claim it. No deploy, migration, merge or automatic permission approval is performed.

CLI: `fdera workboard <repo> [repo ...]` prints the shared board DTO as JSON.

The preview creates additive SQLite `wb_*` tables in the existing database. It does not replace requests or handoffs. Stable item IDs and last successful issue/PR observations persist per local clone and remote identity. On source failure, cached data is labeled stale if the remote identity can still be resolved; otherwise local-only evidence is displayed. Open-issue/PR observations are capped at 500 each, with a partial warning at the cap. Closed/merged/released history, explicit session assignments, custom workstreams, full persistent artifact links, automated replies, protected deployment recipes and resource locks are follow-up work (#2–#7). No complete delivery or deployment state is inferred. Native and core compilation must pass Windows CI before merging. See #1 and the proposed domain design in PR #8.

## Cooperative sessions, decisions and locks (Windows preview)

Register a separate MCP server for each participating agent session using the absolute path of the compiled `fdera.exe` and arguments:

```text
session
claude
C:\Projects\example
implementation-session-1
```

Use a unique stable key per logical session, and reuse it only for that same logical session on reconnect. Provider can be claude, codex, chatgpt or antigravity (requires compatible local MCP support or bridge). This is a cooperative declared identity, not automatic discovery or authenticated control of a native provider conversation. The existing `handoffs` mode remains available.

- `list_work_items` lists the selected project's persisted work items (including historical entries; verify current state).
- `claim_work_item` records implementer, reviewer or tester. One implementation owner per item; stale assignments require reconciliation and do not automatically transfer.
- `report_progress` records idempotent activity and updates declared status. Use distinct event keys for distinct updates. Completed assignments are immutable.
- `heartbeat` refreshes reachability; any session tool call refreshes it. After 120 seconds without contact the dashboard marks heartbeat stale, not idle or failed.
- `request_decision` queues a question tied to the work item and session; use a stable question key for retries. Open Inbox in the native dashboard, select a question and choose Yes to write an answer or No to reject. The originating session calls `poll_decisions` and `acknowledge_decision`. Acknowledgment is receipt, not execution or permission approval.
- `acquire_resource` and `release_resource` use expiring machine- or project-scoped cooperative leases. For example, use machine scope and a consistent resource name `full-verification` before starting expensive tests. Only proceed if acquired; renew before expiration and release using the returned fence. A stale token cannot release a later grant. Do not rely on these leases for external unmanaged processes or as a security boundary; a client must stop its own work if it loses the lease. No automatic cleanup or termination.

Work item details show declared assignments and recent progress separately from observed processes. **Sessions & locks** shows registered sessions and active cooperative leases. The human-only CLI also accepts `fdera answer <question-id> "<answer>"`. The preview does not push messages into arbitrary native sessions or bypass provider permissions; answers are polled. No live deployments are enabled. The existing review and release-preflight buttons remain proposal-only.

All state is local, plaintext SQLite with additive `wb_*` tables. Only trusted local clients should register; same-user clients may modify local state. Never put credentials in session keys, summaries, answers or prompts. See #4, #5, #7 and #8 for remaining integration and hardening work.

## Command & release center (Windows preview)

Open a Work Item and choose **send instruction** to select a registered cooperative session assigned to that item. Enter the session ID and message, then confirm the exact recipient. The message is queued locally; its state changes only when that session calls `poll_instructions`, `acknowledge_instruction`, and `complete_instruction`. Existing provider permissions and project rules still apply. Instructions do not automatically launch tools or inject into a native agent conversation. The work item detail shows recent instruction history, including reported results. A command can be cancelled before acknowledgement with the human-only CLI.

In a selected project, **Release status** fetches current GitHub branch SHAs, check runs and commit statuses, and the newest deployment records for the conventional test/staging/production environment names. These are observations, not approval of required checks or proof of runtime health. Missing data and failed requests remain unknown; the existing **Plan deploy** button still queues a read-only assessment. The report runs off the UI thread and does not perform writes.

**Cleanup preview** lists secondary clean worktrees with a local HEAD exactly matching a merged same-repository PR. Primary, dirty, locked, prunable and conventional protected branches are excluded. Candidates require manual ownership, protection and data-loss review; no resource is stopped or deleted. The selected project scopes the preview, or all saved projects when none is selected. The merged PR scan is capped at 500 and reports a warning at the cap.

CLI (after building fdera-cli):
```text
fdera release-status <repo>
fdera cleanup-preview <repo> [repo ...]
fdera send-instruction <item-id> <session-id> <instruction>
fdera cancel-instruction <command-id>
```

These are additive features using the same local database and project identity as the workboard. No automated deployments, cleanup execution, provider-native push integration, custom environment recipes, or enforcement against unmanaged processes is enabled in this preview. See #4–#7.

## Local project policies & guarded deployment preview

Import a human-reviewed local policy file, starting with [the disabled-by-default example](docs/project-policy.example.json). See [the policy and workflow contract](docs/project-policy.md) before enabling a recipe.

The Windows dashboard's Plan deploy action now offers a configured Test/Staging deployment request or the existing read-only agent assessment. The configured path requires a pinned workflow blob, explicitly configured required checks, exact candidate SHA, a pending Inbox request and a separate dispatch confirmation after reviewing migrations/dependencies. Reopen a submitted item to reconcile workflow evidence. Production remains disabled. No MCP tool can dispatch.

The policy also adds exact branch and worktree-name exclusions to Cleanup preview. It does not yet enforce rules against unmanaged agents or stop/delete anything. A workflow may be dispatched only after explicit configuration and human action. The workflow itself must enforce the expected SHA and fixed environment before side effects. See the contract for limitations; submission or successful workflow completion is not proof of deployment health.
