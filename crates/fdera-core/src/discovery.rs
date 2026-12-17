use crate::{capture, repo_root};
use anyhow::{bail, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::{path::{Path, PathBuf}, collections::HashSet};
use sysinfo::{Pid, System};

#[derive(Debug, Clone, Serialize)]
pub struct Process {
    pub pid: u32,
    pub parent: Option<u32>,
    pub started: u64,
    pub name: String,
    pub kind: String,
    pub provider: Option<String>,
    pub cwd: Option<String>,
    pub cpu: f32,
    pub memory_bytes: u64,
    pub stoppable: bool,
}

fn basename(value: &str) -> &str { value.rsplit(['/', '\\']).next().unwrap_or(value) }
fn clean_name(value: &str) -> String {
    basename(value).to_ascii_lowercase().trim_end_matches(".exe").to_owned()
}
fn classify(name: &str, args: &[String]) -> Option<(String, Option<String>)> {
    let name = clean_name(name);
    if matches!(name.as_str(), "chatgpt" | "antigravity") {
        return Some(("agent".into(), Some(name)));
    }
    for provider in ["claude", "codex", "gemini", "opencode", "aider"] {
        let shim = name == "node" && args.iter().skip(1).take(2).any(|a| {
            let a = a.replace('\\', "/").to_ascii_lowercase();
            a.ends_with(&format!("/{provider}.js")) || a.ends_with(&format!("/{provider}/cli.js"))
        });
        if name == provider || shim { return Some(("agent".into(), Some(provider.into()))); }
    }
    if matches!(name.as_str(), "runner.listener" | "runner.worker" | "act" | "cargo" | "rustc" | "node" | "bun" | "deno" | "pytest" | "vitest" | "playwright" | "pnpm" | "npm" | "python" | "python3") {
        return Some(("runner".into(), None));
    }
    None
}

fn protected(sys: &System) -> HashSet<Pid> {
    let mut ids = HashSet::new();
    let mut next = Some(Pid::from_u32(std::process::id()));
    while let Some(pid) = next {
        if !ids.insert(pid) { break; }
        next = sys.process(pid).and_then(|p| p.parent());
    }
    ids
}

fn scan(sys: &System) -> Vec<Process> {
    let protected = protected(sys);
    let mut out = Vec::new();
    for (pid, p) in sys.processes() {
        let name = p.name().to_string_lossy().into_owned();
        let args = p.cmd().iter().map(|v| v.to_string_lossy().into_owned()).collect::<Vec<_>>();
        if let Some((kind, provider)) = classify(&name, &args) {
            let observe_only = matches!(provider.as_deref(), Some("chatgpt" | "antigravity"));
            out.push(Process { pid: pid.as_u32(), parent: p.parent().map(|id| id.as_u32()), started: p.start_time(), name, kind, provider,
                cwd: p.cwd().map(|v| v.to_string_lossy().into_owned()), cpu: p.cpu_usage(), memory_bytes: p.memory(),
                stoppable: !observe_only && !protected.contains(pid) && p.start_time() > 0 });
        }
    }
    out.sort_by_key(|p| (p.kind != "agent", p.pid));
    out
}

pub fn processes() -> Vec<Process> {
    let mut sys = System::new_all();
    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
    sys.refresh_cpu_usage();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    scan(&sys)
}

/// Revalidate process identity and classification immediately before acting.
pub fn stop_process(pid: u32, started: u64, force: bool) -> Result<()> {
    let sys = System::new_all();
    let entry = scan(&sys).into_iter().find(|p| p.pid == pid && p.started == started && p.stoppable)
        .context("Process exited, changed identity, or is protected")?;
    #[cfg(windows)] {
        let pid = entry.pid.to_string();
        let mut args = vec!["/PID", &pid];
        if force { args.push("/F"); }
        capture("taskkill", &args, None)?;
    }
    #[cfg(not(windows))] {
        let process = sys.process(Pid::from_u32(entry.pid)).context("Process disappeared")?;
        let ok = if force { process.kill() } else { process.kill_with(sysinfo::Signal::Term).unwrap_or(false) };
        if !ok { bail!("Unable to stop process"); }
    }
    Ok(())
}

fn local_docker_only() -> Result<()> {
    let is_local = |host: &str| host.starts_with("npipe://") || host.starts_with("unix://");
    if let Ok(host) = std::env::var("DOCKER_HOST") {
        if !host.is_empty() && !is_local(&host) { bail!("Remote Docker endpoint is not allowed"); }
    }
    let host = capture("docker", &["context", "inspect", "--format", "{{.Endpoints.docker.Host}}"], None)?;
    if !is_local(host.trim()) { bail!("Current Docker context is not a local socket or named pipe"); }
    Ok(())
}

pub fn containers() -> Result<Vec<Value>> {
    local_docker_only()?;
    let output = capture("docker", &["ps", "--no-trunc", "--format", "{{json .}}"], None)?;
    output.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).map_err(Into::into)).collect()
}
pub fn stop_container(id: &str) -> Result<()> {
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) { bail!("Expected full Docker container ID"); }
    if !containers()?.iter().any(|v| v["ID"].as_str() == Some(id)) { bail!("Container is no longer running"); }
    local_docker_only()?;
    capture("docker", &["stop", "--time", "5", id], None)?;
    Ok(())
}

pub fn worktrees(repo: &Path) -> Result<Vec<Value>> {
    let raw = capture("git", &["worktree", "list", "--porcelain", "-z"], Some(repo))?;
    let mut items = Vec::new();
    let mut item = serde_json::Map::new();
    for token in raw.split('\0') {
        if token.is_empty() { if !item.is_empty() { items.push(Value::Object(std::mem::take(&mut item))); } continue; }
        let (key, val) = token.split_once(' ').unwrap_or((token, ""));
        item.insert(key.into(), if val.is_empty() { Value::Bool(true) } else { json!(val) });
    }
    if !item.is_empty() { items.push(Value::Object(item)); }
    Ok(items)
}

fn branch(repo: &Path, name: &str) -> Value {
    let reference = format!("refs/remotes/origin/{name}");
    let local = capture("git", &["rev-parse", "--verify", &reference], Some(repo)).ok().map(|s| s.trim().to_owned());
    let runs = capture("gh", &["run", "list", "--branch", name, "--limit", "5", "--json", "databaseId,status,conclusion,headSha,displayTitle,url,createdAt"], Some(repo))
        .and_then(|s| Ok(serde_json::from_str::<Value>(&s)?));
    let (runs, error) = match runs { Ok(v) => (v, None), Err(e) => (Value::Null, Some(e.to_string())) };
    json!({"name":name,"cached_remote_sha":local,"workflow_runs":runs,"workflow_error":error})
}

#[derive(Serialize)]
pub struct Snapshot {
    pub repo: Option<PathBuf>,
    pub processes: Vec<Process>,
    pub containers: Vec<Value>,
    pub worktrees: Vec<Value>,
    pub pull_requests: Vec<Value>,
    pub branches: Vec<Value>,
    pub errors: Vec<String>,
}

fn collect<T: Default>(label: &str, result: Result<T>, errors: &mut Vec<String>) -> T {
    match result { Ok(v) => v, Err(e) => { errors.push(format!("{label}: {e}")); T::default() } }
}

pub fn snapshot(path: Option<&Path>) -> Snapshot {
    let mut errors = Vec::new();
    let processes = processes();
    let containers = collect("Docker", containers(), &mut errors);
    let repo = path.and_then(|p| match repo_root(p) { Ok(p) => Some(p), Err(e) => { errors.push(format!("Git: {e}")); None } });
    let mut trees = Vec::new(); let mut prs = Vec::new(); let mut branches = Vec::new();
    if let Some(p) = &repo {
        trees = collect("Worktrees", worktrees(p), &mut errors);
        prs = collect("GitHub PRs", capture("gh", &["pr", "list", "--state", "open", "--limit", "100", "--json", "number,title,isDraft,mergeStateStatus,reviewDecision,headRefName,baseRefName,statusCheckRollup,url"], Some(p))
            .and_then(|s| Ok(serde_json::from_str::<Vec<Value>>(&s)?)), &mut errors);
        branches = ["main", "staging"].iter().map(|n| branch(p, n)).collect();
    }
    Snapshot { repo, processes, containers, worktrees: trees, pull_requests: prs, branches, errors }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_process_names_are_exact() {
        for (name, expected) in [
            ("ChatGPT.exe", "chatgpt"),
            ("Antigravity.exe", "antigravity"),
            ("Claude.exe", "claude"),
            ("Codex.exe", "codex"),
        ] {
            assert_eq!(classify(name, &[]), Some(("agent".into(), Some(expected.into()))));
        }
        assert!(classify("AntigravityUpdater.exe", &[]).is_none());
        assert_eq!(classify("node", &["node".into(), "chatgpt.js".into()]), Some(("runner".into(), None)));
    }
    #[test] fn agent_discovery_is_conservative() {
        assert_eq!(classify("claude.exe", &[]).unwrap().1.as_deref(), Some("claude"));
        assert_eq!(classify("node", &["node".into(), "C:\\tools\\codex.js".into()]).unwrap().1.as_deref(), Some("codex"));
        assert!(classify("notepad.exe", &["claude".into()]).is_none());
    }
    #[test] fn invalid_container_ids_rejected() { assert!(stop_container("--help").is_err()); }
}
