// Rooms: a coordinator plans a goal across agents with roles, Fdera starts
// their sessions after you review the plan, and every plan, report and note
// stays in one thread. Service side: rooms.cjs and the "room" op.
const commandsHint =
  'Off: a background run stops when Antigravity needs approval for a command. On: it runs commands without asking, inside its terminal sandbox (agy auto mode). Needs file edits on.'
let roomList = [],
  projectList = [],
  currentRoom = null,
  roomRoles = { project: '', roles: [], antigravity: null },
  feedFilter = 'all'
// Agent transcripts for the room feed, by session key.
const transcripts = new Map()
const roomAgentNames = ['Claude', 'Codex', 'Antigravity']
const roomBase = (p) => p.split(/[\\/]/).filter(Boolean).pop() || p
const roomTime = (t) =>
  new Date(t).toLocaleString(undefined, { weekday: 'short', hour: 'numeric', minute: '2-digit' })
const busyState = (s) => /^(Queued|Waiting|Starting|Continuing|Working)/.test(s || '')
function stateTone(s) {
  if (busyState(s)) return 'working'
  if (/^(Held|Failed|Interrupted|Plan failed)/.test(s || '')) return 'problem'
  if (/^(Reported|Round finished)/.test(s || '')) return 'done'
  return ''
}
function updateRooms(list) {
  roomList = Array.isArray(list) ? list : []
  renderRoomStrip()
  if (currentRoom && !$('room').hidden) {
    if (roomList.some((r) => r.id === currentRoom)) renderRoom()
    else closeRoom()
  }
}
function updateProjects(list) {
  projectList = Array.isArray(list) ? list.filter((p) => typeof p === 'string') : []
}
async function rolesFor(project) {
  if (!project) return { roles: [], antigravity: null }
  if (roomRoles.project === project) return roomRoles
  try {
    const r = await chat.room({ action: 'roles', project })
    roomRoles = { project, roles: r?.roles || [], antigravity: r?.antigravity || null }
  } catch {
    roomRoles = { project, roles: [], antigravity: null }
  }
  return roomRoles
}
function roleName(id) {
  return roomRoles.roles.find((r) => r.id === id)?.name || ''
}
function agentName(room, slot) {
  const a = room.agents[slot]
  const same = room.agents.filter((x) => x.provider === a.provider).length > 1
  const n = room.agents.slice(0, slot + 1).filter((x) => x.provider === a.provider).length
  const role = roleName(a.role)
  return (role ? role + ' · ' : '') + a.provider + (same && !role ? ' ' + n : '')
}
function renderRoomStrip() {
  const box = $('rooms')
  if (!box) return
  box.replaceChildren()
  const head = make('div', '', 'bar')
  const title = make('div')
  title.append(
    make('h2', 'Rooms'),
    make('small', 'Give a goal to a team of agents with roles. The coordinator plans, you review, and Fdera starts their sessions in the project.'),
  )
  const add = make('button', '+ New room', 'accent')
  add.onclick = () => newRoomDialog()
  head.append(title, add)
  box.append(head)
  // Every room is listed; rooms outside the selected project come last
  // and say which project they run in.
  const scope = roots[0]?.toLowerCase()
  const here = (r) => !scope || r.project.toLowerCase().startsWith(scope)
  const shown = [...roomList.filter(here), ...roomList.filter((r) => !here(r))]
  if (!shown.length) return
  const list = make('div', '', 'roomlist')
  for (const r of shown) {
    const b = make('button', '', 'roomcard ' + stateTone(r.state) + (here(r) ? '' : ' elsewhere'))
    if (!here(r)) b.title = 'Runs in ' + r.project
    b.append(
      make('strong', r.name),
      make('small', roomBase(r.project) + ' · ' + r.agents.length + (r.agents.length === 1 ? ' agent' : ' agents')),
      make('small', r.state, 'state'),
    )
    b.onclick = () => showRoom(r.id)
    list.append(b)
  }
  box.append(list)
}
function roomProjects() {
  const seen = new Set()
  return [...projectList, ...roots, ...roomList.map((r) => r.project)].filter((p) => {
    const k = p?.toLowerCase()
    if (!p || seen.has(k)) return false
    seen.add(k)
    return true
  })
}
async function newRoomDialog(draft) {
  const projects = roomProjects()
  const state = draft || {
    name: '',
    // Only preselect when a project filter is active; otherwise ask.
    project: roots[0] || '',
    lead: $('lead')?.value || 'Claude',
    leadModel: modelFor($('lead')?.value || 'Claude'),
    agents: roomAgentNames.map((n) => ({ provider: n, model: modelFor(n), role: '' })),
    brief: $('brief')?.value || '',
    edits: false,
    commands: false,
    allowUnknown: false,
    timeoutMinutes: '',
    allowedTools: '',
  }
  const form = make('div', '', 'cleanup roomform')
  const field = (label, el, hint) => {
    form.append(make('label', label), el)
    if (hint) form.append(hint)
  }
  // Project first: roles and tool projects depend on it.
  const project = make('select')
  project.append(new Option('Choose a project…', ''))
  for (const p of projects) project.append(new Option(roomBase(p) + ' · ' + p, p))
  project.value = state.project
  const toolsLine = make('small', '', 'hint tools')
  field('Project', project, toolsLine)
  const name = make('input')
  name.maxLength = 80
  name.placeholder = 'e.g. Blocchi go-live and GTM'
  name.value = state.name
  name.oninput = () => (state.name = name.value)
  field('Room name', name)
  const brief = make('textarea')
  brief.rows = 4
  brief.maxLength = 16000
  brief.placeholder = 'What should the room accomplish? Include what is already done and what to check.'
  brief.value = state.brief
  brief.oninput = () => (state.brief = brief.value)
  field('Goal', brief)
  // Coordinator
  const leadRow = make('div', '', 'segmented')
  const leadModel = make('div')
  const drawLead = () =>
    leadModel.replaceChildren(
      modelPicker(state.lead, state.leadModel, (id) => {
        state.leadModel = id
        drawLead()
      }),
    )
  for (const n of roomAgentNames) {
    const b = make('button', n, n === state.lead ? 'active' : '')
    b.type = 'button'
    b.onclick = () => {
      state.lead = n
      state.leadModel = modelFor(n)
      for (const x of leadRow.children) x.classList.toggle('active', x === b)
      drawLead()
    }
    leadRow.append(b)
  }
  drawLead()
  field('Coordinator', leadRow)
  form.append(leadModel)
  // Agents: any mix of providers, each with a role, model and effort.
  const agentBox = make('div', '', 'roomagents')
  const boxes = {}
  const drawAgents = () => {
    if (boxes.commands) syncOptions()
    agentBox.replaceChildren()
    state.agents.forEach((a, i) => {
      const row = make('div', '', 'roomagent')
      const who = make('select', '', 'provider')
      for (const n of roomAgentNames) who.append(new Option(n, n))
      who.value = a.provider
      who.onchange = () => {
        a.provider = who.value
        a.model = modelFor(who.value)
        drawAgents()
      }
      const role = make('select', '', 'role')
      role.append(new Option('No role', ''))
      for (const [label, list] of [
        ['This project', roomRoles.roles.filter((r) => r.project)],
        ['General', roomRoles.roles.filter((r) => !r.project)],
      ]) {
        if (!list.length) continue
        const group = make('optgroup')
        group.label = label
        for (const r of list) group.append(new Option(r.name, r.id))
        role.append(group)
      }
      role.value = roomRoles.roles.some((r) => r.id === a.role) ? a.role : ''
      role.title = roomRoles.roles.find((r) => r.id === role.value)?.description || 'Role instructions sent with every assignment'
      role.onchange = () => {
        a.role = role.value
        drawAgents()
      }
      const remove = make('button', '×', 'remove')
      remove.type = 'button'
      remove.title = 'Remove this agent'
      remove.disabled = state.agents.length === 1
      remove.onclick = () => {
        state.agents.splice(i, 1)
        drawAgents()
      }
      const top = make('div', '', 'line')
      top.append(who, role, remove)
      row.append(
        top,
        modelPicker(a.provider, a.model, (id) => {
          a.model = id
          drawAgents()
        }),
      )
      const folder = make('input')
      folder.placeholder = 'Working folder (optional): project folder or a git worktree of it'
      folder.value = a.folder || ''
      folder.title = 'Absolute path. Fdera does not create or delete worktrees.'
      folder.oninput = () => (a.folder = folder.value.trim())
      row.append(folder)
      const desc = roomRoles.roles.find((r) => r.id === a.role)?.description
      if (desc) row.append(make('small', desc, 'roledesc'))
      agentBox.append(row)
    })
    const add = make('button', '+ Add agent', 'link')
    add.type = 'button'
    add.disabled = state.agents.length >= 8
    add.onclick = () => {
      state.agents.push({ provider: 'Claude', model: modelFor('Claude'), role: '' })
      drawAgents()
    }
    agentBox.append(add)
  }
  const drawTools = () => {
    if (!state.project) {
      toolsLine.textContent = 'Choose the project the agents should work in.'
      return
    }
    const agy = roomRoles.antigravity
    toolsLine.textContent =
      'Claude and Codex sessions open in ' + state.project + '. ' +
      (agy ? 'Antigravity uses its “' + agy.name + '” project.' : 'No Antigravity project points at this folder, so it uses its default CLI project.') +
      (roomRoles.roles.some((r) => r.project) ? ' Project roles available.' : '')
  }
  project.onchange = async () => {
    state.project = project.value
    await rolesFor(state.project)
    drawTools()
    drawAgents()
  }
  await rolesFor(state.project)
  drawTools()
  drawAgents()
  field('Agents', agentBox)
  const option = (key, text, hint) => {
    const row = make('label', '', 'step')
    const box = make('input')
    box.type = 'checkbox'
    box.checked = state[key]
    box.onchange = () => {
      state[key] = box.checked
      syncOptions()
    }
    boxes[key] = { box, row }
    const info = make('div')
    info.append(make('strong', text), make('small', hint))
    row.append(box, info)
    return row
  }
  const options = make('div', '', 'steps')
  options.append(
    option('edits', 'Let agents edit files', 'Off: agents investigate and report only. On: they may change files for their assignment; commands needing approval are still refused.'),
    option('commands', 'Let Antigravity run commands', commandsHint),
    option('allowUnknown', 'Use agents with unknown usage', 'Otherwise agents without a fresh usage reading are held.'),
  )
  // Commands are a second opt-in on top of edits, for Antigravity agents only.
  function syncOptions() {
    const usable = state.edits && state.agents.some((a) => a.provider === 'Antigravity')
    if (!usable) state.commands = false
    boxes.commands.box.checked = state.commands
    boxes.commands.box.disabled = !usable
    boxes.commands.row.classList.toggle('off', !usable)
  }
  syncOptions()
  field('Options', options)
  const timeout = make('input')
  timeout.type = 'number'
  timeout.min = 5
  timeout.max = 180
  timeout.placeholder = '15'
  timeout.value = state.timeoutMinutes
  timeout.oninput = () => (state.timeoutMinutes = timeout.value)
  field('Agent timeout (minutes, 5–180, default 15)', timeout)
  const tools = make('textarea')
  tools.rows = 3
  tools.placeholder = 'Bash(npx vitest run:*)\nBash(git commit:*)'
  tools.value = state.allowedTools
  tools.oninput = () => (state.allowedTools = tools.value)
  field('Allowed Claude commands (one rule per line; needs file edits on)', tools, make('small', 'Claude rules such as Bash(git commit:*), or Read, Grep, Glob, Edit, Write. Anything not listed is still refused. Bash(*) is rejected. You confirm the list before agents start.', 'hint'))
  form.append(
    make('small', 'The coordinator gets each agent’s role, model, effort and remaining capacity, and plans who does what. You review the plan before anything starts.', 'hint'),
  )
  const hook = () => {
    drawLead()
    drawAgents()
    syncOptions()
  }
  modelHooks.add(hook)
  name.autofocus = !!state.project
  project.autofocus = !state.project
  const ok = await dialogs.form({
    title: 'New room',
    message: 'Coordinate agents on one goal',
    body: form,
    confirm: 'Create room and plan',
  })
  modelHooks.delete(hook)
  if (!ok) return
  try {
    if (!state.project) throw Error('Choose the project the agents should work in.')
    const id = await chat.room({
      action: 'create',
      room: {
        name: state.name,
        project: state.project,
        lead: state.lead,
        leadModel: state.leadModel,
        agents: state.agents.map(({ provider, model, role, folder }) => ({ provider, model, role, ...(folder ? { folder } : {}) })),
        brief: state.brief,
        edits: state.edits,
        commands: state.commands,
        allowUnknown: state.allowUnknown,
        ...(String(state.timeoutMinutes).trim() ? { timeoutMinutes: Number(state.timeoutMinutes) } : {}),
        ...(state.allowedTools.trim() ? { allowedTools: state.allowedTools.split(/\r?\n/).map((x) => x.trim()).filter(Boolean) } : {}),
      },
    })
    showRoom(id)
    roomAction('plan')
  } catch (e) {
    await dialogs.notify('Room not created', e.message)
    newRoomDialog(state)
  }
}
async function showRoom(id) {
  if (currentRoom !== id) feedFilter = 'all'
  currentRoom = id
  visible = false
  $('control').hidden = true
  hidePages()
  $('room').hidden = false
  document.body.classList.add('coordinating')
  const room = roomList.find((r) => r.id === id)
  if (room) await rolesFor(room.project)
  renderRoom()
  if (room) startFeed(room)
}
function closeRoom() {
  currentRoom = null
  showControl()
}
let roomPending = ''
async function roomAction(action) {
  roomPending = action
  renderRoom()
  try {
    await chat.room({ action, id: currentRoom })
  } catch (e) {
    dialogs.notify(action === 'plan' ? 'No plan created' : 'Not done', e.message)
  } finally {
    roomPending = ''
    renderRoom()
  }
}
// Review before start: what each agent will do, with the chance to edit or
// skip an assignment. This is the confirmation; the service checks it.
async function reviewStart() {
  const room = roomList.find((r) => r.id === currentRoom)
  if (!room) return
  const proposed = room.tasks.filter((t) => t.state === 'Proposed')
  const picks = proposed.map((t) => ({ slot: t.slot, run: true, task: t.task }))
  const body = make('div', '', 'review')
  const where = make('div', '', 'reviewwhere')
  where.append(
    make('strong', roomBase(room.project)),
    make('small', room.project),
    make('span', room.edits ? 'Agents may edit files' : 'Read-only: agents report, no file changes', 'badge ' + (room.edits ? 'edit' : 'read')),
  )
  if (room.tools?.Antigravity && room.agents.some((a) => a.provider === 'Antigravity'))
    where.append(make('small', 'Antigravity project: ' + room.tools.Antigravity.name))
  where.append(make('small', 'Agent timeout: ' + (room.timeoutMinutes || 15) + ' minutes'))
  body.append(where)
  if (room.allowedTools?.length && room.edits) {
    const rules = make('div', '', 'reviewrules')
    rules.append(make('strong', 'Claude may run without asking:'), make('small', room.allowedTools.join('\n')))
    rules.lastChild.style.whiteSpace = 'pre-wrap'
    body.append(rules)
  }
  // Confirmed here, with the assignments: Antigravity may run commands.
  let commands
  if (room.edits && proposed.some((t) => room.agents[t.slot]?.provider === 'Antigravity')) {
    commands = room.commands === true
    const row = make('label', '', 'step')
    const box = make('input')
    box.type = 'checkbox'
    box.checked = commands
    box.onchange = () => (commands = box.checked)
    const info = make('div')
    info.append(make('strong', 'Let Antigravity run commands'), make('small', commandsHint))
    row.append(box, info)
    const wrap = make('div', '', 'steps reviewopt')
    wrap.append(row)
    body.append(wrap)
  }
  const count = make('span')
  const recount = () => {
    const n = picks.filter((p) => p.run).length
    count.textContent = n + ' of ' + picks.length + ' selected'
  }
  for (const t of proposed) {
    const pick = picks.find((p) => p.slot === t.slot)
    const a = room.agents[t.slot]
    const card = make('section', '', 'reviewcard')
    const head = make('label', '', 'reviewhead')
    const box = make('input')
    box.type = 'checkbox'
    box.checked = true
    box.onchange = () => {
      pick.run = box.checked
      card.classList.toggle('off', !box.checked)
      recount()
    }
    const info = make('div')
    info.append(make('strong', t.title || 'Assignment'), make('small', agentName(room, t.slot) + ' · ' + choiceLabel(a.provider, a.model) + (a.session ? ' · continues its session' : ' · new session') + (a.folder ? ' · folder ' + a.folder : '')))
    head.append(box, info)
    card.append(head)
    const usage = capacity(a.provider)
    const warn = []
    if (usage === null && !room.allowUnknown) warn.push('No fresh usage reading for ' + a.provider + ': it will be held.')
    else if (usage !== null && usage <= 10) warn.push(a.provider + ' is at its reserve: it will be held.')
    const role = roomRoles.roles.find((r) => r.id === a.role)
    if (role?.edits && !room.edits) warn.push(role.name + ' normally edits files, but this room is read-only.')
    if (t.after?.length)
      card.append(make('small', 'Starts after: ' + t.after.map((s) => room.tasks.find((x) => x.slot === s)?.title || 'slot ' + s).join(', '), 'after'))
    for (const w of warn) card.append(make('small', w, 'warning'))
    const text = make('textarea')
    text.rows = 5
    text.maxLength = 6000
    text.value = t.task
    text.oninput = () => (pick.task = text.value)
    const details = make('details')
    details.append(make('summary', 'Instructions it will receive'), text)
    if (t.verification) details.append(make('small', 'Done when: ' + t.verification, 'hint'))
    card.append(details)
    body.append(card)
  }
  recount()
  body.append(count)
  const ok = await dialogs.form({
    title: room.name,
    message: 'Review and start agents',
    body,
    confirm: 'Start selected',
  })
  if (!ok) return
  roomPending = 'start'
  renderRoom()
  try {
    await chat.room({ action: 'start', id: room.id, approved: picks, commands })
  } catch (e) {
    dialogs.notify('Agents not started', e.message)
  } finally {
    roomPending = ''
    renderRoom()
  }
}
function planCard(plan, room) {
  const box = make('div', '', 'plancard')
  box.append(messageBody(plan.summary))
  const grid = make('div', '', 'plangrid')
  for (const a of plan.assignments) {
    const task = room.tasks.find((t) => t.slot === a.slot && t.title === a.title)
    const card = make('section', '', 'assign ' + stateTone(task?.state))
    const top = make('div', '', 'assigntop')
    top.append(make('small', a.agent), make('small', task?.state || '', 'state'))
    card.append(top, make('strong', a.title))
    if (a.why) card.append(make('p', a.why, 'why'))
    if (a.after?.length)
      card.append(
        make('small', '↳ after ' + a.after.map((s) => plan.assignments.find((x) => x.slot === s)?.title || 'slot ' + s).join(', '), 'after'),
      )
    const more = make('details')
    more.append(make('summary', 'Details'), messageBody(a.task))
    if (a.verification) more.append(make('p', 'Done when: ' + a.verification, 'why'))
    card.append(more)
    grid.append(card)
  }
  box.append(grid)
  if (plan.dependencies?.trim()) {
    const dep = make('details', '', 'deps')
    dep.append(make('summary', 'Sequencing and dependencies'), messageBody(plan.dependencies))
    box.append(dep)
  }
  if (plan.idle?.length) box.append(make('small', 'Not used this round: ' + plan.idle.join(', '), 'hint'))
  return box
}
function openInSessions(key) {
  if (!rows.some((r) => r.key === key)) {
    dialogs.notify('Session not listed yet', 'Fdera refreshes sessions every few seconds. Try again shortly.')
    return
  }
  visible = true
  document.body.classList.remove('coordinating')
  hidePages()
  $('control').hidden = true
  $('back').hidden = false
  $('back').textContent = '← Room'
  queue = false
  archived = false
  provider = ''
  $('filter').value = ''
  choose(key)
}
const sessionKeyOf = (a) =>
  a.session ? { Claude: 'claude', Codex: 'codex', Antigravity: 'agy' }[a.provider] + ':' + a.session : null
const agentColors = ['#6be6c3', '#8fb8ff', '#ffb38a', '#f08ccf', '#d6e07a', '#7fd6ff', '#c9a7ff', '#ff9e9e']
const agentColor = (slot) => agentColors[slot % agentColors.length]
async function loadTranscripts(room, onlyBusy) {
  await Promise.all(
    room.agents.map(async (a, slot) => {
      const key = sessionKeyOf(a)
      if (!key) return
      const task = room.tasks.find((t) => t.slot === slot)
      if (onlyBusy && transcripts.has(key) && !busyState(task?.state)) return
      try {
        const h = await chat.history(key)
        transcripts.set(key, h.messages || [])
      } catch {}
    }),
  )
}
// One timeline: the room thread (goal, notes, plans, final reports) plus what
// each agent says in its own session, ordered by time.
function feedItems(room) {
  const items = room.thread.map((m, i) => {
    // Reports from before slots were recorded: match them to their task.
    if (m.kind === 'report' && !Number.isInteger(m.slot)) {
      const t = room.tasks.find((t) => t.report?.trim() === m.text.trim())
      if (t) m = { ...m, slot: t.slot, title: m.title || t.title }
    }
    return { at: m.at, order: i, source: 'room', m }
  })
  const reports = new Set(room.thread.filter((m) => m.kind === 'report').map((m) => m.text.trim()))
  room.agents.forEach((a, slot) => {
    let last = 0
    for (const m of transcripts.get(sessionKeyOf(a)) || []) {
      const at = m.at || last
      last = at
      if (m.role === 'assistant' && reports.has(m.body.trim())) continue
      items.push({ at, order: 0, source: 'agent', slot, m })
    }
  })
  const keep = (x) => {
    if (feedFilter === 'all') return true
    if (feedFilter === 'room') return x.source === 'room' && x.m.kind !== 'report'
    if (x.source === 'agent') return x.slot === feedFilter
    return x.m.kind === 'plan' || (x.m.kind === 'report' && x.m.slot === feedFilter)
  }
  return items.filter(keep).sort((x, y) => (x.at || 0) - (y.at || 0) || x.order - y.order)
}
function clamp(body, limit = 1400) {
  const el = messageBody(body)
  if (body.length <= limit) return [el]
  const wrap = make('div', '', 'clamp')
  const more = make('button', 'Show more', 'link more')
  more.onclick = () => {
    wrap.classList.toggle('open')
    more.textContent = wrap.classList.contains('open') ? 'Show less' : 'Show more'
  }
  wrap.append(el)
  return [wrap, more]
}
function agentArticle(room, item, previous) {
  const m = item.m
  const name = agentName(room, item.slot)
  let who, cls, label, body
  if (m.role === 'user') {
    // Fdera's assignment prompt: show its title line, full text on demand.
    const first = m.body.split('\n')[0]
    const assigned =
      first.startsWith(room.name + ' · ') || /Fdera room assignment/.test(m.body.slice(0, 400))
    who = 'to:' + item.slot
    cls = 'handoff'
    label = (assigned ? 'Assignment → ' : 'You → ') + name
    if (assigned) {
      const d = make('details')
      d.append(make('summary', first.replace(room.name + ' · ', '')), messageBody(m.body))
      body = [d]
    } else body = clamp(m.body)
  } else {
    who = 'agent:' + item.slot
    cls = 'assistant agentmsg'
    label = name
    body = clamp(m.body)
  }
  const a = make('article', '', cls + (previous === who ? ' same' : ''))
  a.style.setProperty('--agent', agentColor(item.slot))
  if (previous !== who) a.append(make('small', label + (m.at ? ' · ' + roomTime(m.at) : '')))
  a.append(...body)
  return [a, who]
}
function roomArticle(room, m, previous) {
  if (m.kind === 'start') {
    const e = make('article', m.text + ' · ' + roomTime(m.at), 'eventmsg')
    return [e, 'event']
  }
  const mine = m.from === 'You'
  const who = 'room:' + m.from + m.kind
  const same = previous === who && m.kind !== 'plan' && m.kind !== 'report'
  const a = make(
    'article',
    '',
    (mine ? 'user' : 'assistant') +
      (same ? ' same' : '') +
      (m.kind === 'error' ? ' notice' : '') +
      (m.kind === 'plan' ? ' planmsg' : '') +
      (m.kind === 'report' ? ' reportmsg' : '') +
      (m.kind === 'start' ? ' eventmsg' : ''),
  )
  if (m.kind === 'report' && Number.isInteger(m.slot)) a.style.setProperty('--agent', agentColor(m.slot))
  const kind = {
    plan: ' · plan',
    brief: ' · goal',
    note: ' · note',
    report: ' · final report' + (m.title ? ' · ' + m.title : ''),
  }[m.kind] || ''
  if (!same) a.append(make('small', m.from + kind + ' · ' + roomTime(m.at)))
  if (m.kind === 'plan' && m.plan) a.append(planCard(m.plan, room))
  else if (m.kind === 'report') a.append(...clamp(m.text))
  else a.append(messageBody(m.text))
  return [a, who]
}
function renderFeed(room) {
  const thread = $('roomThread')
  const bottom = thread.scrollHeight - thread.scrollTop - thread.clientHeight < 80
  const scroll = thread.scrollTop
  // Keep expanded details open across live refreshes.
  const open = new Set(
    [...thread.querySelectorAll('details[open] > summary, .clamp.open')].map((el) => el.textContent.slice(0, 80)),
  )
  thread.replaceChildren()
  let previous
  for (const item of feedItems(room)) {
    const [a, who] =
      item.source === 'agent' ? agentArticle(room, item, previous) : roomArticle(room, item.m, previous)
    previous = who
    thread.append(a)
  }
  for (const s of thread.querySelectorAll('details > summary'))
    if (open.has(s.textContent.slice(0, 80))) s.parentElement.open = true
  for (const c of thread.querySelectorAll('.clamp'))
    if (open.has(c.textContent.slice(0, 80))) {
      c.classList.add('open')
      c.nextSibling.textContent = 'Show less'
    }
  if (roomPending === 'plan' || room.state === 'Planning')
    thread.append(make('p', room.lead + ' is planning…', 'empty live'))
  for (const t of room.tasks.filter((t) => busyState(t.state)))
    if (feedFilter === 'all' || feedFilter === t.slot) {
      const p = make('p', agentName(room, t.slot) + ' · ' + t.state.toLowerCase() + '…', 'empty live')
      p.style.setProperty('--agent', agentColor(t.slot))
      thread.append(p)
    }
  if (!thread.children.length) thread.append(make('p', 'Nothing here yet.', 'empty'))
  thread.scrollTop = bottom ? thread.scrollHeight : scroll
}
function renderFilter(room) {
  const bar = $('roomFilter')
  bar.replaceChildren()
  const chip = (value, text, extra = '', color) => {
    const b = make('button', '', 'chip' + (feedFilter === value ? ' active' : '') + extra)
    if (color) b.style.setProperty('--agent', color)
    b.append(make('span', '', 'dot'), document.createTextNode(text))
    b.onclick = () => {
      feedFilter = value
      renderRoom()
    }
    bar.append(b)
  }
  chip('all', 'Everyone')
  chip('room', 'Coordinator and you', '', '#b59cff')
  room.agents.forEach((a, slot) => {
    const task = room.tasks.find((t) => t.slot === slot)
    chip(slot, agentName(room, slot), busyState(task?.state) ? ' busy' : '', agentColor(slot))
  })
}
let feedTimer = null
function startFeed(room) {
  clearInterval(feedTimer)
  loadTranscripts(room, false).then(renderRoom)
  feedTimer = setInterval(() => {
    const r = roomList.find((x) => x.id === currentRoom)
    if (!r || $('room').hidden) return clearInterval(feedTimer)
    if (r.tasks.some((t) => busyState(t.state))) loadTranscripts(r, true).then(renderRoom)
  }, 4000)
}
function renderRoom() {
  const room = roomList.find((r) => r.id === currentRoom)
  if (!room) return
  const running = room.tasks.some((t) => busyState(t.state))
  const proposed = room.tasks.filter((t) => t.state === 'Proposed').length
  $('roomScope').textContent =
    'Room · ' + roomBase(room.project) + ' · ' + room.project + (room.edits ? ' · agents may edit files' + (room.commands ? ' · Antigravity may run commands' : '') : ' · read-only')
  $('roomName').textContent = room.name
  $('roomState').textContent = room.otherProcess
    ? 'Running in another Fdera process · read-only here'
    : roomPending === 'plan' ? 'Planning…' : roomPending === 'start' ? 'Starting…' : room.state
  $('roomState').className = 'pill ' + stateTone(room.state)
  const plan = $('roomPlan'),
    start = $('roomStart')
  plan.textContent = room.tasks.length ? 'Plan next round' : 'Create plan'
  plan.disabled = running || !!roomPending || !!room.otherProcess
  start.textContent = proposed ? 'Review and start ' + proposed : 'Start agents'
  start.disabled = running || !proposed || !!roomPending || !!room.otherProcess
  if (room.otherProcess) plan.title = start.title = 'This room is running in another Fdera process'
  else plan.title = start.title = ''
  const agents = $('roomAgents')
  agents.replaceChildren(make('h2', 'Team'))
  const lead = make('section', '', 'roomagentcard lead' + (feedFilter === 'room' ? ' watched' : ''))
  lead.append(make('small', 'Coordinator'), make('strong', room.lead), make('small', choiceLabel(room.lead, room.leadModel)))
  lead.title = 'Show only the coordinator and your notes'
  lead.onclick = () => {
    feedFilter = feedFilter === 'room' ? 'all' : 'room'
    renderRoom()
  }
  agents.append(lead)
  room.agents.forEach((a, slot) => {
    const task = room.tasks.find((t) => t.slot === slot)
    const card = make('section', '', 'roomagentcard ' + stateTone(task?.state) + (feedFilter === slot ? ' watched' : ''))
    card.style.setProperty('--agent', agentColor(slot))
    const name = make('strong')
    name.append(make('span', '', 'swatch'), document.createTextNode(agentName(room, slot)))
    card.append(
      name,
      make('small', (roleName(a.role) ? a.provider + ' · ' : '') + choiceLabel(a.provider, a.model)),
      make('small', task ? task.state : 'No assignment this round', 'state'),
    )
    if (task?.title) card.append(make('p', task.title))
    if (task?.error) card.append(make('small', task.error, 'reason'))
    card.title = 'Show only ' + agentName(room, slot) + ' in the conversation'
    card.onclick = () => {
      feedFilter = feedFilter === slot ? 'all' : slot
      renderRoom()
    }
    const key = sessionKeyOf(a)
    if (key) {
      const open = make('button', 'Open in Sessions', 'link')
      open.onclick = (e) => {
        e.stopPropagation()
        openInSessions(key)
      }
      card.append(open)
    }
    agents.append(card)
  })
  agents.append(
    make(
      'small',
      'Agents work in their own sessions and don’t message each other. The coordinator plans, Fdera hands each agent its assignment and the results it depends on, and everything they say appears in the conversation.',
      'hint teamhint',
    ),
  )
  renderFilter(room)
  renderFeed(room)
}
$('roomPlan').onclick = () => roomAction('plan')
$('roomStart').onclick = reviewStart
$('roomClose').onclick = closeRoom
$('roomDelete').onclick = async () => {
  const room = roomList.find((r) => r.id === currentRoom)
  if (
    !room ||
    !(await dialogs.ask(
      'Delete “' + room.name + '”?',
      'Removes the room and its thread from Fdera. The agents’ sessions stay under Sessions.',
      { confirm: 'Delete room', danger: true },
    ))
  )
    return
  try {
    await chat.room({ action: 'remove', id: room.id })
    closeRoom()
  } catch (e) {
    dialogs.notify('Room not deleted', e.message)
  }
}
$('roomSend').onclick = async () => {
  const text = $('roomNote').value
  if (!text.trim()) return
  try {
    await chat.room({ action: 'note', id: currentRoom, text })
    $('roomNote').value = ''
  } catch (e) {
    dialogs.notify('Note not added', e.message)
  }
}
$('back').onclick = () => (currentRoom ? showRoom(currentRoom) : showControl())
chat.room({ action: 'list' }).catch(() => {})
