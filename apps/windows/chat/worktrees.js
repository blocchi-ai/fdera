// Worktrees page: readable repository state per project, plus a clean-up
// launcher that hands the project to an agent and model the user picks.
let inventory = { projects: [], errors: [] },
  modifiedOnly = false
const zeroSha = /^0+$/
const agents = ['Claude', 'Codex', 'Antigravity']
function hidePages() {
  $('worktrees').hidden = true
  $('report').hidden = true
  $('room').hidden = true
}
function updateWorktrees(next) {
  inventory = next || { projects: [], errors: [] }
  if (!$('worktrees').hidden) renderWorktrees()
}
function showWorktrees() {
  visible = false
  $('control').hidden = true
  hidePages()
  $('worktrees').hidden = false
  document.body.classList.add('coordinating')
  renderWorktrees()
}
const baseName = (p) => p.split(/[\\/]/).filter(Boolean).pop() || p
function describe(tree) {
  const facts = [],
    issues = []
  const branch = tree.branch?.replace('refs/heads/', '')
  if (tree.prunable)
    issues.push('Folder is missing · Git can prune this worktree')
  else if (tree.status === 'Unavailable')
    issues.push('Fdera could not read this folder')
  if (!tree.HEAD || zeroSha.test(tree.HEAD)) issues.push('No commits yet')
  if (tree.detached) issues.push('Detached HEAD · not on a branch')
  if (tree.changes > 0)
    issues.push(
      tree.changes + (tree.changes === 1 ? ' uncommitted change' : ' uncommitted changes'),
    )
  if (tree.ahead > 0) issues.push(tree.ahead + ' commits not pushed')
  if (tree.behind > 0) facts.push(tree.behind + ' commits behind ' + tree.upstream)
  if (branch && !tree.upstream && !tree.bare && tree.status !== 'Unavailable')
    facts.push('Not published · no upstream branch')
  if (tree.upstream && !tree.ahead && !tree.behind)
    facts.push('In sync with ' + tree.upstream)
  if (tree.locked) facts.push('Locked')
  if (tree.HEAD && !zeroSha.test(tree.HEAD))
    facts.push('Commit ' + tree.HEAD.slice(0, 8))
  return {
    branch: branch || (tree.bare ? 'Bare repository' : 'Detached HEAD'),
    facts,
    issues,
    state: tree.prunable
      ? 'Missing'
      : tree.status === 'Modified'
        ? 'Modified'
        : tree.status || 'Unknown',
  }
}
function renderWorktrees() {
  const box = $('trees')
  box.replaceChildren()
  const scope = roots[0] && normalize(roots[0])
  const projects = inventory.projects.filter(
    (p) => !scope || normalize(p.path) === scope,
  )
  $('treeScope').textContent =
    (roots[0] ? baseName(roots[0]) : 'All projects') + '   /   Repository state'
  for (const b of $('treeFilter').children)
    b.classList.toggle('active', (b.dataset.only === '1') === modifiedOnly)
  let shown = 0
  for (const error of inventory.errors.filter(
    (e) => !scope || normalize(e).startsWith(scope),
  ))
    box.append(make('p', error, 'warning'))
  for (const project of projects) {
    const trees = project.trees.filter(
      (t) => !modifiedOnly || t.status === 'Modified' || t.prunable,
    )
    const section = make('section', '', 'project')
    const head = make('div', '', 'bar')
    const title = make('div')
    title.append(make('h2', baseName(project.path)), make('small', project.path))
    const needs = project.trees.filter(
      (t) => t.status !== 'Clean' || t.ahead > 0 || !t.HEAD || zeroSha.test(t.HEAD),
    ).length
    const clean = make('button', 'Clean up…', needs ? 'accent' : '')
    clean.title =
      'Ask an agent to commit, merge and tidy this project. It asks before acting.'
    clean.onclick = () => cleanupDialog(project)
    head.append(title, clean)
    section.append(head)
    section.append(
      make(
        'p',
        project.trees.length +
          (project.trees.length === 1 ? ' worktree' : ' worktrees') +
          (needs ? ' · ' + needs + (needs === 1 ? ' needs' : ' need') + ' attention' : ' · all tidy'),
        'summary',
      ),
    )
    for (const tree of trees) {
      const d = describe(tree)
      const card = make('div', '', 'tree ' + d.state.toLowerCase())
      const top = make('div', '', 'bar')
      top.append(make('strong', d.branch), make('span', d.state, 'pill'))
      card.append(top, make('small', tree.worktree || '', 'path'))
      const list = make('ul')
      for (const i of d.issues) list.append(make('li', i, 'issue'))
      for (const f of d.facts) list.append(make('li', f))
      card.append(list)
      section.append(card)
      shown++
    }
    if (!trees.length) section.append(make('p', 'No modified worktrees.', 'empty'))
    box.append(section)
  }
  if (!projects.length)
    box.append(
      make(
        'p',
        inventory.projects.length
          ? 'This project has no readable worktrees.'
          : 'Reading repositories… Add projects with Edit projects if this stays empty.',
        'empty',
      ),
    )
  $('treeCount').textContent = shown ? shown + ' shown' : ''
}
for (const b of $('treeFilter').children)
  b.onclick = () => {
    modifiedOnly = b.dataset.only === '1'
    renderWorktrees()
  }
const cleanupSteps = [
  ['commit', 'Commit uncommitted work', 'In logical commits with clear messages'],
  ['merge', 'Merge finished branches', 'Into the default branch, one at a time'],
  ['prune', 'Remove merged or missing worktrees', 'And branches that are fully merged'],
  ['push', 'Push when done', 'Never force-push'],
]
async function cleanupDialog(project) {
  const form = make('div', '', 'cleanup')
  const remembered = localStorage.getItem('fdera.cleanup.agent')
  let agent = agents.includes(remembered) ? remembered : 'Claude'
  const agentRow = make('div', '', 'segmented')
  const modelSlot = make('div')
  let model = modelFor(agent)
  function drawModel() {
    modelSlot.replaceChildren(
      modelPicker(agent, model, (id) => {
        model = id
        drawModel()
      }),
    )
  }
  for (const name of agents) {
    const b = make('button', name, name === agent ? 'active' : '')
    b.type = 'button'
    b.onclick = () => {
      agent = name
      model = modelFor(name)
      for (const x of agentRow.children) x.classList.toggle('active', x === b)
      drawModel()
    }
    agentRow.append(b)
  }
  const hook = () => drawModel()
  modelHooks.add(hook)
  drawModel()
  const agentLabel = make('label', 'Agent')
  const modelLabel = make('label', 'Model')
  const stepsLabel = make('label', 'What should it do?')
  const steps = make('div', '', 'steps')
  const checks = {}
  for (const [key, text, hint] of cleanupSteps) {
    const row = make('label', '', 'step')
    const box = make('input')
    box.type = 'checkbox'
    box.checked = key !== 'push'
    checks[key] = box
    const info = make('div')
    info.append(make('strong', text), make('small', hint))
    row.append(box, info)
    steps.append(row)
  }
  const notes = make('textarea')
  notes.rows = 3
  notes.maxLength = 4000
  notes.placeholder =
    'Anything the agent should know? e.g. “feature/x is abandoned”, “keep the qa branch”.'
  form.append(
    agentLabel,
    agentRow,
    modelLabel,
    modelSlot,
    stepsLabel,
    steps,
    notes,
    make(
      'small',
      'The agent first surveys the repository and reports back. It asks you before every commit, merge, deletion or push.',
      'hint',
    ),
  )
  chat.models()
  const ok = await dialogs.form({
    title: baseName(project.path),
    message: 'Clean up this project',
    body: form,
    confirm: 'Start clean-up',
  })
  modelHooks.delete(hook)
  if (!ok) return
  const tasks = Object.keys(checks).filter((k) => checks[k].checked)
  if (!tasks.length) {
    dialogs.notify('Nothing selected', 'Choose at least one clean-up step.')
    return
  }
  localStorage.setItem('fdera.cleanup.agent', agent)
  try {
    const key = await chat.cleanup({
      project: project.path,
      provider: agent,
      model,
      tasks,
      notes: notes.value,
    })
    if (!key) return
    hidePages()
    document.body.classList.remove('coordinating')
    visible = true
    queue = false
    archived = false
    provider = ''
    $('filter').value = ''
    requested = key
    if (rows.some((r) => r.key === key)) {
      requested = null
      choose(key)
    }
  } catch (e) {
    dialogs.notify('Clean-up not started', e.message)
  }
}
// Reports from the workspace (resources, release evidence, cleanup preview).
function showReport(title, body) {
  visible = false
  $('control').hidden = true
  hidePages()
  $('report').hidden = false
  document.body.classList.add('coordinating')
  $('reportTitle').textContent = (title || 'Report').replace(/^Fdera · /, '')
  const box = $('reportBody')
  box.replaceChildren()
  const text = String(body || '')
  try {
    // Pretty-print JSON results; otherwise keep line structure.
    const value = JSON.parse(text)
    box.append(make('pre', JSON.stringify(value, null, 2)))
  } catch {
    for (const block of text.split(/\n{2,}/)) {
      const lines = block.split('\n')
      const section = make('section')
      if (lines.length > 1 && lines[0].length < 80 && /:$|^[A-Z][^.]*$/.test(lines[0])) {
        section.append(make('h3', lines.shift().replace(/:$/, '')))
      }
      for (const line of lines) section.append(make('p', line))
      box.append(section)
    }
  }
}
$('reportClose').onclick = () => chat.close()
