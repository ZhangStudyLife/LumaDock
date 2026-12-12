const path = require('node:path')
const { channel } = require('./devices.cjs')

function create({ notify, readonly = false, factory = channel }) {
  let helper = null
  let state = {}
  let timer, reading, writing = false

  function publish(next) {
    if (JSON.stringify(next) === JSON.stringify(state)) return
    state = next
    notify()
  }

  async function refresh() {
    const current = helper
    if (!current || reading || writing) return
    reading = current
    const result = await current.ask('status', 8000)
    if (reading === current) reading = null
    if (helper === current && !writing) publish(result || { error: true })
  }

  function enable(on) {
    if (on === !!helper) return
    if (!on) {
      const old = helper
      helper = reading = null
      writing = false
      clearInterval(timer)
      old.stop()
      state = {}
      return
    }
    helper = factory(path.join(__dirname, 'native', 'Media.exe'),[],{event:refresh})
    refresh()
    // Health recovery if a session provider stops sending events.
    timer = setInterval(refresh, 30000)
    timer.unref()
  }

  function trackCommand(action, track) {
    if (!track?.source || state.source !== track.source) return null
    const command = { action, source: track.source }
    for (const field of ['title', 'artist', 'album']) {
      command[field] = state[field] || ''
      if (command[field] !== (track[field] || '')) return null
    }
    return command
  }

  async function cover(track) {
    const command = trackCommand('cover', track)
    if (!helper || !command) return null
    const result = await helper.ask(JSON.stringify(command), 12000)
    return result?.cover || null
  }

  async function control(action, source, track) {
    const current = helper
    if (readonly || !current || writing || !['previous', 'play', 'pause', 'next', 'seek'].includes(action) ||
        !source || state.source !== source || !state[action]) return false
    let command = { action, source }
    if (action === 'seek') {
      command = trackCommand(action, track)
      if (!command || !Number.isFinite(track.seconds) || track.seconds < state.seekMin || track.seconds > state.seekMax) return false
      command.seconds = String(track.seconds)
    }
    writing = true
    notify()
    try {
      const result = await current.ask(JSON.stringify(command), 8000)
      return result?.ok === true
    } finally {
      if (helper === current) {
        writing = false
        notify()
        await refresh()
      }
    }
  }

  return { enable, control, cover, get state() { return { ...state, busy: writing } } }
}

module.exports = { create }
