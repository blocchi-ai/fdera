const fs = require('node:fs'),
  path = require('node:path')
const home = require('node:os').homedir()
const uuid = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i
const join = (...parts) => path.join(home, ...parts)
const entries = (dir) => {
  try {
    return fs.readdirSync(dir, { withFileTypes: true })
  } catch {
    return []
  }
}
function matchesStore(dir, cli) {
  if (!dir) return !cli
  const store = path.win32.basename(dir).toLowerCase()
  return store === (cli ? 'antigravity-cli' : 'antigravity')
}
function catalog() {
  const rows = new Map(),
    errors = []
  const root = join('.claude', 'projects')
  for (const folder of entries(root).filter((f) => f.isDirectory())) {
    const dir = path.join(root, folder.name)
    for (const file of entries(dir)) {
      const id = file.name.slice(0, -6)
      if (!file.isFile() || !file.name.endsWith('.jsonl') || !uuid.test(id))
        continue
      const log = path.join(dir, file.name)
      rows.set('claude:' + id, {
        id,
        provider: 'Claude',
        folder: folder.name,
        title: 'Claude · ' + id.slice(0, 8),
        log,
        time: fs.statSync(log, { throwIfNoEntry: false })?.mtimeMs || 0,
      })
    }
  }
  const agSql =
    'SELECT conversation_id AS id,title,preview,workspace_uris,app_data_dir,unixepoch(last_modified_time)*1000 AS time FROM conversation_summaries WHERE nesting_depth=0 ORDER BY last_modified_time DESC LIMIT 200'
  for (const [provider, dbPath, sql] of [
    [
      'ChatGPT',
      join('.codex', 'sqlite', 'codex.db'),
      "SELECT thread_id AS id,display_title AS title,source_updated_at*1000 AS time FROM local_thread_catalog WHERE source_kind='chatgpt' AND coalesce(missing_candidate,0)=0 ORDER BY source_updated_at DESC",
    ],
    [
      'Codex',
      join('.codex', 'state_5.sqlite'),
      "SELECT id,title,cwd,rollout_path AS log,updated_at*1000 AS time FROM threads WHERE archived=0 AND source NOT LIKE '%subagent%' ORDER BY updated_at DESC",
    ],
    [
      'Antigravity',
      join('.gemini', 'antigravity', 'conversation_summaries.db'),
      agSql,
    ],
    [
      'Antigravity',
      join('.gemini', 'antigravity-cli', 'conversation_summaries.db'),
      agSql,
    ],
  ]) {
    const cli = dbPath.includes('antigravity-cli')
    if (cli && !fs.existsSync(dbPath)) continue
    let db
    try {
      db = new (require('node:sqlite').DatabaseSync)(dbPath, { readOnly: true })
      db.exec('PRAGMA trusted_schema=OFF')
      for (const r of db.prepare(sql).all()) {
        if (!uuid.test(r.id)) continue
        if (provider === 'Antigravity') {
          if (!matchesStore(r.app_data_dir, cli)) continue
          r.kind = cli ? 'cli' : 'desktop'
        }
        if (r.workspace_uris) {
          try {
            const uri = JSON.parse(r.workspace_uris)[0]
            if (uri) r.cwd = require('node:url').fileURLToPath(uri)
          } catch {}
        }
        if (r.log) {
          const rel = path.relative(
            join('.codex', 'sessions'),
            path.resolve(r.log.replace(/^\\\\\?\\/, '')),
          )
          if (
            rel.startsWith('..') ||
            path.isAbsolute(rel) ||
            !rel.endsWith(r.id + '.jsonl')
          )
            continue
        }
        const key = (cli ? 'agy' : provider.toLowerCase()) + ':' + r.id
        rows.set(key, { ...r, provider })
      }
    } catch {
      errors.push(provider + ' index unavailable')
    } finally {
      db?.close()
    }
  }
  let inbox
  try {
    const file = path.join(
      process.env.FDERA_DATA_DIR ||
        path.join(process.env.LOCALAPPDATA, 'Fdera'),
      'state.sqlite3',
    )
    if (fs.existsSync(file)) {
      inbox = new (require('node:sqlite').DatabaseSync)(file, {
        readOnly: true,
      })
      inbox.exec('PRAGMA trusted_schema=OFF')
      if (
        inbox
          .prepare("SELECT 1 FROM sqlite_master WHERE name='wb_questions'")
          .get()
      ) {
        const sql = `SELECT r.id,r.title,r.body,r.repo AS cwd,s.label,unixepoch(r.created_at)*1000 AS time
          FROM requests r JOIN wb_questions q ON q.request_id=r.id JOIN wb_sessions s ON s.id=q.session_id
          WHERE r.kind='session_question' AND r.state='pending'
          AND NOT EXISTS(SELECT 1 FROM fd_defer WHERE request_id=r.id AND until>unixepoch())`
        for (const r of inbox.prepare(sql).all())
          rows.set('question:' + r.id, {
            ...r,
            status: 'waiting',
            provider: 'Fdera · ' + r.label,
          })
      }
    }
  } catch {
    errors.push('Session questions unavailable')
  } finally {
    inbox?.close()
  }
  return { rows, errors }
}
const codexContext =
  /^\s*(<environment_context>|<user_instructions>|<INSTRUCTIONS>|# AGENTS\.md instructions for )/
function parse(lines, id) {
  const messages = []
  let cwd
  for (const line of lines) {
    let e
    try {
      e = JSON.parse(line)
    } catch {
      continue
    }
    if (e.sessionId === id && e.cwd && !e.isSidechain) cwd ??= e.cwd
    // Claude also logs request copies (api-request-blob) that repeat
    // earlier messages; only real conversation records are shown.
    if (e.type && !['user', 'assistant', 'response_item'].includes(e.type))
      continue
    let m = e.type === 'response_item' ? e.payload : e.message
    if (
      !m ||
      e.isMeta ||
      e.isSidechain ||
      !['user', 'assistant'].includes(m.role)
    )
      continue
    const body =
      typeof m.content === 'string'
        ? m.content
        : (Array.isArray(m.content) ? m.content : [])
            .filter((c) =>
              ['text', 'input_text', 'output_text'].includes(c.type),
            )
            .map((c) => c.text)
            .join('\n')
    // Codex records the context it injects (AGENTS.md, environment) as
    // user messages; they are not part of the conversation.
    if (e.type === 'response_item' && m.role === 'user' && codexContext.test(body)) continue
    if (body.trim())
      messages.push({
        role: m.role,
        body: body.slice(0, 32000),
        ...(Date.parse(e.timestamp) ? { at: Date.parse(e.timestamp) } : {}),
      })
  }
  return { messages: messages.slice(-80), cwd }
}
function chatURL(row) {
  if (row.provider !== 'ChatGPT' || !uuid.test(row.id))
    throw Error('Invalid ChatGPT conversation')
  return 'https://chatgpt.com/c/' + row.id
}
function history(row) {
  if (row.provider === 'ChatGPT')
    return {
      messages: [],
      error:
        'ChatGPT · ' +
        new Date(row.time).toLocaleString() +
        '\n\n' +
        row.title +
        '\n\nOpen this conversation in ChatGPT to read and reply.',
    }
  if (row.provider === 'Codex' && row.log && !fs.existsSync(row.log)) {
    const db = new (require('node:sqlite').DatabaseSync)(
      join('.codex', 'thread_history_1.sqlite'),
      { readOnly: true },
    )
    try {
      const messages = []
      for (const item of db
        .prepare(
          "SELECT item_json, created_at_ms FROM thread_items WHERE thread_id=? AND item_type IN ('userMessage','agentMessage') ORDER BY rollout_ordinal DESC LIMIT 80",
        )
        .all(row.id)
        .reverse()) {
        const m = JSON.parse(item.item_json)
        const body =
          m.type === 'userMessage'
            ? m.content
                .filter((c) => c.type === 'text')
                .map((c) => c.text)
                .join('\n')
            : m.text
        if (body)
          messages.push({
            role: m.type === 'userMessage' ? 'user' : 'assistant',
            body: body.slice(0, 32000),
            ...(Number(item.created_at_ms) ? { at: Number(item.created_at_ms) } : {}),
          })
      }
      return { messages, cwd: row.cwd }
    } finally {
      db.close()
    }
  }
  if (row.status === 'waiting' && row.body != null)
    return { messages: [{ role: 'assistant', body: row.body }], cwd: row.cwd }
  if (row.provider === 'Antigravity' && row.preview)
    return {
      messages: [{ role: 'assistant', body: row.preview }],
      cwd: row.cwd,
    }
  if (!row.log)
    return {
      messages: [],
      error: 'No local preview. Open the Antigravity terminal to continue.',
    }
  const fd = fs.openSync(row.log, 'r')
  try {
    const size = fs.fstatSync(fd).size,
      buf = Buffer.alloc(Math.min(size, 8 * 1024 * 1024))
    fs.readSync(fd, buf, 0, buf.length, size - buf.length)
    const data = parse(buf.toString().split('\n'), row.id)
    row.cwd ??= data.cwd
    return { ...data, cwd: row.cwd }
  } finally {
    fs.closeSync(fd)
  }
}
function command(row) {
  if (row.provider === 'Antigravity' && uuid.test(row.id)) {
    if (row.kind === 'cli') return ['--conversation', row.id]
    if (row.kind === 'desktop') return []
  }
  if (!uuid.test(row.id) || !['Claude', 'Codex'].includes(row.provider))
    throw Error('Invalid session')
  if (row.provider === 'Claude' && row.kind === 'background') {
    if (!/^[\w-]+$/.test(row.shortId || row.id))
      throw Error('Invalid background ID')
    return ['attach', row.shortId || row.id]
  }
  if (row.provider === 'Claude' && row.status && row.status !== 'idle')
    throw Error(
      'This session is active in Claude. Finish its current turn or prompt there before resuming.',
    )
  return [row.provider === 'Claude' ? '--resume' : 'resume', row.id]
}
module.exports = { matchesStore, chatURL, catalog, history, parse, command }
