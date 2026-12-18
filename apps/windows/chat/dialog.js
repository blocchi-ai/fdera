// In-app dialogs. Replaces window.alert/confirm and native message boxes so
// prompts match the app and can carry clear, labelled buttons.
const dialogs = (() => {
  let open = null
  function close(value) {
    if (!open) return
    const { el, resolve } = open
    open = null
    el.close()
    el.remove()
    resolve(value)
  }
  function show({
    title = '',
    message = '',
    detail = '',
    confirm = 'OK',
    cancel = 'Cancel',
    danger = false,
    body = null,
  }) {
    close(false)
    return new Promise((resolve) => {
      const el = document.createElement('dialog')
      el.className = 'modal'
      if (title) el.append(make('small', title, 'eyebrow'))
      if (message) el.append(make('h2', message))
      if (detail) el.append(make('p', detail, 'detail'))
      if (body) el.append(body)
      const actions = make('div', '', 'actions')
      if (cancel) {
        const no = make('button', cancel)
        no.onclick = () => close(false)
        actions.append(no)
      }
      const yes = make('button', confirm, danger ? 'danger' : 'accent')
      yes.onclick = () => close(true)
      actions.append(yes)
      el.append(actions)
      el.addEventListener('cancel', (e) => {
        e.preventDefault()
        close(false)
      })
      document.body.append(el)
      open = { el, resolve }
      el.showModal()
      ;(body?.querySelector('[autofocus]') ||
        (cancel ? actions.firstChild : yes)
      ).focus()
    })
  }
  return {
    ask: (message, detail, options = {}) =>
      show({ message, detail, ...options }),
    notify: (message, detail = '') =>
      show({ message, detail, cancel: null }),
    form: (options) => show(options),
    dismiss: () => close(false),
  }
})()
