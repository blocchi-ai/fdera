import React, { useCallback, useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { invoke } from '@tauri-apps/api/core';
import { Activity, Bot, Box, GitBranch, GitPullRequest, Inbox, LayoutDashboard, RefreshCw, Square, Terminal } from 'lucide-react';
import './style.css';

type Proc = { pid:number; parent:number|null; started:number; name:string; kind:string; provider:string|null; cwd:string|null; cpu:number; memory_bytes:number; stoppable:boolean };
type Container = {ID:string; Names:string; Image:string; Status:string; Ports:string};
type Tree = {worktree:string; HEAD?:string; branch?:string; detached?:boolean; locked?:boolean};
type Check = {status?:string; conclusion?:string; state?:string};
type PR = {number:number; title:string; isDraft:boolean; mergeStateStatus:string; reviewDecision:string; headRefName:string; baseRefName:string; statusCheckRollup?:Check[]; url:string};
type Run = {databaseId:number; status:string; conclusion:string; displayTitle:string; headSha:string; createdAt:string};
type Branch = {name:string; cached_remote_sha:string|null; workflow_runs:Run[]|null; workflow_error:string|null};
type Snapshot = {repo:string|null; processes:Proc[]; containers:Container[]; worktrees:Tree[]; pull_requests:PR[]; branches:Branch[]; errors:string[]};
type Request = {id:number;kind:string;target:string|null;repo:string;title:string;body:string;state:string;created_at:string};
const tabs = [{name:'Overview',icon:LayoutDashboard},{name:'Agents',icon:Bot},{name:'Runners',icon:Terminal},{name:'Containers',icon:Box},{name:'Worktrees',icon:GitBranch},{name:'Pull requests',icon:GitPullRequest},{name:'Human actions',icon:Inbox}] as const;
type Tab = typeof tabs[number]['name'];
function prState(p:PR) { return p.statusCheckRollup?.some(c=>['FAILURE','TIMED_OUT','ACTION_REQUIRED','CANCELLED','ERROR'].includes(c.conclusion??c.state??'')) ? 'Check failed' : p.statusCheckRollup?.some(c=>['QUEUED','IN_PROGRESS','PENDING','REQUESTED','WAITING'].includes(c.status??c.state??'')) ? 'Checks running' : p.isDraft ? 'Draft' : p.reviewDecision || p.mergeStateStatus || 'Unknown'; }
function Table({head,rows}:{head:string[];rows:React.ReactNode[][]}) { return <div className="table-wrap"><table><thead><tr>{head.map(h=><th key={h}>{h}</th>)}</tr></thead><tbody>{rows.map((r,i)=><tr key={i}>{r.map((c,j)=><td key={j}>{c}</td>)}</tr>)}</tbody></table>{!rows.length&&<div className="empty">No observations available.</div>}</div>; }
function Pill({children}:{children:React.ReactNode}) {return <span className="pill">{children}</span>}
function App(){
  const [tab,setTab]=useState<Tab>('Overview');
  const [input,setInput]=useState(()=>localStorage.getItem('fdera.repo')||'');
  const [repo,setRepo]=useState(input); const [snap,setSnap]=useState<Snapshot|null>(null); const [requests,setRequests]=useState<Request[]>([]);
  const [busy,setBusy]=useState(false); const [error,setError]=useState(''); const [updated,setUpdated]=useState(''); const [action,setAction]=useState(false);
  const [confirm,setConfirm]=useState<{title:string;message:string;run:()=>Promise<unknown>}|null>(null);
  const current=useRef(0); const inFlight=useRef(false);
  const refresh=useCallback(async()=>{
    if(inFlight.current)return; inFlight.current=true;const version=current.current;setBusy(true);
    try {const [s,q]=await Promise.allSettled([invoke<Snapshot>('snapshot',{repo:repo.trim()||null}),invoke<Request[]>('requests')]); if(version!==current.current)return;
      if(s.status==='fulfilled'){setSnap(s.value);setUpdated(new Date().toLocaleTimeString());}else{setSnap(null);}
      if(q.status==='fulfilled')setRequests(q.value);else setRequests([]);
      setError([s,q].filter(x=>x.status==='rejected').map(x=>String((x as PromiseRejectedResult).reason)).join(' · '));
    } finally {inFlight.current=false;setBusy(false);}
  },[repo]);
  useEffect(()=>{void refresh();const timer=window.setInterval(()=>void refresh(),15000);return()=>window.clearInterval(timer)},[refresh]);
  function selectRepo(){current.current++;setSnap(null);setRepo(input.trim());localStorage.setItem('fdera.repo',input.trim());}
  async function perform(){if(!confirm)return;setAction(true);try{await confirm.run();setConfirm(null);await refresh()}catch(e){setError(String(e));setConfirm(null)}finally{setAction(false)}}
  const agents=snap?.processes.filter(p=>p.kind==='agent')??[];const runners=snap?.processes.filter(p=>p.kind==='runner')??[];const prs=snap?.pull_requests??[];const pending=requests.filter(r=>r.state==='pending');
  const review=prs.filter(p=>prState(p)==='Check failed'||p.reviewDecision==='REVIEW_REQUIRED'||p.reviewDecision==='CHANGES_REQUESTED');
  const stop=(p:Proc,force:boolean)=>setConfirm({title:force?'Force terminate process?':'Stop process?',message:`${p.name} · PID ${p.pid}. This may interrupt work or lose unsaved changes. Process identity is rechecked before stopping.`,run:()=>invoke('stop_process',{pid:p.pid,started:p.started,force})});
  const procTable=(items:Proc[])=> <Table head={['Process / provider','PID','CPU','Memory','Working directory','Actions']} rows={items.map(p=>[<><strong>{p.provider??p.name}</strong><small>{p.name} · parent {p.parent??'—'}</small></>,p.pid,`${p.cpu.toFixed(1)}%`,`${(p.memory_bytes/1048576).toFixed(0)} MB`,<span className="path">{p.cwd??'Unavailable'}</span>,p.stoppable?<div className="flex gap-2"><button onClick={()=>stop(p,false)}>Stop</button><button className="danger" onClick={()=>stop(p,true)}>Force</button></div>:<Pill>Protected</Pill>])}/>;
  const prTable=(items:PR[])=> <Table head={['PR','Branch','Status','Review']} rows={items.map(p=>[<><strong>#{p.number} · {p.title}</strong><small className="select-all">{p.url}</small></>,`${p.headRefName} → ${p.baseRefName}`,<Pill>{prState(p)}</Pill>,p.reviewDecision||'—'])}/>;
  return <div className="shell"><aside><div className="brand"><div className="logo">F</div><div>Fdera<small>DEVELOPMENT CONTROL</small></div></div><nav>{tabs.map(({name,icon:Icon})=><button key={name} className={tab===name?'selected':''} onClick={()=>setTab(name)}><Icon size={17}/>{name}{name==='Human actions'&&pending.length>0&&<span className="count">{pending.length}</span>}</button>)}</nav><footer><span className="dot"/>Local-first · v0.1.0</footer></aside><main><header><div><div className="eyebrow">WORKSPACE / LOCAL MACHINE</div><h1>{tab}</h1></div><button className="refresh" disabled={busy} onClick={()=>void refresh()}><RefreshCw size={15} className={busy?'animate-spin':''}/>{busy?'Scanning…':'Refresh'}</button></header>
    <form className="project" onSubmit={e=>{e.preventDefault();selectRepo()}}><GitBranch size={18}/><input aria-label="Local repository path" placeholder="C:\\LocalProjects\\your-repo" value={input} onChange={e=>setInput(e.target.value)}/><button className="primary" disabled={busy}>Connect</button></form>
    <div className="meta">{snap?.repo??(repo?'Repository not resolved yet':'No repository selected · machine discovery only')} · {updated?`Last scan ${updated}`:'Not scanned'}</div>
    {error&&<div role="alert" className="warning">{error}</div>}{snap?.errors.map(e=><div className="warning" key={e}>{e}</div>)}
    {tab==='Overview'&&<><div className="metrics">{[['Agents',agents.length],['Runners',runners.length],['Containers',snap?.containers.length??0],['Pull requests',prs.length],['Human actions',pending.length]].map(([label,num])=><button key={label} onClick={()=>setTab(label as Tab)}><span>{label}</span><strong>{snap?num:'—'}</strong></button>)}</div><section><h2><Activity size={18}/> Branch health</h2><p className="muted">Remote SHAs are locally cached. Workflow runs are live GitHub observations, not deployment health.</p><div className="branch-grid">{snap?.branches.map(b=><article key={b.name}><div className="flex justify-between"><strong>{b.name}</strong><Pill>{b.workflow_runs?.[0]?.conclusion||b.workflow_runs?.[0]?.status||'Unknown'}</Pill></div><small>Cached SHA: {b.cached_remote_sha?.slice(0,10)??'Unavailable'}</small>{b.workflow_error&&<small>{b.workflow_error}</small>}{b.workflow_runs?.map(r=><div className="run" key={r.databaseId}><span>{r.displayTitle}</span><small>{r.conclusion||r.status} · {r.headSha.slice(0,7)}</small></div>)}</article>)}</div></section><section><h2><Inbox size={18}/> PRs needing attention</h2>{prTable(review)}</section><section><h2><Bot size={18}/> Detected agents</h2>{procTable(agents)}</section></>}
    {tab==='Agents'&&<><p className="muted">Process discovery only. Running does not prove an agent is actively generating or awaiting approval.</p>{procTable(agents)}</>}
    {tab==='Runners'&&<><p className="muted">Machine-wide candidates; generic Node/Python processes may belong to unrelated projects.</p>{procTable(runners)}</>}
    {tab==='Containers'&&<><p className="muted">Running containers in the current Docker context. Stopping is explicit; no pruning or volume removal.</p><Table head={['Container','Image','Status','Ports','Action']} rows={(snap?.containers??[]).map(c=>[<><strong>{c.Names}</strong><small>{c.ID.slice(0,12)}</small></>,c.Image,c.Status,c.Ports,<button className="danger" onClick={()=>setConfirm({title:'Stop Docker container?',message:`Stop ${c.Names}? Confirm that no agent or protected environment is using it.`,run:()=>invoke('stop_container',{id:c.ID})})}><Square size={12}/> Stop</button>])}/></>}
    {tab==='Worktrees'&&<Table head={['Path','Branch','HEAD','State']} rows={(snap?.worktrees??[]).map(t=>[<span className="path">{t.worktree}</span>,t.branch??'Detached',t.HEAD?.slice(0,10)??'—',t.locked?'Locked':'Observed'])}/>}
    {tab==='Pull requests'&&prTable(prs)}
    {tab==='Human actions'&&<><p className="muted">MCP requests from all configured local projects. Approving a delegation queues it for explicit CLI execution; it does not run automatically.</p>{requests.map(r=><article className="request" key={r.id}><div className="flex justify-between gap-3"><strong>#{r.id} · {r.title}</strong><Pill>{r.state}</Pill></div><small>{r.kind} {r.target?`→ ${r.target}`:''} · {r.repo} · {r.created_at} UTC</small><pre>{r.body}</pre>{r.state==='pending'&&<div className="flex gap-2"><button className="primary" onClick={()=>setConfirm({title:'Approve request?',message:r.title,run:()=>invoke('decide_request',{id:r.id,approve:true})})}>Approve</button><button onClick={()=>setConfirm({title:'Reject request?',message:r.title,run:()=>invoke('decide_request',{id:r.id,approve:false})})}>Reject</button></div>}{r.state==='approved'&&r.kind==='delegation'&&<code>fdera run-request {r.id}</code>}</article>)}{!requests.length&&<div className="empty">No requests yet. Connect an agent to the Fdera MCP server.</div>}</>}
  </main>{confirm&&<div className="overlay"><div className="dialog" role="dialog" aria-modal="true" aria-label={confirm.title}><h2>{confirm.title}</h2><p>{confirm.message}</p><div className="flex justify-end gap-2"><button disabled={action} onClick={()=>setConfirm(null)}>Cancel</button><button className="primary" disabled={action} onClick={()=>void perform()}>{action?'Working…':'Confirm'}</button></div></div></div>}</div>
}
createRoot(document.getElementById('root')!).render(<App/>);
