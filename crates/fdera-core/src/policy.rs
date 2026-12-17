//! Human-configured project policies and guarded, non-production workflow dispatch.
//! Local same-user SQLite is not a privilege boundary. No MCP dispatch/approval tools.
use crate::{capture, queue, release, workboard};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeSet,path::Path};

#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub struct RequiredCheck { pub name:String,pub app:String }
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub environment:String,
    pub branch:String,
    pub workflow_id:u64,
    pub workflow_file:String,
    pub workflow_blob_sha:String,
    pub required_checks:Vec<RequiredCheck>,
    /// Human attestation: workflow enforces expected_sha before side effects,
    /// uses the fixed environment, and records fdera_request_id in run-name.
    pub reviewed_workflow_contract:bool,
}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub version:u32,
    #[serde(default)]pub validation:Option<crate::checks::Validation>,
    #[serde(default)]pub protected_branches:Vec<String>,
    #[serde(default)]pub protected_worktree_names:Vec<String>,
    #[serde(default)]pub deployments:Vec<Recipe>,
}
pub(crate) fn name(s:&str)->bool {
    !s.is_empty()&&s.len()<=100&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))&&!s.starts_with('-')&&!s.contains("..")
}
fn validate(p:&Policy)->Result<()>{
    if let Some(v)=&p.validation{v.validate()?;ensure!(!p.deployments.iter().any(|r|r.workflow_id==v.workflow_id||r.workflow_file==v.workflow_file),"Test workflow cannot be a deployment recipe");}
    ensure!(p.version==1,"Unsupported policy version");
    ensure!(p.protected_branches.len()<=100&&p.protected_worktree_names.len()<=100,"Too many protection entries");
    ensure!(p.protected_branches.iter().all(|s|!s.trim().is_empty()&&s.len()<=200&&!s.contains('\0')),"Invalid protected branch");
    ensure!(p.protected_worktree_names.iter().all(|s|name(s)),"Invalid protected worktree name");
    let mut envs=BTreeSet::new();
    for r in &p.deployments {
        ensure!(matches!(r.environment.as_str(),"test"|"staging"),"Production and custom environments are disabled in this preview");
        ensure!(envs.insert(&r.environment),"Duplicate environment");
        ensure!(name(&r.branch)&&!matches!(r.branch.to_ascii_lowercase().as_str(),"main"|"master"|"prod"|"production"),"Only explicit non-production simple branch names are supported");
        ensure!(r.workflow_id>0&&name(&r.workflow_file)&&(r.workflow_file.ends_with(".yml")||r.workflow_file.ends_with(".yaml"))&&release::sha(&r.workflow_blob_sha),"Invalid pinned workflow");
        ensure!(r.reviewed_workflow_contract,"Workflow contract must be reviewed and explicitly attested");
        ensure!(!r.required_checks.is_empty()&&r.required_checks.len()<=30,"Configure at least one required check");
        let mut keys=BTreeSet::new();
        for c in &r.required_checks {
            ensure!(!c.name.trim().is_empty()&&c.name.len()<=200&&!c.name.contains('\0')&&name(&c.app),"Invalid required check");
            ensure!(keys.insert((&c.name,&c.app)),"Duplicate required check");
        }
    }
    Ok(())
}
fn schema(c:&Connection)->Result<()>{
    workboard::schema(c)?;
    c.execute_batch("CREATE TABLE IF NOT EXISTS wb_policies(
      common_dir TEXT PRIMARY KEY, repository_id TEXT NOT NULL, repository TEXT NOT NULL,
      revision INTEGER NOT NULL, policy TEXT NOT NULL, updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
      CREATE TABLE IF NOT EXISTS wb_deployments(
      request_id INTEGER PRIMARY KEY REFERENCES requests(id), common_dir TEXT NOT NULL,
      repository_id TEXT NOT NULL, repository TEXT NOT NULL, policy_revision INTEGER NOT NULL,
      environment TEXT NOT NULL, branch TEXT NOT NULL, candidate_sha TEXT NOT NULL,
      recipe TEXT NOT NULL, correlation_token TEXT NOT NULL UNIQUE, expires_at INTEGER NOT NULL, dispatch_state TEXT NOT NULL DEFAULT 'not_dispatched',
      run_id INTEGER, run_status TEXT, run_conclusion TEXT, updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
      CREATE INDEX IF NOT EXISTS wb_deployments_target ON wb_deployments(common_dir,environment,candidate_sha);
    ")?;
    Ok(())
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct Config {
    pub repository_id:String,pub repository:String,pub revision:i64,pub policy:Policy
}
fn load(c:&Connection,common:&str)->Result<Option<Config>>{
    let row:Option<(String,String,i64,String)>=c.query_row("SELECT repository_id,repository,revision,policy FROM wb_policies WHERE common_dir=?",[common],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
    row.map(|(repository_id,repository,revision,payload)|->Result<Config>{
        let policy=serde_json::from_str(&payload)?;validate(&policy)?;
        Ok(Config{repository_id,repository,revision,policy})
    }).transpose()
}
pub(crate) fn identity(repo:&Path)->Result<(release::Remote,String,String)>{
    let r=release::remote(repo)?;
    let raw=capture("gh",&["api","--hostname",&r.host,"--method","GET",&format!("repos/{}",r.name)],Some(repo))?;
    let v:Value=serde_json::from_str(&raw)?;
    ensure!(release::field(&v,"full_name")==r.name,"GitHub repository identity mismatch");
    let id=v["id"].as_u64().filter(|i|*i>0).context("Missing immutable GitHub repository ID")?;
    Ok((r,format!("{id}"),workboard::common_dir(repo)?))
}
fn store(c:&mut Connection,common:&str,id:&str,repository:&str,p:&Policy)->Result<i64>{
    validate(p)?;
    let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute("INSERT INTO wb_policies(common_dir,repository_id,repository,revision,policy)
      VALUES (?,?,?,1,?) ON CONFLICT(common_dir) DO UPDATE SET repository_id=excluded.repository_id,
      repository=excluded.repository,revision=wb_policies.revision+1,policy=excluded.policy,updated_at=CURRENT_TIMESTAMP",
      params![common,id,repository,serde_json::to_string(p)?])?;
    let rev=tx.query_row("SELECT revision FROM wb_policies WHERE common_dir=?",[common],|r|r.get(0))?;
    tx.commit()?;Ok(rev)
}
/// Import only from an explicitly selected local file. Never read policy from an agent checkout automatically.
pub fn import(repo:&Path,file:&Path)->Result<i64>{
    let bytes=std::fs::read(file)?;
    ensure!(bytes.len()<=128*1024,"Policy file too large");
    let p:Policy=serde_json::from_slice(&bytes)?;validate(&p)?;
    let repo=crate::repo_root(repo)?;
    let (r,id,common)=identity(&repo)?;
    let mut c=queue::db()?;schema(&c)?;
    store(&mut c,&common,&id,&format!("{}/{}",r.host,r.name),&p)
}
pub fn show(repo:&Path)->Result<Option<Config>>{
    let common=workboard::common_dir(repo)?;
    let c=queue::db()?;schema(&c)?;load(&c,&common)
}
/// Additional cleanup exclusions. Missing configuration does not grant deletion.
pub fn protected(repo:&Path,branch:&str,checkout:&Path)->Result<bool>{
    let Some(config)=show(repo)? else{return Ok(false);};
    if config.policy.protected_branches.iter().any(|b|b==branch){return Ok(true);}
    let path_name=checkout.file_name().and_then(|s|s.to_str()).unwrap_or("");
    Ok(config.policy.protected_worktree_names.iter().any(|n| {
        if cfg!(windows){n.eq_ignore_ascii_case(path_name)}else{n==path_name}
    }))
}
#[derive(Debug,Clone,Serialize,Deserialize)]
pub struct Preflight {
    pub repository:String,pub repository_id:String,pub policy_revision:i64,
    pub recipe:Recipe,pub candidate_sha:String,pub blockers:Vec<String>,
    #[serde(default)] pub impact:String
}
fn check_blockers(recipe:&Recipe,checks:&Value)->Vec<String>{
    let mut blockers=Vec::new();
    let Some(rows)=checks["check_runs"].as_array()else{return vec!["Check runs unavailable".into()];};
    if checks["total_count"].as_u64()!=Some(rows.len() as u64){blockers.push("Partial check-run evidence".into());}
    for required in &recipe.required_checks {
        let matches=rows.iter().filter(|r|release::field(r,"name")==required.name&&release::field(&r["app"],"slug")==required.app).collect::<Vec<_>>();
        if matches.len()!=1||release::field(matches[0],"status")!="completed"||release::field(matches[0],"conclusion")!="success"{
            blockers.push(format!("Required check {} ({}) missing, ambiguous or not successful",required.name,required.app));
        }
    }
    blockers
}
fn diff_summary(v:&Value)->Result<String>{
    let files=v["files"].as_array().context("No comparison file list")?;
    let mut migrations=vec![];let mut packages=vec![];
    for f in files{
        for p in ["filename","previous_filename"].iter().filter_map(|key|f[*key].as_str()){
            let s=p.to_lowercase();
            if s.contains("migration")||s.ends_with(".sql")||s.contains("schema."){migrations.push(p);}
            if ["package.json","lock.json","cargo.lock","cargo.toml","requirements.txt","pyproject.toml","pnpm-lock.yaml","yarn.lock","go.mod","pom.xml"].iter().any(|x|s.ends_with(x)){packages.push(p);}
        }
    }
    Ok(format!("{} files{} · {} migration/schema hints: {} · {} dependency hints: {}. Filename heuristics only.",files.len(),if files.len()>=300{" (possibly truncated)"}else{""},migrations.len(),migrations.into_iter().take(5).collect::<Vec<_>>().join(", "),packages.len(),packages.into_iter().take(5).collect::<Vec<_>>().join(", ")))
}
fn impact(repo:&Path,r:&release::Remote,env:&str,sha:&str)->String{
    let d=release::deployment(repo,r,env);
    let Some(base)=d.latest_record_sha else{return "Deployment baseline unavailable; migration and dependency impact unknown.".into()};
    if d.latest_record_status.as_deref()!=Some("success"){return format!("Latest deployment record {base} has no successful status. Baseline unknown.");}
    if base==sha{return format!("Latest successful deployment record matches {sha}. Runtime health unknown.")}
    let changes=release::get(repo,r,&format!("compare/{base}...{sha}")).and_then(|v|diff_summary(&v)).unwrap_or_else(|_|"Comparison unavailable; migration and dependency impact unknown.".into());
    format!("Latest successful record {base} → {sha}. {changes} Runtime health unknown.")
}
fn preflight_with(repo:&Path,r:&release::Remote,id:&str,config:&Config,environment:&str)->Result<Preflight>{
    ensure!(config.repository_id==id&&config.repository==format!("{}/{}",r.host,r.name),"Policy is bound to a different repository; import it explicitly");
    let recipe=config.policy.deployments.iter().find(|p|p.environment==environment).context("No enabled recipe for this environment")?.clone();
    let branch=release::get(repo,r,&format!("branches/{}",recipe.branch))?;
    let candidate=release::field(&branch["commit"],"sha").to_owned();
    ensure!(release::sha(&candidate),"Candidate SHA unavailable");
    let mut blockers=Vec::new();
    let workflow=release::get(repo,r,&format!("actions/workflows/{}",recipe.workflow_id))?;
    let path=format!(".github/workflows/{}",recipe.workflow_file);
    if workflow["id"].as_u64()!=Some(recipe.workflow_id)||release::field(&workflow,"path")!=path||release::field(&workflow,"state")!="active" {
        blockers.push("Workflow ID, path or state differs from configured recipe".into());
    }
    let file=release::get(repo,r,&format!("contents/{path}?ref={candidate}"))?;
    if !release::field(&file,"sha").eq_ignore_ascii_case(&recipe.workflow_blob_sha)||release::field(&file,"type")!="file" {
        blockers.push("Candidate workflow differs from reviewed blob; re-review and import a new policy".into());
    }
    let checks=release::get(repo,r,&format!("commits/{candidate}/check-runs?filter=latest&per_page=100"))?;
    blockers.extend(check_blockers(&recipe,&checks));
    let impact=impact(repo,r,environment,&candidate);
    Ok(Preflight{impact,repository:config.repository.clone(),repository_id:id.into(),policy_revision:config.revision,recipe,candidate_sha:candidate,blockers})
}
pub fn preflight(repo:&Path,environment:&str)->Result<Preflight>{
    let repo=crate::repo_root(repo)?;
    let (r,id,common)=identity(&repo)?;
    let c=queue::db()?;schema(&c)?;
    let config=load(&c,&common)?.context("No local policy imported; deploy disabled")?;
    preflight_with(&repo,&r,&id,&config,environment)
}
fn queue_on(c:&mut Connection,common:&str,repo:&str,p:&Preflight)->Result<i64>{
    ensure!(p.blockers.is_empty(),"Preflight blocked: {}",p.blockers.join("; "));
    let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let config=load(&tx,common)?.context("Policy removed")?;
    ensure!(config.revision==p.policy_revision&&config.repository_id==p.repository_id&&config.repository==p.repository&&config.policy.deployments.contains(&p.recipe),"Policy changed; prepare again");
    let existing:Option<(i64,String,String)>=tx.query_row("SELECT d.request_id,r.state,d.dispatch_state FROM wb_deployments d JOIN requests r ON r.id=d.request_id
      WHERE common_dir=? AND environment=? AND candidate_sha=? AND (d.dispatch_state!='not_dispatched' OR (r.state IN ('pending','approved') AND d.expires_at>unixepoch()))
      ORDER BY d.request_id DESC LIMIT 1",params![common,p.recipe.environment,p.candidate_sha],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
    if let Some((id,state,dispatch))=existing {
        anyhow::bail!("Existing request #{id}: {state}/{dispatch}. Reconcile it instead of dispatching the same candidate twice.");
    }
    let title=format!("Deploy {} · {}",p.recipe.environment,p.recipe.branch);
    let body=format!("Repository: {}\nEnvironment: {}\nBranch: {}\nExact SHA: {}\nWorkflow: {} ({})\nPolicy revision: {}\nConfigured checks passed at preparation. Approval does not execute deployment. Dispatch requires a separate exact-SHA confirmation and explicit human migration/dependency review. Expires in 15 minutes.",
      p.repository,p.recipe.environment,p.recipe.branch,p.candidate_sha,p.recipe.workflow_file,p.recipe.workflow_id,p.policy_revision);
    let body=format!("{body}\n\nComparison evidence (untrusted): {}",p.impact);
    tx.execute("INSERT INTO requests(kind,repo,title,body) VALUES ('deployment',?,?,?)",params![repo,title,body])?;
    let req=tx.last_insert_rowid();
    tx.execute("INSERT INTO wb_deployments(request_id,common_dir,repository_id,repository,policy_revision,environment,branch,candidate_sha,recipe,correlation_token,expires_at)
      VALUES (?,?,?,?,?,?,?,?,?,lower(hex(randomblob(16))),unixepoch()+900)",params![req,common,p.repository_id,p.repository,p.policy_revision,p.recipe.environment,p.recipe.branch,p.candidate_sha,serde_json::to_string(&p.recipe)?])?;
    tx.commit()?;Ok(req)
}
pub fn prepare(repo:&Path,environment:&str)->Result<i64>{
    let repo=crate::repo_root(repo)?;
    let p=preflight(&repo,environment)?;
    let common=workboard::common_dir(&repo)?;
    let mut c=queue::db()?;schema(&c)?;
    queue_on(&mut c,&common,&repo.to_string_lossy(),&p)
}
#[derive(Debug,Serialize)]
pub struct Deployment {
    pub request_id:i64,pub repo:String,pub environment:String,pub branch:String,pub candidate_sha:String,
    pub approval_state:String,pub dispatch_state:String,pub expires_at:i64,pub run_id:Option<i64>,pub correlation_token:String,
    pub run_status:Option<String>,pub run_conclusion:Option<String>,
    pub latest_deployment:Option<release::DeploymentEvidence>,pub health:String,
}
fn row(c:&Connection,id:i64)->Result<Deployment>{
    Ok(c.query_row("SELECT d.request_id,r.repo,d.environment,d.branch,d.candidate_sha,r.state,d.dispatch_state,d.expires_at,d.run_id,d.run_status,d.run_conclusion,d.correlation_token
      FROM wb_deployments d JOIN requests r ON r.id=d.request_id WHERE d.request_id=?",[id],|r|Ok(Deployment{
      request_id:r.get(0)?,repo:r.get(1)?,environment:r.get(2)?,branch:r.get(3)?,candidate_sha:r.get(4)?,approval_state:r.get(5)?,dispatch_state:r.get(6)?,expires_at:r.get(7)?,run_id:r.get(8)?,run_status:r.get(9)?,run_conclusion:r.get(10)?,correlation_token:r.get(11)?,latest_deployment:None,health:"Runtime unknown".into()}))?)
}
pub fn status(id:i64)->Result<Deployment>{let c=queue::db()?;schema(&c)?;row(&c,id)}
fn reserve(c:&mut Connection,id:i64,common:&str,p:&Preflight,confirmed_sha:&str,migration_reviewed:bool)->Result<()>{
    ensure!(migration_reviewed,"Explicit migration/dependency review required");
    ensure!(p.blockers.is_empty(),"Preflight blocked: {}",p.blockers.join("; "));
    ensure!(p.candidate_sha==confirmed_sha,"Exact SHA confirmation does not match current branch");
    let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let config=load(&tx,common)?.context("Policy missing")?;
    ensure!(config.revision==p.policy_revision&&config.repository_id==p.repository_id&&config.repository==p.repository&&config.policy.deployments.contains(&p.recipe),"Policy changed");
    let changed=tx.execute("UPDATE wb_deployments SET dispatch_state='dispatching',updated_at=CURRENT_TIMESTAMP
      WHERE request_id=? AND common_dir=? AND repository_id=? AND repository=? AND policy_revision=? AND environment=? AND branch=? AND candidate_sha=? AND recipe=?
      AND expires_at>unixepoch() AND dispatch_state='not_dispatched' AND EXISTS(SELECT 1 FROM requests WHERE id=? AND state='approved' AND kind='deployment')",
      params![id,common,p.repository_id,p.repository,p.policy_revision,p.recipe.environment,p.recipe.branch,confirmed_sha,serde_json::to_string(&p.recipe)?,id])?;
    ensure!(changed==1,"Request expired, not approved, changed or already dispatched");
    tx.commit()?;Ok(())
}
/// Explicit human dispatch only. The reviewed workflow must independently verify
/// expected_sha and its fixed environment before any side effect: refs can race.
pub fn dispatch(id:i64,confirmed_sha:&str,migration_reviewed:bool)->Result<Deployment>{
    let mut c=queue::db()?;schema(&c)?;
    let d=row(&c,id)?;
    ensure!(d.approval_state=="approved"&&d.dispatch_state=="not_dispatched","Request is not approved and undispatched");
    let repo=crate::repo_root(Path::new(&d.repo))?;
    let (r,remote_id,common)=identity(&repo)?;
    let config=load(&c,&common)?.context("Policy missing")?;
    let p=preflight_with(&repo,&r,&remote_id,&config,&d.environment)?;
    reserve(&mut c,id,&common,&p,confirmed_sha,migration_reviewed)?;
    let endpoint=format!("repos/{}/actions/workflows/{}/dispatches",r.name,p.recipe.workflow_id);
    let reference=format!("ref={}",p.recipe.branch);
    let input_sha=format!("inputs[expected_sha]={}",p.candidate_sha);
    let input_id=format!("inputs[fdera_request_id]={}",d.correlation_token);
    let input_env=format!("inputs[environment]={}",p.recipe.environment);
    let result=capture("gh",&["api","--hostname",&r.host,"--method","POST",&endpoint,"-f",&reference,"-f",&input_sha,"-f",&input_id,"-f",&input_env],Some(&repo));
    // A timeout or crash may occur after remote acceptance. Never retry automatically.
    let state=if result.is_ok(){"submitted"}else{"unknown"};
    c.execute("UPDATE wb_deployments SET dispatch_state=?,updated_at=CURRENT_TIMESTAMP WHERE request_id=? AND dispatch_state='dispatching'",params![state,id])?;
    row(&c,id)
}
/// Workflow observation only. The exact run-name contract and candidate SHA
/// correlate a run; workflow success is not proof of serving deployment.
pub fn reconcile(id:i64)->Result<Deployment>{
    let c=queue::db()?;schema(&c)?;
    let d=row(&c,id)?;
    ensure!(matches!(d.dispatch_state.as_str(),"dispatching"|"submitted"|"unknown"),"No dispatch to reconcile");
    let (common,remote_id,repository,recipe_json):(String,String,String,String)=c.query_row("SELECT common_dir,repository_id,repository,recipe FROM wb_deployments WHERE request_id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
    let recipe:Recipe=serde_json::from_str(&recipe_json)?;
    let repo=crate::repo_root(Path::new(&d.repo))?;
    let (r,actual_id,actual_common)=identity(&repo)?;
    ensure!(common==actual_common&&remote_id==actual_id&&repository==format!("{}/{}",r.host,r.name),"Repository identity changed");
    let data=if let Some(run)=d.run_id {
        let v=release::get(&repo,&r,&format!("actions/runs/{run}"))?;
        serde_json::json!({"workflow_runs":[v]})
    } else {
        release::get(&repo,&r,&format!("actions/workflows/{}/runs?event=workflow_dispatch&branch={}&per_page=100",recipe.workflow_id,recipe.branch))?
    };
    let runs=data["workflow_runs"].as_array().context("Workflow runs unavailable")?;
    let expected=format!("fdera-{}-{}",d.correlation_token,d.candidate_sha);
    let matches=runs.iter().filter(|v|release::field(v,"event")=="workflow_dispatch"&&release::field(v,"head_branch")==recipe.branch&&release::field(v,"display_title")==expected&&release::field(v,"head_sha")==d.candidate_sha&&v["id"].as_i64().is_some()&&v["workflow_id"].as_u64()==Some(recipe.workflow_id)).collect::<Vec<_>>();
    if matches.len()==1 {
        let run=matches[0];let run_id=run["id"].as_i64().unwrap();
        if let Some(previous)=d.run_id{ensure!(previous==run_id,"Conflicting workflow run identity");}
        c.execute("UPDATE wb_deployments SET dispatch_state='submitted',run_id=?,run_status=?,run_conclusion=?,updated_at=CURRENT_TIMESTAMP WHERE request_id=? AND (run_id IS NULL OR run_id=?)",
          params![run_id,run["status"].as_str(),run["conclusion"].as_str(),id,run_id])?;
    }else if matches.len()>1{anyhow::bail!("Ambiguous workflow run correlation; reconcile manually");}else if d.run_id.is_some(){anyhow::bail!("Previously linked workflow run identity no longer matches");}
    let mut result=row(&c,id)?;
    let evidence=release::deployment(&repo,&r,&result.environment);
    result.health=if evidence.latest_record_sha.as_deref()==Some(&result.candidate_sha)&&evidence.latest_record_status.as_deref()==Some("success"){
        "Candidate matches a successful deployment record. Serving SHA and runtime health unverified."
    }else{"No matching successful latest deployment record confirmed. Runtime unknown."}.into();
    result.latest_deployment=Some(evidence);
    Ok(result)
}
#[test]fn impact_detects_renames(){
    let s=diff_summary(&serde_json::json!({"files":[{"filename":"Cargo.lock"},{"filename":"doc","previous_filename":"migrations/a.sql"}]})).unwrap();
    assert!(s.contains("1 migration")&&s.contains("1 dependency"));
    assert!(diff_summary(&Value::Null).is_err());
}
#[cfg(test)]
mod tests{
    use super::*;use serde_json::json;
    fn fixture()->(Connection,Policy,Preflight){
        let mut c=Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE requests(id INTEGER PRIMARY KEY,kind TEXT,repo TEXT,title TEXT,body TEXT,state TEXT DEFAULT 'pending');").unwrap();
        schema(&c).unwrap();
        let r=Recipe{environment:"staging".into(),branch:"staging".into(),workflow_id:42,workflow_file:"deploy.yml".into(),workflow_blob_sha:"a".repeat(40),required_checks:vec![RequiredCheck{name:"CI".into(),app:"github-actions".into()}],reviewed_workflow_contract:true};
        let p=Policy{validation:None,version:1,protected_branches:vec![],protected_worktree_names:vec![],deployments:vec![r.clone()]};
        store(&mut c,"common","123","github.com/example/repo",&p).unwrap();
        let f=Preflight{impact:String::new(),repository:"github.com/example/repo".into(),repository_id:"123".into(),policy_revision:1,recipe:r,candidate_sha:"b".repeat(40),blockers:vec![]};
        (c,p,f)
    }
    #[test]fn production_and_empty_checks_denied(){
        let (_,mut p,_)=fixture();
        p.deployments[0].environment="production".into();assert!(validate(&p).is_err());
        p.deployments[0].environment="staging".into();p.deployments[0].required_checks.clear();assert!(validate(&p).is_err());
    }
    #[test]fn checks_require_exact_app_success_and_complete_evidence(){
        let (_,_,f)=fixture();
        let mut v=json!({"total_count":1,"check_runs":[{"name":"CI","app":{"slug":"github-actions"},"status":"completed","conclusion":"success"}]});
        assert!(check_blockers(&f.recipe,&v).is_empty());
        v["check_runs"][0]["app"]["slug"]=json!("other");assert!(!check_blockers(&f.recipe,&v).is_empty());
        v["check_runs"][0]["app"]["slug"]=json!("github-actions");v["total_count"]=json!(2);assert!(!check_blockers(&f.recipe,&v).is_empty());
    }
    #[test]fn dispatch_requires_approval_exact_sha_and_once_only(){
        let (mut c,_,f)=fixture();let id=queue_on(&mut c,"common","repo",&f).unwrap();
        assert!(queue_on(&mut c,"common","repo",&f).is_err());
        assert!(reserve(&mut c,id,"common",&f,&f.candidate_sha,true).is_err());
        c.execute("UPDATE requests SET state='approved' WHERE id=?",[id]).unwrap();
        assert!(reserve(&mut c,id,"common",&f,&"c".repeat(40),true).is_err());
        assert!(reserve(&mut c,id,"common",&f,&f.candidate_sha,false).is_err());
        reserve(&mut c,id,"common",&f,&f.candidate_sha,true).unwrap();
        assert!(reserve(&mut c,id,"common",&f,&f.candidate_sha,true).is_err());
        assert!(queue_on(&mut c,"common","repo",&f).is_err());
    }
    #[test]fn changed_policy_or_expired_request_blocks_dispatch(){
        let (mut c,p,f)=fixture();let id=queue_on(&mut c,"common","repo",&f).unwrap();
        c.execute("UPDATE requests SET state='approved' WHERE id=?",[id]).unwrap();
        c.execute("UPDATE wb_deployments SET expires_at=0 WHERE request_id=?",[id]).unwrap();
        assert!(reserve(&mut c,id,"common",&f,&f.candidate_sha,true).is_err());
        c.execute("UPDATE wb_deployments SET expires_at=unixepoch()+900 WHERE request_id=?",[id]).unwrap();
        store(&mut c,"common","123","github.com/example/repo",&p).unwrap();
        assert!(reserve(&mut c,id,"common",&f,&f.candidate_sha,true).is_err());
    }
}
