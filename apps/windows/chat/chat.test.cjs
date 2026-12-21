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
    c.agModels('Fetching available models...\ngemini-4-neon-high\tGemini 4 Neon (High)\r\ngemini-4-neon-medium\tGemini 4 Neon (Medium)\nbad line\n-x\tFlag\norch-neon\tOrchestrator (Neon)\n'),
    [
      {
        id: 'gemini-4-neon-medium',
        name: 'Gemini 4 Neon',
        variants: { high: 'gemini-4-neon-high', medium: 'gemini-4-neon-medium' },
        efforts: ['medium', 'high'],
        defaultEffort: 'medium',
      },
      { id: 'orch-neon', name: 'Orchestrator (Neon)' },
    ],
  )
})
test('Model choices carry an optional effort for every provider', () => {
  const c = require('./coordinator.cjs')
  assert.deepEqual(c.modelArgs('Claude', 'opus@high'), ['--model', 'opus', '--effort', 'high'])
  assert.deepEqual(c.modelArgs('Claude', '@max'), ['--effort', 'max'])
  assert.deepEqual(c.modelArgs('Codex', 'gpt-x@xhigh'), ['-m', 'gpt-x', '-c', 'model_reasoning_effort=xhigh'])
  assert.deepEqual(c.modelArgs('Antigravity', 'gemini-4-neon-high'), ['--model', 'gemini-4-neon-high'])
  assert.deepEqual(c.modelArgs('Antigravity', 'orch@low'), ['--model', 'orch', '--effort', 'low'])
  for (const bad of ['gpt@turbo', '@', 'a b@high', 'x@high;rm', 'm@high@low'])
    assert.throws(() => c.checkModel(bad), bad)
  assert.deepEqual(c.agentArgs('Codex', 'gpt-x@high').slice(0, 5), ['exec', '-m', 'gpt-x', '-c', 'model_reasoning_effort=high'])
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
  const roles = [{ id: 'tester', name: 'Tester', description: 'Checks', body: 'Give evidence.', skills: ['qa-kit'], project: '' }]
  const base = { name: 'Launch', project, lead: 'Claude', agents: [{ provider: 'Claude', role: 'tester' }, { provider: 'Codex', model: 'gpt-x@high' }], brief: 'Ship it' }
  assert.throws(() => r.create({ ...base, name: '' }, checkModel, 1, roles))
  assert.throws(() => r.create({ ...base, project: 'C:/missing/nowhere' }, checkModel, 1, roles))
  assert.throws(() => r.create({ ...base, agents: [{ provider: 'ChatGPT' }] }, checkModel, 1, roles))
  assert.throws(() => r.create({ ...base, agents: [{ provider: 'Codex', model: 'a b' }] }, checkModel, 1, roles))
  assert.throws(() => r.create({ ...base, agents: [{ provider: 'Codex', role: 'boss' }] }, checkModel, 1, roles))
  assert.throws(() => r.create({ ...base, edits: 'yes' }, checkModel, 1, roles))
  const room = r.create(base, checkModel, 5, roles)
  assert.equal(room.edits, false)
  assert.equal(room.agents[0].role, 'tester')
  assert.equal(r.agentLabel(room.agents[1], 1, room.agents, roles), 'Codex (gpt-x · high)')
  assert.equal(r.agentLabel(room.agents[0], 0, room.agents, roles), 'Tester · Claude')
  r.note(room, 'Use LinkedIn first', 6)
  assert.throws(() => r.note(room, '   '))
  const input = r.planInput(room, { roles, left: (p) => (p === 'Codex' ? 40 : null), overrides: {} })
  assert.deepEqual(input.notes_from_user, ['Use LinkedIn first'])
  assert.equal(input.agents[0].role, 'Tester')
  assert.equal(input.agents[1].model.effort, 'high')
  assert.deepEqual([input.agents[0].remaining_capacity_percent, input.agents[1].remaining_capacity_percent], [null, 40])
  const plan = {
    summary: 'Split',
    dependencies: 'Test after the deploy check',
    assignments: [
      { slot: 1, title: 'Check deploy', task: 'Check deploy', why: 'Fast', verification: 'URL', after: [] },
      { slot: 0, title: 'Test signup', task: 'Test signup', why: 'Tester', verification: 'Run', after: [1] },
    ],
  }
  r.applyPlan(room, plan, roles, 7)
  assert.equal(room.state, 'Plan ready')
  assert.deepEqual(room.tasks.map((t) => [t.slot, t.title, t.state, t.after]), [[1, 'Check deploy', 'Proposed', []], [0, 'Test signup', 'Proposed', [1]]])
  const card = room.thread.at(-1)
  assert.equal(card.kind, 'plan')
  assert.deepEqual(card.plan.assignments.map((a) => a.agent), ['Codex (gpt-x · high)', 'Tester · Claude'])
  assert.deepEqual(card.plan.idle, [])
  room.agents[1].session = '00000000-0000-4000-8000-0000000000bb'
  assert.equal(r.sessionKey(room.agents[1]), 'codex:00000000-0000-4000-8000-0000000000bb')
  room.tasks[0].report = 'Deploy is live'
  assert.deepEqual(r.reports(room), ['Slot 1 (Check deploy) reported:\nDeploy is live'])
  const text = r.prompt(room, room.tasks[1], roles)
  assert(text.startsWith('Launch · Test signup\n'), 'short title line')
  assert(text.includes('read-only'))
  assert(text.includes('## Your role: Tester\nGive evidence.'))
  assert(text.includes('qa-kit'))
  assert(text.includes('### From Check deploy\nDeploy is live'), 'dependency results passed on')
  assert(!r.prompt(room, room.tasks[0], roles).includes('## Your role'))
  const file = require('node:path').join(project, 'fdera-rooms-test-' + process.pid + '.json')
  r.save([room], file)
  assert.equal(r.load(file)[0].name, 'Launch')
  require('node:fs').unlinkSync(file)
  assert.deepEqual(r.load(file), [])
})
test('Room plans keep real slots, drop bad dependencies and refuse cycles', () => {
  const { validateRoomPlan } = require('./coordinator.cjs')
  const a = (slot, after = []) => ({ slot, title: 'T' + slot, task: 'Do ' + slot, why: '', verification: '', after })
  const ok = validateRoomPlan({ summary: 's', dependencies: '', assignments: [a(0), a(1, [0, 0, 1, 7, 'x'])] }, 2)
  assert.deepEqual(ok.assignments[1].after, [0])
  assert.throws(() => validateRoomPlan({ summary: 's', dependencies: '', assignments: [a(0), a(0)] }, 2))
  assert.throws(() => validateRoomPlan({ summary: 's', dependencies: '', assignments: [a(2)] }, 2))
  assert.throws(() => validateRoomPlan({ summary: 's', dependencies: '', assignments: [a(0, [1]), a(1, [0])] }, 2), /Circular/)
  assert.throws(() => validateRoomPlan({ summary: 's', dependencies: '', assignments: [{ ...a(0), title: '' }] }, 2))
  assert.throws(() => validateRoomPlan({ summary: 's', assignments: [] }, 2))
})
test('Roles load from files, filtered by project, and reject bad ids', () => {
  const fs = require('node:fs'), path = require('node:path'), os = require('node:os')
  const r = require('./rooms.cjs')
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fdera-roles-'))
  const mine = path.join(dir, 'mine'), other = path.join(dir, 'other')
  fs.mkdirSync(mine)
  fs.writeFileSync(path.join(dir, 'a.md'), '---\r\nid: dev\r\nname: Dev\r\nskills: one, bad skill, two\r\n---\r\nBuild it.')
  fs.writeFileSync(path.join(dir, 'b.md'), '---\nid: mine-qa\nname: My QA\nproject: ' + mine + '\nedits: true\n---\nTest it.')
  fs.writeFileSync(path.join(dir, 'c.md'), '---\nid: ../evil\nname: Evil\n---\nx')
  fs.writeFileSync(path.join(dir, 'd.md'), 'no front matter')
  const inMine = r.loadRoles(path.join(mine, 'sub'), [dir])
  assert.deepEqual(inMine.map((x) => x.id), ['mine-qa', 'dev'])
  assert.deepEqual(inMine[1].skills, ['one', 'two'])
  assert.equal(inMine[0].edits, true)
  assert.equal(inMine[1].body, 'Build it.')
  assert.deepEqual(r.loadRoles(other, [dir]).map((x) => x.id), ['dev'])
  const builtIn = r.loadRoles(dir)
  for (const id of ['developer', 'tester', 'reviewer', 'researcher', 'strategist']) assert(builtIn.some((x) => x.id === id), id)
  fs.rmSync(dir, { recursive: true })
})
test('Model profiles use known Claude tiers, list data and your own notes only', () => {
  const { modelProfile } = require('./rooms.cjs')
  const lists = { Antigravity: [{ id: 'g-medium', name: 'Gemini', variants: { high: 'g-high', medium: 'g-medium' }, defaultEffort: 'medium', description: 'Fast' }] }
  const g = modelProfile('Antigravity', 'g-high', lists, {})
  assert.deepEqual([g.model, g.effort, g.description, g.tier], ['Gemini', 'high', 'Fast', undefined])
  assert.equal(modelProfile('Claude', 'opus@max', {}, {}).tier, 4)
  assert.equal(modelProfile('Claude', 'haiku', {}, {}).tier, 2)
  const own = modelProfile('Antigravity', 'g-medium', lists, { 'Antigravity/g-medium': { tier: 4, strengths: 'UI work', notes: 7 } })
  assert.deepEqual([own.tier, own.strengths, own.notes], [4, 'UI work', undefined])
  assert.equal(modelProfile('Codex', '', {}, { 'Codex/': { tier: 9 } }).tier, undefined)
})
test('Antigravity sessions use the project that owns the folder', () => {
  const fs = require('node:fs'), path = require('node:path'), os = require('node:os')
  const { agyProject } = require('./rooms.cjs')
  const { agentArgs } = require('./coordinator.cjs')
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fdera-agy-'))
  const repo = path.join(dir, 'repo')
  const uri = require('node:url').pathToFileURL(repo).href
  fs.writeFileSync(path.join(dir, 'p1.json'), JSON.stringify({ id: 'p-1', name: 'repo', projectResources: { resources: [{ gitFolder: { folderUri: uri } }] } }))
  fs.writeFileSync(path.join(dir, 'p2.json'), JSON.stringify({ id: 'bad id;', name: 'x', projectResources: { resources: [{ gitFolder: { folderUri: uri } }] } }))
  assert.deepEqual(agyProject(path.join(repo, 'apps', 'web'), dir), { id: 'p-1', name: 'repo' })
  assert.equal(agyProject(repo + '-other', dir), null)
  fs.rmSync(dir, { recursive: true })
  const args = agentArgs('Antigravity', '', { project: 'p-1' })
  assert.equal(args[args.indexOf('--project') + 1], 'p-1')
  assert(!agentArgs('Antigravity', '', { project: 'p-1', resume: true, session: '00000000-0000-4000-8000-0000000000aa' }).includes('--project'))
  assert.throws(() => agentArgs('Antigravity', '', { project: '--yolo' }))
})
test('Codex injected context is not shown as conversation', () => {
  const { parse } = require('./sessions.cjs')
  const r = (x) => JSON.stringify({ type: 'response_item', payload: { type: 'message', role: 'user', content: [{ type: 'input_text', text: x }] } })
  assert.deepEqual(parse([r('# AGENTS.md instructions for C:/x\n<INSTRUCTIONS>'), r('<environment_context><cwd>x</cwd>'), r('Hi')], 'z').messages, [{ role: 'user', body: 'Hi' }])
})
test('Antigravity runs commands only with both opt-ins, never skipping permissions', () => {
  const c = require('./coordinator.cjs')
  const mode = (o) => { const a = c.agentArgs('Antigravity', '', o); return a[a.indexOf('--mode') + 1] }
  assert.equal(mode({ edits: true, commands: true }), 'auto')
  assert.equal(mode({ edits: true }), 'accept-edits')
  assert(c.agentArgs('Antigravity', '', { edits: true, commands: true }).includes('--sandbox'))
  assert(!c.agentArgs('Antigravity', '', { edits: true, commands: true }).includes('--dangerously-skip-permissions'))
  assert.throws(() => c.agentArgs('Antigravity', '', { commands: true }))
  assert.throws(() => c.agentArgs('Codex', '', { edits: true, commands: true }))
  const rooms = require('./rooms.cjs')
  const base = { name: 'R', project: __dirname, lead: 'Claude', agents: [{ provider: 'Antigravity' }], brief: 'Goal' }
  assert.equal(rooms.create(base, (m) => m).commands, false)
  assert.equal(rooms.create({ ...base, edits: true, commands: true }, (m) => m).commands, true)
  assert.throws(() => rooms.create({ ...base, commands: true }, (m) => m), /needs file edits/)
  assert.throws(() => rooms.create({ ...base, edits: true, commands: 'yes' }, (m) => m))
})
test('A stopped agent gets a reason from what its CLI printed', () => {
  const { failureReason } = require('./coordinator.cjs')
  const agy = [
    { event: 'init', conversation_id: 'x' },
    { event: 'step_update', step_update: { state: 'ERROR', step_type: 'tool', tool_info: { parameters: { CommandLine: 'git log -5' }, error: { message: 'permission check failed for command: user denied permission' } } } },
    { event: 'result', result: { status: 'SUCCESS', response: '', denied_actions: [{ action: 'command', display_name: 'Bash' }] } },
  ].map((e) => JSON.stringify(e)).join('\n')
  const r = failureReason('Antigravity', agy)
  assert.match(r, /approval to run a command \(git log -5\)/)
  assert.match(r, /Let Antigravity run commands/)
  assert.match(failureReason('Antigravity', JSON.stringify({ event: 'result', result: { status: 'SUCCESS', response: '', denied_actions: [{ display_name: 'Bash' }] } })), /approval to use Bash/)
  assert.match(failureReason('Antigravity', JSON.stringify({ event: 'result', result: { status: 'ERROR', error: 'quota exhausted' } })), /Antigravity reported: quota exhausted/)
  assert.match(failureReason('Codex', JSON.stringify({ type: 'turn.failed', error: { message: 'usage limit' } })), /Codex reported: usage limit/)
  const claude = failureReason('Claude', JSON.stringify({ result: '', permission_denials: [{ tool_name: 'Bash' }, { tool_name: 'Bash' }] }))
  assert.match(claude, /approval to use Bash\. /)
  assert(!/Let Antigravity/.test(claude))
  assert.equal(failureReason('Codex', '', { killed: true }), 'It ran past the 15-minute limit and was stopped.')
  assert.match(failureReason('Codex', 'not json', { stderr: 'a\nboom' }), /exited with an error: boom/)
  assert.equal(failureReason('Claude', ''), 'It finished without a reply.')
})
test('Rooms: per-agent folders, timeout and allowed commands are validated opt-ins', () => {
  const cp = require('node:child_process')
  const os = require('node:os')
  const fsx = require('node:fs')
  const pathx = require('node:path')
  const rooms = require('./rooms.cjs')
  const c = require('./coordinator.cjs')
  const tmp = fsx.mkdtempSync(pathx.join(os.tmpdir(), 'fdera-room-'))
  const git = (cwd, ...a) => cp.execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', ...a], { cwd, stdio: 'ignore' })
  const repo = pathx.join(tmp, 'repo'), wt = pathx.join(tmp, 'wt'), wt2 = pathx.join(tmp, 'wt2'), other = pathx.join(tmp, 'other')
  fsx.mkdirSync(repo)
  fsx.mkdirSync(other)
  git(repo, 'init', '-q')
  git(repo, 'commit', '--allow-empty', '-q', '-m', 'x')
  git(repo, 'worktree', 'add', '-q', '-b', 'a', wt)
  git(repo, 'worktree', 'add', '-q', '-b', 'b', wt2)
  git(other, 'init', '-q')
  const mk = (extra = {}, agents) => rooms.create({ name: 'R', project: repo, lead: 'Claude', agents: agents || [{ provider: 'Claude' }], brief: 'Goal', ...extra }, (m) => m)
  try {
    // absent fields keep old shape
    const plain = mk()
    assert.equal(plain.timeoutMinutes, undefined)
    assert.equal(plain.allowedTools, undefined)
    assert.equal(plain.agents[0].folder, undefined)
    // folders
    const ok = mk({ edits: true }, [{ provider: 'Claude', folder: wt }, { provider: 'Claude', folder: wt2 }, { provider: 'Codex', folder: repo }])
    assert.equal(ok.agents[0].folder, pathx.resolve(wt))
    assert(rooms.agentLabel(ok.agents[0], 0, ok.agents).includes(wt))
    assert.throws(() => mk({}, [{ provider: 'Claude', folder: other }]), /worktree of the same repository/)
    assert.throws(() => mk({}, [{ provider: 'Claude', folder: pathx.join(tmp, 'missing') }]), /existing absolute folder/)
    assert.throws(() => mk({}, [{ provider: 'Claude', folder: 'relative' }]))
    assert.throws(() => mk({ edits: true }, [{ provider: 'Claude', folder: wt }, { provider: 'Codex', folder: wt.toUpperCase() === wt ? wt : wt }]), /share a folder/)
    assert.throws(() => mk({ edits: true }, [{ provider: 'Claude', folder: repo }, { provider: 'Codex' , folder: repo }]), /share a folder/)
    mk({ edits: false }, [{ provider: 'Claude', folder: wt }, { provider: 'Codex', folder: wt }])
    // timeout
    assert.equal(mk({ timeoutMinutes: 45 }).timeoutMinutes, 45)
    for (const bad of [4, 181, 5.5, '30', NaN]) assert.throws(() => mk({ timeoutMinutes: bad }), /timeout/)
    // allowed tools
    const tools = ['Bash(npx vitest run:*)', 'Bash(git commit:*)', 'Read']
    assert.deepEqual(mk({ edits: true, allowedTools: tools }).allowedTools, tools)
    assert.throws(() => mk({ allowedTools: tools }), /need file edits/)
    for (const bad of ['Bash(*)', 'Bash(:*)', 'Bash( * )', 'Bash(**)', 'Bash', 'Bash()', 'Bash(a\nb)', 'Bash(a(b))', 'Bash(x) ', 'WebFetch', 'Task', 'Bash(' + 'a'.repeat(201) + ')', 7])
      assert.throws(() => mk({ edits: true, allowedTools: [bad] }), undefined, JSON.stringify(bad))
    assert.throws(() => mk({ edits: true, allowedTools: Array(41).fill('Read') }), /40/)
    // Claude args: allowedTools passed, acceptEdits kept, never bypassed
    const s = '00000000-0000-4000-8000-0000000000aa'
    const args = c.agentArgs('Claude', '', { edits: true, session: s, allowedTools: tools })
    assert.deepEqual(args.slice(args.indexOf('--allowedTools'), args.indexOf('--allowedTools') + 4), ['--allowedTools', ...tools])
    assert.equal(args[args.indexOf('--permission-mode') + 1], 'acceptEdits')
    assert(!args.join(' ').includes('bypass') && !args.includes('--dangerously-skip-permissions'))
    assert(!c.agentArgs('Claude', '', { edits: true, session: s }).includes('--allowedTools'))
    assert.throws(() => c.agentArgs('Claude', '', { session: s, allowedTools: tools }))
    assert.throws(() => c.agentArgs('Codex', '', { edits: true, allowedTools: tools }))
    // prompt tells agents unlisted commands are refused
    const room = mk({ edits: true, allowedTools: tools })
    const text = rooms.prompt(room, { slot: 0, title: 'T', task: 'do' })
    assert(text.includes('Bash(git commit:*)') && /not on this list is refused/.test(text))
  } finally {
    fsx.rmSync(tmp, { recursive: true, force: true })
  }
})
test('Planner failures show the provider message, and unreadable plans are told apart', async () => {
  const c = require('./coordinator.cjs')
  const msg = 'Failed to authenticate: OAuth session expired and could not be refreshed'
  const oauth = JSON.stringify({ is_error: true, terminal_reason: 'api_error', result: msg })
  // CLI exits non-zero with JSON on stdout
  const failed = Promise.reject(Object.assign(Error('Command failed'), { stdout: oauth, stderr: '', code: 1 }))
  const e1 = await c.planOutput('Claude', failed, 3).catch((e) => e)
  assert.match(c.planProblem('Claude', e1), /^Claude could not return a plan: Claude reported: Failed to authenticate: OAuth session expired/)
  // exit 0 but is_error
  const e2 = await c.planOutput('Claude', Promise.resolve({ stdout: oauth }), 3).catch((e) => e)
  assert(c.planProblem('Claude', e2).includes(msg))
  // Codex: error line on stdout; Antigravity/others: stderr's last line
  const codex = JSON.stringify({ type: 'error', message: 'usage limit reached\u0007\n' + 'x'.repeat(500) })
  const e3 = await c.planOutput('Codex', Promise.reject(Object.assign(Error('x'), { stdout: codex })), 3).catch((e) => e)
  const p3 = c.planProblem('Codex', e3)
  assert(p3.includes('usage limit reached') && !/[\u0000-\u001f]/.test(p3) && p3.length < 420)
  const e4 = await c.planOutput('Antigravity', Promise.reject(Object.assign(Error('x'), { stdout: '', stderr: 'boot\nnot signed in', code: 2 })), 3).catch((e) => e)
  assert(c.planProblem('Antigravity', e4).includes('exited with an error: not signed in'))
  // timeout names the real limit
  const e5 = await c.planOutput('Claude', Promise.reject(Object.assign(Error('x'), { killed: true, signal: 'SIGTERM' })), 3).catch((e) => e)
  assert(c.planProblem('Claude', e5).includes('3-minute limit'))
  // CLI worked but the plan is not JSON: a different message
  const e6 = await c.planOutput('Claude', Promise.resolve({ stdout: JSON.stringify({ result: 'not json' }) }), 3).catch((e) => e)
  const p6 = c.planProblem('Claude', e6)
  assert(/returned a plan Fdera could not use/.test(p6) && !/could not return a plan:/.test(p6))
  // agent failures use the room's own timeout in minutes
  assert(c.failureReason('Claude', '', { killed: true }, 45).includes('45-minute'))
})
test('Two Fdera processes share rooms.json without wiping each other', () => {
  const os = require('node:os'), fsx = require('node:fs'), pathx = require('node:path')
  const rooms = require('./rooms.cjs')
  const dir = fsx.mkdtempSync(pathx.join(os.tmpdir(), 'fdera-share-'))
  const file = pathx.join(dir, 'rooms.json')
  const A = { pid: 111, startedAt: 1 }, B = { pid: 222, startedAt: 2 }
  const running = new Set()
  const room = (id, updated, extra = {}) => ({ id, name: id, created: updated, updated, tasks: [], thread: [], ...extra })
  try {
    const a = rooms.openStore(file, { me: A, busy: (r) => running.has('A' + r.id) })
    const b = rooms.openStore(file, { me: B, busy: (r) => running.has('B' + r.id) })
    a.list.push(room('r1', 10)); a.save()
    b.list.push(room('r2', 20)); b.save() // does not wipe r1
    assert.deepEqual(JSON.parse(fsx.readFileSync(file, 'utf8')).map((r) => r.id).sort(), ['r1', 'r2'])
    // A reloads B's change; its own write is not an external change
    assert.equal(a.reload(), true)
    assert.deepEqual(a.list.map((r) => r.id).sort(), ['r1', 'r2'])
    assert.equal(a.reload(), false)
    assert.equal(b.reload(), false)
    // newer copy wins on save; rooms we run keep our copy
    b.list.find((r) => r.id === 'r1').updated = 50
    b.list.find((r) => r.id === 'r1').summary = 'from B'
    b.save()
    a.list.find((r) => r.id === 'r2').summary = 'A edit older'
    a.save()
    assert.equal(a.list.find((r) => r.id === 'r1').summary, 'from B')
    running.add('Ar2')
    b.list.find((r) => r.id === 'r2').updated = 999
    b.list.find((r) => r.id === 'r2').summary = 'B newer'
    b.save()
    a.list.find((r) => r.id === 'r2').summary = 'A running'
    a.save()
    assert.equal(JSON.parse(fsx.readFileSync(file, 'utf8')).find((r) => r.id === 'r2').summary, 'A running')
    assert.equal(JSON.parse(fsx.readFileSync(file, 'utf8')).find((r) => r.id === 'r2').owner.pid, 111)
    running.delete('Ar2')
    a.list.find((r) => r.id === 'r2').updated = 1000
    a.save()
    assert.equal(a.list.find((r) => r.id === 'r2').owner, undefined)
    // removal sticks, even after the other process saves
    a.remove(a.list.find((r) => r.id === 'r1'))
    a.save()
    b.save()
    assert(!JSON.parse(fsx.readFileSync(file, 'utf8')).some((r) => r.id === 'r1') || b.list.some((r) => r.id === 'r1') === false)
    assert.deepEqual(a.list.map((r) => r.id), ['r2'])
    // ownership: live owner keeps its tasks, stale or dead owner is interrupted
    const now = 1_000_000
    const task = () => [{ slot: 0, state: 'Working' }]
    const owned = (owner) => room('x', 1, { tasks: task(), owner })
    const alive = (pid) => pid === 222
    const live = [owned({ pid: 222, startedAt: 2, at: now - 5000 })]
    assert.equal(rooms.interruptStale(live, now, A, alive), false)
    assert.equal(live[0].tasks[0].state, 'Working')
    assert.equal(rooms.ownedByOther(live[0], now, A, alive), true)
    assert.equal(rooms.ownedByOther(live[0], now, B, alive), false)
    for (const owner of [{ pid: 222, startedAt: 2, at: now - 61000 }, { pid: 333, startedAt: 3, at: now - 1000 }, undefined]) {
      const list = [owned(owner)]
      assert.equal(rooms.interruptStale(list, now, A, alive), true)
      assert(list[0].tasks[0].state.startsWith('Interrupted'))
      assert.equal(list[0].state, 'Round interrupted')
    }
  } finally {
    fsx.rmSync(dir, { recursive: true, force: true })
  }
})
