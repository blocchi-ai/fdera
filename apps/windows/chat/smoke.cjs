// No provider processes or real session data. Exercise the stdio service with
// a real Windows terminal and verify that only a confirmation starts it.
const assert = require('node:assert/strict')
const { spawn } = require('node:child_process')
const path = require('node:path')
const id = '00000000-0000-4000-8000-000000000001'
const key = 'claude:' + id
if (process.argv.includes('--fixture')) {
  const sessions = require('./sessions.cjs')
  sessions.catalog = () => ({
    rows: new Map([
      [key, { id, title: 'Demo', provider: 'Claude', cwd: __dirname }],
    ]),
    errors: [],
  })
  sessions.history = () => ({ messages: [{ role: 'user', body: 'Demo' }] })
  process.env.FDERA_CLAUDE_BIN = process.execPath
  require('node:child_process').execFile = (_exe, _args, _opts, cb) =>
    cb(null, '[]')
  const pty = require('node-pty'),
    start = pty.spawn
  pty.spawn = (_, args, opts) => {
    assert.deepEqual(args, ['--resume', id])
    return start(
      path.join(process.env.SystemRoot, 'System32', 'cmd.exe'),
      ['/d', '/q', '/c', 'echo Space to select & set /p line= & echo DONE'],
      opts,
    )
  }
  require('./service.cjs')
} else {
  const child = spawn(process.execPath, [__filename, '--fixture'], {
    stdio: ['pipe', 'pipe', 'inherit'],
  })
  const send = (...args) => child.stdin.write(JSON.stringify(args) + '\n')
  send('init')
  const timeout = setTimeout(() => {
    child.kill()
    throw Error('Service timed out')
  }, 12000)
  let requested = false,
    confirmed = false,
    typed = false,
    output = ''
  require('node:readline')
    .createInterface({ input: child.stdout })
    .on('line', (line) => {
      const [op, k, value] = JSON.parse(line)
      if (op === 'list' && !requested) {
        requested = true
        send('history', 1, key)
      }
      if (op === 'result' && k === 1) {
        assert.equal(value.messages[0].body, 'Demo')
        send('open', 2, key)
      }
      if (op === 'confirm') {
        confirmed = true
        send('decision', k, true)
      }
      if (op === 'error') throw Error(value)
      if (op === 'data') {
        assert.equal(k, key)
        assert(confirmed)
        output += value
        if (!typed && output.includes('Space to select')) {
          typed = true
          send('input', 0, key, ' ')
          send('input', 0, key, '\r')
        }
      }
      if (op === 'exit') {
        assert(typed)
        assert.match(output, /DONE/)
        clearTimeout(timeout)
        child.stdin.end()
        console.log('Embedded chat service smoke passed')
      }
    })
}
