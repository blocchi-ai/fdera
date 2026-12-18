const providers = ['Codex', 'Claude', 'Antigravity', 'ChatGPT']
// Providers with usage limits. ChatGPT has none, so it is not tracked.
const metered = ['Codex', 'Claude', 'Antigravity']
const unmetered = (name) => name === 'ChatGPT'
const manualReadings = {}
// Model choice per provider. Empty means the provider's own default.
let modelLists = {}
const modelPattern = /^[A-Za-z0-9][A-Za-z0-9._:\-\[\]\/]{0,79}$/
const effortNames = ['none', 'low', 'medium', 'high', 'xhigh', 'max', 'ultra', 'persistent']
const effortLabel = { none: 'None', low: 'Low', medium: 'Medium', high: 'High', xhigh: 'Extra high', max: 'Max', ultra: 'Ultra', persistent: 'Persistent' }
// A choice is "model", "model@effort" or "@effort"; empty parts mean the default.
function splitChoice(choice = '') {
  const at = choice.lastIndexOf('@')
  return at < 0 ? [choice, ''] : [choice.slice(0, at), choice.slice(at + 1)]
}
function validChoice(choice) {
  const [model, effort] = splitChoice(choice)
  return (!model || modelPattern.test(model)) && (!effort || effortNames.includes(effort)) && !!(model || effort)
}
function modelFor(name) {
  const value = localStorage.getItem('fdera.model.' + name) || ''
  return validChoice(value) ? value : ''
}
// Short label for a choice, e.g. "Opus (latest) · High".
function choiceLabel(name, choice) {
  const [model, effort] = splitChoice(choice)
  const list = modelLists[name] || []
  const family = list.find((m) => m.id === model || Object.values(m.variants || {}).includes(model))
  const variant = family && Object.entries(family.variants || {}).find(([, id]) => id === model)?.[0]
  const e = effort || variant
  return (family?.name || model || 'Default model') + (e ? ' · ' + (effortLabel[e] || e) : '')
}
function setModel(name, value) {
  if (value) localStorage.setItem('fdera.model.' + name, value)
  else localStorage.removeItem('fdera.model.' + name)
}
function updateModels(next) {
  modelLists = next || {}
  if (!$('control').hidden) renderCapacity()
  refreshModelPickers()
}
// Model and effort pickers for a provider. onPick receives the new choice.
function modelPicker(name, value, onPick) {
  const wrap = make('span', '', 'modelpick')
  const list = modelLists[name] || []
  let [model, effort] = splitChoice(value)
  // Antigravity variants carry the effort in the model id.
  let family = list.find((m) => m.id === model || Object.values(m.variants || {}).includes(model))
  if (family?.variants) {
    effort = Object.entries(family.variants).find(([, id]) => id === model)?.[0] || effort
    model = family.id
  }
  const select = make('select', '', 'model')
  select.setAttribute('aria-label', name + ' model')
  const fallback = list.find((m) => m.default)
  select.append(new Option(fallback ? 'Default · ' + fallback.name : 'Default model', ''))
  for (const m of list) select.append(new Option(m.name, m.id))
  if (model && !list.some((m) => m.id === model))
    select.append(new Option(model + ' (custom)', model))
  select.append(new Option('Custom model…', '__custom'))
  if (name === 'Codex' && !modelLists.Codex) select.title = 'Checking available Codex models…'
  select.value = model
  const levels = family?.efforts?.length
    ? family.efforts
    : !model && fallback?.efforts?.length
      ? fallback.efforts
      : ['low', 'medium', 'high', 'xhigh', 'max']
  const effortSelect = make('select', '', 'model effort')
  effortSelect.setAttribute('aria-label', name + ' effort')
  const base = family?.defaultEffort || (!model && fallback?.defaultEffort)
  effortSelect.append(new Option(base ? 'Effort · default (' + (effortLabel[base] || base) + ')' : 'Effort · default', ''))
  for (const e of levels) effortSelect.append(new Option(effortLabel[e] || e, e))
  if (effort && !levels.includes(effort)) effortSelect.append(new Option(effortLabel[effort] || effort, effort))
  effortSelect.value = effort
  const compose = (m, e) => {
    const fam = list.find((x) => x.id === m)
    if (fam?.variants) return e && fam.variants[e] ? fam.variants[e] : m
    return m + (e ? '@' + e : '')
  }
  effortSelect.onchange = () => onPick(compose(model, effortSelect.value))
  select.onchange = () => {
    if (select.value !== '__custom') {
      const fam = list.find((x) => x.id === select.value)
      const keep = fam?.variants ? (fam.variants[effort] ? effort : '') : effort
      return onPick(compose(select.value, keep))
    }
    // Inline entry, so it also works inside dialogs.
    const box = make('span', '', 'custommodel')
    const input = make('input')
    input.placeholder = name === 'Codex' ? 'e.g. gpt-6.3-astra' : 'Exact model name'
    input.value = model
    input.setAttribute('aria-label', name + ' model name')
    const use = make('button', 'Use')
    use.type = 'button'
    const cancel = make('button', '×')
    cancel.type = 'button'
    cancel.title = 'Cancel'
    const apply = () => {
      const typed = input.value.trim()
      if (typed && !modelPattern.test(typed)) {
        input.setCustomValidity('Letters, digits, . _ - : / only')
        input.reportValidity()
        return
      }
      onPick(compose(typed, effort))
    }
    use.onclick = apply
    input.onkeydown = (e) => {
      if (e.key === 'Enter') {
        e.preventDefault()
        apply()
      }
      if (e.key === 'Escape') {
        e.preventDefault()
        e.stopPropagation()
        onPick(value)
      }
    }
    input.oninput = () => input.setCustomValidity('')
    cancel.onclick = () => onPick(value)
    box.append(input, use, cancel)
    wrap.replaceWith(box)
    input.focus()
  }
  wrap.append(select, effortSelect)
  return wrap
}
function refreshModelPickers() {
  for (const hook of modelHooks) hook()
}
const modelHooks = new Set()
let pendingWorkspace
if (
  ['Codex', 'Claude', 'Antigravity'].includes(
    localStorage.getItem('fdera.lead'),
  )
)
  $('lead').value = localStorage.getItem('fdera.lead')
$('lead').onchange = () => {
  localStorage.setItem('fdera.lead', $('lead').value)
  renderTeam()
}
$('auto').onchange = renderTeam
function dispatchProgress(message) {
  if (!pendingWorkspace) return
  pendingWorkspace.status = message
  if (pendingWorkspace === workspace()) $('planStatus').textContent = message
}

let usage = {},
  checked = 0,
  editingProvider,
  checking = false,
  planning = false
const plans = new Map()
function workspace() {
  const name = roots[0] || '*'
  if (!plans.has(name))
    plans.set(name, {
      team: new Set(),
      goal: '',
      plan: null,
      status:
        'Select up to 12 inactive CLI sessions. Confirm once to send the generated assignments. Turn off automatic submission for drafts, ChatGPT or desktop imports.',
    })
  return plans.get(name)
}
function reading(name) {
  return usage[name] || manualReadings[name]
}
function capacity(name) {
  const record = reading(name)
  if (
    !record?.windows.length ||
    Date.now() - record.at > 900000 ||
    record.windows.some((w) => w.reset && w.reset <= Date.now())
  )
    return null
  return Math.min(...record.windows.map((w) => w.left))
}
const tone = (left) =>
  left === null ? 'unknown' : left <= 10 ? 'low' : left <= 25 ? 'warn' : 'good'
function showMeter(name) {
  const badge = $('meter')
  badge.hidden = !metered.includes(name)
  if (badge.hidden) return
  const n = capacity(name)
  badge.className = tone(n)
  badge.textContent = n === null ? 'Usage unknown' : Math.floor(n) + '% left'
  badge.title =
    n === null
      ? 'Open Coordinator to check limits'
      : reading(name)
          .windows.map((w) => w.label + ' · ' + Math.floor(w.left) + '% left'+(w.reset?' · Resets in '+timeUntilReset(w.reset):''))
          .join('\n')
  const track = make('div', '', 'track'),
    fill = make('div')
  fill.style.width = (n || 0) + '%'
  track.append(fill)
  badge.append(track)
}
function updateCapacity(next) {
  usage = next
  showMeter(current()?.provider)
  checked = Date.now()
  checking = false
  renderCapacity()
  renderTeam()
}
function captureClaude(lines) {
  const windows = []
  for (let i = 0; i < lines.length; i++) {
    const label = lines[i]?.match(/Current (session|week(?:\s*\([^)]+\))?)/i)
    if (!label) continue
    const match = lines
      .slice(i, i + 3)
      .join(' ')
      .match(/\b(\d{1,3})%\s*(used|remaining)/i)
    if (match && +match[1] <= 100)
      windows.push({
        label: label[1],
        left:
          match[2].toLowerCase() === 'used'
            ? 100 - Number(match[1])
            : Number(match[1]),
      })
  }
  if (
    windows.length &&
    lines.some((l) => /Resets/i.test(l)) &&
    !manualReadings.Claude?.manual
  ) {
    manualReadings.Claude = {
      at: Date.now(),
      source: 'Terminal estimate',
      windows,
    }
  }
}
function query() {
  if (checking) return
  checking = true
  chat.usage()
  renderCapacity()
}
let lastResetCheck=0
setInterval(()=>{
 if($('control').hidden)return
 const now=Date.now()
 for(const el of $('capacity').querySelectorAll('[data-reset]')){
  const target=Number(el.dataset.reset)
  el.textContent=target>now?'In '+timeUntilReset(target,now):'Reset due'
  if(target<=now&&!checking&&now-lastResetCheck>=60000){lastResetCheck=now;query();break}
 }
},1000)
function renderCapacity() {
  $('updated').textContent = checking
    ? 'Checking limits…'
    : checked
      ? 'Checked ' + new Date(checked).toLocaleTimeString()
      : ''
  $('query').disabled = checking
  const cards = $('capacity')
  cards.replaceChildren()
  for (const name of metered) {
    const rec = reading(name),
      left = capacity(name)
    const card = make('section', '', tone(left))
    const top = make('div', '', 'bar')
    top.append(
      make('h3', name),
      make(
        'small',
        left === null
          ? 'Unknown'
          : left <= 10
            ? 'Reserved'
            : left <= 25
              ? 'Low'
              : 'Available',
        'signal',
      ),
    )
    const ring = make('div', '', 'ring')
    ring.style.setProperty('--fill', (left || 0) + '%')
    ring.append(make('strong', left === null ? '—' : Math.floor(left) + '%'))
    const lead = make('div', '', 'summary')
    const info = make('div')
    info.append(
      make('small', left === null ? 'No fresh reading' : 'remaining'),
      make('small', rec?.source || 'Unreported'),
    )
    lead.append(ring, info)
    card.append(top, lead)
    const picker = modelPicker(name, modelFor(name), (id) => {
      setModel(name, id)
      renderCapacity()
    })
    picker.title = 'Model used for plans, assignments, resumed chats and clean-ups'
    card.append(picker)
    if (rec?.partial)
      card.append(make('small', 'Only the visible limit is reported.'))
    if (left !== null) {
      for (const w of rec.windows) {
        const line = make('div', '', 'bar window')
        const age = w.seen ? Date.now() - w.seen : 0
        line.append(
          make(
            'span',
            w.label +
              (age > 900000
                ? ' · as of ' +
                  (age < 3600000
                    ? Math.round(age / 60000) + 'm ago'
                    : Math.round(age / 3600000) + 'h ago')
                : ''),
          ),
          make('span', Math.floor(w.left) + '%'),
        )
        const track = make('div', '', 'track ' + tone(w.left))
        const bar = make('div')
        bar.style.width = w.left + '%'
        track.append(bar)
        card.append(line, track)
        if(w.reset){
          const reset=make('div','','reset')
          const remaining=make('strong', 'In '+timeUntilReset(w.reset))
          remaining.dataset.reset=w.reset
          const date=new Date(w.reset)
          const when=date.toLocaleString(undefined,{weekday:'short',hour:'numeric',minute:'2-digit'})
          reset.append(remaining,make('span',when))
          reset.title='Resets '+date.toLocaleString()
          card.append(reset)
        }else if(!rec.manual)card.append(make('small','Reset time unavailable','reset'))
      }
    } else
      card.append(
        make(
          'p',
          name === 'Claude'
            ? 'Waiting for the Claude Desktop usage indicator. Keep Claude open.'
            : 'Refresh to check the provider CLI.',
        ),
      )
    if (!usage[name] && name === 'Claude') {
      const edit = make('button', 'Set remaining %', 'link')
      edit.onclick = () => {
        editingProvider = name
        $('manualLabel').textContent = name + ' · Lowest remaining limit'
        $('manual').hidden = false
        $('percent').value = ''
        $('percent').focus()
      }
      card.append(edit)
    }
    cards.append(card)
  }
}
$('record').onclick = () => {
  const n = $('percent').valueAsNumber
  if (!Number.isFinite(n) || n < 0 || n > 100) {
    $('percent').focus()
    return
  }
  manualReadings[editingProvider] = {
    source: 'Manual',
    manual: true,
    at: Date.now(),
    windows: [{ label: 'User estimate', left: n }],
  }
  $('manual').hidden = true
  renderCapacity()
  renderTeam()
}
$('dismiss').onclick = () => {
  $('manual').hidden = true
}
$('query').onclick = query
async function includeReport(key, body) {
  const task = workspace().plan?.tasks.find((i) => i.key === key)
  if (!task) return
  if (
    task.report &&
    !(await dialogs.ask(
      'Replace the draft report?',
      'This worker already has a draft report for the next plan.',
      { confirm: 'Replace' },
    ))
  )
    return
  task.report = body.slice(0, 5000)
  showControl()
  const el =
    $('assignments').querySelectorAll('.assignment')[
      workspace().plan.tasks.indexOf(task)
    ]
  el?.scrollIntoView({ block: 'nearest' })
  el?.querySelector('textarea:last-child')?.focus()
}
function showControl() {
  currentRoom = null
  $('back').textContent = '← Plan'
  hidePages()
  visible = false
  $('control').hidden = false
  document.body.classList.add('coordinating')
  $('projectLabel').textContent =
    (roots[0] || 'All projects') + '   /   Usage and delegation'
  $('findWorker').value = ''
  $('brief').value = workspace().goal
  $('allowUnknown').checked = false
  $('manual').hidden = true
  renderCapacity()
  renderTeam()
  renderPlan()
  renderRoomStrip()
  if (Date.now() - checked > 60000) query()
}
setInterval(() => {
  if (!visible && $('control').hidden) return
  showMeter(current()?.provider)
  if (Date.now() - checked > 300000) query()
  renderCapacity()
}, 30000)
function blocked(r) {
  if (!r || inArchive(r) || !inProject(r)) return 'Unavailable'
  if (r.prompt || (r.status && r.status !== 'idle'))
    return r.status || 'Check prompt'
  if ($('auto').checked) {
    if (r.provider === 'ChatGPT') return 'Browser only'
    if (r.provider === 'Antigravity' && r.kind !== 'cli')
      return 'Import into CLI first'
    if (terminals.has(r.key) || r.kind === 'background')
      return 'Already connected'
  }
  const left = unmetered(r.provider) ? null : capacity(r.provider)
  if (left !== null && left <= 10) return 'Reserved'
  return null
}
function renderTeam() {
  if ($('control').hidden) return
  const state = workspace(),
    box = $('workers'),
    scroll = box.scrollTop
  box.replaceChildren()
  const query = $('findWorker').value.toLowerCase()
  const pool = rows.filter(
    (r) =>
      providers.includes(r.provider) &&
      !inArchive(r) &&
      inProject(r) &&
      [r.title, r.provider, r.cwd].join(' ').toLowerCase().includes(query),
  )
  pool.sort(
    (a, b) =>
      Number(state.team.has(b.key)) - Number(state.team.has(a.key)) ||
      Number(!!blocked(a)) - Number(!!blocked(b)) ||
      b.time - a.time,
  )
  for (const r of pool) {
    const row = make('label', '', 'worker')
    const check = make('input')
    check.type = 'checkbox'
    check.checked = state.team.has(r.key)
    const why = blocked(r)
    check.disabled =
      planning || (!check.checked && (!!why || state.team.size >= 12))
    check.onchange = () => {
      if (check.checked) state.team.add(r.key)
      else state.team.delete(r.key)
      renderTeam()
    }
    const details = make('div')
    details.append(
      make('strong', r.title),
      make(
        'small',
        r.provider +
          ' · ' +
          (why ||
            (terminals.has(r.key)
              ? 'Connected'
              : r.provider === 'ChatGPT'
                ? 'Browser handoff'
                : r.kind === 'desktop'
                  ? 'Import required'
                  : r.status || 'History')),
      ),
    )
    row.title = r.title
    row.append(check, details)
    box.append(row)
  }
  if (!pool.length)
    box.append(make('p', 'No matching sessions in this project.'))
  box.scrollTop = scroll
  $('chosen').textContent = state.team.size + ' selected'
  $('plan').disabled = planning
  $('lead').disabled =
    $('auto').disabled =
    $('allowUnknown').disabled =
      planning
  $('clearTeam').disabled = planning
  $('brief').disabled = planning
  $('plan').textContent = planning
    ? 'Working…'
    : $('auto').checked
      ? 'Plan & send'
      : state.plan
        ? 'Revise plan'
        : 'Create plan'
}
$('brief').oninput = () => (workspace().goal = $('brief').value)
$('findWorker').oninput = renderTeam
$('clearTeam').onclick = () => {
  workspace().team.clear()
  renderTeam()
}
$('plan').onclick = async () => {
  const state = workspace()
  // Without a team there is nothing to send to: say so, and offer a room,
  // which starts new sessions for the brief instead.
  if (!state.team.size) {
    if (
      await dialogs.ask(
        'No sessions selected',
        'The Coordinator sends assignments to sessions you tick in Session team. To have the coordinator start new agent sessions for this brief, create a room instead.',
        { confirm: 'Create a room' },
      )
    )
      newRoomDialog()
    return
  }
  if (!state.goal.trim()) {
    dialogs.notify('Write a task brief', 'Describe what the team should accomplish before planning.')
    $('brief').focus()
    return
  }
  try {
    const workers = [...state.team].map((key) => {
      const r = rows.find((r) => r.key === key)
      if (blocked(r))
        throw Error(
          'Remove unavailable, busy or reserved sessions before planning.',
        )
      if (
        !unmetered(r.provider) &&
        capacity(r.provider) === null &&
        !$('allowUnknown').checked
      )
        throw Error(
          r.provider +
            ' has unknown capacity. Enter a reading or explicitly include unmetered sessions.',
        )
      return { key, manual: manualReadings[r.provider] }
    })
    if (!workers.length || !state.goal.trim())
      throw Error('Choose sessions and enter a task brief.')
    planning = true
    pendingWorkspace = state
    renderTeam()
    state.status = 'Checking current limits before planning…'
    renderPlan()
    const updates = (state.plan?.tasks || [])
      .filter((i) => i.report?.trim())
      .map((i) => i.report)
    const auto = $('auto').checked
    const plan = await chat.coordinate({
      models: Object.fromEntries(
        ['Codex', 'Claude', 'Antigravity'].map((n) => [n, modelFor(n)]),
      ),
      lead: $('lead').value,
      auto,
      brief: state.goal,
      workers,
      updates,
      allowUnknown: $('allowUnknown').checked,
    })
    if (plan) {
      state.plan = plan
      if (workspace() === state)
        $('assignments').scrollIntoView({ block: 'nearest' })
    }
    state.status = plan
      ? auto
        ? plan.tasks.filter((t) => t.delivery === 'Reply received').length +
          ' of ' +
          plan.tasks.length +
          ' replies received. Check delivery status below.'
        : 'Drafts only. Review the destination and message before sending.'
      : 'Cancelled. No new plan created.'
  } catch (e) {
    state.status = e.message
  } finally {
    planning = false
    pendingWorkspace = null
    renderTeam()
    renderPlan()
    if (workspace() === state && !$('control').hidden)
      $('planStatus').scrollIntoView({ block: 'center' })
  }
}
function renderPlan() {
  const state = workspace()
  $('planStatus').textContent = state.status
  const box = $('assignments')
  box.replaceChildren()
  if (!state.plan) return
  box.append(make('p', state.plan.summary))
  for (const item of state.plan.tasks) {
    const r = rows.find((r) => r.key === item.key)
    const section = make('section', '', 'assignment')
    section.append(
      make('strong', r ? r.provider + ' · ' + r.title : 'Unavailable session'),
    )
    if (item.delivery) section.append(make('p', item.delivery))
    const text = make('textarea')
    text.readOnly = !!item.delivery
    text.value = item.task
    text.maxLength = 6000
    text.rows = 4
    text.oninput = () => (item.task = text.value)
    const button = make(
      'button',
      r?.provider === 'ChatGPT'
        ? 'Copy and review in ChatGPT'
        : 'Review in session',
    )
    button.hidden = !!item.delivery
    button.onclick = async () => {
      const dest = rows.find((r) => r.key === item.key)
      if (blocked(dest)) {
        dialogs.notify(
          'Session unavailable',
          'This session is unavailable, busy or reserved. Revise the plan.',
        )
        return
      }
      if (
        !unmetered(dest.provider) &&
        capacity(dest.provider) === null &&
        !(await dialogs.ask(
          'Usage is unknown',
          'Fdera has no fresh usage reading for ' +
            dest.provider +
            '. Continue to review this draft?',
          { confirm: 'Continue' },
        ))
      )
        return
      if (dest.provider === 'ChatGPT') {
        try {
          await navigator.clipboard.writeText(item.task)
        } catch {
          text.select()
          dialogs.notify(
            'Copy the text manually',
            'Fdera could not use the clipboard. Copy the selected text before opening ChatGPT.',
          )
          return
        }
      } else {
        if (
          drafts.get(item.key) &&
          drafts.get(item.key) !== item.task &&
          !(await dialogs.ask(
            'Replace the unsent draft?',
            'This session already has an unsent draft.',
            { confirm: 'Replace' },
          ))
        )
          return
        drafts.set(item.key, item.task)
      }
      visible = true
      document.body.classList.remove('coordinating')
      $('control').hidden = true
      $('back').hidden = false
      queue = false
      archived = false
      provider = ''
      $('filter').value = ''
      choose(item.key)
    }
    const report = make('textarea')
    report.rows = 2
    report.maxLength = 5000
    report.placeholder =
      'Worker report for the next plan. Review before sharing with your coordinator.'
    report.value = item.report || ''
    report.oninput = () => (item.report = report.value)
    section.append(text, button, report)
    box.append(section)
  }
}
$('back').onclick = showControl

query()
chat.models()
