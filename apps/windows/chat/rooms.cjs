// Rooms: a saved goal, a project, a coordinator and a set of agents. The
// coordinator plans each round; Fdera starts or continues one headless
// session per assignment after the user approves, and keeps one thread.
const fs = require('node:fs'),
  path = require('node:path')
const providers = ['Claude', 'Codex', 'Antigravity']
const sessionPrefix = { Claude: 'claude', Codex: 'codex', Antigravity: 'agy' }
function file() {
  return path.join(
    process.env.FDERA_DATA_DIR || path.join(process.env.LOCALAPPDATA, 'Fdera'),
    'rooms.json',
  )
}
function load(target = file()) {
  try {
    const rooms = JSON.parse(fs.readFileSync(target, 'utf8'))
    return Array.isArray(rooms) ? rooms.filter((r) => r && r.id) : []
  } catch {
    return []
  }
}
function save(rooms, target = file()) {
  fs.mkdirSync(path.dirname(target), { recursive: true })
  const temp = target + '.' + process.pid + '.tmp'
  fs.writeFileSync(temp, JSON.stringify(rooms, null, 1))
  fs.renameSync(temp, target)
}
const text = (value, max) =>
  typeof value === 'string' && value.trim() && value.length <= max
function create(input, checkModel, now = Date.now()) {
  const {
    name,
    project,
    lead,
    leadModel = '',
    agents,
    brief,
    edits = false,
    allowUnknown = false,
  } = input || {}
  if (!text(name, 80)) throw Error('Name the room (up to 80 characters).')
  if (
    typeof project !== 'string' ||
    !path.isAbsolute(project) ||
    !fs.statSync(project, { throwIfNoEntry: false })?.isDirectory()
  )
    throw Error('Choose an existing project folder.')
  if (!providers.includes(lead)) throw Error('Choose a coordinator.')
  if (!Array.isArray(agents) || !agents.length || agents.length > 6)
    throw Error('Choose 1–6 agents.')
  if (!text(brief, 16000)) throw Error('Describe the goal for the room.')
  if (typeof edits !== 'boolean' || typeof allowUnknown !== 'boolean')
    throw Error('Invalid room options.')
  return {
    id: 'room-' + now.toString(36) + Math.random().toString(36).slice(2, 6),
    name: name.trim(),
    project,
    lead,
    leadModel: checkModel(leadModel),
    agents: agents.map((a) => {
      if (!providers.includes(a?.provider)) throw Error('Unsupported agent.')
      return { provider: a.provider, model: checkModel(a.model || '') }
    }),
    brief: brief.trim(),
    edits,
    allowUnknown,
    created: now,
    updated: now,
    state: 'New',
    summary: '',
    tasks: [],
    thread: [{ at: now, from: 'You', kind: 'brief', text: brief.trim() }],
  }
}
function sessionKey(agent) {
  return agent.session ? sessionPrefix[agent.provider] + ':' + agent.session : null
}
function agentLabel(agent, index, agents) {
  const same = agents.filter((a) => a.provider === agent.provider).length > 1
  return (
    agent.provider +
    (same ? ' ' + (agents.slice(0, index + 1).filter((a) => a.provider === agent.provider).length) : '') +
    (agent.model ? ' (' + agent.model + ')' : '')
  )
}
// Planner slots: one per agent. Titles are generated here, never user text.
function pool(room, left = () => null) {
  return room.agents.map((agent, slot) => ({
    key: 'slot:' + slot,
    provider: agent.provider,
    title:
      agentLabel(agent, slot, room.agents) +
      (agent.session ? ' · continuing its room session' : ' · new session'),
    status: agent.session ? 'idle' : 'new',
    left: left(agent.provider),
  }))
}
// Goal for the coordinator: brief, the user's room notes, and earlier rounds.
function goal(room) {
  const notes = room.thread.filter((m) => m.kind === 'note').slice(-12)
  return (
    room.brief +
    (notes.length
      ? '\n\nLatest notes from the user, newest last:\n' +
        notes.map((n) => '- ' + n.text).join('\n')
      : '') +
    (room.summary ? '\n\nPrevious plan summary:\n' + room.summary : '')
  ).slice(0, 16000)
}
function reports(room) {
  return room.tasks
    .filter((t) => t.report)
    .slice(-12)
    .map((t) =>
      (agentLabel(room.agents[t.slot], t.slot, room.agents) + ' reported:\n' + t.report).slice(0, 5000),
    )
}
function applyPlan(room, plan, now = Date.now()) {
  room.summary = plan.summary
  room.tasks = plan.tasks.map((t) => {
    const slot = Number(t.key.slice(5))
    return { slot, provider: room.agents[slot].provider, task: t.task, state: 'Proposed' }
  })
  room.state = room.tasks.length ? 'Plan ready' : 'Nothing to assign'
  room.updated = now
  room.thread.push({
    at: now,
    from: room.lead,
    kind: 'plan',
    text:
      plan.summary +
      (room.tasks.length
        ? '\n\n' +
          room.tasks
            .map((t) => '**' + agentLabel(room.agents[t.slot], t.slot, room.agents) + '** · ' + t.task)
            .join('\n\n')
        : '\n\nNo assignments.'),
  })
  return room
}
function prompt(room, task) {
  return (
    'Fdera room assignment · ' +
    room.name +
    '\nYou are one of several agents working toward the same goal in this project. Other agents handle related work, so stay within your assignment and do not edit files outside it. Follow the project rules (AGENTS.md, CLAUDE.md) and provider permissions. ' +
    (room.edits
      ? 'You may edit files needed for your assignment. '
      : 'This round is read-only: investigate and report, do not change files. ') +
    'Ask for approval instead of running destructive or outward-facing actions (deploys, pushes, deletions, messages). End with a concise report: what you did, results, and any questions for the user.\n\nRoom goal:\n' +
    room.brief +
    '\n\nYour assignment:\n' +
    task.task
  )
}
function note(room, body, now = Date.now()) {
  if (!text(body, 4000)) throw Error('Write a note of up to 4,000 characters.')
  room.thread.push({ at: now, from: 'You', kind: 'note', text: body.trim() })
  room.thread = room.thread.slice(-200)
  room.updated = now
  return room
}
module.exports = {
  providers,
  file,
  load,
  save,
  create,
  sessionKey,
  agentLabel,
  pool,
  goal,
  reports,
  applyPlan,
  prompt,
  note,
}
