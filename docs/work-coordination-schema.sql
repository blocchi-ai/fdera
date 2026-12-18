-- Design reference only. Not an installed migration.
PRAGMA foreign_keys = ON;

CREATE TABLE projects (
 id TEXT PRIMARY KEY, name TEXT NOT NULL, created_at TEXT NOT NULL
);
CREATE TABLE repositories (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id),
 provider TEXT NOT NULL, provider_host TEXT NOT NULL, external_id TEXT,
 display_name TEXT NOT NULL, UNIQUE(project_id,id),
 UNIQUE(project_id,provider,provider_host,external_id)
);
CREATE TABLE workstreams (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id),
 name TEXT NOT NULL, UNIQUE(project_id,id), UNIQUE(project_id,name)
);
CREATE TABLE work_items (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id),
 workstream_id TEXT, title TEXT NOT NULL, objective TEXT,
 kind TEXT NOT NULL CHECK(kind IN ('feature','bug','investigation','release','maintenance','task')),
 priority INTEGER, manual_stage TEXT, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
 UNIQUE(project_id,id),
 FOREIGN KEY(project_id,workstream_id) REFERENCES workstreams(project_id,id)
);
CREATE TABLE work_item_edges (
 project_id TEXT NOT NULL, from_id TEXT NOT NULL, to_id TEXT NOT NULL,
 kind TEXT NOT NULL CHECK(kind IN ('parent_of','depends_on','related')),
 PRIMARY KEY(project_id,from_id,to_id,kind), CHECK(from_id <> to_id),
 FOREIGN KEY(project_id,from_id) REFERENCES work_items(project_id,id),
 FOREIGN KEY(project_id,to_id) REFERENCES work_items(project_id,id)
);
CREATE TABLE artifacts (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL, repository_id TEXT NOT NULL,
 provider TEXT NOT NULL, kind TEXT NOT NULL, external_id TEXT NOT NULL,
 title TEXT, url TEXT, head_ref TEXT, head_sha TEXT, base_ref TEXT, base_sha TEXT,
 state TEXT, observed_at TEXT NOT NULL, source_updated_at TEXT, stale_after TEXT,
 UNIQUE(project_id,id), UNIQUE(repository_id,provider,kind,external_id),
 FOREIGN KEY(project_id,repository_id) REFERENCES repositories(project_id,id)
);
CREATE TABLE artifact_links (
 project_id TEXT NOT NULL, work_item_id TEXT NOT NULL, artifact_id TEXT NOT NULL,
 relation TEXT NOT NULL, required INTEGER NOT NULL DEFAULT 1 CHECK(required IN (0,1)),
 source TEXT NOT NULL, confidence REAL CHECK(confidence BETWEEN 0 AND 1),
 disposition TEXT NOT NULL CHECK(disposition IN ('suggested','confirmed','rejected')),
 observed_at TEXT NOT NULL, expires_at TEXT,
 PRIMARY KEY(project_id,work_item_id,artifact_id,relation),
 FOREIGN KEY(project_id,work_item_id) REFERENCES work_items(project_id,id),
 FOREIGN KEY(project_id,artifact_id) REFERENCES artifacts(project_id,id)
);
CREATE TABLE actors (
 id TEXT PRIMARY KEY, kind TEXT NOT NULL CHECK(kind IN ('human','agent','service')),
 display_name TEXT NOT NULL
);
CREATE TABLE agent_sessions (
 id TEXT PRIMARY KEY, actor_id TEXT NOT NULL REFERENCES actors(id),
 provider TEXT NOT NULL, installation_id TEXT NOT NULL, external_session_id TEXT,
 capability_json TEXT NOT NULL DEFAULT '{}', state TEXT NOT NULL,
 last_seen_at TEXT, UNIQUE(provider,installation_id,external_session_id)
);
CREATE TABLE assignments (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL, work_item_id TEXT NOT NULL,
 actor_id TEXT NOT NULL REFERENCES actors(id), session_id TEXT REFERENCES agent_sessions(id),
 role TEXT NOT NULL CHECK(role IN ('owner','implementer','reviewer','tester','release','observer')),
 state TEXT NOT NULL, assigned_at TEXT NOT NULL, lease_expires_at TEXT,
 UNIQUE(project_id,id),
 FOREIGN KEY(project_id,work_item_id) REFERENCES work_items(project_id,id)
);
CREATE TABLE environments (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id), name TEXT NOT NULL,
 protected INTEGER NOT NULL DEFAULT 1 CHECK(protected IN (0,1)),
 UNIQUE(project_id,id), UNIQUE(project_id,name)
);
CREATE TABLE executions (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL, work_item_id TEXT NOT NULL,
 assignment_id TEXT, environment_id TEXT, kind TEXT NOT NULL, state TEXT NOT NULL,
 started_at TEXT, finished_at TEXT, evidence_json TEXT NOT NULL DEFAULT '{}',
 UNIQUE(project_id,id),
 FOREIGN KEY(project_id,work_item_id) REFERENCES work_items(project_id,id),
 FOREIGN KEY(project_id,assignment_id) REFERENCES assignments(project_id,id),
 FOREIGN KEY(project_id,environment_id) REFERENCES environments(project_id,id)
);
CREATE TABLE resources (
 id TEXT PRIMARY KEY, project_id TEXT REFERENCES projects(id), host_id TEXT NOT NULL,
 kind TEXT NOT NULL, identity_key TEXT NOT NULL, display_name TEXT NOT NULL,
 observed_at TEXT NOT NULL, state TEXT, UNIQUE(host_id,kind,identity_key)
);
CREATE TABLE execution_resources (
 project_id TEXT NOT NULL, execution_id TEXT NOT NULL, resource_id TEXT NOT NULL REFERENCES resources(id),
 relation TEXT NOT NULL, PRIMARY KEY(project_id,execution_id,resource_id,relation),
 FOREIGN KEY(project_id,execution_id) REFERENCES executions(project_id,id)
);
CREATE TABLE action_requests (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id), work_item_id TEXT,
 originating_session_id TEXT REFERENCES agent_sessions(id), requested_by TEXT REFERENCES actors(id),
 kind TEXT NOT NULL, title TEXT NOT NULL, context_json TEXT NOT NULL DEFAULT '{}',
 target_json TEXT NOT NULL, payload_json TEXT NOT NULL, risk TEXT NOT NULL,
 revision INTEGER NOT NULL DEFAULT 1, policy_version TEXT, state TEXT NOT NULL,
 idempotency_key TEXT NOT NULL, created_at TEXT NOT NULL, expires_at TEXT,
 UNIQUE(project_id,id), UNIQUE(project_id,idempotency_key),
 FOREIGN KEY(project_id,work_item_id) REFERENCES work_items(project_id,id)
);
CREATE TABLE action_decisions (
 id TEXT PRIMARY KEY, request_id TEXT NOT NULL REFERENCES action_requests(id),
 revision INTEGER NOT NULL, actor_id TEXT NOT NULL REFERENCES actors(id),
 decision TEXT NOT NULL CHECK(decision IN ('approve','reject','answer','clarify','defer')),
 response_json TEXT, decided_at TEXT NOT NULL
);
CREATE TABLE action_attempts (
 id TEXT PRIMARY KEY, request_id TEXT NOT NULL REFERENCES action_requests(id),
 decision_id TEXT NOT NULL REFERENCES action_decisions(id),
 attempt_number INTEGER NOT NULL CHECK(attempt_number > 0), delivery_state TEXT NOT NULL,
 execution_state TEXT NOT NULL, verification_state TEXT NOT NULL,
 external_operation_id TEXT, evidence_json TEXT, started_at TEXT, finished_at TEXT,
 UNIQUE(request_id,attempt_number)
);
CREATE TABLE events (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id),
 work_item_id TEXT, session_id TEXT REFERENCES agent_sessions(id), source TEXT NOT NULL,
 dedupe_key TEXT NOT NULL, kind TEXT NOT NULL, occurred_at TEXT, received_at TEXT NOT NULL,
 payload_json TEXT NOT NULL, UNIQUE(project_id,source,dedupe_key),
 FOREIGN KEY(project_id,work_item_id) REFERENCES work_items(project_id,id)
);
CREATE INDEX work_items_by_project ON work_items(project_id,workstream_id);
CREATE INDEX assignments_by_item ON assignments(project_id,work_item_id,state);
CREATE INDEX actions_by_state ON action_requests(project_id,state,created_at);
CREATE INDEX events_by_item ON events(project_id,work_item_id,received_at);
-- Before production: versioned additive migration, legacy request mapping,
-- validated session/actor/item consistency, link evidence history, branch refs,
-- environment observations, policy/recipe and resource lease tables, strict
-- action transition checks and transactional idempotency. See ADR and #2-#7.
