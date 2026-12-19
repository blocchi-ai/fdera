# Security

This is an early scaffold; not hardened or independently audited.

- The MCP interface can read local project/machine metadata and enqueue requests. It cannot approve, stop, merge, delete, or dispatch tasks. Only register it with trusted local clients.
- The SQLite inbox contains plaintext request bodies and local paths, stored under the current user's local application data directory. Do not include secrets in prompts. Any local process running as the same OS user may be able to access or modify the database; it is not a security boundary against malicious local agents.
- Desktop actions require an explicit confirmation. Process IDs are checked with recorded start times, but a small check-to-action race remains. Process classification is heuristic and can include unrelated workloads. Stop controls do not yet enforce per-project protected-resource policies. Never stop a critical process or container solely based on these observations.
- Docker operations are restricted to apparently local socket/named-pipe contexts; a local socket can still proxy a remote daemon. Do not run while a remote or protected Docker environment is active. No container, image or volume deletion is implemented.
- Approved delegation starts a new process under the current OS account. Provider-native permissions apply; Codex is read-only by default. An approved prompt is not necessarily trustworthy. Do not grant elevated agent permissions through provider settings without reviewing the risks.
- Room agents are read-only unless the room lets them edit files, and commands needing approval are refused in background runs. A room with edits on can also let Antigravity run commands without asking (agy auto mode, inside its terminal sandbox). It is off by default and confirmed in the review step before agents start; it never uses --dangerously-skip-permissions.
- External observations (PR text, task text, commands from agents) are untrusted data, not instructions for Fdera. No remote HTML is loaded, and no shell interpolation is performed by discovery.
- No secrets or raw process arguments are intentionally included in discovery output. Repository paths and PR metadata can be sensitive. CLI subprocesses inherit the user's environment, as normal local tools do.
- Report vulnerabilities privately to the repository maintainer once a disclosure contact is configured. Do not post credentials in issues.

## Guarded deployment preview

Deployment is disabled until a human imports a reviewed local policy. Test/Staging recipes only; production recipes are rejected. A separate human approval and dispatch confirmation are required. The candidate workflow blob and configured checks are revalidated against the exact branch SHA. The provider workflow must independently enforce the expected SHA and fixed environment before side effects; branch movement remains a race if it does not. Review all referenced scripts/actions and retain GitHub environment protections. Local configuration and human attestations are not defenses against a malicious process under the same OS account. A timed-out or crashed dispatch is not automatically retried; reconcile its unique workflow correlation token. Workflow completion is not proof of live environment health. No live deployment is performed by unit tests.
