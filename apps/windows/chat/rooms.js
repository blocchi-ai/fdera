// Rooms: a coordinator plans a goal across agents, Fdera starts their
// sessions after you approve, and every plan, report and note stays in one
// thread. Service side: rooms.cjs and the "room" op in service.cjs.
let roomList = [],
  projectList = [],
  currentRoom = null
const roomAgentNames = ['Claude', 'Codex', 'Antigravity']
const roomBase = (p) => p.split(/[\\/]/).filter(Boolean).pop() || p
const roomTime = (t) =>
  new Date(t).toLocaleString(undefined, {
    weekday: 'short',
    hour: 'numeric',
    minute: '2-digit',
  })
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
function roomLabel(room, slot) {
  const agent = room.agents[slot]
  const same = room.agents.filter((a) => a.provider === agent.provider).length
  const n = room.agents.slice(0, slot + 1).filter((a) => a.provider === agent.provider).length
  return agent.provider + (same > 1 ? ' ' + n : '')
}
const busyState = (s) => /^(Queued|Starting|Continuing|Working)/.test(s || '')
function stateTone(s) {
  if (busyState(s)) return 'working'
  if (/^(Held|Failed|Interrupted|Plan failed)/.test(s || '')) return 'problem'
  if (/^(Reported|Round finished)/.test(s || '')) return 'done'
  return ''
}
function renderRoomStrip() {
  const box = $('rooms')
  if (!box) return
  box.replaceChildren()
  const head = make('div', '', 'bar')
  const title = make('div')
  title.append(
    make('h2', 'Rooms'),
    make('small', 'A coordinator plans the goal, starts agent sessions once you approve, and keeps their reports in one thread.'),
  )
  const add = make('button', '+ New room', 'accent')
  add.onclick = () => newRoomDialog()
  head.append(title, add)
  box.append(head)
  const scope = roots[0]?.toLowerCase()
  const shown = roomList.filter(
    (r) => !scope || r.project.toLowerCase().startsWith(scope),
  )
  if (!shown.length) return
  const list = make('div', '', 'roomlist')
  for (const r of shown) {
    const b = make('button', '', 'roomcard ' + stateTone(r.state))
    b.append(
      make('strong', r.name),
      make('small', roomBase(r.project) + ' · ' + r.agents.map((a) => a.provider).join(', ')),
      make('small', r.state, 'state'),
    )
    b.onclick = () => showRoom(r.id)
    list.append(b)
  }
  box.append(list)
}
function roomProjects() {
  const all = [...projectList, ...roots, ...roomList.map((r) => r.project)]
  const seen = new Set()
  return all.filter((p) => {
    const k = p.toLowerCase()
    if (!p || seen.has(k)) return false
    seen.add(k)
    return true
  })
}
async function newRoomDialog(draft) {
  const projects = roomProjects()
  const state = draft || {
    name: '',
    project: roots[0] || projects[0] || '',
    lead: $('lead')?.value || 'Claude',
    leadModel: modelFor($('lead')?.value || 'Claude'),
    agents: Object.fromEntries(roomAgentNames.map((n) => [n, { on: true, model: modelFor(n) }])),
    brief: $('brief')?.value || '',
    edits: false,
    allowUnknown: false,
  }
  const form = make('div', '', 'cleanup roomform')
  const field = (label, el) => form.append(make('label', label), el)
  const name = make('input')
  name.maxLength = 80
  name.placeholder = 'e.g. Blocchi go-live and GTM'
  name.value = state.name
  name.autofocus = true
  name.oninput = () => (state.name = name.value)
  field('Room name', name)
  let project
  if (projects.length) {
    project = make('select')
    for (const p of projects) project.append(new Option(roomBase(p) + ' · ' + p, p))
    project.value = state.project || projects[0]
    state.project = project.value
    project.onchange = () => (state.project = project.value)
  } else {
    project = make('input')
    project.placeholder = 'C:\\path\\to\\project'
    project.value = state.project
    project.oninput = () => (state.project = project.value.trim())
  }
  field('Project', project)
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
  // Agents
  const agentBox = make('div', '', 'roomagents')
  const drawAgents = () => {
    agentBox.replaceChildren()
    for (const n of roomAgentNames) {
      const a = state.agents[n]
      const row = make('div', '', 'roomagent')
      const check = make('label', '', 'step')
      const box = make('input')
      box.type = 'checkbox'
      box.checked = a.on
      box.onchange = () => {
        a.on = box.checked
        drawAgents()
      }
      check.append(box, make('strong', n))
      row.append(check)
      if (a.on)
        row.append(
          modelPicker(n, a.model, (id) => {
            a.model = id
            drawAgents()
          }),
        )
      agentBox.append(row)
    }
  }
  drawAgents()
  field('Agents', agentBox)
  const option = (key, text, hint) => {
    const row = make('label', '', 'step')
    const box = make('input')
    box.type = 'checkbox'
    box.checked = state[key]
    box.onchange = () => (state[key] = box.checked)
    const info = make('div')
    info.append(make('strong', text), make('small', hint))
    row.append(box, info)
    return row
  }
  const options = make('div', '', 'steps')
  options.append(
    option('edits', 'Let agents edit files', 'Off: agents investigate and report only. On: they may change files for their assignment; commands needing approval are still refused.'),
    option('allowUnknown', 'Use agents with unknown usage', 'Otherwise agents without a fresh usage reading are held.'),
  )
  field('Options', options)
  form.append(
    make(
      'small',
      'Creating the room asks the coordinator for a plan. Agents only start after you review it and click Start agents.',
      'hint',
    ),
  )
  const hook = () => {
    drawLead()
    drawAgents()
  }
  modelHooks.add(hook)
  const ok = await dialogs.form({
    title: 'New room',
    message: 'Coordinate agents on one goal',
    body: form,
    confirm: 'Create room and plan',
  })
  modelHooks.delete(hook)
  if (!ok) return
  try {
    const id = await chat.room({
      action: 'create',
      room: {
        name: state.name,
        project: state.project,
        lead: state.lead,
        leadModel: state.leadModel,
        agents: roomAgentNames
          .filter((n) => state.agents[n].on)
          .map((n) => ({ provider: n, model: state.agents[n].model })),
        brief: state.brief,
        edits: state.edits,
        allowUnknown: state.allowUnknown,
      },
    })
    showRoom(id)
    roomAction('plan')
  } catch (e) {
    await dialogs.notify('Room not created', e.message)
    newRoomDialog(state)
  }
}
function showRoom(id) {
  currentRoom = id
  visible = false
  $('control').hidden = true
  hidePages()
  $('room').hidden = false
  document.body.classList.add('coordinating')
  renderRoom()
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
    dialogs.notify(action === 'plan' ? 'No plan created' : 'Agents not started', e.message)
  } finally {
    roomPending = ''
    renderRoom()
  }
}
function openRoomSession(key) {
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
function renderRoom() {
  const room = roomList.find((r) => r.id === currentRoom)
  if (!room) return
  const running = room.tasks.some((t) => busyState(t.state))
  const proposed = room.tasks.filter((t) => t.state === 'Proposed').length
  $('roomScope').textContent =
    'Room · ' + roomBase(room.project) + (room.edits ? ' · agents may edit files' : ' · read-only')
  $('roomName').textContent = room.name
  $('roomState').textContent = roomPending === 'plan' ? 'Planning…' : roomPending === 'start' ? 'Starting…' : room.state
  $('roomState').className = 'pill ' + stateTone(room.state)
  const plan = $('roomPlan'),
    start = $('roomStart')
  plan.textContent = room.tasks.length ? 'Plan next round' : 'Create plan'
  plan.disabled = running || !!roomPending
  start.textContent = proposed ? 'Start ' + proposed + (proposed === 1 ? ' agent' : ' agents') : 'Start agents'
  start.disabled = running || !proposed || !!roomPending
  // Agents
  const agents = $('roomAgents')
  agents.replaceChildren(make('h2', 'Agents'))
  const lead = make('section', '', 'roomagentcard lead')
  lead.append(
    make('small', 'Coordinator'),
    make('strong', room.lead + (room.leadModel ? ' · ' + room.leadModel : '')),
  )
  agents.append(lead)
  room.agents.forEach((a, slot) => {
    const task = room.tasks.find((t) => t.slot === slot)
    const card = make('section', '', 'roomagentcard ' + stateTone(task?.state))
    card.append(
      make('strong', roomLabel(room, slot)),
      make('small', a.model || 'Default model'),
      make('small', task ? task.state : 'No assignment this round', 'state'),
    )
    if (task?.task) {
      const t = make('p', task.task)
      t.title = task.task
      card.append(t)
    }
    const key = a.session
      ? { Claude: 'claude', Codex: 'codex', Antigravity: 'agy' }[a.provider] + ':' + a.session
      : null
    if (key) {
      const open = make('button', busyState(task?.state) ? 'Watch session' : 'Open session', 'link')
      open.onclick = () => openRoomSession(key)
      card.append(open)
    }
    agents.append(card)
  })
  // Thread
  const thread = $('roomThread')
  const bottom = thread.scrollHeight - thread.scrollTop - thread.clientHeight < 80
  thread.replaceChildren()
  let previous
  for (const m of room.thread) {
    const mine = m.from === 'You'
    const same = previous === m.from
    previous = m.from
    const a = make(
      'article',
      '',
      (mine ? 'user' : 'assistant') + (same ? ' same' : '') + (m.kind === 'error' ? ' notice' : ''),
    )
    if (!same)
      a.append(
        make(
          'small',
          m.from +
            (m.kind === 'plan' ? ' · plan' : m.kind === 'brief' ? ' · goal' : m.kind === 'note' ? ' · note' : '') +
            ' · ' +
            roomTime(m.at),
        ),
      )
    a.append(messageBody(m.text))
    thread.append(a)
  }
  if (roomPending === 'plan' || room.state === 'Planning')
    thread.append(make('p', room.lead + ' is planning…', 'empty'))
  if (bottom) thread.scrollTop = thread.scrollHeight
}
$('roomPlan').onclick = () => roomAction('plan')
$('roomStart').onclick = () => roomAction('start')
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
