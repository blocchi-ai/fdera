const fs = require('node:fs'),
  path = require('node:path'),
  cp = require('node:child_process')
const sessions = require('./sessions.cjs')
const coordinator = require('./coordinator.cjs')
const rooms = require('./rooms.cjs')
const running = new Set()
const live = new Map(),
  confirms = new Map()
let rows,
  errors,
  loading,
  serial = 0
function send(...args) {
  process.stdout.write(JSON.stringify(args) + '\n')
}
function confirm(options) {
  const token = ++serial
  return new Promise((resolve) => {
    confirms.set(token, resolve)
    send('confirm', token, [
      options.message,
      options.detail,
      { confirm: options.confirm || options.buttons?.[1] },
    ])
  })
}
function bin(provider) {
  const name =
    provider === 'Antigravity' ? 'agy.exe' : provider.toLowerCase() + '.exe'
  const override = process.env['FDERA_' + provider.toUpperCase() + '_BIN']
  const options = override
    ? [override]
    : [
        ...(provider === 'Antigravity'
          ? [
              path.join(
                path.dirname(
                  process.env.FDERA_CLI_BIN ||
                    path.resolve(
                      __dirname,
                      '../../../target/control/debug/fdera.exe',
                    ),
                ),
                name,
              ),
              path.join(process.env.LOCALAPPDATA, 'agy/bin', name),
            ]
          : []),
        ...process.env.PATH.split(';')
          .filter(path.isAbsolute)
          .map((d) => path.join(d, name)),
        path.join(
          process.env.APPDATA,
          'npm/node_modules/@anthropic-ai/claude-code/bin',
          name,
        ),
        path.join(require('os').homedir(), '.local/bin', name),
      ]
  if (
    provider === 'Codex' &&
    !override &&
    !options.some((f) => fs.existsSync(f))
  ) {
    try {
      const powershell = path.join(
        process.env.SystemRoot,
        'System32/WindowsPowerShell/v1.0/powershell.exe',
      )
      const dir = cp
        .execFileSync(
          powershell,
          [
            '-NoProfile',
            '-NonInteractive',
            '-Command',
            '(Get-AppxPackage OpenAI.Codex).InstallLocation',
          ],
          { windowsHide: true, timeout: 6000, encoding: 'utf8' },
        )
        .trim()
      if (dir) options.push(path.join(dir, 'app/resources/codex.exe'))
    } catch {}
  }
  return options.find(
    (f) => path.isAbsolute(f) && f.endsWith('.exe') && fs.existsSync(f),
  )
}
function publish() {
  const list = [...rows].map(
    ([key, { provider, title, time, status, kind, folder, cwd }]) => ({
      key,
      provider,
      title:
        (
          title
            ?.split(/## My request:\s*/)
            .pop()
            ?.trim() || title
        )?.slice(0, 160) || key,
      time,
      status,
      kind,
      folder,
      cwd,
    }),
  )
  send('list', list, errors)
}
async function refresh() {
  if (loading) return loading
  loading = (async () => {
    const next = sessions.catalog()
    try {
      const agents = await new Promise((resolve, reject) =>
        cp.execFile(
          bin('Claude'),
          ['agents', '--json'],
          { windowsHide: true, timeout: 8000 },
          (err, out) => (err ? reject(err) : resolve(out)),
        ),
      )
      for (const a of JSON.parse(agents)) {
        const r = next.rows.get('claude:' + a.sessionId)
        if (r)
          Object.assign(r, {
            title: a.name || r.title,
            status: a.status,
            kind: a.kind,
            shortId: a.id,
            cwd: a.cwd,
          })
      }
    } catch {
      next.errors.push('Claude live status unavailable')
    }
    for (const k of live.keys())
      if (!next.rows.has(k)) next.rows.set(k, rows.get(k))
    rows = next.rows
    errors = next.errors
    publish()
  })().finally(() => (loading = null))
  return loading
}
async function answer(key, body) {
  const r = rows.get(key)
  if (
    !r ||
    key !== 'question:' + r.id ||
    typeof body !== 'string' ||
    !body.trim() ||
    Buffer.byteLength(body) > 32000
  )
    throw Error('Invalid or expired question')
  if (
    (await confirm({
      message: 'Reply to ' + r.provider + '?',
      detail:
        r.cwd +
        ' · #' +
        r.id +
        '\n\n' +
        body +
        '\n\nDelivery requires polling. This does not grant tool permissions.',
      buttons: ['Cancel', 'Send reply'],
      defaultId: 0,
      cancelId: 0,
    })) !== 1
  )
    return false
  const now = sessions.catalog().rows.get(key)
  if (
    !now ||
    now.body !== r.body ||
    now.provider !== r.provider ||
    now.cwd !== r.cwd
  )
    throw Error('Question changed. Refresh before replying.')
  const cli =
    process.env.FDERA_CLI_BIN ||
    path.resolve(__dirname, '../../../target/control/debug/fdera.exe')
  cp.execFileSync(cli, ['answer-stdin', String(r.id)], {
    input: body,
    windowsHide: true,
    timeout: 8000,
  })
  rows.delete(key)
  publish()
  return true
}
async function open(key, model = '') {
  await refresh()
  const r = rows.get(key)
  if (!r || live.has(key) || running.has(key))
    throw Error('Session changed. Select it again.')
  if (r.provider === 'ChatGPT') {
    const url = sessions.chatURL(r)
    if (
      (await confirm({
        message: 'Open this conversation in ChatGPT?',
        detail: url + '\n\nOpens in your default browser.',
      })) === 1
    ) {
      cp.execFile(
        path.join(process.env.SystemRoot, 'explorer.exe'),
        [url],
        { windowsHide: true },
        (e) => {
          if (e && e.code === 'ENOENT') send('error', 0, e.message)
        },
      )
    }
    return false
  }
  sessions.history(r)
  const base = sessions.command(r)
  // Attaching to a background session or importing in Antigravity Desktop keeps its own model.
  const args =
    base.length && base[0] !== 'attach'
      ? [...coordinator.modelArgs(r.provider, model), ...base]
      : base,
    exe = bin(r.provider)
  if (!exe)
    throw Error(
      'Set FDERA_' +
        r.provider.toUpperCase() +
        '_BIN to the provider executable.',
    )
  if (
    !/^[a-z]:[\\/]/i.test(r.cwd?.replace(/^\\\\\?\\/, '') || '') ||
    !fs.statSync(r.cwd).isDirectory()
  )
    throw Error('No verified working directory available.')
  const action =
    r.provider === 'Antigravity' && r.kind === 'desktop'
      ? 'Start'
      : args[0] === 'attach'
        ? 'Attach'
        : 'Resume'
  if (
    (await confirm({
      buttons: ['Cancel', action],
      cancelId: 0,
      defaultId: 0,
      message: action + ' ' + r.provider + ' in this project?',
      detail:
        r.cwd +
        '\n' +
        r.id +
        '\n\n' +
        (action === 'Start'
          ? 'Opens an Antigravity terminal in this workspace. Complete setup, then use /resume → Other to select and import the conversation. Google creates a copy. Existing approvals stay in the desktop app. '
          : action === 'Resume'
            ? 'Starts another CLI for this conversation. Stop using the original window first. Pending prompts in other windows do not transfer. '
            : '') +
        'Provider permissions and project hooks apply.',
    })) !== 1
  )
    return false
  if (live.has(key)) throw Error('Session already connected')
  const p = require('node-pty').spawn(exe, args, {
    cwd: r.cwd,
    cols: 90,
    rows: 28,
    env: { ...process.env, TERM: 'xterm-256color' },
  })
  live.set(key, p)
  send('live', live.size)
  p.onData((data) => send('data', key, data))
  p.onExit(({ exitCode }) => {
    live.delete(key)
    send('live', live.size)
    send('exit', key, exitCode)
  })
  return true
}
let checking,
  readings = {},
  planning = false
async function quotas() {
  if (!checking)
    checking = coordinator
      .readUsage(bin)
      .then((next) => {
        readings = next
        send('usage', next)
        return next
      })
      .finally(() => (checking = null))
  return checking
}
async function claudeSignedIn() {
  try {
    const out = await require('node:util').promisify(cp.execFile)(
      bin('Claude'),
      ['auth', 'status', '--json'],
      { windowsHide: true, timeout: 8000 },
    )
    return JSON.parse(out.stdout).loggedIn === true
  } catch {
    return false
  }
}
function workerEligibility(r, key) {
  if (r.provider === 'ChatGPT') return 'Browser handoff only'
  if (r.provider === 'Antigravity' && r.kind !== 'cli')
    return 'Import into Antigravity CLI first'
  if (r.kind === 'background' || live.has(key) || running.has(key))
    return 'Session already connected'
  if (r.status && r.status !== 'idle') return 'Session is busy'
  if (!r.cwd && r.provider === 'Claude') {
    try {
      sessions.history(r)
    } catch {}
  }
  if (
    !r.cwd ||
    !path.isAbsolute(r.cwd) ||
    !fs.statSync(r.cwd, { throwIfNoEntry: false })?.isDirectory()
  )
    return 'Workspace missing'
  if (!bin(r.provider)) return 'CLI missing'
  try {
    coordinator.workerArgs(r)
  } catch {
    return 'Unsupported destination'
  }
  return null
}
async function deliver(plan, pool, allowUnknown, models = {}) {
  await Promise.all([refresh(), quotas()])
  const claudeReady =
    !pool.some((r) => r.provider === 'Claude') || (await claudeSignedIn())
  await Promise.all(
    plan.tasks.map(async (task) => {
      const r = rows.get(task.key),
        original = pool.find((w) => w.key === task.key)
      const hold = (why) => {
        task.delivery = 'Held · ' + why
      }
      if (
        !r ||
        !original ||
        r.id !== original.id ||
        r.provider !== original.provider ||
        r.kind !== original.kind
      )
        return hold('Session changed')
      const reason = workerEligibility(r, task.key)
      if (reason) return hold(reason)
      if (r.cwd !== original.cwd || r.time !== original.time)
        return hold('Workspace or session changed during planning')
      if (r.provider === 'Claude' && !claudeReady)
        return hold('Sign in to Claude Code')
      const left = coordinator.available(readings[r.provider])
      if (left === null ? !allowUnknown : left <= 10)
        return hold('Capacity changed')
      running.add(task.key)
      try {
        send(
          'dispatch',
          task.key,
          'Submitting to ' + r.provider + ' · ' + r.title,
        )
        task.report = await coordinator.submit(
          bin(r.provider),
          r,
          task.task,
          models[r.provider],
        )
        task.delivery = 'Reply received'
      } catch {
        task.delivery =
          'Delivery uncertain · inspect the session before retrying'
      } finally {
        running.delete(task.key)
      }
    }),
  )
}
async function coordinate({
  brief,
  workers,
  allowUnknown,
  updates = [],
  lead = 'Codex',
  auto = false,
  models = {},
}) {
  if (!coordinator.leads.includes(lead) || typeof auto !== 'boolean')
    throw Error('Invalid coordinator')
  if (typeof models !== 'object' || models === null) models = {}
  models = Object.fromEntries(
    coordinator.leads.map((name) => [name, coordinator.checkModel(models[name])]),
  )
  if (planning) throw Error('A plan is already running')
  if (
    typeof brief !== 'string' ||
    !brief.trim() ||
    brief.length > 16000 ||
    !Array.isArray(workers) ||
    !workers.length ||
    workers.length > 12
  )
    throw Error('Provide a goal and 1–12 sessions.')
  if (
    !Array.isArray(updates) ||
    updates.length > 12 ||
    updates.some((u) => typeof u !== 'string' || u.length > 5000)
  )
    throw Error('Limit each worker report to 5,000 characters.')
  planning = true
  try {
    await Promise.all([quotas(), refresh()])
    if (lead === 'Claude' && !(await claudeSignedIn()))
      throw Error(
        'Claude Desktop usage is separate from CLI sign-in. Sign in once with claude auth login to use Claude as coordinator.',
      )
    const remaining = coordinator.available(readings[lead])
    if (remaining === null ? !allowUnknown : remaining <= 10)
      throw Error(
        lead +
          ' coordinator needs capacity above the 10% reserve. Unknown usage requires opt-in.',
      )
    const unique = new Set()
    const pool = workers.map(({ key, manual }) => {
      const r = rows.get(key)
      if (
        !r ||
        unique.has(key) ||
        key.startsWith('question:') ||
        (r.status && r.status !== 'idle')
      )
        throw Error(
          'A selected session is unavailable or busy. Review your team.',
        )
      if (auto) {
        const reason = workerEligibility(r, key)
        if (reason)
          throw Error(
            r.provider +
              ' · ' +
              reason +
              '. Deselect this session or use draft mode.',
          )
      }
      unique.add(key)
      // ChatGPT has no usage limit, so it is never held back for capacity.
      const left =
        r.provider === 'ChatGPT'
          ? null
          : coordinator.available(readings[r.provider] || manual)
      if (r.provider !== 'ChatGPT' && (left === null ? !allowUnknown : left <= 10))
        throw Error('Check capacity for ' + r.provider + '. No plan sent.')
      return {
        key,
        provider: r.provider,
        id: r.id,
        kind: r.kind,
        time: r.time,
        cwd: r.cwd,
        title: r.title?.slice(0, 160),
        status: r.status || 'history',
        left,
      }
    })
    if (
      (await confirm({
        message: auto
          ? 'Plan with ' + lead + (models[lead] ? ' (' + models[lead] + ')' : '') + ' and automatically submit assignments?'
          : 'Create a plan with ' + lead + (models[lead] ? ' (' + models[lead] + ')' : '') + '?',
        detail:
          'Sends your goal, selected session titles, provider names, status and remaining percentages to ' +
          lead +
          '. Includes ' +
          updates.length +
          ' explicitly added worker reports. ' +
          (auto
            ? 'Generated instructions will go directly to these sessions, without another review. CLI permissions apply. Only select inactive sessions in trusted projects.'
            : 'No assignments will be sent.') +
          '\n\n' +
          pool
            .map(
              (r) =>
                r.provider +
                (models[r.provider] ? ' (' + models[r.provider] + ')' : '') +
                ' · ' +
                r.title +
                (auto ? ' · ' + r.id + ' · ' + r.cwd : ''),
            )
            .join('\n'),
      })) !== 1
    )
      return null
    const plan = await coordinator.plan(
      bin(lead),
      brief,
      pool,
      remaining,
      updates,
      lead,
      models[lead],
    )
    if (auto) await deliver(plan, pool, allowUnknown, models)
    quotas()
    return plan
  } finally {
    planning = false
  }
}
let modelList, modelsLoading
async function models() {
  if (!modelsLoading)
    modelsLoading = coordinator
      .listModels(bin)
      .then((list) => {
        modelList = list
        send('models', list)
        return list
      })
      .finally(() => (modelsLoading = null))
  return modelsLoading
}
const cleanupTasks = {
  survey:
    'Survey the repository first: git status, branches, git worktree list, stashes, unpushed commits and branches already merged into the default branch. Summarise what you find before changing anything.',
  commit:
    'Group uncommitted changes into logical commits with clear messages. Show me the proposed grouping and messages before committing. Never commit secrets, build output or files ignored by the project.',
  merge:
    'For branches and worktrees whose work looks finished, propose merging them into the default branch. Ask me before each merge, and stop if there are conflicts you cannot resolve with certainty.',
  prune:
    'List worktrees and local branches that are fully merged or whose folders no longer exist, and ask me before removing each one. Never remove a worktree with uncommitted or unmerged work.',
  push: 'When I confirm, push the cleaned-up branches to their upstream. Never force-push.',
}
let cleanupSerial = 0
async function cleanup({ project, provider, model = '', tasks = [], notes = '' }) {
  if (!coordinator.leads.includes(provider)) throw Error('Choose an agent')
  model = coordinator.checkModel(model)
  if (
    typeof project !== 'string' ||
    !path.isAbsolute(project) ||
    !fs.statSync(project, { throwIfNoEntry: false })?.isDirectory()
  )
    throw Error('Project folder not found')
  if (
    !Array.isArray(tasks) ||
    !tasks.length ||
    tasks.some((t) => !cleanupTasks[t])
  )
    throw Error('Choose at least one clean-up step')
  if (typeof notes !== 'string' || notes.length > 4000)
    throw Error('Keep notes under 4,000 characters')
  const exe = bin(provider)
  if (!exe)
    throw Error(
      provider + ' CLI not found. Set FDERA_' + provider.toUpperCase() + '_BIN.',
    )
  const name = project.split(/[\\/]/).filter(Boolean).pop()
  const steps = ['survey', ...tasks.filter((t) => t !== 'survey')]
  const prompt =
    'Fdera project clean-up for ' +
    project +
    '.\n\nWork through these steps in order. Ask me questions whenever intent is unclear, and get my explicit confirmation before any commit, merge, deletion or push. Never force-push, reset, discard uncommitted changes or delete unmerged work. Follow the project rules (AGENTS.md, CLAUDE.md) and normal permission prompts.\n\n' +
    steps.map((t, i) => i + 1 + '. ' + cleanupTasks[t]).join('\n') +
    (notes.trim() ? '\n\nNotes from me:\n' + notes.trim() : '')
  if (
    (await confirm({
      message:
        'Start a clean-up session with ' +
        provider +
        (model ? ' · ' + model : '') +
        '?',
      detail:
        project +
        '\n\nOpens an interactive ' +
        provider +
        ' session in this project. The agent asks before every commit, merge, deletion or push, and provider permission prompts still apply.',
      confirm: 'Start clean-up',
    })) !== 1
  )
    return null
  const key = 'cleanup:' + ++cleanupSerial + '-' + Date.now()
  const args = [
    ...coordinator.modelArgs(provider, model),
    ...(provider === 'Antigravity'
      ? [
          ...(rooms.agyProject(project) ? ['--project', rooms.agyProject(project).id] : []),
          '--prompt-interactive',
          prompt,
        ]
      : [prompt]),
  ]
  const p = require('node-pty').spawn(exe, args, {
    cwd: project,
    cols: 90,
    rows: 28,
    env: { ...process.env, TERM: 'xterm-256color' },
  })
  rows.set(key, {
    provider,
    title: 'Clean up · ' + name + (model ? ' · ' + model : ''),
    time: Date.now(),
    status: 'Connected',
    kind: 'cli',
    cwd: project,
    id: key,
  })
  live.set(key, p)
  send('live', live.size)
  publish()
  p.onData((data) => send('data', key, data))
  p.onExit(({ exitCode }) => {
    live.delete(key)
    send('live', live.size)
    send('exit', key, exitCode)
  })
  return key
}
const roomBusy = new Set()
const busyTask = rooms.busyPattern
// Rooms are shared with any other Fdera process using the same data folder.
const roomStore = rooms.openStore(undefined, {
  busy: (r) => roomBusy.has(r.id) || r.tasks?.some((t) => busyTask.test(t.state)),
})
const roomList = roomStore.list
// Running work whose owning process is gone cannot be followed any more;
// rooms another live process runs are left alone.
if (rooms.interruptStale(roomList))
  try {
    roomStore.save()
  } catch {}
function publishRooms() {
  send(
    'rooms',
    roomList.map((r) => (rooms.ownedByOther(r) ? { ...r, otherProcess: true } : r)),
  )
}
function storeRooms() {
  try {
    roomStore.save()
  } catch (e) {
    send('error', 0, 'Could not save rooms: ' + e.message)
  }
  publishRooms()
}
const inOtherProcess = (room) => {
  if (rooms.ownedByOther(room)) throw Error('This room is running in another Fdera process. Wait for it to finish.')
}
// Pick up changes other processes make, and keep our heartbeat fresh.
fs.watchFile(rooms.file(), { interval: 1500, persistent: false }, () => {
  try {
    if (roomStore.reload()) publishRooms()
  } catch {}
})
setInterval(() => {
  if (roomList.some((r) => roomBusy.has(r.id) || r.tasks?.some((t) => busyTask.test(t.state)))) storeRooms()
}, rooms.heartbeatMs).unref()
function findRoom(id) {
  const room = roomList.find((r) => r.id === id)
  if (!room) throw Error('Room not found. It may have been deleted.')
  return room
}
function roomLog(room, from, kind, text) {
  room.thread.push({ at: Date.now(), from, kind, text: String(text).slice(0, 8000) })
  room.thread = room.thread.slice(-200)
  room.updated = Date.now()
}
const roomRunning = (room) => room.tasks.some((t) => busyTask.test(t.state))
async function modelCatalog() {
  if (modelList) return modelList
  try {
    return await models()
  } catch {
    return {}
  }
}
async function roomPlan(room) {
  inOtherProcess(room)
  if (roomBusy.has(room.id) || roomRunning(room))
    throw Error('Agents in this room are still working.')
  if (planning) throw Error('A plan is already running')
  planning = true
  roomBusy.add(room.id)
  try {
    await Promise.all([quotas(), refresh()])
    const lead = room.lead
    if (lead === 'Claude' && !(await claudeSignedIn()))
      throw Error('Sign in once with claude auth login to use Claude as coordinator.')
    const remaining = coordinator.available(readings[lead])
    if (remaining === null ? !room.allowUnknown : remaining <= 10)
      throw Error(
        lead + ' needs capacity above the 10% reserve. Unknown usage requires the room option.',
      )
    const roles = rooms.loadRoles(room.project)
    const input = rooms.planInput(room, {
      roles,
      lists: await modelCatalog(),
      left: (p) => coordinator.available(readings[p]),
    })
    const updates = rooms.reports(room)
    if (
      (await confirm({
        message:
          'Plan ' + (room.tasks.length ? 'the next round' : 'this room') + ' with ' + lead +
          (room.leadModel ? ' (' + room.leadModel.replace('@', ' · ') + ')' : '') + '?',
        detail:
          'Sends the room goal, your notes' +
          (updates.length ? ', ' + updates.length + ' agent reports' : '') +
          ', and each agent’s role, model and remaining capacity to ' + lead +
          '. Nothing starts until you review the plan.\n\n' +
          'Agent timeout: ' + (room.timeoutMinutes || 15) + ' minutes' +
          (room.edits && room.allowedTools?.length ? '\nClaude may run without asking: ' + room.allowedTools.join(', ') : '') +
          '\n\n' +
          room.agents.map((a, i) => rooms.agentLabel(a, i, room.agents, roles)).join('\n'),
        confirm: 'Create plan',
      })) !== 1
    )
      return null
    room.state = 'Planning'
    storeRooms()
    const plan = await coordinator.planRoom(bin(lead), lead, room.leadModel, input, updates)
    rooms.applyPlan(room, plan, roles)
    storeRooms()
    quotas()
    return true
  } catch (e) {
    room.state = 'Plan failed'
    roomLog(room, 'Fdera', 'error', e.message)
    storeRooms()
    throw e
  } finally {
    planning = false
    roomBusy.delete(room.id)
  }
}
// The page shows the plan for review; this receives what the user approved:
// which assignments to run and their (possibly edited) text.
async function roomStart(room, approved, commands) {
  inOtherProcess(room)
  if (roomBusy.has(room.id) || roomRunning(room))
    throw Error('Agents in this room are still working.')
  const proposed = room.tasks.filter((t) => t.state === 'Proposed')
  if (!proposed.length) throw Error('No proposed assignments. Plan a round first.')
  if (!Array.isArray(approved) || approved.length !== proposed.length)
    throw Error('The plan changed. Review it again.')
  for (const a of approved) {
    const t = proposed.find((x) => x.slot === a?.slot)
    if (!t || typeof a.run !== 'boolean' || typeof a.task !== 'string' || !a.task.trim() || a.task.length > 6000)
      throw Error('The plan changed. Review it again.')
  }
  const chosen = proposed.filter((t) => approved.find((a) => a.slot === t.slot).run)
  if (!chosen.length) throw Error('Choose at least one assignment to start.')
  // The review dialog is where the commands opt-in is confirmed.
  if (commands !== undefined) {
    if (typeof commands !== 'boolean') throw Error('Invalid room options.')
    if (commands && !room.edits) throw Error('Letting Antigravity run commands needs file edits on.')
    room.commands = commands
  }
  roomBusy.add(room.id)
  try {
    await Promise.all([quotas(), refresh()])
    const claudeReady = !chosen.some((t) => t.provider === 'Claude') || (await claudeSignedIn())
    for (const t of proposed) {
      const a = approved.find((x) => x.slot === t.slot)
      if (!a.run) {
        t.state = 'Skipped'
        continue
      }
      if (a.task.trim() !== t.task) t.edited = true
      t.task = a.task.trim()
      t.after = (t.after || []).filter((s) => chosen.some((c) => c.slot === s))
      t.state = 'Queued'
    }
    room.state = 'Running'
    roomLog(
      room,
      'You',
      'start',
      'Started ' + chosen.length + (chosen.length === 1 ? ' assignment' : ' assignments') +
        (chosen.length < proposed.length ? ', skipped ' + (proposed.length - chosen.length) : '') + '.',
    )
    storeRooms()
    runRound(room, chosen, claudeReady).finally(() => {
      room.state = room.tasks.some((t) => /^(Held|Failed)/.test(t.state))
        ? 'Round finished · needs attention'
        : 'Round finished'
      storeRooms()
      refresh().catch(() => {})
      quotas()
    })
    return true
  } finally {
    roomBusy.delete(room.id)
  }
}
// Starts each assignment once the assignments it depends on have reported.
function runRound(room, tasks, claudeReady) {
  const outcome = new Map()
  const started = new Set()
  return new Promise((resolve) => {
    const tick = () => {
      let changed = true
      while (changed) {
        changed = false
        for (const t of tasks) {
          if (started.has(t.slot)) continue
          const deps = t.after || []
          if (deps.some((s) => outcome.get(s) === false)) {
            started.add(t.slot)
            outcome.set(t.slot, false)
            t.state = 'Held · an assignment it depends on did not finish'
            changed = true
          } else if (deps.every((s) => outcome.get(s) === true)) {
            started.add(t.slot)
            changed = true
            roomTask(room, t, claudeReady).then(() => {
              outcome.set(t.slot, t.state === 'Reported')
              tick()
            })
          } else {
            t.state =
              'Waiting for ' +
              deps
                .filter((s) => !outcome.has(s))
                .map((s) => tasks.find((x) => x.slot === s)?.title)
                .join(', ')
          }
        }
      }
      storeRooms()
      if (outcome.size === tasks.length) resolve()
    }
    tick()
  })
}
async function roomTask(room, task, claudeReady) {
  const agent = room.agents[task.slot]
  const roles = rooms.loadRoles(room.project)
  const label = rooms.agentLabel(agent, task.slot, room.agents, roles)
  const hold = (why) => {
    task.state = 'Held · ' + why
    roomLog(room, 'Fdera', 'error', label + ' held: ' + why)
    storeRooms()
  }
  const exe = bin(agent.provider)
  if (!exe) return hold(agent.provider + ' CLI not found')
  if (agent.provider === 'Claude' && !claudeReady) return hold('Sign in to Claude Code')
  const left = coordinator.available(readings[agent.provider])
  if (left === null ? !room.allowUnknown : left <= 10)
    return hold(left === null ? 'Usage unknown' : 'Capacity at reserve')
  let key = rooms.sessionKey(agent)
  if (key && (live.has(key) || running.has(key))) return hold('Its session is open in Fdera')
  const known = key && rows.get(key)
  if (known?.status && known.status !== 'idle') return hold('Its session is busy')
  if (key) running.add(key)
  task.state = agent.session ? 'Continuing session' : 'Starting session'
  delete task.error
  task.session = key
  storeRooms()
  try {
    const result = await coordinator.startAgent(
      exe,
      agent.provider,
      agent.folder || room.project,
      rooms.prompt(room, task, roles),
      {
        model: agent.model,
        edits: room.edits,
        commands: agent.provider === 'Antigravity' && room.edits && room.commands === true,
        timeoutMinutes: room.timeoutMinutes,
        allowedTools: agent.provider === 'Claude' && room.edits ? room.allowedTools : undefined,
        resume: !!agent.session,
        session: agent.session,
        project: agent.provider === 'Antigravity' ? rooms.agyProject(agent.folder || room.project)?.id : undefined,
      },
      (id) => {
        if (!agent.session) agent.session = id
        if (!key) {
          key = rooms.sessionKey(agent)
          running.add(key)
        }
        task.session = key
        task.state = 'Working'
        storeRooms()
        refresh().catch(() => {})
      },
    )
    task.report = result.report
    task.state = 'Reported'
    roomLog(room, label, 'report', result.report)
    Object.assign(room.thread.at(-1), { title: task.title, slot: task.slot })
  } catch (e) {
    task.state = 'Failed · open its session before retrying'
    task.error = String(e?.message || 'It finished without a reply.').slice(0, 600)
    roomLog(room, 'Fdera', 'error', label + ' stopped. ' + task.error)
  } finally {
    if (key) running.delete(key)
    storeRooms()
  }
}
async function room(value) {
  const { action, id } = value || {}
  if (action === 'list') return publishRooms()
  if (action === 'roles') {
    if (typeof value.project !== 'string' || !path.isAbsolute(value.project)) return []
    return {
      roles: rooms.loadRoles(value.project).map(({ body, ...rest }) => rest),
      antigravity: rooms.agyProject(value.project),
    }
  }
  if (action === 'create') {
    const created = rooms.create(value.room, coordinator.checkModel)
    created.tools = { Antigravity: rooms.agyProject(created.project) }
    roomList.unshift(created)
    storeRooms()
    return created.id
  }
  const target = findRoom(id)
  if (action === 'note' || action === 'plan' || action === 'start') inOtherProcess(target)
  if (action === 'plan') return roomPlan(target)
  if (action === 'start') return roomStart(target, value.approved, value.commands)
  if (action === 'note') {
    rooms.note(target, value.text)
    storeRooms()
    return true
  }
  if (action === 'remove') {
    if (roomRunning(target)) throw Error('Wait for the agents to finish first.')
    inOtherProcess(target)
    roomStore.remove(target)
    storeRooms()
    return true
  }
  throw Error('Unknown room action')
}
async function handle([op, id, key, value, extra]) {
  try {
    if (op === 'models') {
      if (modelList) send('models', modelList)
      if (!modelList || key) await models()
      return
    }
    if (op === 'room') {
      send('result', id, (await room(key)) ?? null)
      return
    }
    if (op === 'cleanup') {
      send('result', id, await cleanup(key || {}))
      return
    }
    if (op === 'usage') {
      await quotas()
      return
    }
    if (op === 'coordinate') {
      send('result', id, await coordinate(key))
      return
    }
    if (op === 'decision') {
      confirms.get(id)?.(key ? 1 : 0)
      confirms.delete(id)
      return
    }
    if (op === 'input') return live.get(key)?.write(value)
    if (op === 'resize') return live.get(key)?.resize(value, extra)
    if (op === 'init') {
      ;({ rows, errors } = sessions.catalog())
      publish()
      publishRooms()
      await refresh()
      return
    }
    if (op === 'history')
      send(
        'result',
        id,
        key?.startsWith('cleanup:')
          ? {
              cwd: rows.get(key)?.cwd,
              messages: [],
              error:
                'This clean-up session has ended. Find the full conversation under Sessions.',
            }
          : sessions.history(rows.get(key)),
      )
    else if (op === 'open') send('result', id, await open(key, value))
    else if (op === 'answer') send('result', id, await answer(key, value))
  } catch (e) {
    send('error', id, e.message)
  }
}
require('node:readline')
  .createInterface({ input: process.stdin })
  .on('line', (line) => {
    try {
      handle(JSON.parse(line))
    } catch {}
  })
  .on('close', () => {
    for (const p of live.values()) p.kill()
    process.exit()
  })
setInterval(() => {
  if (rows) refresh().catch((e) => send('error', 0, e.message))
}, 7000).unref()
