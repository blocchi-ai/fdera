import {test} from 'node:test'
import assert from 'node:assert/strict'
import {execFileSync,spawn} from 'node:child_process'
import {mkdtempSync,rmSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {once} from 'node:events'
import {createInterface} from 'node:readline'

test('offline board, session evidence, scoped replies, resource contention and audit',async t=>{
 const dir=mkdtempSync(join(tmpdir(),'fdera-control-'))
 const bin=process.env.FDERA_BIN||'target/debug/fdera'
 const env={...process.env,FDERA_DATA_DIR:join(dir,'data'),GH_PROMPT_DISABLED:'1'}
 const children=[]
 t.after(async()=>{
   await Promise.all(children.map(async p=>{if(p.exitCode===null){const end=once(p,'exit');p.stdin.end();await end}}))
   rmSync(dir,{recursive:true,force:true})
 })
 const repo=join(dir,'demo')
 execFileSync('git',['init','-q','-b','main',repo])
 const cli=(...args)=>execFileSync(bin,args.map(String),{env,encoding:'utf8',windowsHide:true}).trim()
 const board=()=>JSON.parse(cli('workboard',repo))
 const connect=(provider,key)=>{
   const p=spawn(bin,['session',provider,repo,key],{env,windowsHide:true,stdio:['pipe','pipe','inherit']})
   children.push(p)
   const lines=createInterface({input:p.stdout})[Symbol.asyncIterator]()
   let id=0
   return async(name,args={})=>{
     p.stdin.write(JSON.stringify({jsonrpc:'2.0',id:++id,method:'tools/call',params:{name,arguments:args}})+'\n')
     const reply=JSON.parse((await lines.next()).value)
     assert.equal(reply.id,id)
     if(reply.result.isError)throw Error(reply.result.content[0].text)
     return JSON.parse(reply.result.content[0].text)
   }
 }
 const a=connect('claude','a')
 const s=await a('register_session')
 const b=connect('antigravity','b')
 await b('register_session')
 assert.equal((await connect('claude','a')('register_session')).session_id,s.session_id)
 cli('group-repo',repo,'Sample')
 const create=key=>Number(cli('new-item',repo,key,'task','Delivery',key,'Verify local changes'))
 const item_id=create('A'),other=create('B')
 assert.equal(item_id,create('A'))
 cli('item-link',item_id,'depends',other)
 const {assignment_id}=await a('claim_work_item',{item_id,role:'implementer'})
 await assert.rejects(b('claim_work_item',{item_id,role:'implementer'}))
 const artifact={assignment_id,event_key:'check',kind:'test',reference:'fixture run'}
 await a('attach_artifact',artifact)
 await assert.rejects(b('attach_artifact',artifact))
 await a('report_blocker',{assignment_id,event_key:'blocked',summary:'Pending review'})
 const {request_id}=await a('request_decision',{item_id,question_key:'Q',title:'Confirm',body:'Review fixture?'})
 cli('defer',request_id)
 assert.equal(JSON.parse(cli('requests'))[0].deferred,true)
 const ev=board().items.find(i=>i.id===item_id).evidence
 assert.equal(ev.group,'Sample')
 assert.equal(ev.pending,1)
 assert.equal(ev.blockers.length,2)
 assert.match(ev.timeline.join('\n'),/fixture run/)
 cli('answer',request_id,'Inspect only')
 assert.match(cli('audit',request_id),/answered/)
 assert.equal((await b('poll_decisions')).length,0)
 assert.equal((await a('poll_decisions'))[0].answer,'Inspect only')
 await a('acknowledge_decision',{request_id})
 const second=await a('request_decision',{item_id,question_key:'more',title:'Details',body:'Continue?'})
 cli('clarify',second.request_id)
 const clarification=(await a('poll_decisions')).find(r=>r.request_id===second.request_id)
 assert.equal(clarification.state,'clarification_requested')
 await a('acknowledge_decision',{request_id:second.request_id})
 const lease={scope:'machine',resource:'build',seconds:45}
 assert.equal((await a('acquire_resource',lease)).acquired,true)
 assert.equal((await b('acquire_resource',lease)).position,1)
 assert.equal((await b('cancel_wait',{scope:'machine',resource:'build'})).cancelled,true)
 await a('complete_assignment',{assignment_id,event_key:'done',summary:'Finished'})
 cli('item-link',other,'done')
 assert.equal(board().items.find(i=>i.id===item_id).evidence.blockers.length,0)
})
