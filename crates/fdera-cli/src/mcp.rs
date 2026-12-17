//! Minimal MCP JSON-RPC stdio transport. No shell, approval or destructive tools are exposed.
use anyhow::{anyhow, Result};
use fdera_core::{coordination, discovery, handoffs, queue};
use serde_json::{json, Value};
use std::{io::{self, BufRead, Write}, path::Path};

fn tools() -> Value {
    let empty = json!({"type":"object","properties":{},"additionalProperties":false});
    let request = json!({"type":"object","properties":{"title":{"type":"string"},"body":{"type":"string"}},"required":["title","body"],"additionalProperties":false});
    json!([
        {"name":"get_project_status","description":"Discover project worktrees, CI, PRs and local resources. Observations may be incomplete.","inputSchema":empty},
        {"name":"list_agents","description":"List detected agent processes, not authoritative session IDs.","inputSchema":empty},
        {"name":"request_human_action","description":"Queue a human decision for the selected repository.","inputSchema":request},
        {"name":"delegate_task","description":"Propose a new Claude or Codex task for explicit human approval. Does not launch or steer a session.","inputSchema":{"type":"object","properties":{"target":{"type":"string","enum":["claude","codex"]},"title":{"type":"string"},"body":{"type":"string"}},"required":["target","title","body"],"additionalProperties":false}}
    ])
}
fn call(name: &str, args: &Value, repo: &Path) -> Result<Value> {
    let string = |key: &str| args[key].as_str().ok_or_else(|| anyhow!("Missing string argument: {key}"));
    match name {
        "get_project_status" => Ok(serde_json::to_value(discovery::snapshot(Some(repo)))?),
        "list_agents" => Ok(serde_json::to_value(discovery::processes().into_iter().filter(|p| p.kind == "agent").collect::<Vec<_>>())?),
        "request_human_action" | "delegate_task" => {
            let delegation = name == "delegate_task";
            let target = if delegation { Some(string("target")?) } else { None };
            let id = queue::enqueue(if delegation {"delegation"} else {"human"}, target, repo, string("title")?, string("body")?)?;
            Ok(json!({"id":id,"state":"pending","executed":false}))
        }
        _ => Err(anyhow!("Unknown tool")),
    }
}
fn response(id: Value, result: Value) -> Value { json!({"jsonrpc":"2.0","id":id,"result":result}) }
fn error(id: Value, code: i64, msg: &str) -> Value { json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":msg}}) }
fn handle(msg: Value, repo: &Path, actor: Option<&str>) -> Option<Value> {
    let id = msg.get("id")?.clone(); // notifications have no response
    let params = &msg["params"];
    Some(match msg["method"].as_str().unwrap_or("") {
        "initialize" => {
            let requested = params["protocolVersion"].as_str().unwrap_or("2024-11-05");
            let version = match requested { "2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25" => requested, _ => "2025-11-25" };
            response(id,json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"fdera","version":"0.1.0"}}))
        }
        "ping" => response(id,json!({})),
        "tools/list" => response(id,json!({"tools":actor.map(handoffs::tools).unwrap_or_else(tools)})),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let empty = json!({});
            let args = params.get("arguments").unwrap_or(&empty);
            let result = match actor {
                Some(provider) => handoffs::call(provider,repo,name,args),
                None => call(name,args,repo),
            };
            let content = match result { Ok(v) => json!({"content":[{"type":"text","text":v.to_string()}],"isError":false}), Err(e) => json!({"content":[{"type":"text","text":e.to_string()}],"isError":true}) };
            response(id,content)
        }
        _ => error(id,-32601,"Method not found"),
    })
}
pub fn serve(repo: &Path, actor: Option<&str>) -> Result<()> {
    if let Some(provider) = actor {
        anyhow::ensure!(handoffs::PROVIDERS.contains(&provider), "Unknown provider");
    }
    let repo = fdera_core::repo_root(repo)?;
    let stdin = io::stdin(); let mut stdout = io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        let reply = match serde_json::from_str::<Value>(&line) { Ok(v) => handle(v, &repo, actor), Err(_) => Some(error(Value::Null,-32700,"Parse error")) };
        if let Some(reply) = reply { writeln!(stdout,"{reply}")?; stdout.flush()?; }
    }
    Ok(())
}
/// Session-scoped MCP transport. No human-only actions are exposed here.
pub fn serve_session(repo: &Path, provider: &str, key: &str) -> Result<()> {
    let repo = fdera_core::repo_root(repo)?;
    let session = coordination::connect(provider, &repo, key)?;
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    for line in stdin.lock().lines() {
        let line=line?;
        let reply=match serde_json::from_str::<Value>(&line) {
            Ok(msg)=>handle_session(msg,&repo,&session),
            Err(_)=>Some(error(Value::Null,-32700,"Parse error")),
        };
        if let Some(reply)=reply {writeln!(stdout,"{reply}")?;stdout.flush()?;}
    }
    Ok(())
}
fn handle_session(msg:Value,repo:&Path,session:&coordination::Session)->Option<Value>{
    let id=msg.get("id")?.clone();
    match msg["method"].as_str() {
        Some("tools/list")=>Some(response(id,json!({"tools":coordination::tools()}))),
        Some("tools/call")=>{
            let p=&msg["params"];
            let empty=json!({});
            let result=coordination::call(session,p["name"].as_str().unwrap_or(""),p.get("arguments").unwrap_or(&empty));
            let content=match result {
                Ok(v)=>json!({"content":[{"type":"text","text":v.to_string()}],"isError":false}),
                Err(e)=>json!({"content":[{"type":"text","text":e.to_string()}],"isError":true}),
            };
            Some(response(id,content))
        }
        _=>handle(msg,repo,None)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn mcp_never_exposes_destructive_tools() {
        let names = tools(); let names = names.as_array().unwrap();
        assert_eq!(names.len(),4);
        assert!(!names.iter().any(|v| matches!(v["name"].as_str(),Some("stop_process" | "run_request" | "approve"))));
    }
    #[test] fn notifications_do_not_reply() { assert!(handle(json!({"jsonrpc":"2.0","method":"notifications/initialized"}),Path::new("."),None).is_none()); }
}
