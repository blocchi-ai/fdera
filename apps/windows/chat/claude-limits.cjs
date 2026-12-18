#!/usr/bin/env node
// Claude Code statusLine command. Claude Code passes session JSON on stdin,
// including rate_limits.five_hour / seven_day. This records only those limit
// figures to ~/.fdera/claude-limits.json for the Fdera dashboard, then prints
// a short status line. No network, credentials or other session data.
const fs = require('node:fs')
const path = require('node:path')
const os = require('node:os')

const file = path.join(os.homedir(), '.fdera', 'claude-limits.json')

function resetTime(value) {
  if (typeof value === 'number' && Number.isFinite(value))
    return value < 1e12 ? value * 1000 : value
  if (typeof value === 'string') {
    const n = Number(value)
    if (value.trim() && Number.isFinite(n)) return resetTime(n)
    const t = Date.parse(value)
    return Number.isFinite(t) ? t : null
  }
  return null
}
function limit(raw) {
  const used = Number(raw?.used_percentage)
  if (!Number.isFinite(used) || used < 0 || used > 100) return null
  return { used, reset: resetTime(raw.resets_at) }
}
function extract(input, now = Date.now()) {
  const limits = input?.rate_limits
  const five = limit(limits?.five_hour)
  const week = limit(limits?.seven_day)
  if (!five && !week) return null
  return { at: now, five_hour: five, seven_day: week }
}
function line(input, record) {
  const parts = [input?.model?.display_name].filter(Boolean)
  if (record?.five_hour) parts.push('5h ' + Math.round(record.five_hour.used) + '%')
  if (record?.seven_day) parts.push('week ' + Math.round(record.seven_day.used) + '%')
  return parts.join(' · ')
}
function save(record, target = file) {
  fs.mkdirSync(path.dirname(target), { recursive: true })
  const temp = target + '.' + process.pid + '.tmp'
  fs.writeFileSync(temp, JSON.stringify(record))
  fs.renameSync(temp, target)
}

if (require.main === module) {
  let text = ''
  process.stdin.setEncoding('utf8')
  process.stdin.on('data', (chunk) => (text += chunk))
  process.stdin.on('end', () => {
    let input = null
    try {
      input = JSON.parse(text)
    } catch {}
    const record = extract(input)
    try {
      if (record) save(record)
    } catch {}
    process.stdout.write(line(input, record))
  })
}

module.exports = { extract, line, save, resetTime, file }
