// Local fixture for the stdio coordinator contract. No providers or user data.
const assert = require('node:assert/strict')
const { spawn } = require('node:child_process')
if (process.argv.includes('--fixture')) {
  const c = require('./coordinator.cjs')
  const s = require('./sessions.cjs')
  process.env.FDERA_CODEX_BIN = process.execPath
  let revision = 1,
    submissions = 0
  c.submit = async (exe, r, task) => {
    assert.equal(exe, process.execPath)
    assert.equal(task, 'Verify demo')
    assert.equal(r.provider, 'Codex')
    if (++submissions === 2) throw Error('synthetic failure')
    return 'Synthetic reply ' + submissions
  }
  const low = { at: Date.now(), windows: [{ left: 5 }] }
  const ok = { at: Date.now(), windows: [{ left: 70 }] }
  c.readUsage = async () => ({ Codex: ok, Antigravity: low })
  c.plan = async (exe, brief, pool, left, updates, lead) => {
    assert.equal(lead, 'Codex')
    if (submissions === 1 && revision === 1) revision++
    assert.equal(left, 70)
    assert.equal(brief, 'Demo')
    assert.deepEqual(updates, ['Synthetic result'])
    assert.equal(pool.length, 1)
    return c.validatePlan(
      { summary: 'Demo plan', assignments: [{ slot: 0, task: 'Verify demo' }] },
      pool,
    )
  }
  s.catalog = () => ({
    rows: new Map(
      ['Codex', 'ChatGPT', 'Antigravity'].map((provider) => [
        provider,
        {
          provider,
          title: 'Demo',
          time: revision,
          id: '00000000-0000-4000-8000-000000000001',
          cwd: __dirname,
        },
      ]),
    ),
    errors: [],
  })
  require('node:child_process').execFile = (_a, _b, _c, cb) => cb(null, '[]')
  require('./service.cjs')
} else {
  const child = spawn(process.execPath, [__filename, '--fixture'], {
    stdio: ['pipe', 'pipe', 'inherit'],
  })
  const send = (...data) => child.stdin.write(JSON.stringify(data) + '\n')
  const plan = (n, key, allowUnknown = false) =>
    send('coordinate', n, {
      auto: n >= 5,
      workers: [{ key }],
      brief: 'Demo',
      updates: ['Synthetic result'],
      allowUnknown,
    })
  let ready = false,
    confirmations = 0
  const timer = setTimeout(() => {
    child.kill()
    throw Error('Fixture timed out')
  }, 15000)
  require('node:readline')
    .createInterface({ input: child.stdout })
    .on('line', (line) => {
      const [op, id, value] = JSON.parse(line)
      if (op === 'list' && !ready) {
        ready = true
        plan(1, 'Antigravity')
      }
      if (op === 'error') {
        assert.match(value, /capacity/)
        if (id === 1) plan(2, 'ChatGPT')
        else if (id === 2) plan(3, 'ChatGPT', true)
        else assert.fail(value)
      }
      if (op === 'confirm') {
        confirmations++
        send('decision', id, confirmations >= 2)
      }
      if (op === 'result' && id === 3) {
        assert.equal(value, null)
        plan(4, 'Codex')
      }
      if (op === 'result' && id === 4) {
        assert.equal(confirmations, 2)
        assert.deepEqual(value.tasks, [{ key: 'Codex', task: 'Verify demo' }])
        plan(5, 'Codex')
      }
      if (op === 'result' && id === 5) {
        assert.equal(value.tasks[0].report, 'Synthetic reply 1')
        plan(6, 'Codex')
      }
      if (op === 'result' && id === 6) {
        assert.match(value.tasks[0].delivery, /Held/)
        plan(7, 'Codex')
      }
      if (op === 'result' && id === 7) {
        assert.match(value.tasks[0].delivery, /uncertain/)
        assert.equal(confirmations, 5)
        child.stdin.end()
        clearTimeout(timer)
        console.log(
          'Capacity, opt-in, cancellation automatic submission, revalidation and failure handling passed',
        )
      }
    })
  send('init')
}
