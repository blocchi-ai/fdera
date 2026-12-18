const keys = {
  up: '\x1b[A',
  down: '\x1b[B',
  left: '\x1b[D',
  right: '\x1b[C',
  tab: '\t',
  space: ' ',
  enter: '\r',
  esc: '\x1b',
}
function priority(r) {
  if (
    r.prompt ||
    /waiting|permission|input|blocked|attention/i.test(r.status || '')
  )
    return 2
  return r.unread ? 1.5 : r.status === 'idle' ? 1 : 0
}
function pending(rows, reviewed) {
  return rows
    .filter((r) => priority(r) && reviewed.get(r.key) !== stamp(r))
    .sort(
      (a, b) =>
        priority(b) - priority(a) ||
        (priority(a) === 1 ? b.time - a.time : a.time - b.time),
    )
}
function stamp(r) {
  return [r.status, r.time, r.prompt, r.version].join('|')
}
function promptOnScreen(text) {
  return /import this conversation|allow once|enter to (?:select|confirm|submit)|space to (?:select|toggle)|esc to (?:cancel|reject)|do you want to (?:proceed|allow)|would you like to run|tab to amend/i.test(
    text,
  )
}
function queueRows(rows, reviewed) {
  const urgent = pending(rows, reviewed).filter((r) => priority(r) > 1)
  const counts = new Map()
  const recent = rows
    .filter((r) => priority(r) <= 1 && reviewed.get(r.key) !== stamp(r))
    .sort((a, b) => b.time - a.time)
    .filter((r) => {
      const n = counts.get(r.provider) || 0
      counts.set(r.provider, n + 1)
      return n < 5 || r.connected || r.status === 'idle'
    })
  return urgent.concat(recent)
}
function archiveSet(storage) {
  const id = 'fdera.archived.v1'
  const saved = new Set(JSON.parse(storage.getItem(id) || '[]'))
  return {
    has: (key) => saved.has(key),
    change(key, hide) {
      if (!/^(claude|antigravity|agy|chatgpt|codex):/.test(key))
        throw Error('Only provider sessions can be archived')
      const next = new Set(saved)
      if (hide) next.add(key)
      else next.delete(key)
      storage.setItem(id, JSON.stringify([...next]))
      if (hide) saved.add(key)
      else saved.delete(key)
    },
  }
}
function timeUntilReset(reset,now=Date.now()){
 if(!Number.isFinite(reset))return ''
 const ms=reset-now
 if(ms<=0)return 'Reset due'
 if(ms<60000)return '<1m'
 const total=Math.ceil(ms/60000)
 const days=Math.floor(total/1440),hours=Math.floor(total%1440/60),minutes=total%60
 return [days&&days+'d',hours&&hours+'h',minutes&&minutes+'m'].filter(Boolean).join(' ')
}
if (typeof module !== 'undefined')
  module.exports = {
    timeUntilReset,archiveSet,
    queueRows,
    priority,
    pending,
    stamp,
    keys,
    promptOnScreen,
  }
