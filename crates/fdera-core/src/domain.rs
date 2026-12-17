use crate::{
    coordination, queue,
    workboard::{self, Artifact, Board, Item},
};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::path::Path;

pub(crate) fn schema(c: &Connection) -> Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS fd_groups(id INTEGER PRIMARY KEY,name TEXT UNIQUE NOT NULL);
 CREATE TABLE IF NOT EXISTS fd_repos(clone INTEGER PRIMARY KEY REFERENCES wb_projects(id),group_id INTEGER REFERENCES fd_groups(id),remote_id TEXT,remote_url TEXT);
 CREATE TABLE IF NOT EXISTS fd_specs(item INTEGER PRIMARY KEY REFERENCES wb_items(id),objective TEXT NOT NULL,kind TEXT NOT NULL,done INTEGER NOT NULL DEFAULT 0);
 CREATE TABLE IF NOT EXISTS fd_edges(item INTEGER REFERENCES wb_items(id),other INTEGER REFERENCES wb_items(id),relation TEXT NOT NULL CHECK(relation IN ('parent','depends')),PRIMARY KEY(item,other,relation),CHECK(item!=other));
 CREATE UNIQUE INDEX IF NOT EXISTS fd_one_parent ON fd_edges(item) WHERE relation='parent';
 CREATE TABLE IF NOT EXISTS fd_links(item INTEGER REFERENCES wb_items(id),source TEXT NOT NULL,external TEXT NOT NULL,relation TEXT NOT NULL,confidence TEXT NOT NULL,observed_at INTEGER NOT NULL DEFAULT(unixepoch()),expires INTEGER,PRIMARY KEY(item,source,external));
 CREATE TABLE IF NOT EXISTS fd_events(id INTEGER PRIMARY KEY,item INTEGER REFERENCES wb_items(id),event TEXT NOT NULL,at TEXT DEFAULT CURRENT_TIMESTAMP);
 CREATE TABLE IF NOT EXISTS fd_artifacts(assignment INTEGER REFERENCES wb_assignments(id),event_key TEXT NOT NULL,kind TEXT NOT NULL,reference TEXT NOT NULL,at TEXT DEFAULT CURRENT_TIMESTAMP,PRIMARY KEY(assignment,event_key));")?;
    Ok(())
}
fn open() -> Result<Connection> {
    let c = queue::db()?;
    coordination::schema(&c)?;
    schema(&c)?;
    Ok(c)
}
fn project(c: &Connection, path: &Path) -> Result<i64> {
    let common = workboard::common_dir(path)?;
    c.query_row(
        "SELECT id FROM wb_projects WHERE common_dir=?",
        [common],
        |r| r.get(0),
    )
    .context("Scan the repository first")
}
pub fn group(path: &Path, name: &str) -> Result<()> {
    ensure!(
        !name.trim().is_empty() && name.len() <= 100,
        "Invalid project name"
    );
    let mut c = open()?;
    let id = project(&c, path)?;
    let tx = c.transaction()?;
    tx.execute("INSERT OR IGNORE INTO fd_groups(name) VALUES(?)", [name])?;
    tx.execute("INSERT INTO fd_repos(clone,group_id) VALUES(?,(SELECT id FROM fd_groups WHERE name=?)) ON CONFLICT(clone) DO UPDATE SET group_id=excluded.group_id",params![id,name])?;
    tx.commit()?;
    Ok(())
}
pub fn create(
    path: &Path,
    key: &str,
    kind: &str,
    stream: &str,
    title: &str,
    objective: &str,
) -> Result<i64> {
    let mut c = open()?;
    let pid = project(&c, path)?;
    create_on(&mut c, pid, key, kind, stream, title, objective)
}
fn create_on(
    c: &mut Connection,
    pid: i64,
    key: &str,
    kind: &str,
    stream: &str,
    title: &str,
    objective: &str,
) -> Result<i64> {
    ensure!(
        matches!(
            kind,
            "feature" | "bug" | "task" | "release" | "investigation"
        ) && [key, title, stream]
            .iter()
            .all(|s| !s.trim().is_empty() && s.len() <= 200)
            && objective.len() <= 4000,
        "Invalid item fields"
    );
    let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let key = format!("manual:{key}");
    let changed = tx.execute(
        "INSERT OR IGNORE INTO wb_items(project_id,item_key,title,workstream) VALUES(?,?,?,?)",
        params![pid, key, title, stream],
    )?;
    let id:i64=tx.query_row("SELECT id FROM wb_items WHERE project_id=? AND item_key=? AND title=? AND workstream=?",params![pid,key,title,stream],|r|r.get(0)).context("Key already used by a different item")?;
    if changed == 1 {
        tx.execute(
            "INSERT INTO fd_specs(item,objective,kind) VALUES(?,?,?)",
            params![id, objective, kind],
        )?;
        tx.execute(
            "INSERT INTO fd_events(item,event) VALUES(?,'Created locally')",
            [id],
        )?;
    } else {
        ensure!(
            tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM fd_specs WHERE item=? AND objective=? AND kind=?)",
                params![id, objective, kind],
                |r| r.get::<_, bool>(0)
            )?,
            "Key reused with different scope"
        );
    }
    tx.commit()?;
    Ok(id)
}
pub fn link(item: i64, relation: &str, value: &str) -> Result<()> {
    let mut c = open()?;
    link_on(&mut c, item, relation, value)
}
fn link_on(c: &mut Connection, item: i64, relation: &str, value: &str) -> Result<()> {
    let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let pid: i64 = tx.query_row("SELECT project_id FROM wb_items WHERE id=?", [item], |r| {
        r.get(0)
    })?;
    let changed = match relation {
        "parent" | "depends" | "unlink-parent" | "unlink-depends" => {
            let other = value.parse::<i64>()?;
            let rel = relation.trim_start_matches("unlink-");
            if rel != relation {
                tx.execute(
                    "DELETE FROM fd_edges WHERE item=? AND other=? AND relation=?",
                    params![item, other, rel],
                )?
            } else {
                ensure!(
                    tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM wb_items WHERE id=? AND project_id=?)",
                        params![other, pid],
                        |r| r.get::<_, bool>(0)
                    )?,
                    "Different project or missing item"
                );
                ensure!(!tx.query_row("WITH RECURSIVE chain(id) AS (SELECT ? UNION SELECT e.other FROM fd_edges e JOIN chain ON e.item=chain.id) SELECT EXISTS(SELECT 1 FROM chain WHERE id=?)",params![other,item],|r|r.get::<_,bool>(0))?,"Cyclic dependency");
                tx.execute("INSERT INTO fd_edges VALUES(?,?,?) ON CONFLICT(item,other,relation) DO NOTHING",params![item,other,rel])?
            }
        }
        "done" | "reopen" => tx.execute(
            "UPDATE fd_specs SET done=? WHERE item=? AND done!=?",
            params![relation == "done", item, relation == "done"],
        )?,
        "include" | "exclude" | "reset" => {
            ensure!(
                value.len() <= 1000
                    && value.starts_with("https://")
                    && !value.contains('@')
                    && !value.contains('?')
                    && !value.contains('#'),
                "Expected a canonical issue or PR URL"
            );
            if relation == "reset" {
                tx.execute(
                    "DELETE FROM fd_links WHERE item=? AND external=? AND source='manual'",
                    params![item, value],
                )?
            } else {
                let base: String = tx.query_row(
                    "SELECT remote_url FROM fd_repos WHERE clone=?",
                    [pid],
                    |r| r.get(0),
                )?;
                let suffix = value
                    .strip_prefix(&format!("{base}/"))
                    .context("Wrong repository")?;
                let (kind, n) = suffix.split_once('/').context("Invalid link")?;
                ensure!(
                    matches!(kind, "issues" | "pull") && n.parse::<u64>()? > 0,
                    "Invalid artifact"
                );
                tx.execute("INSERT INTO fd_links(item,source,external,relation,confidence) VALUES(?,'manual',?,?,'human') ON CONFLICT(item,source,external) DO UPDATE SET relation=excluded.relation,observed_at=unixepoch() WHERE relation!=excluded.relation",params![item,value,relation])?
            }
        }
        _ => anyhow::bail!("Unknown relationship"),
    };
    if changed > 0 {
        tx.execute(
            "INSERT INTO fd_events(item,event) VALUES(?,?)",
            params![item, format!("{relation} {value}")],
        )?;
    }
    tx.commit()?;
    Ok(())
}
#[derive(Serialize, Default, Clone, Debug, serde::Deserialize)]
pub struct Evidence {
    pub objective: String,
    pub group: Option<String>,
    pub dependencies: Vec<String>,
    pub participants: Vec<String>,
    pub blockers: Vec<String>,
    pub pending: i64,
    pub timeline: Vec<String>,
}
pub(crate) fn enrich(c: &Connection, board: &mut Board, paths: &[String]) -> Result<()> {
    let mut st=c.prepare("SELECT i.id,p.path,i.title,i.workstream,d.kind,d.done FROM fd_specs d JOIN wb_items i ON i.id=d.item JOIN wb_projects p ON p.id=i.project_id")?;
    for r in st.query_map([], |r| {
        Ok((
            r.get(0)?,
            r.get::<_, String>(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, bool>(5)?,
        ))
    })? {
        let (id, project, title, workstream, kind, done) = r?;
        if paths.contains(&project) {
            board.items.push(Item {
                id,
                project,
                title,
                workstream,
                stage: if done { "Completed" } else { "Planned" }.into(),
                next_action: format!("Local {kind}"),
                artifacts: vec![],
                observed_agents: vec![],
                worktrees: vec![],
                stale: false,
                evidence: Default::default(),
            });
        }
    }
    let idx: std::collections::HashMap<_, _> = board
        .items
        .iter()
        .flat_map(|i| {
            i.artifacts
                .iter()
                .map(move |a| ((i.project.clone(), a.url.clone()), a.clone()))
        })
        .collect();
    let tx = c.unchecked_transaction()?;
    let mut links =
        tx.prepare("SELECT external,relation FROM fd_links WHERE item=? AND source='manual'")?;
    let mut observed=tx.prepare("INSERT INTO fd_links(item,source,external,relation,confidence,expires) VALUES(?,'github',?,'observed','provider',unixepoch()+300) ON CONFLICT(item,source,external) DO UPDATE SET observed_at=unixepoch(),expires=unixepoch()+300")?;
    for i in &mut board.items {
        if !i.stale {
            for a in &i.artifacts {
                observed.execute(params![i.id, a.url])?;
            }
        }
        for link in links.query_map([i.id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })? {
            let (url, rel) = link?;
            i.artifacts.retain(|a| a.url != url);
            if rel == "include" {
                if let Some(a) = idx.get(&(i.project.clone(), url.clone())) {
                    i.artifacts.push(a.clone())
                } else {
                    i.artifacts.push(Artifact {
                        checks: vec![],
                        revision: String::new(),
                        number: 0,
                        title: "Manual link".into(),
                        url,
                        kind: "Reference".into(),
                        state: "Unverified".into(),
                    });
                }
            }
            i.stale = true;
            i.stage = "Manual scope".into();
            i.next_action = "Verify manually adjusted links and checks".into();
            i.worktrees.clear();
            i.observed_agents.clear();
        }
    }
    drop(links);
    drop(observed);
    let by_id: std::collections::HashMap<_, _> = board
        .items
        .iter()
        .enumerate()
        .map(|(n, i)| (i.id, n))
        .collect();
    for (sql,kind) in [
 ("SELECT i.id,g.name FROM wb_items i JOIN fd_repos r ON r.clone=i.project_id JOIN fd_groups g ON g.id=r.group_id",0),
 ("SELECT item,objective FROM fd_specs",1),
 ("SELECT e.item,e.relation||' #'||e.other||' '||i.title||CASE WHEN d.done=1 THEN ' (done)' ELSE ' (unresolved)' END FROM fd_edges e JOIN wb_items i ON e.other=i.id LEFT JOIN fd_specs d ON d.item=e.other",2),
 ("SELECT a.item_id,s.label||' / '||a.role||' / '||a.state||CASE WHEN unixepoch()-unixepoch(s.last_seen)>120 THEN ' (stale)' ELSE '' END||' '||a.summary FROM wb_assignments a JOIN wb_sessions s ON a.session_id=s.id WHERE a.state!='completed'",3),
 ("SELECT x.work_item_id,CAST(count(*) AS TEXT) FROM wb_request_context x JOIN requests r ON r.id=x.request_id WHERE r.state='pending' GROUP BY x.work_item_id",4),
 ("SELECT a.item_id,e.at||' UTC / '||e.kind||' / '||e.reference FROM fd_artifacts e JOIN wb_assignments a ON a.id=e.assignment ORDER BY e.rowid DESC",5),
 ("SELECT item,at||' UTC / '||event FROM fd_events ORDER BY id DESC",5)]{
 let mut stmt=tx.prepare(sql)?;
 for row in stmt.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?)))?{
 let (id,v)=row?;let Some(&n)=by_id.get(&id) else{continue};let e=&mut board.items[n].evidence;
 match kind{0=>e.group=Some(v),1=>e.objective=v,2=>{if v.starts_with("depends ")&&v.ends_with("(unresolved)"){e.blockers.push(v.clone())}e.dependencies.push(v)},3=>{if v.contains(" / blocked"){e.blockers.push(v.clone())}e.participants.push(v)},4=>e.pending=v.parse()?,_=>if e.timeline.len()<20{e.timeline.push(v)}}
 }}
    tx.commit()?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_scope_and_corrections() -> Result<()> {
        let mut c = Connection::open_in_memory()?;
        workboard::schema(&c)?;
        schema(&c)?;
        schema(&c)?;
        c.execute_batch("INSERT INTO wb_projects VALUES(1,'x','x'),(2,'y','y');INSERT INTO fd_repos(clone,remote_url) VALUES(1,'https://github.com/a/b');")?;
        let new = |c: &mut Connection, pid, key| create_on(c, pid, key, "task", "a", "b", "c");
        let a = new(&mut c, 1, "a")?;
        assert_eq!(a, new(&mut c, 1, "a")?);
        let b = new(&mut c, 1, "b")?;
        let other = new(&mut c, 2, "a")?;
        assert!(link_on(&mut c, a, "depends", &other.to_string()).is_err());
        link_on(&mut c, a, "depends", &b.to_string())?;
        assert!(link_on(&mut c, b, "parent", &a.to_string()).is_err());
        let url = "https://github.com/a/b/issues/4";
        link_on(&mut c, a, "include", url)?;
        link_on(&mut c, a, "exclude", url)?;
        assert_eq!(
            c.query_row("SELECT relation FROM fd_links", [], |r| r
                .get::<_, String>(0))?,
            "exclude"
        );
        Ok(())
    }
}
