//! Best-effort local history. No transcript bodies, prompts or credentials.
use crate::projects::Inventory;
use rusqlite::{Connection, OpenFlags};
use std::{
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(serde::Serialize)]
pub struct Row {
    pub app: &'static str,
    pub title: String,
    pub paths: Vec<String>,
    pub id: String,
    pub time: i64,
    pub signal: String,
}
pub const APPS: [&str; 3] = ["Antigravity", "Claude", "GPT / Codex"];
fn norm(s: &str) -> String {
    s.trim_start_matches(r"\\?\")
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}
fn uri(s: &str) -> String {
    let s = s.strip_prefix("file:///").unwrap_or(s);
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if let Some(n) = s
                .get(i + 1..i + 3)
                .and_then(|s| u8::from_str_radix(s, 16).ok())
            {
                out.push(n);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1
    }
    String::from_utf8_lossy(&out).into_owned()
}
pub fn matches(inv: &Inventory, selected: Option<&str>, path: &str) -> bool {
    let Some(root) = selected else { return true };
    let p = norm(path);
    let inside = |r: &str| {
        let r = norm(r);
        !r.is_empty() && (p == r || p.starts_with(&format!("{r}/")))
    };
    inside(root)
        || inv
            .projects
            .iter()
            .find(|g| g.path == root)
            .is_some_and(|g| {
                g.trees
                    .iter()
                    .filter_map(|t| t["worktree"].as_str())
                    .any(inside)
            })
}
pub fn age(t: i64) -> String {
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
        - t;
    match n {
        ..=59 => "Just now".into(),
        60..=3599 => format!("{}m ago", n / 60),
        3600..=86399 => format!("{}h ago", n / 3600),
        _ => format!("{}d ago", n / 86400),
    }
}
fn read(db: &Path, app: &'static str, sql: &str) -> rusqlite::Result<Vec<Row>> {
    let c = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_URI,
    )?;
    c.busy_timeout(std::time::Duration::from_millis(300))?;
    c.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
    let mut st = c.prepare(sql)?;
    let rows = st.query_map([], |r| {
        let raw: String = r.get(2)?;
        let paths = if app == APPS[0] {
            serde_json::from_str::<Vec<String>>(&raw)
                .unwrap_or_default()
                .iter()
                .map(|p| uri(p))
                .collect()
        } else {
            vec![raw]
        };
        Ok(Row {
            app,
            id: r.get(0)?,
            title: r.get(1)?,
            paths,
            time: r.get(3)?,
            signal: r.get(4)?,
        })
    })?;
    rows.collect()
}
pub fn scan() -> (Vec<Row>, Vec<String>) {
    let Some(home) = dirs::home_dir() else {
        return (vec![], vec!["Home folder unavailable".into()]);
    };
    let mut rows = vec![];
    let mut issues = vec![];
    for (app,path,sql) in [
 (APPS[0],".gemini/antigravity/conversation_summaries.db","SELECT conversation_id,substr(title,1,160),workspace_uris,unixepoch(last_modified_time),CASE WHEN killed THEN 'Stopped' WHEN status='CASCADE_RUN_STATUS_RUNNING' AND unixepoch()-unixepoch(last_modified_time) BETWEEN 0 AND 120 THEN 'Running (reported)' WHEN status='CASCADE_RUN_STATUS_IDLE' THEN 'Last reported idle' ELSE 'History' END FROM conversation_summaries WHERE nesting_depth=0 ORDER BY last_modified_time DESC LIMIT 150"),
 (APPS[2],".codex/state_5.sqlite","SELECT id,substr(title,1,160),cwd,updated_at,'History' FROM threads WHERE archived=0 AND source NOT LIKE '%subagent%' ORDER BY updated_at DESC LIMIT 150")]{
 let db=home.join(path);
 let mut result=read(&db,app,sql);
 // A checkpointed SQLite database may require a writable directory to create
 // WAL sidecars. Only accept a stable, checkpointed snapshot in this case.
 if result.is_err() && app==APPS[0] {
     let wal=db.with_extension("db-wal");
     let modified=||fs::metadata(&db).and_then(|m|m.modified()).ok();
     let before=modified();
     if before.is_some() && matches!(wal.try_exists(),Ok(false)) {
         let name=db.to_string_lossy().replace('\\',"/").replace('%',"%25").replace('#',"%23").replace('?',"%3F");
         let url=format!("file:/{name}?immutable=1");
         let snapshot=read(Path::new(&url),app,sql);
         if modified()==before && matches!(wal.try_exists(),Ok(false)){result=snapshot;}
     }
 }
 match result{Ok(mut v)=>rows.append(&mut v),Err(e)=>issues.push(format!("{app} local index unavailable ({e})"))}
 }
    let mut records = std::collections::HashMap::new();
    let system = sysinfo::System::new_all();
    for entry in fs::read_dir(home.join(".claude/sessions"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let p = entry.path();
        if p.extension().is_none_or(|e| e != "json")
            || !entry.file_type().is_ok_and(|t| t.is_file())
            || !entry.metadata().is_ok_and(|m| m.len() < 65536)
        {
            continue;
        }
        let Some(row) = fs::read(&p)
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        else {
            continue;
        };
        let Some(key) = row["sessionId"].as_str() else {
            continue;
        };
        let name = row["name"]
            .as_str()
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let mut signal = "History";
        if let (Some(pid), Some(start)) = (row["pid"].as_u64(), row["procStart"].as_u64()) {
            if let Some(proc) = system.process(sysinfo::Pid::from_u32(pid as u32)) {
                let epoch = (start / 10_000_000).saturating_sub(11644473600);
                if proc.start_time() == epoch
                    && proc
                        .name()
                        .to_string_lossy()
                        .eq_ignore_ascii_case("claude.exe")
                {
                    signal = "Session process present";
                }
            }
        }
        records.insert(
            key.to_owned(),
            (name.chars().take(160).collect::<String>(), signal),
        );
    }
    let claude = home.join(".claude/projects");
    match fs::read_dir(claude) {
        Err(_) => issues.push("Claude Code local project history unavailable".into()),
        Ok(dirs) => {
            for dir in dirs
                .flatten()
                .filter(|d| d.file_type().is_ok_and(|t| t.is_dir()))
            {
                let folder = dir.file_name().to_string_lossy().into_owned();
                let path = folder.replacen("--", ":/", 1);
                for f in fs::read_dir(dir.path()).into_iter().flatten().flatten() {
                    let p = f.path();
                    if p.extension().is_none_or(|e| e != "jsonl")
                        || !f.file_type().is_ok_and(|t| t.is_file())
                    {
                        continue;
                    }
                    let id = p.file_stem().unwrap().to_string_lossy().into_owned();
                    if id.len() != 36 {
                        continue;
                    }
                    let Ok(t) = f.metadata().and_then(|m| m.modified()) else {
                        continue;
                    };
                    let (name, signal) = records.remove(&id).unwrap_or((String::new(), "History"));
                    rows.push(Row {
                        app: APPS[1],
                        signal: signal.into(),
                        title: if name.is_empty() {
                            format!("Claude Code · {}", id.chars().take(8).collect::<String>())
                        } else {
                            name
                        },
                        id,
                        paths: vec![path.clone()],
                        time: t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64,
                    });
                }
            }
        }
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.time));
    let mut count = 0;
    rows.retain(|r| {
        if r.app == APPS[1] {
            count += 1;
            count <= 150
        } else {
            true
        }
    });
    // Join only explicitly declared provider/session keys in the matching repository.
    if let Ok(c) = crate::queue::db() {
        if let Ok(mut st)=c.prepare("SELECT provider,session_key,path,unixepoch()-unixepoch(last_seen) BETWEEN 0 AND 120 FROM wb_sessions JOIN wb_projects ON wb_projects.id=project_id"){
            if let Ok(entries)=st.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,bool>(3)?))){
                for (provider,key,path,fresh) in entries.flatten(){
                    let app=match provider.as_str(){"codex"|"chatgpt"=>APPS[2],"antigravity"=>APPS[0],"claude"=>APPS[1],_=>continue};
                    for row in rows.iter_mut().filter(|r|r.app==app&&r.id==key&&r.in_scope(&Inventory::default(),Some(&path))){
                        row.signal=if fresh{"Fdera connected"}else{"Heartbeat stale"}.into();
                    }
                }
            }
        }
    }
    (rows, issues)
}
impl Row {
    pub fn in_scope(&self, inv: &Inventory, selected: Option<&str>) -> bool {
        let Some(root) = selected else { return true };
        if self.app != APPS[1] {
            return self.paths.iter().any(|p| matches(inv, selected, p));
        }
        let key = |p: &str| norm(p).replace(['/', '.'], "-");
        inv.projects
            .iter()
            .filter(|g| g.path == root)
            .flat_map(|g| g.trees.iter().filter_map(|t| t["worktree"].as_str()))
            .chain([root])
            .any(|p| {
                self.paths
                    .iter()
                    .any(|s| norm(s).replace('/', "-") == key(p))
            })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope() {
        let inv = Inventory {
            projects: vec![crate::projects::Project {
                path: "C:/proj".into(),
                trees: vec![serde_json::json!({"worktree":"C:/other"})],
            }],
            errors: vec![],
        };
        assert!(matches(&inv, Some("C:/proj"), r"\\?\C:\OTHER\src"));
        assert!(!matches(&inv, Some("C:/proj"), "C:/project"));
        assert!(matches(&inv, None, ""));
        assert_eq!(uri("file:///c%3A/My%20Repo"), "c:/My Repo");
    }
}
#[test]
#[ignore = "local smoke check reads provider metadata only"]
fn local_metadata() {
    let (rows, issues) = scan();
    for app in APPS {
        println!("{app} {}", rows.iter().filter(|r| r.app == app).count());
    }
    println!("{issues:?}");
    assert!(rows.windows(2).all(|r| r[0].time >= r[1].time));
}
