// Install before main.jsx reads window.dock. Each webview has its own document and request IDs.
export function installBridge(page, getGlassEngine) {
  const win = page.chrome?.webview
  const linux = page.webkit?.messageHandlers?.luma
  const pending = new Map()
  const listeners = new Set()
  const feedback = new Set()
  let sequence = 0
  let state

  function call(cmd, arg = null, files) {
    const seq = ++sequence
    return new Promise((resolve, reject) => {
      pending.set(seq, resolve)
      try {
        const payload = JSON.stringify({ seq, cmd, arg })
        if (files && win) win.postMessageWithAdditionalObjects(payload, files)
        else (win ?? linux).postMessage(payload)
      } catch (error) {
        pending.delete(seq)
        reject(error)
      }
    })
  }

  function escape() {
    if (page.location.hash !== '#quick' || !state?.quickOpen) return
    if (state.fromCenter) call('center-page', 'controls')
    else call('dismiss')
  }

  page.dock = Object.freeze({
    call,
    listen(fn) { listeners.add(fn) },
    onVolumeFeedback(fn) { feedback.add(fn) },
    drop(files) { return call('drop', null, files) },
  })

  page.lumaReceive = ({ type, seq, data }) => {
    switch (type) {
      case 'state':
        // Probe the actual shared renderer once, without allocating a second GPU context.
        if (!state && !getGlassEngine()) call('graphics', { webgl2: false })
        state = data
        for (const listener of listeners) listener(data)
        break
      case 'reply':
        pending.get(seq)?.(data)
        pending.delete(seq)
        break
      case 'volume-feedback':
        for (const listener of feedback) listener(data)
        break
      case 'escape':
        escape()
        break
    }
  }

  if (page.location.hash === '#quick') {
    page.addEventListener('keydown', event => {
      if (event.key === 'Escape' && !event.repeat && !event.defaultPrevented) escape()
    })
  }
}
