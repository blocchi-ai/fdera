# Working with Fdera on Windows

## Finding activity

Select a checkout under Project filter. The work board, worktrees, inbox, recent sessions and cleanup preview use that selection until you change it. All projects clears the filter. Process and Docker observations may be machine-wide and are labelled separately. Saved paths may point to linked checkouts. Git groups them under their primary checkout.

Recent sessions shows the newest 150 local records per adapter before project filtering. Select a provider card to focus the list. Select it again to clear the filter. The list refreshes every 30 seconds while visible. Click a row for its provider ID and local evidence.

- Antigravity reads the local conversation summary index. A recent running signal comes from its reported status. Older rows can be idle or historical.
- Claude Code uses the timestamps of local session files, optional session names and the PID plus creation time in session metadata. No transcript body is parsed. A process match does not confirm which tab is visible. Encoded project folder names can be ambiguous.
- GPT / Codex uses the local Codex thread database. Cloud-only ChatGPT conversations and other devices are outside this index. Archived threads and subagents are excluded.

These are best-effort adapters for local data formats. Updates to third-party apps can break them. Titles may be sensitive. The CLI command `fdera recent` prints local metadata to your terminal. Keep it private. No Fdera session is created by observing history.

## Work items

After discovery, choose a project, then Work board → Actions → New work item. Enter a title, workstream and objective on separate lines. Select a row to open the details or adjust links. An observed process is a hint. A declared participant comes from a cooperating agent. A reported test is unverified until corroborated.

The CLI accepts a stable key for idempotent creation. Example using a disposable repository that has already been scanned:

```powershell
fdera group-repo . Example
fdera new-item . fixture-01 task Delivery "Validate import" "Check empty files and retry handling"
fdera workboard .
```

Use actual numeric IDs from the board with `fdera item-link ID OPERATION [VALUE]`. Parent and dependency edges require another item in this repository. Use parent, depends, unlink-parent or unlink-depends. Use include, exclude or reset with a canonical GitHub issue or PR URL for the observed repository. Correcting links suppresses inferred ownership and stage. Use done and reopen for local items. Group names label related repositories. Permissions and assignments remain scoped to one Git common directory. The dashboard has no group-wide command dispatch.

## Cooperating agents

Run `fdera session PROVIDER REPO SESSION_KEY` as a stdio MCP server. Each installation should use a unique key and reuse it only to recover that session. Supported provider labels are claude, codex, antigravity and chatgpt. For explicit history matching, use the actual local provider session ID. The protocol relies on trusted local callers. A session key is not a password or a verified provider identity.

1. Call register_session and heartbeat. A heartbeat older than two minutes is stale. It does not automatically release an implementation assignment.
2. Call list_work_items, claim_work_item, report_progress, report_blocker, attach_artifact and complete_assignment. Reuse an event key only for identical content. Keep secrets out of summaries.
3. Call request_decision, then poll_decisions and acknowledge_decision. Clarification closes the original question without approval. Submit the revised question with a new key.
4. Poll poll_instructions and explicitly acknowledge and complete commands. The app cannot inject keystrokes into another provider. A human can cancel a queued instruction before acknowledgment.
5. Use acquire_resource with machine or project scope. Unsuccessful callers get a queue position. Retry within 120 seconds to keep the ticket or call cancel_wait. An owner may renew. New grants increment a fence. Release with the current fence. Locks are advisory for outside tools.

The separate `handoffs` transport delivers approved planning tasks to a polling provider. Read-only plans, including rollback proposals, do not authorize execution.

## Human actions

The Windows inbox offers review, answer, clarification, one-hour deferral and rejection as appropriate. Deferred requests remain pending and stay visible at the end of the list. Validation and deployment requests expire after 15 minutes. Inspect state changes with `fdera audit ID`. The audit is local SQLite history and is not tamper-proof. Only informational human requests can use `fdera decide-info approve|reject ID...` in batches of up to 20. A stale or ineligible ID rolls back the entire batch.

## Validation workflows

Test execution and retry are disabled until the human imports a project policy with a reviewed test-only GitHub Actions workflow. The optional validation object contains branch, workflow_id, workflow_file, workflow_blob_sha and reviewed_test_only_contract. Use test, staging or develop. Never reuse a deployment workflow. Pin the exact reviewed Git blob. The workflow must validate expected_sha before running, use least privilege, accept fdera_request_id and use run name `fdera-<fdera_request_id>-<expected_sha>`. The attestation is a human review, not a static analysis guarantee.

From a selected project use Actions → Run registered tests or Retry failed validation. A retry requires the numeric ID of a failed workflow_dispatch run of the same repository, workflow, branch and current SHA. Open the inbox, review the exact request and approve it. Open it again to confirm dispatch. The application rechecks the target, policy, workflow file and SHA. GitHub can still change between a check and a request. The workflow itself must enforce its contract.

CLI equivalents are `validation-request REPO [FAILED_RUN_ID]`, `validation-dispatch ID EXACT_SHA` and `validation-status ID`. A timeout may mean GitHub accepted a request. Never retry blindly. Open the submitted entry to reconcile. The newest 100 workflow dispatches are searched. Uncertain correlation remains unresolved. A successful validation does not indicate deployment.

## Release and resource boundaries

Release status observes branch checks and GitHub deployment records. Preflight compares the latest successful record when available and lists filename hints for migration and dependency changes. A partial diff or a filename match cannot establish safety. Deployment approval requires separate exact-SHA dispatch and human review. See [project policy](project-policy.md). Production dispatch and automatic rollback remain disabled. A deployment record alone cannot verify the serving SHA or runtime health.

Resources and conflicts summarizes cooperative locks, waiting sessions, matching runners, Windows TCP listeners and Docker port mappings. Unknown owners and different network interfaces require manual review. Cleanup remains preview-only. A clean, merged checkout can still contain valuable ignored files or have an external owner. Fdera never removes a checkout or volume from this preview.

Run `cargo test --locked --workspace --exclude fdera-desktop`, build fdera-cli and run `node --test scripts/*.test.*`. The integration fixtures create temporary repositories and SQLite databases. The opt-in local_metadata test reads provider indexes and prints aggregate counts. No test dispatches a real workflow.

## Room options for parallel editing agents

Rooms have three opt-in settings. All are absent by default and shown in the review step before agents start.

- **Agent working folder.** Each agent may have a `folder` (absolute path). It must exist and be the project folder itself or a git worktree of the same repository (same `git rev-parse --git-common-dir`). With file edits on, two agents cannot share a folder. Fdera never creates or deletes worktrees; create one per agent yourself (`git worktree add`).
- **Agent timeout.** `timeoutMinutes`, a whole number from 5 to 180 (default 15), replaces the fixed 15-minute limit per agent run.
- **Allowed commands (Claude only).** `allowedTools` lists up to 40 Claude permission rules, each `Bash(command)` (for example `Bash(git commit:*)`) or one of Read, Grep, Glob, Edit, Write. It needs file edits on. Rules are passed as `--allowedTools` next to `--permission-mode acceptEdits`. `Bash(*)`, `Bash(:*)`, wildcard-only rules and newlines are rejected. Commands not on the list are refused in background runs, and the agent prompt says so. Provider prompts are never bypassed.

Example `create` input:

```json
{
  "name": "Fix issues", "project": "C:\\repo", "lead": "Claude", "brief": "Fix issues 1 and 2",
  "edits": true, "timeoutMinutes": 45,
  "allowedTools": ["Bash(npx vitest run:*)", "Bash(git add:*)", "Bash(git commit:*)"],
  "agents": [
    { "provider": "Claude", "folder": "C:\\repo\\.worktrees\\fx-1" },
    { "provider": "Claude", "folder": "C:\\repo\\.worktrees\\fx-2" }
  ]
}
```
