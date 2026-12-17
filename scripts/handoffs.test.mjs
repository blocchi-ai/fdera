import test from 'node:test'
import assert from 'node:assert/strict'
import {spawn} from 'node:child_process'
import {createInterface} from 'node:readline'
import {DatabaseSync} from 'node:sqlite'
import {mkdtempSync,rmSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {once} from 'node:events'

test('three independent stdio clients exchange approved tasks', async t => {
  const folder = mkdtempSync(join(tmpdir(),'fdera-'))
  const clients = []
  let db
  t.after(async () => {
    db?.close()
    await Promise.all(clients.map(async child => {
      if (child.exitCode !== null) return
      const done = once(child,'exit')
      child.stdin.end()
      await done
    }))
    rmSync(folder,{recursive:true,force:true})
  })
  async function connect(actor) {
    const child = spawn(process.env.FDERA_BIN || 'target/debug/fdera',['handoffs',actor,'.'],{
      env:{...process.env,FDERA_DATA_DIR:folder},windowsHide:true,stdio:['pipe','pipe','inherit']})
    clients.push(child)
    const lines = createInterface({input:child.stdout})[Symbol.asyncIterator]()
    let id = 0
    async function rpc(method,params) {
      child.stdin.write(JSON.stringify({jsonrpc:'2.0',id:++id,method,params})+'\n')
      const reply = JSON.parse((await lines.next()).value)
      assert.equal(reply.id,id)
      return reply.result
    }
    assert.ok((await rpc('initialize',{protocolVersion:'2025-06-18'})).capabilities.tools)
    assert.equal((await rpc('tools/list')).tools.length,4)
    return async (name,args={}) => {
      const result = await rpc('tools/call',{name,arguments:args})
      if (result.isError) throw Error(result.content[0].text)
      return JSON.parse(result.content[0].text)
    }
  }
  const actors = ['chatgpt','antigravity','claude']
  const peers = await Promise.all(actors.map(connect))
  db = new DatabaseSync(join(folder,'state.sqlite3'))
  for (const [i,send] of peers.entries()) {
    const target = actors[(i+1)%3]
    const receive = peers[(i+1)%3]
    const other = peers[(i+2)%3]
    const task = await send('propose_handoff',{target,title:'Round trip',body:'Return OK'})
    const id = task.id
    assert.equal(task.state,'pending')
    assert.ok(!(await receive('list_handoffs')).some(row=>row.id===id))
    await assert.rejects(receive('acknowledge_handoff',{id}))
    await assert.rejects(send('approve',{id}))
    db.prepare("UPDATE requests SET state='approved' WHERE id=? AND state='pending'").run(id)
    assert.ok((await receive('list_handoffs')).some(row=>row.id===id && row.sender===actors[i]))
    await assert.rejects(other('acknowledge_handoff',{id}))
    await assert.rejects(receive('return_result',{id,result:'early'}))
    await receive('acknowledge_handoff',{id})
    await assert.rejects(receive('acknowledge_handoff',{id}))
    await receive('return_result',{id,result:'OK'})
    await assert.rejects(receive('return_result',{id,result:'overwrite'}))
    assert.equal((await send('list_handoffs')).find(row=>row.id===id).result,'OK')
    console.log(actors[i], '->', target, '->', actors[i], 'OK')
  }
})
