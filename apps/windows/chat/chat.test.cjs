const test = require('node:test'),
  assert = require('node:assert/strict')
const { parse, command, history } = require('./sessions.cjs')
const { keys, pending, stamp, promptOnScreen } = require('./queue.js')
const id = '00000000-0000-4000-8000-000000000001'
test('only user and assistant text from both transcript formats', () => {
  const a = parse(
    [
      'bad',
      ...[
        {
          sessionId: id,
          cwd: 'C:\\demo',
          message: { role: 'user', content: 'hi' },
        },
        {
          message: {
            role: 'assistant',
            content: [{ type: 'thinking', text: 'hidden' }],
          },
        },
        {
          type: 'response_item',
          payload: {
            role: 'assistant',
            content: [{ type: 'output_text', text: 'hello' }],
          },
        },
      ].map(JSON.stringify),
    ],
    id,
  )
  assert.deepEqual(
    a.messages.map((m) => m.body),
    ['hi', 'hello'],
  )
  assert.equal(a.cwd, 'C:\\demo')
})
test('provider selection and busy guard', () => {
  const r = { provider: 'Claude', id }
  assert.deepEqual(command(r), ['--resume', id])
  assert.deepEqual(command({ ...r, provider: 'Codex' }), ['resume', id])
  assert.deepEqual(command({ ...r, kind: 'background', shortId: 'abc' }), [
    'attach',
    'abc',
  ])
  assert.throws(() => command({ ...r, status: 'busy' }))
  assert.throws(() => command({ ...r, id: '--help' }))
  assert.throws(() => command({ ...r, provider: 'Antigravity' }))
})
test('review applies only to this revision and prompt priority wins', () => {
  const a = { key: 'a', time: 1, status: 'idle' },
    b = { key: 'b', time: 2, prompt: true }
  const seen = new Map()
  assert.deepEqual(pending([a, b], seen), [b, a])
  seen.set('b', stamp(b))
  assert.deepEqual(pending([a, b], seen), [a])
  b.time++
  assert.deepEqual(pending([a, b], seen), [b, a])
})
test('question routing and controls', () => {
  assert.equal(
    history({ status: 'waiting', body: 'Choose' }).messages[0].body,
    'Choose',
  )
  assert.ok(promptOnScreen('Space to toggle · Enter to submit'))
  assert.equal(keys.space + keys.down + keys.space + keys.enter, ' \x1b[B \r')
  assert.equal(keys.esc, '\x1b')
})
test('Master queue puts requests first and includes recent providers without live status', () => {
  const { queueRows } = require('./queue.js')
  const rows = ['Claude', 'Codex', 'Antigravity'].map((provider, i) => ({
    key: provider,
    provider,
    time: i,
  }))
  const request = {
    key: 'question:1',
    provider: 'Fdera',
    status: 'waiting',
    time: 0,
  }
  const reviewed = new Map()
  assert.deepEqual(queueRows([...rows, request], reviewed), [
    request,
    ...rows.slice().reverse(),
  ])
  reviewed.set('Claude', stamp(rows[0]))
  assert.equal(queueRows(rows, reviewed).length, 2)
})
test('Archive persists by provider, restores and protects questions', () => {
  const { archiveSet } = require('./queue.js')
  const db = new Map()
  const storage = { getItem: (k) => db.get(k), setItem: (k, v) => db.set(k, v) }
  const a = archiveSet(storage)
  a.change('claude:' + id, true)
  const b = archiveSet(storage)
  assert(b.has('claude:' + id))
  assert(!b.has('codex:' + id))
  assert.throws(() => b.change('question:1', true))
  b.change('claude:' + id, false)
  assert(!archiveSet(storage).has('claude:' + id))
})
test('Archived sessions return when they have new activity', () => {
  const { archiveSet } = require('./queue.js')
  const db = new Map([['fdera.archived.v1', JSON.stringify(['chatgpt:' + id])]])
  const storage = { getItem: (k) => db.get(k), setItem: (k, v) => db.set(k, v) }
  const a = archiveSet(storage, 1000)
  assert(a.has('chatgpt:' + id, 900))
  assert(!a.has('chatgpt:' + id, 1001))
  a.change('codex:' + id, true, 500)
  const b = archiveSet(storage, 9999)
  assert(b.has('codex:' + id, 500))
  assert(!b.has('codex:' + id, 501))
  assert(b.has('chatgpt:' + id, 1000))
})
test('Antigravity requires a known storage type before launch', () => {
  const row = { provider: 'Antigravity', id, preview: 'Example' }
  assert.equal(history(row).messages[0].body, row.preview)
  assert.throws(() => command(row))
})

test('Antigravity separates desktop import and exact CLI resume', () => {
  const { matchesStore } = require('./sessions.cjs')
  const r = { id, provider: 'Antigravity' }
  assert(matchesStore('C:/users/test/.gemini/antigravity', false))
  assert(!matchesStore('C:/users/test/.gemini/antigravity', true))
  assert(matchesStore('C:/users/test/.gemini/antigravity-cli', true))
  assert.deepEqual(command({ ...r, kind: 'desktop' }), [])
  assert.deepEqual(command({ ...r, kind: 'cli' }), ['--conversation', id])
  assert.throws(() => command({ ...r, kind: 'cli', id: '--continue' }))
})
test('ChatGPT opens only validated conversation links and never runs a CLI', () => {
  const { chatURL } = require('./sessions.cjs')
  const r = { provider: 'ChatGPT', id, time: 0, title: 'Demo' }
  assert.equal(chatURL(r), 'https://chatgpt.com/c/' + id)
  assert.throws(() => chatURL({ ...r, id: '../settings' }))
  assert.throws(() => chatURL({ ...r, provider: 'Codex' }))
  assert.throws(() => command(r))
  assert.equal(history(r).messages.length, 0)
})
const {
  available,
  agWindows,
  codexWindows,
  validatePlan,
} = require('./coordinator.cjs')
test('Codex converts used to remaining and honors tightest window and expiry', () => {
  const now = Date.now()
  const record = {
    at: now,
    windows: codexWindows({
      rateLimits: {
        primary: {
          windowDurationMins: 300,
          usedPercent: 75,
          resetsAt: now / 1000 + 30,
        },
        secondary: { windowDurationMins: 10080, usedPercent: 95 },
      },
    }),
  }
  assert.equal(record.windows[0].left, 25)
  assert.equal(available(record, now), 5)
  assert.equal(available(record, now + 31000), null)
  assert.equal(
    available({ at: now - 910000, windows: [{ left: 90 }] }, now),
    null,
  )
  assert.equal(available(undefined), null)
  assert.equal(available({ at: now, windows: [{ left: 0 }] }, now), 0)
})
test('Antigravity separates weekly, short and model limits', () => {
  const windows = agWindows({
    status: 'SUCCESS',
    response:
      'Gemini Models\tWeekly Limit Remaining\t22%\t2030-01-01T00:00:00Z\nClaude and GPT models\tFive Hour Limit Remaining\t100%\t\nBroken\tLimit Remaining\t200%',
  })
  assert.equal(windows.length, 2)
  assert.equal(available({ at: Date.now(), windows }), 22)
  assert.equal(windows[1].reset, null)
})
test('Planner cannot invent, duplicate or execute worker targets', () => {
  const pool = [{ key: 'codex:demo' }, { key: 'claude:demo' }]
  const payload = {
    summary: 'Example',
    assignments: [{ slot: 1, task: 'Review results', command: 'unused' }],
  }
  assert.deepEqual(validatePlan(payload, pool).tasks, [
    { key: 'claude:demo', task: 'Review results' },
  ])
  assert.throws(() =>
    validatePlan(
      { ...payload, assignments: [{ slot: 2, task: 'wrong' }] },
      pool,
    ),
  )
  assert.throws(() =>
    validatePlan(
      {
        ...payload,
        assignments: [...payload.assignments, ...payload.assignments],
      },
      pool,
    ),
  )
})
test('Claude Desktop usage meters are converted to remaining and expire', () => {
  const { desktopReading } = require('./coordinator.cjs')
  const cache = new Map()
  const now = Date.now()
  const weekly = {
    usage: 'Usage: Weekly · all models: 18%, Resets Wed 2:00 AM',
  }
  const first = desktopReading([weekly], now, cache)
  assert.equal(first.partial, true)
  assert.equal(first.windows[0].left, 82)
  const both = desktopReading(
    [{ label: '5-hour limit', used: 11 }],
    now + 1,
    cache,
  )
  assert.equal(both.partial, false)
  assert.equal(both.windows[1].left, 89)
  const later = desktopReading([], now + 1000000, cache)
  assert.deepEqual(later.windows.map((w) => w.label), ['Weekly'])
  assert.equal(desktopReading([], now + 7 * 3600000, cache), undefined)
})
test('Only identified CLI sessions can receive direct tasks', () => {
  const { workerArgs, plannerArgs, resultText } = require('./coordinator.cjs')
  for (const provider of ['Codex', 'Claude', 'Antigravity']) {
    const args = workerArgs({ id, provider, kind: 'cli' })
    assert(args.includes(id))
    assert(!args.some((a) => a.includes('dangerously')))
    assert(plannerArgs(provider).some((a) => a.includes('schema')))
  }
  assert.throws(() => workerArgs({ provider: 'ChatGPT', id }))
  assert.throws(() =>
    workerArgs({ provider: 'Antigravity', kind: 'desktop', id }),
  )
  assert.throws(() => workerArgs({ provider: 'Codex', id: '--last' }))
  assert.throws(() => plannerArgs('ChatGPT'))
  assert.equal(resultText('Claude', '{"result":"OK"}'), 'OK')
  assert.equal(
    resultText('Antigravity', '{"response":"OK","status":"SUCCESS"}'),
    'OK',
  )
  assert.equal(
    resultText(
      'Codex',
      '{"type":"item.completed","item":{"type":"agent_message","text":"OK"}}',
    ),
    'OK',
  )
})
test('Antigravity submits one framed turn and reads the final result', () => {
  const { wire, resultText } = require('./coordinator.cjs')
  const input = wire('Antigravity', 'one\ntwo')
  assert.equal(input.trim().split('\n').length, 1)
  assert.equal(JSON.parse(input).message.content, 'one\ntwo')
  assert.equal(
    resultText(
      'Antigravity',
      '{"event":"start"}\n{"event":"result","result":{"status":"SUCCESS","response":"OK"}}',
    ),
    'OK',
  )
})
test('Reset countdown crosses hours, days and expiry',()=>{
 const {timeUntilReset}=require('./queue.js')
 assert.equal(timeUntilReset(0,0),'Reset due')
 assert.equal(timeUntilReset(30000,0),'<1m')
 assert.equal(timeUntilReset(3600000,0),'1h')
 assert.equal(timeUntilReset(1511*60000,0),'1d 1h 11m')
 assert.equal(timeUntilReset(null,0),'')
})
test('Claude maps local reset labels to the next short and weekly window',()=>{
 const {claudeReset,desktopReading}=require('./coordinator.cjs')
 const now=+new Date(2026,11,18,12,0)
 assert.equal(claudeReset('Resets at 3:10 PM','5-hour limit',now),+new Date(2026,11,18,15,10))
 assert.equal(claudeReset('Resets at 1:00 AM','5-hour limit',+new Date(2026,11,18,23)),+new Date(2026,11,19,1))
 assert.equal(claudeReset('Resets at 8:00 AM','5-hour limit',now),null)
 const reading=desktopReading([{usage:'Usage: Weekly · all models: 18%, Resets Wed 2:00 AM'}],now,new Map())
 assert.equal(reading.windows[0].reset,+new Date(2026,11,23,2))
})
test('model choice becomes one argv entry per provider and rejects flags', () => {
  const c = require('./coordinator.cjs')
  assert.deepEqual(c.modelArgs('Claude', 'opus'), ['--model', 'opus'])
  assert.deepEqual(c.modelArgs('Codex', 'gpt-6.3-astra'), ['-m', 'gpt-6.3-astra'])
  assert.deepEqual(c.modelArgs('Antigravity', 'gemini-4-neon-high'), [
    '--model',
    'gemini-4-neon-high',
  ])
  assert.deepEqual(c.modelArgs('Claude', ''), [])
  for (const bad of ['--dangerously-skip-permissions', '-c', 'a b', 'x;y', 7])
    assert.throws(() => c.modelArgs('Claude', bad))
})
test('chosen model reaches planners and workers before the prompt', () => {
  const c = require('./coordinator.cjs')
  const row = { id, cwd: 'C:\\demo', kind: 'cli' }
  assert.deepEqual(c.workerArgs({ ...row, provider: 'Codex' }, 'gpt-x').slice(0, 3), [
    'exec',
    '-m',
    'gpt-x',
  ])
  assert.deepEqual(c.workerArgs({ ...row, provider: 'Claude' }, 'sonnet').slice(0, 2), [
    '--model',
    'sonnet',
  ])
  assert.equal(c.workerArgs({ ...row, provider: 'Claude' }).includes('--model'), false)
  assert.deepEqual(c.plannerArgs('Codex', 'gpt-x').slice(0, 3), ['exec', '-m', 'gpt-x'])
  assert.deepEqual(c.plannerArgs('Antigravity', 'g').slice(0, 2), ['--model', 'g'])
})
test('Antigravity model list ignores progress text and malformed lines', () => {
  const c = require('./coordinator.cjs')
  assert.deepEqual(
    c.agModels('Fetching available models...\ngemini-4-neon-high\tGemini 4 Neon (High)\r\nbad line\n-x\tFlag\n'),
    [{ id: 'gemini-4-neon-high', name: 'Gemini 4 Neon (High)' }],
  )
})
test('Claude Desktop current usage wording is read with its reset time', () => {
  const { desktopReading } = require('./coordinator.cjs')
  const now = new Date(2026, 11, 18, 13, 0).getTime()
  const r = desktopReading(
    [{ usage: 'Usage: 32% of 5-hour limit, Resets at 3:10 PM' }, { usage: 'Usage: 18% of weekly limit, Resets Fri 7:53 AM' }],
    now,
    new Map(),
  )
  const short = r.windows.find((w) => w.label === '5 hours')
  assert.equal(short.left, 68)
  assert.equal(new Date(short.reset).getHours(), 15)
  assert.equal(r.windows.find((w) => w.label === 'Weekly').left, 82)
  assert.equal(r.partial, false)
})
test('Claude Code status line records only the limit figures', () => {
  const l = require('./claude-limits.cjs')
  const input = {
    model: { display_name: 'Opus' },
    workspace: { current_dir: 'C:/secret' },
    rate_limits: {
      five_hour: { used_percentage: 34, resets_at: 1797000000 },
      seven_day: { used_percentage: 12.5, resets_at: '2026-12-20T07:00:00Z' },
    },
  }
  const r = l.extract(input, 5)
  assert.deepEqual(r, {
    at: 5,
    five_hour: { used: 34, reset: 1797000000000 },
    seven_day: { used: 12.5, reset: Date.parse('2026-12-20T07:00:00Z') },
  })
  assert.equal(JSON.stringify(r).includes('secret'), false)
  assert.equal(l.line(input, r), 'Opus · 5h 34% · week 13%')
  assert.equal(l.extract({ rate_limits: { five_hour: { used_percentage: 140 } } }), null)
  assert.equal(l.extract(null), null)
})
test('Claude Code weekly limit fills in what Claude Desktop hides', () => {
  const { desktopReading, codeReading } = require('./coordinator.cjs')
  const now = new Date(2026, 11, 18, 13, 0).getTime()
  const meters = new Map()
  codeReading(
    { at: now - 2 * 3600000, five_hour: { used: 50, reset: now + 3600000 }, seven_day: { used: 20, reset: now + 86400000 } },
    now,
    meters,
  )
  const r = desktopReading([{ usage: 'Usage: 37% of 5-hour limit, Resets at 3:10 PM' }], now, meters)
  assert.equal(r.partial, false)
  assert.equal(r.windows.find((w) => w.label === '5 hours').left, 63)
  assert.equal(r.windows.find((w) => w.label === 'Weekly').left, 80)
  assert.equal(r.at, now)
  assert.equal(r.source, 'Claude Desktop + Claude Code')
  // Stale after six hours, or once its reset passes.
  assert.equal(desktopReading([], now + 7 * 3600000, meters), undefined)
  const late = new Map()
  codeReading({ at: now, seven_day: { used: 20, reset: now + 1000 } }, now, late)
  assert.equal(desktopReading([], now + 2000, late), undefined)
  // An older file never replaces a newer reading.
  codeReading({ at: now - 1, five_hour: { used: 99, reset: null } }, now, meters)
  assert.equal(meters.get('5-hour limit').left, 63)
})
test('Claude request copies are not shown as repeated messages', () => {
  const lines = [
    { type: 'assistant', message: { role: 'assistant', content: [{ type: 'text', text: 'Tests written.' }] } },
    { type: 'api-request-blob', hash: 'x', message: { role: 'assistant', content: [{ type: 'text', text: 'Tests written.' }] } },
    { type: 'user', message: { role: 'user', content: 'ok' } },
  ].map(JSON.stringify)
  assert.deepEqual(parse(lines, id).messages, [
    { role: 'assistant', body: 'Tests written.' },
    { role: 'user', body: 'ok' },
  ])
})
test('Room agents start read-only unless edits are opted in', () => {
  const c = require('./coordinator.cjs')
  const s = '00000000-0000-4000-8000-0000000000aa'
  const claude = c.agentArgs('Claude', 'opus', { session: s })
  assert.deepEqual(claude.slice(0, 4), ['--model', 'opus', '--session-id', s])
  assert.equal(claude[claude.indexOf('--permission-mode') + 1], 'default')
  assert.equal(
    c.agentArgs('Claude', '', { session: s, edits: true, resume: true }).join(' ').includes('--resume ' + s + ' ') &&
      c.agentArgs('Claude', '', { session: s, edits: true })[c.agentArgs('Claude', '', { session: s, edits: true }).indexOf('--permission-mode') + 1],
    'acceptEdits',
  )
  assert.throws(() => c.agentArgs('Claude', '', {}))
  const codex = c.agentArgs('Codex', 'gpt-x')
  assert.deepEqual(codex.slice(0, 5), ['exec', '-m', 'gpt-x', '--sandbox', 'read-only'])
  assert.deepEqual(c.agentArgs('Codex', '', { edits: true, resume: true, session: s }).slice(1, 6), [
    '--sandbox', 'workspace-write', 'resume', '--json', '--skip-git-repo-check',
  ])
  // agy ignores --mode when slash commands are disabled, so never combine them.
  for (const args of [c.agentArgs('Antigravity', ''), c.agentArgs('Antigravity', '', { edits: true }), c.plannerArgs('Antigravity'), c.workerArgs({ provider: 'Antigravity', kind: 'cli', id: s })])
    assert(!args.includes('--disable-slash-commands') && args.includes('--mode') && args.includes('--sandbox'))
  assert.equal(c.agentArgs('Antigravity', '')[c.agentArgs('Antigravity', '').indexOf('--mode') + 1], 'plan')
  assert.equal(c.workerArgs({ provider: 'Antigravity', kind: 'cli', id: s })[c.workerArgs({ provider: 'Antigravity', kind: 'cli', id: s }).indexOf('--mode') + 1], 'plan')
  assert(!c.agentArgs('Antigravity', '').includes('--dangerously-skip-permissions'))
  assert.deepEqual(c.agentArgs('Antigravity', '', { edits: true }).slice(3, 5), ['--mode', 'accept-edits'])
  assert.throws(() => c.agentArgs('Codex', '', { resume: true, session: 'x;rm' }))
  assert.throws(() => c.agentArgs('ChatGPT', ''))
})
test('Room agents announce their new session id', () => {
  const { sessionFrom } = require('./coordinator.cjs')
  const s = '2f7e2228-cda3-4553-a32d-e17fab7fddf3'
  assert.equal(sessionFrom('Codex', JSON.stringify({ type: 'thread.started', thread_id: s })), s)
  assert.equal(sessionFrom('Antigravity', JSON.stringify({ event: 'init', conversation_id: s })), s)
  assert.equal(sessionFrom('Codex', JSON.stringify({ type: 'thread.started', thread_id: '../x' })), null)
  assert.equal(sessionFrom('Codex', 'not json'), null)
})
test('Rooms validate input, plan per agent and keep notes in the thread', () => {
  const r = require('./rooms.cjs')
  const { checkModel } = require('./coordinator.cjs')
  const project = require('node:os').tmpdir()
  const base = { name: 'Launch', project, lead: 'Claude', agents: [{ provider: 'Claude' }, { provider: 'Codex', model: 'gpt-x' }], brief: 'Ship it' }
  assert.throws(() => r.create({ ...base, name: '' }, checkModel))
  assert.throws(() => r.create({ ...base, project: 'C:/missing/nowhere' }, checkModel))
  assert.throws(() => r.create({ ...base, agents: [{ provider: 'ChatGPT' }] }, checkModel))
  assert.throws(() => r.create({ ...base, agents: [{ provider: 'Codex', model: 'a b' }] }, checkModel))
  assert.throws(() => r.create({ ...base, edits: 'yes' }, checkModel))
  const room = r.create(base, checkModel, 5)
  assert.equal(room.edits, false)
  const slots = r.pool(room, (p) => (p === 'Codex' ? 40 : null))
  assert.deepEqual(slots.map((s) => [s.key, s.status, s.left]), [['slot:0', 'new', null], ['slot:1', 'new', 40]])
  assert.equal(slots[1].title, 'Codex (gpt-x) · new session')
  r.applyPlan(room, { summary: 'Split', tasks: [{ key: 'slot:1', task: 'Check deploy' }] }, 6)
  assert.deepEqual(room.tasks, [{ slot: 1, provider: 'Codex', task: 'Check deploy', state: 'Proposed' }])
  assert.equal(room.state, 'Plan ready')
  r.note(room, 'Use LinkedIn first', 7)
  assert.throws(() => r.note(room, '   '))
  assert(r.goal(room).includes('- Use LinkedIn first'))
  assert(r.goal(room).includes('Previous plan summary:\nSplit'))
  room.agents[1].session = '00000000-0000-4000-8000-0000000000bb'
  assert.equal(r.sessionKey(room.agents[1]), 'codex:00000000-0000-4000-8000-0000000000bb')
  assert.equal(r.pool(room)[1].status, 'idle')
  room.tasks[0].report = 'Deploy is live'
  assert.deepEqual(r.reports(room), ['Codex (gpt-x) reported:\nDeploy is live'])
  assert(r.prompt(room, room.tasks[0]).includes('read-only'))
  const file = require('node:path').join(project, 'fdera-rooms-test-' + process.pid + '.json')
  r.save([room], file)
  assert.equal(r.load(file)[0].name, 'Launch')
  require('node:fs').unlinkSync(file)
  assert.deepEqual(r.load(file), [])
})
