const calls = new Map()
let serial = 0,
  listener
function request(op, ...args) {
  return new Promise((resolve, reject) => {
    const id = ++serial
    calls.set(id, { resolve, reject })
    window.ipc.postMessage(JSON.stringify([op, id, ...args]))
  })
}
window.receive = ([event, id, value]) => {
  if (event === 'result' || event === 'error') {
    const call = calls.get(id)
    calls.delete(id)
    if (!call) {
      document.getElementById('health').textContent = value
      return
    }
    if (event === 'error') call.reject(new Error(value))
    else call.resolve(value)
  } else listener(event, id, value)
}
window.chat = {
  coordinate: (data) => request('coordinate', data),
  usage: () => window.ipc.postMessage('["usage",0]'),
  answer: (...a) => request('answer', ...a),
  history: (k) => request('history', k),
  open: (k, model) => request('open', k, model || ''),
  models: (refresh) =>
    window.ipc.postMessage(JSON.stringify(['models', 0, !!refresh])),
  cleanup: (options) => request('cleanup', options),
  room: (value) => request('room', value),
  decide: (token, ok) =>
    window.ipc.postMessage(JSON.stringify(['decision', token, ok])),
  close: () => window.ipc.postMessage('["close",0]'),
  input: (...a) => window.ipc.postMessage(JSON.stringify(['input', 0, ...a])),
  resize: (...a) => window.ipc.postMessage(JSON.stringify(['resize', 0, ...a])),
  listen: (fn) => {
    listener = fn
    window.ipc.postMessage('["init"]')
  },
}
