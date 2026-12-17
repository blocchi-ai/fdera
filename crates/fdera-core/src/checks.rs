//! Explicit human-only validation workflow. No executable text from work items or MCP.
use crate::{capture, policy, queue, release};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Validation {
    pub branch: String,
    pub workflow_id: u64,
    pub workflow_file: String,
    pub workflow_blob_sha: String,
    pub reviewed_test_only_contract: bool,
}
impl Validation {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.reviewed_test_only_contract
                && self.workflow_id > 0
                && policy::name(&self.workflow_file)
                && (self.workflow_file.ends_with(".yaml") || self.workflow_file.ends_with(".yml"))
                && release::sha(&self.workflow_blob_sha)
                && matches!(self.branch.as_str(), "test" | "staging" | "develop"),
            "Only reviewed test workflows on test/staging/develop are supported"
        );
        Ok(())
    }
}
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Target {
    common: String,
    repository_id: String,
    repository: String,
    revision: i64,
    recipe: Validation,
    sha: String,
    retry: Option<u64>,
    attempt: u64,
}
fn inspect(repo: &Path, retry: Option<u64>) -> Result<Target> {
    let (r, id, common) = policy::identity(repo)?;
    let cfg = policy::show(repo)?.context("Import a reviewed policy first")?;
    ensure!(
        cfg.repository_id == id && cfg.repository == format!("{}/{}", r.host, r.name),
        "Wrong remote"
    );
    let recipe = cfg
        .policy
        .validation
        .context("No test-only workflow configured")?;
    recipe.validate()?;
    let branch = release::get(repo, &r, &format!("branches/{}", recipe.branch))?;
    let sha = release::field(&branch["commit"], "sha").to_owned();
    ensure!(release::sha(&sha), "Missing branch HEAD");
    let path = format!(".github/workflows/{}", recipe.workflow_file);
    let wf = release::get(
        repo,
        &r,
        &format!("actions/workflows/{}", recipe.workflow_id),
    )?;
    ensure!(
        wf["id"] == recipe.workflow_id && wf["path"] == path && wf["state"] == "active",
        "Unexpected workflow"
    );
    let blob = release::get(repo, &r, &format!("contents/{path}?ref={sha}"))?;
    ensure!(
        blob["type"] == "file" && blob["sha"] == recipe.workflow_blob_sha,
        "Workflow changed"
    );
    let mut attempt = 0;
    if let Some(run) = retry {
        let v = release::get(repo, &r, &format!("actions/runs/{run}"))?;
        ensure!(
            v["id"] == run
                && v["workflow_id"] == recipe.workflow_id
                && v["head_sha"] == sha
                && v["head_branch"] == recipe.branch
                && v["event"] == "workflow_dispatch"
                && v["conclusion"] == "failure"
                && v["status"] == "completed"
                && v["head_repository"]["id"].as_u64().map(|v| v.to_string()) == Some(id.clone()),
            "Run is not an eligible failed validation of this exact revision"
        );
        attempt = v["run_attempt"].as_u64().context("Missing attempt")?;
    }
    Ok(Target {
        common,
        repository_id: id,
        repository: cfg.repository,
        revision: cfg.revision,
        recipe,
        sha,
        retry,
        attempt,
    })
}
fn schema(c: &Connection) -> Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS fd_validation(request_id INTEGER PRIMARY KEY REFERENCES requests(id),target TEXT NOT NULL,expires INTEGER NOT NULL,token TEXT NOT NULL UNIQUE);")?;
    Ok(())
}
fn enqueue(c: &mut Connection, path: &str, t: &Target) -> Result<i64> {
    let data = serde_json::to_string(t)?;
    let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    expire(&tx)?;
    let prior=tx.query_row("SELECT r.id FROM fd_validation v JOIN requests r ON v.request_id=r.id WHERE v.target=? AND r.state NOT IN ('expired','rejected','cancelled')",[&data],|r|r.get::<_,i64>(0)).optional()?;
    if let Some(id) = prior {
        tx.commit()?;
        return Ok(id);
    }
    let action = t
        .retry
        .map(|id| format!("Retry failed CI run #{id} (attempt {})", t.attempt))
        .unwrap_or_else(|| "Run registered tests".into());
    let body=format!("{action}\n{}\nWorkflow {} / ID {}\nBranch {}\nSHA {}\nPolicy revision {}\nRuns reviewed code on GitHub. Approval expires in 15 minutes. Dispatch is separate.",t.repository,t.recipe.workflow_file,t.recipe.workflow_id,t.recipe.branch,t.sha,t.revision);
    tx.execute(
        "INSERT INTO requests(kind,repo,title,body) VALUES ('validation',?,?,?)",
        params![path, action, body],
    )?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO fd_validation VALUES(?,?,unixepoch()+900,lower(hex(randomblob(16))))",
        params![id, data],
    )?;
    tx.commit()?;
    Ok(id)
}
pub(crate) fn expire(c: &Connection) -> Result<()> {
    for (table, kind, condition) in [
        ("fd_validation", "validation", "expires<=unixepoch()"),
        (
            "wb_deployments",
            "deployment",
            "expires_at<=unixepoch() AND dispatch_state='not_dispatched'",
        ),
    ] {
        if c.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?)",
            [table],
            |r| r.get::<_, bool>(0),
        )? {
            c.execute(&format!("UPDATE requests SET state='expired' WHERE kind=? AND state IN ('pending','approved') AND id IN(SELECT request_id FROM {table} WHERE {condition})"),[kind])?;
        }
    }
    Ok(())
}
pub fn prepare(repo: &Path, retry: Option<u64>) -> Result<i64> {
    let repo = crate::repo_root(repo)?;
    let t = inspect(&repo, retry)?;
    let mut c = queue::db()?;
    schema(&c)?;
    enqueue(&mut c, repo.to_str().context("Invalid path")?, &t)
}
/// Observe only the originally confirmed run. Never issue a second dispatch.
pub fn reconcile(id: i64) -> Result<String> {
    let c = queue::db()?;
    schema(&c)?;
    let (path,data,token):(String,String,String)=c.query_row("SELECT repo,v.target,token FROM requests r JOIN fd_validation v ON v.request_id=r.id WHERE r.id=? AND r.state IN ('dispatching','submitted','unknown','running') AND r.kind='validation'",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    let t: Target = serde_json::from_str(&data)?;
    let repo = Path::new(&path);
    let (remote, rid, common) = policy::identity(repo)?;
    ensure!(
        rid == t.repository_id
            && common == t.common
            && format!("{}/{}", remote.host, remote.name) == t.repository,
        "Repository changed"
    );
    let runs = if let Some(run) = t.retry {
        vec![release::get(repo, &remote, &format!("actions/runs/{run}"))?]
    } else {
        release::get(
            repo,
            &remote,
            &format!(
                "actions/workflows/{}/runs?event=workflow_dispatch&branch={}&per_page=100",
                t.recipe.workflow_id, t.recipe.branch
            ),
        )?["workflow_runs"]
            .as_array()
            .context("Run list unavailable")?
            .clone()
    };
    let found = runs
        .iter()
        .filter(|v| {
            v["workflow_id"] == t.recipe.workflow_id
                && v["head_sha"] == t.sha
                && v["event"] == "workflow_dispatch"
                && v["head_branch"] == t.recipe.branch
                && v["id"].as_u64().is_some()
                && match t.retry {
                    Some(n) => {
                        v["id"] == n && v["run_attempt"].as_u64() == t.attempt.checked_add(1)
                    }
                    None => {
                        v["display_title"] == format!("fdera-{token}-{}", t.sha)
                            && v["run_attempt"] == 1
                    }
                }
        })
        .collect::<Vec<_>>();
    ensure!(
        found.len() == 1,
        "No unique run for this request. Check GitHub before taking further action."
    );
    let v = found[0];
    let state = match (v["status"].as_str(), v["conclusion"].as_str()) {
        (Some("completed"), Some("success")) => "completed",
        (Some("completed"), Some("cancelled")) => "cancelled",
        (Some("completed"), Some("failure" | "timed_out" | "action_required")) => "failed",
        (Some("in_progress"), _) => "running",
        (Some("queued" | "pending" | "waiting"), _) => "submitted",
        _ => "unknown",
    };
    ensure!(c.execute("UPDATE requests SET state=? WHERE id=? AND kind='validation' AND state IN ('dispatching','submitted','unknown','running')",params![state,id])?==1,"Already reconciled");
    Ok(format!(
        "Validation #{id} · run {} · {state}\nSHA {}",
        v["id"], t.sha
    ))
}
fn reserve(c: &Connection, id: i64, path: &str, t: &Target, sha: &str) -> Result<()> {
    ensure!(sha == t.sha, "Wrong SHA");
    ensure!(c.execute("UPDATE requests SET state='dispatching' WHERE id=? AND kind='validation' AND repo=? AND state='approved' AND EXISTS(SELECT 1 FROM fd_validation WHERE request_id=requests.id AND target=? AND expires>unixepoch()) AND EXISTS(SELECT 1 FROM wb_policies WHERE common_dir=? AND revision=? AND repository_id=?)",params![id,path,serde_json::to_string(t)?,t.common,t.revision,t.repository_id])?==1,"Expired, changed or already dispatched");
    Ok(())
}
pub fn confirmation(id: i64) -> Result<(String, String)> {
    let c = queue::db()?;
    schema(&c)?;
    expire(&c)?;
    let data:String=c.query_row("SELECT v.target FROM fd_validation v JOIN requests r ON r.id=v.request_id WHERE v.request_id=? AND r.kind='validation' AND r.state='approved'",[id],|r|r.get(0))?;
    let t: Target = serde_json::from_str(&data)?;
    let label = match t.retry {
        Some(n) => format!("Retry failed jobs of run #{n}, attempt {}", t.attempt),
        None => "Launch validation workflow".into(),
    };
    Ok((format!("{label}?\n{} · {}\nWorkflow {} (#{}), policy revision {}\nExact SHA {}\nThis runs code on GitHub. No deployment is authorized.",t.repository,t.recipe.branch,t.recipe.workflow_file,t.recipe.workflow_id,t.revision,t.sha),t.sha))
}
pub fn dispatch(id: i64, sha: &str) -> Result<String> {
    let c = queue::db()?;
    schema(&c)?;
    let (path,data,token):(String,String,String)=c.query_row("SELECT repo,target_data.target,token FROM requests r JOIN fd_validation target_data ON target_data.request_id=r.id WHERE r.id=? AND r.state='approved' AND r.kind='validation'",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    let t: Target = serde_json::from_str(&data)?;
    let repo = Path::new(&path);
    ensure!(inspect(repo, t.retry)? == t, "Target changed");
    let (host, slug) = t.repository.split_once('/').context("Invalid remote")?;
    reserve(&c, id, &path, &t, sha)?;
    let result = if let Some(run) = t.retry {
        capture(
            "gh",
            &[
                "api",
                "--hostname",
                host,
                "--method",
                "POST",
                &format!("repos/{slug}/actions/runs/{run}/rerun-failed-jobs"),
            ],
            Some(repo),
        )
    } else {
        capture(
            "gh",
            &[
                "api",
                "--hostname",
                host,
                "--method",
                "POST",
                &format!(
                    "repos/{slug}/actions/workflows/{}/dispatches",
                    t.recipe.workflow_id
                ),
                "-f",
                &format!("ref={}", t.recipe.branch),
                "-f",
                &format!("inputs[expected_sha]={sha}"),
                "-f",
                &format!("inputs[fdera_request_id]={token}"),
            ],
            Some(repo),
        )
    };
    let state = if result.is_ok() {
        "submitted"
    } else {
        "unknown"
    };
    c.execute(
        "UPDATE requests SET state=? WHERE id=? AND state='dispatching'",
        params![state, id],
    )?;
    Ok(format!(
        "Validation #{id}: {state}. Check GitHub for the result."
    ))
}
#[test]
fn once_only() -> Result<()> {
    let mut c = Connection::open_in_memory()?;
    c.execute_batch("CREATE TABLE requests(id INTEGER PRIMARY KEY,kind TEXT,repo TEXT,title TEXT,body TEXT,state TEXT DEFAULT 'pending');CREATE TABLE wb_policies(common_dir TEXT,revision INTEGER,repository_id TEXT); INSERT INTO wb_policies VALUES('p',1,'42');")?;
    schema(&c)?;
    let mut t = Target {
        common: "p".into(),
        repository_id: "42".into(),
        repository: "github.com/a/b".into(),
        revision: 1,
        recipe: Validation {
            branch: "staging".into(),
            workflow_id: 1,
            workflow_file: "tests.yml".into(),
            workflow_blob_sha: "a".repeat(40),
            reviewed_test_only_contract: true,
        },
        sha: "b".repeat(40),
        retry: Some(10),
        attempt: 1,
    };
    let id = enqueue(&mut c, "repo", &t)?;
    assert_eq!(id, enqueue(&mut c, "repo", &t)?);
    assert!(reserve(&c, id, "repo", &t, &t.sha).is_err());
    c.execute("UPDATE requests SET state='approved'", [])?;
    assert!(reserve(&c, id, "repo", &t, "x").is_err());
    reserve(&c, id, "repo", &t, &t.sha)?;
    assert!(reserve(&c, id, "repo", &t, &t.sha).is_err());
    t.recipe.branch = "production".into();
    assert!(t.recipe.validate().is_err());
    Ok(())
}
