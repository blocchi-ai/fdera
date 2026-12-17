use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::{path::{Path, PathBuf}, process::{Command, Stdio}, time::Duration};

#[derive(Debug, Serialize)]
pub struct Request {
    pub id: i64,
    pub kind: String,
    pub target: Option<String>,
    pub repo: String,
    pub title: String,
    pub body: String,
    pub state: String,
    pub created_at: String,
    pub sender: Option<String>,
    pub result: Option<String>,
    pub deferred: bool,
}

pub(crate) fn db() -> Result<Connection> {
    let dir = if let Some(dir) = std::env::var_os("FDERA_DATA_DIR") {
        PathBuf::from(dir)
    } else {
        dirs::data_local_dir().context("No local data directory")?.join("Fdera")
    };
    std::fs::create_dir_all(&dir)?;
    let conn = Connection::open(dir.join("state.sqlite3"))?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.execute_batch("PRAGMA journal_mode=WAL;
        CREATE TABLE IF NOT EXISTS requests (
          id INTEGER PRIMARY KEY, kind TEXT NOT NULL, target TEXT, repo TEXT NOT NULL,
          title TEXT NOT NULL, body TEXT NOT NULL, state TEXT NOT NULL DEFAULT 'pending',
          created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        CREATE TABLE IF NOT EXISTS handoffs (
          id INTEGER PRIMARY KEY REFERENCES requests(id), sender TEXT NOT NULL, result TEXT
        );")?;
    conn.execute_batch("CREATE TABLE IF NOT EXISTS fd_audit(seq INTEGER PRIMARY KEY,request_id INTEGER NOT NULL REFERENCES requests(id),state TEXT NOT NULL,at TEXT DEFAULT CURRENT_TIMESTAMP);
    CREATE INDEX IF NOT EXISTS fd_audit_lookup ON fd_audit(request_id,seq);
    CREATE TABLE IF NOT EXISTS fd_defer(request_id INTEGER PRIMARY KEY REFERENCES requests(id),until INTEGER NOT NULL);
    CREATE TRIGGER IF NOT EXISTS fd_created AFTER INSERT ON requests BEGIN INSERT INTO fd_audit(request_id,state) VALUES(NEW.id,NEW.state);END;
    CREATE TRIGGER IF NOT EXISTS fd_decided AFTER UPDATE OF state ON requests WHEN NEW.state!=OLD.state BEGIN INSERT INTO fd_audit(request_id,state) VALUES(NEW.id,NEW.state);END;")?;
    Ok(conn)
}

pub fn enqueue(kind: &str, target: Option<&str>, repo: &Path, title: &str, body: &str) -> Result<i64> {
    if !matches!((kind, target), ("human", None) | ("delegation", Some("claude" | "codex"))) { bail!("Unsupported request type or provider"); }
    if title.trim().is_empty() || title.len() > 200 || body.trim().is_empty() || body.len() > 32_000 { bail!("Invalid title or body length"); }
    let root = crate::repo_root(repo)?;
    let conn = db()?;
    conn.execute("INSERT INTO requests(kind,target,repo,title,body) VALUES (?1,?2,?3,?4,?5)", params![kind,target,root.to_string_lossy(),title,body])?;
    Ok(conn.last_insert_rowid())
}

pub fn list() -> Result<Vec<Request>> {
    let conn = db()?;
    crate::checks::expire(&conn)?;
    let mut stmt = conn.prepare("SELECT id,kind,target,repo,title,body,state,created_at,sender,result,EXISTS(SELECT 1 FROM fd_defer WHERE request_id=requests.id AND until>unixepoch() AND requests.state='pending') AS deferred
        FROM requests LEFT JOIN handoffs USING(id) ORDER BY deferred,state='pending' DESC,id DESC")?;
    let rows = stmt.query_map([], |r| Ok(Request {
        id:r.get(0)?,kind:r.get(1)?,target:r.get(2)?,repo:r.get(3)?,title:r.get(4)?,
        body:r.get(5)?,state:r.get(6)?,created_at:r.get(7)?,sender:r.get(8)?,result:r.get(9)?,deferred:r.get(10)?
    }))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn decide(id: i64, approve: bool) -> Result<()> {
    let conn = db()?;
    crate::checks::expire(&conn)?;
    let state = if approve { "approved" } else { "rejected" };
    if conn.execute("UPDATE requests SET state=?1 WHERE id=?2 AND state='pending' AND NOT(kind='session_question' AND ?1='approved')", params![state,id])? != 1 { bail!("Request is missing or no longer pending"); }
    Ok(())
}


pub fn audit(id:i64)->Result<String>{
 let c=db()?;
 let mut q=c.prepare("SELECT at||' UTC  '||state FROM fd_audit WHERE request_id=? ORDER BY seq DESC LIMIT 16")?;
 let lines=q.query_map([id],|r|r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
 Ok(lines.join("\n"))
}
pub fn defer(id:i64)->Result<()>{
 let c=db()?;
 if c.execute("INSERT INTO fd_defer(request_id,until) SELECT id,unixepoch()+3600 FROM requests WHERE id=? AND state='pending' AND kind NOT IN ('deployment','validation') ON CONFLICT(request_id) DO UPDATE SET until=excluded.until",[id])?!=1{bail!("Only pending non-deployment requests may be deferred")}
 c.execute("INSERT INTO fd_audit(request_id,state) VALUES(?,'deferred for one hour')",[id])?;
 Ok(())
}
pub fn decide_batch(ids:&[i64],approve:bool)->Result<()>{
 let mut c=db()?;batch(&mut c,ids,approve)
}
fn batch(c:&mut Connection,ids:&[i64],approve:bool)->Result<()>{
 if ids.is_empty()||ids.len()>20{bail!("Select 1–20 informational requests")}
 let tx=c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
 for id in ids{
    if tx.execute("UPDATE requests SET state=? WHERE id=? AND kind='human' AND target IS NULL AND state='pending' AND NOT EXISTS(SELECT 1 FROM handoffs WHERE id=?)",params![if approve{"approved"}else{"rejected"},id,id])?!=1{bail!("Batch cancelled: stale or actionable request")}
 }
 tx.commit()?;Ok(())
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn atomic_decisions()->Result<()>{
    let mut c=Connection::open_in_memory()?;
    c.execute_batch("CREATE TABLE requests(id INTEGER PRIMARY KEY,kind TEXT,target TEXT,state TEXT);CREATE TABLE handoffs(id INTEGER);INSERT INTO requests VALUES(1,'human',NULL,'pending'),(2,'delegation','claude','pending');")?;
    assert!(batch(&mut c,&[1,2],true).is_err());
    batch(&mut c,&[1],false)?;
    assert!(batch(&mut c,&[1],true).is_err());Ok(())
 }
}

fn agent_command(provider: &str) -> Result<Command> {
    let key = match provider { "claude" => "FDERA_CLAUDE_BIN", "codex" => "FDERA_CODEX_BIN", _ => bail!("Unknown provider") };
    if let Some(path) = std::env::var_os(key) {
        let path = PathBuf::from(path).canonicalize()?;
        if cfg!(windows) && path.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("exe")) != Some(true) { bail!("Use a native .exe, not a batch shim"); }
        return Ok(Command::new(path));
    }
    Ok(crate::command(provider))
}

/// Deliberately available only from the human-operated CLI. MCP cannot approve or execute.
/// Uses a new session with the provider's ordinary permissions, never bypass flags.
pub fn run_approved(id: i64) -> Result<()> {
    let conn = db()?;
    let (provider, repo, title, body): (String,String,String,String) = conn.query_row(
        "SELECT target,repo,title,body FROM requests WHERE id=?1 AND kind='delegation' AND state='approved'", [id],
        |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).context("No approved delegation with that ID")?;
    let repo = crate::repo_root(Path::new(&repo))?;
    let mut cmd = agent_command(&provider)?;
    let prompt = format!("Fdera approved task: {title}\n\n{body}\n\nFollow the repository's instructions and do not bypass permissions.");
    if provider == "claude" { cmd.args(["-p", &prompt]); } else { cmd.args(["exec", "--sandbox", "read-only", &prompt]); }
    if conn.execute("UPDATE requests SET state='running' WHERE id=?1 AND state='approved'", [id])? != 1 { bail!("Request was already claimed"); }
    let result = cmd.current_dir(repo).stdin(Stdio::null()).stdout(Stdio::inherit()).stderr(Stdio::inherit()).status();
    let state = match &result { Ok(s) if s.success() => "completed", _ => "failed" };
    conn.execute("UPDATE requests SET state=?1 WHERE id=?2 AND state='running'", params![state,id])?;
    if result?.success() { Ok(()) } else { bail!("Provider failed; see terminal output") }
}
