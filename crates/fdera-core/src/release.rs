//! Read-only release evidence and worktree cleanup assessment. No provider writes.
use crate::{capture, projects};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BranchEvidence {
    pub branch: String,
    pub sha: Option<String>,
    pub checks: Vec<String>,
    pub check_evidence: String,
    pub error: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeploymentEvidence {
    pub environment: String,
    pub latest_record_sha: Option<String>,
    pub latest_record_status: Option<String>,
    pub created_at: Option<String>,
    pub error: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReleaseReport {
    pub repository: String,
    pub branches: Vec<BranchEvidence>,
    pub deployments: Vec<DeploymentEvidence>,
    pub notice: String,
}
pub(crate) struct Remote { pub host:String, pub name:String }
pub(crate) fn field<'a>(v:&'a Value,k:&str)->&'a str {v[k].as_str().unwrap_or("")}
pub(crate) fn remote(repo:&Path)->Result<Remote>{
    let raw=capture("gh",&["repo","view","--json","nameWithOwner,url"],Some(repo))?;
    let v:Value=serde_json::from_str(&raw)?;
    let name=field(&v,"nameWithOwner");
    let url=field(&v,"url");
    let selector=url.strip_prefix("https://").context("Unsupported remote URL")?;
    let (host,slug)=selector.split_once('/').context("Invalid remote URL")?;
    let valid_part=|s:&str| !s.is_empty() && s.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b));
    ensure!(valid_part(host) && name.split('/').count()==2 && name.split('/').all(valid_part) && slug==name,"Unexpected GitHub repository identity");
    Ok(Remote{host:host.into(),name:name.into()})
}
pub(crate) fn get(repo:&Path,remote:&Remote,endpoint:&str)->Result<Value>{
    let path=format!("repos/{}/{endpoint}",remote.name);
    let output=capture("gh",&["api","--hostname",&remote.host,"--method","GET",&path],Some(repo))?;
    Ok(serde_json::from_str(&output)?)
}
pub(crate) fn sha(s:&str)->bool {s.len()==40 && s.bytes().all(|b|b.is_ascii_hexdigit())}
fn checks(v:&Value,combined:&Value)->Result<(Vec<String>,String)>{
    let rows=v["check_runs"].as_array().context("Missing check runs")?;
    let total=v["total_count"].as_u64().context("Missing check count")?;
    let statuses=combined["statuses"].as_array().context("Missing commit statuses")?;
    let status_total=combined["total_count"].as_u64().context("Missing commit status count")?;
    let mut evidence=rows.iter().map(|r|format!("{}: {} {}",field(r,"name"),field(r,"status"),field(r,"conclusion"))).collect::<Vec<_>>();
    evidence.extend(statuses.iter().map(|r|format!("{}: {}",field(r,"context"),field(r,"state"))));
    let bad=rows.iter().any(|r|matches!(field(r,"conclusion"),"failure"|"timed_out"|"cancelled"|"action_required"|"startup_failure"|"stale")) || statuses.iter().any(|r|matches!(field(r,"state"),"failure"|"error"));
    let pending=rows.iter().any(|r|field(r,"status")!="completed") || statuses.iter().any(|r|field(r,"state")=="pending");
    let complete=total==rows.len() as u64 && status_total==statuses.len() as u64;
    let all_success=rows.iter().all(|r|field(r,"status")=="completed"&&field(r,"conclusion")=="success") && statuses.iter().all(|r|field(r,"state")=="success");
    let label=if bad {"Failure observed"} else if !complete {"Partial check evidence"} else if pending {"Checks pending"} else if evidence.is_empty() {"No checks observed"} else if all_success {"Observed checks successful; required policy unknown"} else {"Non-success or unknown check result"};
    Ok((evidence,label.into()))
}
fn branch(repo:&Path,r:&Remote,name:&str)->BranchEvidence{
    let mut out=BranchEvidence{branch:name.into(),sha:None,checks:vec![],check_evidence:"Unknown".into(),error:None};
    let result=(||->Result<()>{
        let b=get(repo,r,&format!("branches/{name}"))?;
        let commit=field(&b["commit"],"sha");
        ensure!(sha(commit),"Missing or malformed branch SHA");
        out.sha=Some(commit.into());
        let c=get(repo,r,&format!("commits/{commit}/check-runs?per_page=100"))?;
        let s=get(repo,r,&format!("commits/{commit}/status?per_page=100"))?;
        (out.checks,out.check_evidence)=checks(&c,&s)?;
        Ok(())
    })();
    if let Err(e)=result{out.error=Some(e.to_string());}
    out
}
pub(crate) fn deployment(repo:&Path,r:&Remote,env:&str)->DeploymentEvidence{
    let mut out=DeploymentEvidence{environment:env.into(),latest_record_sha:None,latest_record_status:None,created_at:None,error:None};
    let result=(||->Result<()>{
        let data=get(repo,r,&format!("deployments?environment={env}&per_page=10"))?;
        let rows=data.as_array().context("Missing deployment records")?;
        let Some(d)=rows.iter().filter(|d|field(d,"environment")==env).max_by_key(|d|d["id"].as_u64().unwrap_or(0)) else {return Ok(());};
        let id=d["id"].as_u64().context("Invalid deployment ID")?;
        let commit=field(d,"sha");ensure!(sha(commit),"Invalid deployment SHA");
        out.latest_record_sha=Some(commit.into());out.created_at=d["created_at"].as_str().map(str::to_owned);
        let statuses=get(repo,r,&format!("deployments/{id}/statuses?per_page=10"))?;
        let rows=statuses.as_array().context("Missing deployment statuses")?;
        out.latest_record_status=rows.iter().max_by_key(|d|d["id"].as_u64().unwrap_or(0)).and_then(|d|d["state"].as_str()).map(str::to_owned);
        Ok(())
    })();
    if let Err(e)=result{out.error=Some(e.to_string());}
    out
}
pub fn inspect(repo:&Path)->Result<ReleaseReport>{
    let repo=crate::repo_root(repo)?;
    let r=remote(&repo)?;
    let mut names=std::collections::BTreeSet::from(["main".to_owned(),"staging".to_owned()]);
    if let Some(cfg)=crate::policy::show(&repo)? {names.extend(cfg.policy.deployments.into_iter().map(|d|d.branch));}
    let branches=names.iter().map(|n|branch(&repo,&r,n)).collect();
    let deployments=["test","staging","production"].iter().map(|n|deployment(&repo,&r,n)).collect();
    Ok(ReleaseReport{repository:format!("{}/{}",r.host,r.name),branches,deployments,notice:"Read-only snapshot. Main, staging and configured branches. Runtime health unknown. Latest GitHub deployment record is not proof of the currently serving SHA or runtime health. Required checks, migration risks and approval policy have not been verified. No deploy is authorized.".into()})
}
impl ReleaseReport{
    pub fn summary(&self)->String{
        let mut lines=vec![self.repository.clone(),self.notice.clone(),String::new()];
        for b in &self.branches {
            lines.push(format!("Branch {} · {}\n{}{}",b.branch,b.sha.as_deref().unwrap_or("SHA unknown"),b.check_evidence,b.error.as_ref().map(|e|format!(" · {e}")).unwrap_or_default()));
            lines.extend(b.checks.iter().take(8).cloned());
            if b.checks.len()>8{lines.push(format!("… {} more checks in CLI report",b.checks.len()-8));}
        }
        for d in &self.deployments {
            lines.push(format!("Environment {} · latest record {} · {}{}",d.environment,d.latest_record_sha.as_deref().unwrap_or("unknown"),d.latest_record_status.as_deref().unwrap_or("no status"),d.error.as_ref().map(|e|format!(" · {e}")).unwrap_or_default()));
        }
        lines.join("\n")
    }
}
#[derive(Debug, Serialize)]
pub struct CleanupCandidate {
    pub path:String,pub branch:String,pub head:String,pub reason:String,pub merged_pr:Option<u64>
}
#[derive(Debug, Serialize)]
pub struct CleanupReport {
    pub candidates:Vec<CleanupCandidate>,pub errors:Vec<String>,pub notice:String
}
fn candidate(tree:&Value,prs:&[Value])->Option<CleanupCandidate>{
    let path=field(tree,"worktree");let branch=field(tree,"branch").strip_prefix("refs/heads/")?;
    let head=field(tree,"HEAD");
    if path.is_empty()||!sha(head)||matches!(branch,"main"|"master"|"staging"|"develop"|"production"|"test")||
       tree.get("bare").is_some()||tree.get("locked").is_some()||tree.get("prunable").is_some()||
       field(tree,"status")!="Clean"||tree["changes"].as_u64()!=Some(0){return None;}
    let p=prs.iter().find(|p|p["isCrossRepository"]==false && field(p,"headRefName")==branch &&
        field(p,"headRefOid").eq_ignore_ascii_case(head)&&p["number"].as_u64().is_some())?;
    Some(CleanupCandidate{path:path.into(),branch:branch.into(),head:head.into(),reason:"Clean checkout with exact head SHA of a merged same-repository PR; ownership and protection still require manual review.".into(),merged_pr:p["number"].as_u64()})
}
fn worktree_has_extra_files(path:&Path)->Result<bool>{
    Ok(!capture("git",&["--no-optional-locks","-c","core.fsmonitor=false","status","--porcelain","--untracked-files=normal","--ignored=matching"],Some(path))?.is_empty())
}
pub fn cleanup(paths:&[String])->CleanupReport{
    let inventory=projects::inventory(paths);
    let mut report=CleanupReport{candidates:vec![],errors:inventory.errors,notice:"Preview only. Primary checkouts excluded. Candidates are not safe-to-delete decisions. Active/unknown sessions, leases, local protection policies, and unpushed data must be checked separately. No deletion or process/container stop is implemented here.".into()};
    for p in inventory.projects{
        let result=(||->Result<()>{
            let repo=Path::new(&p.path);
            ensure!(crate::coordination::cleanup_clear(repo)?,"Recent sessions, unfinished assignments, or resource leases block cleanup");
            let remote=remote(repo)?;
            let selector=format!("{}/{}",remote.host,remote.name);
            let raw=capture("gh",&["pr","list","--repo",&selector,"--state","merged","--limit","500","--json","number,headRefName,headRefOid,isCrossRepository"],Some(repo))?;
            let prs:Vec<Value>=serde_json::from_str(&raw)?;
            if prs.len()>=500{report.errors.push(format!("{}: merged PR scan capped at 500",p.path));}
            // Git worktree list returns the primary checkout first.
            for c in p.trees.iter().skip(1).filter_map(|t|candidate(t,&prs)) {
                let checkout=Path::new(&c.path);
                if worktree_has_extra_files(checkout)? {report.errors.push(format!("{}: ignored or untracked files present; protected",c.path));continue;}
                match crate::policy::protected(repo,&c.branch,Path::new(&c.path)) {
                    Ok(false)=>report.candidates.push(c),
                    Ok(true)=>{},
                    Err(e)=>report.errors.push(format!("{}: policy unavailable, excluded: {e}",c.path)),
                }
            }
            Ok(())
        })();
        if let Err(e)=result{report.errors.push(format!("{}: {e}",p.path));}
    }
    report
}
impl CleanupReport{
    pub fn summary(&self)->String{
        let mut lines=vec![self.notice.clone(),format!("{} candidate(s)",self.candidates.len())];
        for c in self.candidates.iter().take(20){lines.push(format!("{} · PR #{}\n{}\n{}",c.branch,c.merged_pr.unwrap_or(0),c.path,c.head));}
        if self.candidates.len()>20{lines.push("Additional candidates in CLI report".into());}
        lines.extend(self.errors.iter().cloned());lines.join("\n")
    }
}
#[cfg(test)]
mod tests {
    use super::*;use serde_json::json;
    #[test]fn check_evidence_never_implies_policy_approval(){
        let c=json!({"total_count":1,"check_runs":[{"status":"completed","conclusion":"success"}]});
        let s=json!({"total_count":0,"statuses":[]});
        assert!(checks(&c,&s).unwrap().1.contains("policy unknown"));
        let c=json!({"total_count":2,"check_runs":[{"status":"completed","conclusion":"success"}]});
        assert_eq!(checks(&c,&s).unwrap().1,"Partial check evidence");
        let c=json!({"total_count":1,"check_runs":[{"status":"completed","conclusion":"failure"}]});
        assert_eq!(checks(&c,&s).unwrap().1,"Failure observed");
    }
    #[test]fn cleanup_requires_exact_sha_clean_unprotected_checkout(){
        let hash="a".repeat(40);
        let mut t=json!({"worktree":"/example/feature","branch":"refs/heads/feature","HEAD":hash,"status":"Clean","changes":0});
        let prs=vec![json!({"number":1,"headRefName":"feature","headRefOid":hash,"isCrossRepository":false})];
        assert!(candidate(&t,&prs).is_some());
        t["HEAD"]=json!("b".repeat(40));assert!(candidate(&t,&prs).is_none());
        t["HEAD"]=json!(hash);t["locked"]=json!(true);assert!(candidate(&t,&prs).is_none());
        t.as_object_mut().unwrap().remove("locked");t["changes"]=json!(1);assert!(candidate(&t,&prs).is_none());
        t["changes"]=json!(0);t["branch"]=json!("refs/heads/main");assert!(candidate(&t,&prs).is_none());
    }
}
