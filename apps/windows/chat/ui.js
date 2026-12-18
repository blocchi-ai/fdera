const $ = (id) => document.getElementById(id)
const make = (tag, text, cls = '') => {
  const el = document.createElement(tag)
  el.textContent = text
  el.className = cls
  return el
}
// Transcripts are untrusted. Keep HTML, links and image requests inert.
const md = window.markdownit({ html: false, breaks: true })
md.disable(['image', 'link', 'autolink'])
function messageBody(text) {
  const body = make('div', '', 'markdown')
  try {
    body.innerHTML = md.render(text)
    for (const table of body.querySelectorAll('table')) {
      const wrap = make('div', '', 'table-scroll')
      table.replaceWith(wrap)
      wrap.append(table)
    }
  } catch {
    body.textContent = text
    body.style.whiteSpace = 'pre-wrap'
  }
  return body
}
let rows = [],
  selected,
  queue = true,
  requested,
  historyMode = false,
  sequence = 0
const drafts = new Map()
const terminals = new Map(),
  reviewed = new Map(),
  exits = new Map()
const current = () => rows.find((r) => r.key === selected)
let roots = [],
  visible = true
const remembered = new Map()
const normalize = (s) =>
  s
    .replace(/^\\\\\?\\/, '')
    .replaceAll('\\', '/')
    .replace(/\/$/, '')
    .toLowerCase()
function inProject(r) {
  if (!roots.length) return true
  const cwd = normalize(r.cwd || '')
  return roots.some((root) => {
    const path = normalize(root)
    const folder = path.replace(/[^a-z0-9]/g, '-')
    return (
      cwd === path ||
      cwd.startsWith(path + '/') ||
      (!cwd && r.folder?.toLowerCase() === folder)
    )
  })
}
const archive = archiveSet(localStorage)
let archived = false,
  provider = ''
const inArchive = (r) => archive.has(r.key, r.time)
function candidates(source = provider) {
  const q = $('filter').value.toLowerCase()
  const matches = rows.filter(
    (r) =>
      inArchive(r) === archived &&
      inProject(r) &&
      r.provider.startsWith(source) &&
      [r.provider, r.title, r.key, r.cwd].join(' ').toLowerCase().includes(q),
  )
  return queue
    ? queueRows(matches, reviewed)
    : matches.sort((a, b) => b.time - a.time)
}
function filters() {
  const sources = $('sources')
  sources.replaceChildren()
  for (const name of ['', 'Claude', 'Codex', 'ChatGPT', 'Antigravity']) {
    const b = make('button', name || 'All', provider === name ? 'active' : '')
    b.append(make('span', String(candidates(name).length)))
    b.onclick = () => {
      provider = name
      choose(candidates()[0]?.key)
    }
    sources.append(b)
  }
  $('archives').hidden = queue
  $('archives').textContent = archived
    ? '← Back to sessions'
    : 'Archived  ·  ' + rows.filter((r) => inProject(r) && inArchive(r)).length
}
$('archives').onclick = () => {
  archived = !archived
  provider = ''
  $('filter').value = ''
  choose(candidates()[0]?.key)
}
$('archive').onclick = async () => {
  const r = current()
  if (!r || terminals.has(r.key) || r.key.startsWith('question:')) return
  const action = archived ? 'Restore' : 'Archive'
  if (
    !(await dialogs.ask(
      action + ' “' + r.title + '”?',
      archived
        ? 'This returns it to Sessions.'
        : 'This hides it from Sessions and Master queue until it has new activity. Restore it from Sessions → Archived. It does not stop the agent or delete messages.',
      { confirm: action },
    ))
  )
    return
  try {
    const before = candidates(),
      i = before.indexOf(r)
    archive.change(r.key, !archived, r.time)
    reviewed.delete(r.key)
    const after = candidates()
    choose((after[i] || after[0])?.key)
  } catch (e) {
    dialogs.notify('Could not update the archive', e.message)
  }
}
function label(r) {
  return r.prompt
    ? 'Check prompt'
    : r.unread
      ? 'New activity'
      : terminals.has(r.key)
        ? 'Connected'
        : r.status || 'History'
}
function list() {
  window.ipc.postMessage(
    JSON.stringify([
      'badge',
      pending(
        rows.filter((r) => !inArchive(r)),
        reviewed,
      ).filter((r) => priority(r) > 1).length,
    ]),
  )
  filters()
  const items = candidates()
  $('view').textContent = queue
    ? 'Master queue'
    : archived
      ? 'Archived'
      : 'Sessions'
  $('count').textContent = items.length
  $('count').title = 'Matching sessions'
  $('done').hidden = !queue
  $('next').disabled = items.length < 2
  const box = $('list'),
    scroll = box.scrollTop
  box.replaceChildren()
  let last
  for (const r of items) {
    const group = queue
      ? priority(r) === 2
        ? 'Needs a response'
        : r.unread
          ? 'New activity'
          : 'Recent sessions'
      : 'Recent conversations'
    if (last !== group) box.append(make('small', group, 'group'))
    last = group
    const b = make('button', '', r.key === selected ? 'active' : '')
    const info = make(
      'small',
      r.provider === 'Antigravity' && r.kind === 'cli'
        ? 'Antigravity CLI'
        : r.provider,
    )
    info.append(make('span', label(r), priority(r) === 2 ? 'urgent' : ''))
    b.append(info, make('span', r.title, 'subject'))
    const project = r.cwd?.split(/[\\/]/).filter(Boolean).pop()
    if (project) b.append(make('small', project, 'project'))
    b.title = r.key
    b.onclick = () => choose(r.key)
    box.append(b)
  }
  if (!box.children.length)
    box.append(
      make(
        'div',
        provider === 'ChatGPT' && roots.length
          ? 'ChatGPT conversations have no local project path. Select All projects.'
          : 'No matching sessions.',
        'empty',
      ),
    )
  box.scrollTop = scroll
}
function advance() {
  const a = candidates(),
    i = a.findIndex((r) => r.key === selected)
  choose(a[(i + 1) % a.length]?.key)
}
function choose(key) {
  selected = key
  if (key && !archived) remembered.set(queue, key)
  historyMode = false
  list()
  draw()
  $('list').querySelector('.active')?.scrollIntoView({ block: 'nearest' })
}
function controls(r) {
  showMeter(r.provider)
  const t = terminals.get(selected),
    active = t && !historyMode

  $('title').textContent = r.title
  $('path').title = r.key
  $('path').textContent = [
    r.cwd?.replace(/^\\\\\?\\/, '') || r.key.split(':')[1],
  ]
    .filter(Boolean)
    .join('   ·   ')
  $('tools').hidden = false
  $('keys').hidden = !active
  const question = r.key.startsWith('question:')
  $('archive').hidden = question
  $('archive').textContent = archived ? 'Restore' : 'Archive'
  $('archive').disabled = !!t
  $('archive').title = t
    ? 'Exit the connected terminal before archiving'
    : 'Manage this conversation in Fdera'
  $('compose').hidden = !question && !active
  $('send').textContent = question ? 'Send reply' : 'Insert into chat'
  const desktop = r.provider === 'Antigravity' && r.kind === 'desktop'
  $('resume').hidden =
    archived || question || !!t || r.key.startsWith('cleanup:')
  $('picker').hidden = !desktop || !active
  $('tag').textContent =
    r.provider +
    (r.provider === 'Antigravity' ? (desktop ? ' Desktop' : ' CLI') : '') +
    '   /   ' +
    (desktop && active ? 'Import terminal' : label(r))
  $('resume').disabled = !!(
    r.provider === 'Claude' &&
    r.status &&
    r.status !== 'idle' &&
    r.kind !== 'background'
  )
  $('resume').textContent =
    r.provider === 'ChatGPT'
      ? 'Open in ChatGPT ↗'
      : desktop
        ? 'Import in terminal'
        : r.kind === 'background'
          ? 'Attach chat'
          : 'Resume chat'
  $('toggle').hidden = !t
  $('toggle').textContent = active ? 'History' : 'Back to chat'
  $('notice').textContent = archived
    ? 'Archived in Fdera. Restore to continue this conversation.'
    : question
      ? 'This session polls Fdera for your answer. Your reply does not grant tool permissions.'
      : active
        ? desktop
          ? 'Finish setup, then insert /resume at the chat prompt and press Enter. Tab → Other → select the matching title → confirm import. Check the active conversation before replying.'
          : 'Type directly in the chat. Use arrows to move, Space to toggle multiple choices and Enter to confirm. Follow the prompt shown above.'
        : exits.get(selected) ||
          ($('resume').disabled
            ? 'Active in Claude Desktop. Resolve any live approval there. Resume here once idle.'
            : t
              ? 'Showing saved messages.'
              : r.provider === 'Antigravity'
                ? desktop
                  ? 'Import a copy via /resume → Other. Existing approvals stay in Antigravity Desktop.'
                  : 'Resume the CLI conversation here to reply and handle new prompts.'
                : r.provider === 'ChatGPT'
                  ? 'The local ChatGPT catalog provides titles and dates. Messages open in your browser.'
                  : 'Recent saved messages · Resume to type and respond to new prompts here.')
}
async function draw(keep = false) {
  const r = current(),
    t = terminals.get(selected),
    n = ++sequence,
    box = $('history')
  $('terminals').hidden = !t || historyMode
  box.hidden = !$('terminals').hidden
  for (const [k, v] of terminals) v.host.hidden = k !== selected
  if (!r) {
    $('meter').hidden = true
    $('archive').hidden = true
    $('tools').hidden = true
    $('title').textContent = queue
      ? 'Master queue'
      : archived
        ? 'Archived'
        : 'Sessions'
    $('tag').textContent = $('path').textContent = ''
    box.replaceChildren(
      make(
        'div',
        requested
          ? 'Session unavailable in the local index.'
          : queue
            ? 'You’re caught up. Open Sessions to continue a conversation.'
            : archived
              ? 'No archived conversations in this project.'
              : 'Select a conversation to view its history.',
        'empty',
      ),
    )
    return
  }
  if (!keep) $('reply').value = drafts.get(selected) || ''
  controls(r)
  if (box.hidden) {
    t.fit.fit()
    t.term.focus()
    return
  }
  if (!keep) box.textContent = 'Loading messages…'
  try {
    const h = await chat.history(selected)
    if (n !== sequence) return
    const bottom =
        !keep || box.scrollHeight - box.scrollTop - box.clientHeight < 60,
      scroll = box.scrollTop
    r.cwd = h.cwd
    controls(r)
    box.replaceChildren()
    let previous
    for (const m of h.messages) {
      // Consecutive messages from one speaker share a single name label.
      const same = previous === m.role
      previous = m.role
      const a = make('article', '', m.role + (same ? ' same' : ''))
      a.append(messageBody(m.body))
      if (!same)
        a.prepend(make('small', m.role === 'user' ? 'You' : r.provider))
      if (
        m.role === 'assistant' &&
        !$('back').hidden &&
        workspace().plan?.tasks.some((t) => t.key === r.key)
      ) {
        const add = make('button', 'Use as draft report', 'link')
        add.onclick = () => includeReport(r.key, m.body)
        a.append(add)
      }
      box.append(a)
    }
    if (!h.messages.length)
      box.textContent = h.error || 'No recent text messages.'
    box.scrollTop = bottom ? box.scrollHeight : scroll
  } catch (e) {
    if (n === sequence) box.textContent = e.message
  }
}
function createTerminal(k) {
  const host = make('div', '')
  $('terminals').append(host)
  const term = new Terminal({
    cols: 90,
    rows: 28,
    fontFamily: 'Consolas, monospace',
    fontSize: 15,
    scrollback: 5000,
    theme: { background: '#101317' },
  })
  const fit = new FitAddon.FitAddon()
  term.loadAddon(fit)
  term.open(host)
  const t = { host, term, fit, version: 0 }
  terminals.set(k, t)
  term.onData((data) => chat.input(k, data))
  term.onResize(({ cols, rows }) => chat.resize(k, cols, rows))
  return t
}
function remove(k) {
  const t = terminals.get(k)
  if (!t) return
  clearTimeout(t.timer)
  t.term.dispose()
  t.host.remove()
  terminals.delete(k)
}
$('reply').oninput = () => drafts.set(selected, $('reply').value)
$('send').onclick = async () => {
  const k = selected,
    body = $('reply').value
  if (!body.trim()) return
  if (k.startsWith('question:')) {
    try {
      if (!(await chat.answer(k, body))) return
      drafts.delete(k)
      if (k === selected) advance()
    } catch (e) {
      dialogs.notify('Reply not sent', e.message)
    }
  } else {
    const t = terminals.get(k)
    if (!t || historyMode) return
    if (t.prompt) {
      dialogs.notify(
        'Answer the prompt first',
        'Use the provider controls to resolve the current prompt, then insert your text.',
      )
      return
    }
    if (!t.term.modes.bracketedPasteMode && body.includes('\n')) {
      dialogs.notify(
        'Insert one line at a time',
        'This terminal does not support safe multiline paste.',
      )
      return
    }
    t.term.paste(body.replace(/[\x00-\x09\x0b-\x1f\x7f]/g, ''))
    t.term.focus()
    drafts.delete(k)
    $('reply').value = ''
  }
}
$('picker').onclick = () => {
  const t = terminals.get(selected)
  if (t && current()?.kind === 'desktop' && !historyMode) {
    t.term.paste('/resume')
    t.term.focus()
  }
}
$('resume').onclick = async () => {
  const k = selected
  exits.delete(k)
  $('resume').disabled = true
  try {
    if (!(await chat.open(k, modelFor(rows.find((r) => r.key === k)?.provider))))
      remove(k)
    else if (!terminals.has(k) && !exits.has(k)) createTerminal(k)
  } catch (e) {
    exits.set(k, e.message)
  }
  if (k === selected) draw(true)
}
$('toggle').onclick = () => {
  historyMode = !historyMode
  draw()
}
$('next').onclick = advance
$('done').onclick = () => {
  reviewed.set(selected, stamp(current()))
  advance()
}
$('filter').oninput = list

for (const b of $('keys').children)
  b.onclick = () => {
    const t = terminals.get(selected)
    if (t) {
      chat.input(selected, keys[b.dataset.key])
      t.term.focus()
    }
  }
window.onresize = () => {
  if (!$('terminals').hidden) terminals.get(selected)?.fit.fit()
}
chat.listen((event, k, data) => {
  if (event === 'confirm') {
    // Service confirmations: k is the token, data is [message, detail, options].
    const [message, detail, options = {}] = data || []
    dialogs
      .ask(message, detail, { confirm: options.confirm || 'Continue' })
      .then((ok) => chat.decide(k, ok))
    return
  }
  if (event === 'models') {
    updateModels(k)
    return
  }
  if (event === 'rooms') {
    updateRooms(k)
    return
  }
  if (event === 'projects') {
    updateProjects(k)
    return
  }
  if (event === 'worktrees') {
    updateWorktrees(k)
    return
  }
  if (event === 'report') {
    showReport(k, data)
    return
  }
  if (event === 'dispatch') {
    dispatchProgress(data)
    return
  }
  if (event === 'usage') {
    updateCapacity(k)
    return
  }
  if (event === 'list') {
    const previous = current()
    rows = k.map((r) => {
      const t = terminals.get(r.key)
      return t
        ? {
            ...r,
            connected: true,
            prompt: t.prompt,
            unread: t.unread,
            version: t.version,
          }
        : r
    })
    $('health').textContent =
      data.join(' · ') || 'Local sessions · Auto-refresh on'
    list()
    if (!visible) {
      if (!$('control').hidden) renderTeam()
      return
    }
    if (requested && rows.some((r) => r.key === requested)) {
      choose(requested)
      requested = null
    } else if (!selected && queue && !requested) choose(candidates()[0]?.key)
    else if (previous && !current()) advance()
    else if (
      current() &&
      previous?.time !== current().time &&
      !$('history').hidden
    )
      draw(true)
    else if (current()) controls(current())
  } else if (event === 'select') {
    roots = data || []
    $('back').hidden = true
    hidePages()
    if (k === 'control') {
      showControl()
      return
    }
    if (k === 'worktrees') {
      showWorktrees()
      return
    }
    if (k === 'report') {
      $('report').hidden = false
      document.body.classList.add('coordinating')
      return
    }
    document.body.classList.remove('coordinating')
    $('control').hidden = true
    visible = true
    if (k.includes(':')) remembered.set(false, k)
    queue = k === 'queue'
    roots = data || []
    $('scope').textContent = roots[0]?.split(/[\\/]/).pop() || 'All projects'
    $('filter').value = ''
    archived = false
    provider = ''
    requested = null
    const items = candidates()
    const key =
      items.find((r) => r.key === remembered.get(queue))?.key || items[0]?.key
    if (key === selected && key) {
      list()
      window.onresize()
      controls(current())
    } else choose(key)
  } else if (event === 'hidden') {
    visible = false
    dialogs.dismiss()
    $('control').hidden = true
    hidePages()
  } else if (event === 'exit') {
    remove(k)
    const r = rows.find((r) => r.key === k)
    if (r) {
      r.connected = false
      r.prompt = false
      r.unread = k !== selected
    }
    list()
    exits.set(k, 'Provider exited (' + data + ').')
    if (k === selected) draw()
  } else if (event === 'data') {
    const t = terminals.get(k) || createTerminal(k)
    t.term.write(data)
    clearTimeout(t.timer)
    t.timer = setTimeout(() => {
      const b = t.term.buffer.active,
        lines = []
      for (let i = 0; i < t.term.rows; i++)
        lines.push(b.getLine(b.baseY + i)?.translateToString(true))
      if (rows.find((r) => r.key === k)?.provider === 'Claude')
        captureClaude(lines)
      t.prompt = promptOnScreen(lines.join('\n'))
      t.unread = !visible || k !== selected || historyMode
      const r = rows.find((r) => r.key === k)
      if (r)
        Object.assign(r, {
          prompt: t.prompt,
          unread: t.unread,
          version: ++t.version,
        })
      list()
      if (!selected && queue && !requested && candidates().length)
        choose(candidates()[0].key)
      else if (current()) controls(current())
    }, 550)
  }
})
