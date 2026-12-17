# Local project policies and deployment workflow contract

Policies are explicitly imported by a human, not automatically discovered from a checkout. They are stored in local SQLite, bound to Git common directory, GitHub repository and immutable repository ID. Each import increments the revision and invalidates previously approved deployment requests. Local same-user processes can modify this database; it is not an OS security boundary. Do not put credentials in policy files.

## Safe setup

Build the CLI and dashboard. Copy docs/project-policy.example.json outside agent-controlled checkouts and review it:

    fdera policy-import <repo> <reviewed-json-file>
    fdera policy-show <repo>

An empty deployments array disables deployment. protected_branches and protected_worktree_names add exclusions to cleanup preview only. Worktree names are exact directory basenames; branch names are exact. They do not control other tools or unmanaged agents.

To enable a recipe, append a reviewed entry like this (all IDs, check names and hashes are illustrative placeholders):

    {
      "environment": "staging",
      "branch": "staging",
      "workflow_id": 123456,
      "workflow_file": "deploy-staging.yml",
      "workflow_blob_sha": "<40-character Git blob SHA>",
      "required_checks": [
        {"name": "required-ci-job", "app": "github-actions"}
      ],
      "reviewed_workflow_contract": true
    }

Test and Staging only. Production is disabled. The operator must verify the configured branch and workflow can never deploy to production. GitHub Actions environment protections must remain enabled; Fdera does not configure or bypass them.

## Workflow contract

Review the actual workflow, all referenced actions/reusable workflows and deployment scripts before attesting. Fdera verifies the pinned workflow blob at the candidate commit, active workflow ID/path, branch SHA, and successful configured check names and GitHub App slugs. This does not verify the complete downstream dependency graph, migration impact or all repository rules. Use trusted immutable actions, least privilege and environment protections.

The workflow must accept workflow_dispatch string inputs expected_sha, fdera_request_id, environment. Use this exact run-name:

    run-name: fdera-${{ inputs.fdera_request_id }}-${{ inputs.expected_sha }}

Before any side effect, verify github.sha equals inputs.expected_sha, the event is workflow_dispatch, the ref is allowed, and the environment matches the fixed non-production environment. Checkout that SHA. Every side-effecting job must depend on validation and use a fixed protected environment, not an arbitrary input. Fail closed on mismatch. A branch can advance between preflight and GitHub dispatch; the workflow itself must enforce the SHA. Pinning the workflow blob alone does not prevent that race. Never attest a workflow that does not enforce this contract.

No example here deploys anything. Adapt and review your own workflow first.

## Human flow

1. Run deploy-preflight <repo> staging, or Plan deploy in the selected project's dashboard. Missing/failed/ambiguous required checks, incomplete evidence or changed workflow block dispatch. Successful preflight only means configured check policy passed.
2. Run deploy-request <repo> staging, or choose the configured deployment request in Plan deploy. An expiring request enters Inbox with SHA, environment, recipe and policy revision.
3. Approve or reject the request in Inbox. Approval alone never dispatches.
4. Reopen the approved item and explicitly confirm dispatch after checking migrations/dependencies. Alternatively run deploy-dispatch <id> <exact-sha> --migration-reviewed. This flag is a human attestation, not automated migration detection. Fresh preflight, unchanged policy/recipe, expiry and exact SHA are checked again. A transaction reserves the request before contacting GitHub.
5. Reopen the item or run deploy-reconcile <id> to read workflow run evidence. A unique random token plus exact SHA, workflow ID and run-name identify the run. An accepted POST is only submitted, not deployed. Successful workflow completion does not prove runtime health or the serving SHA.

A crash or network failure can leave dispatching or unknown. Do not retry automatically; reconcile with GitHub. The same local clone/environment/SHA is blocked from another dispatch once any attempt is reserved, even if the workflow fails. Manual reconciliation/retry authorization is future work. Cross-installation duplicate prevention requires provider-side idempotency.

## Scope and tests

No MCP tool can import policy, approve a request or dispatch a workflow. No automatic merge, migration, deploy or cleanup. Read-only release status and preflight remain distinct from execution. Native Windows and CLI use the same core. Unit tests use an in-memory SQLite database and fixture check runs; no provider writes or live deployments. Actual provider integration requires a disposable non-production repository smoke test and operator review.
