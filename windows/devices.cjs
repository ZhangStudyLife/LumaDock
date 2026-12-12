const { spawn } = require('node:child_process')
const { createInterface } = require('node:readline')
const path = require('node:path')

function channel(exe, args = [], { idleMs = 0, event, retain } = {}) {
  let child = null
  let queue = []
  let again = 0
  let idleTimer = null

  function clearIdle() {
    if (idleTimer) {
      clearTimeout(idleTimer)
      idleTimer = null
    }
  }

  function scheduleIdle(proc) {
    clearIdle()
    if (!idleMs || !proc || proc !== child || queue.length > 0) return
    idleTimer = setTimeout(() => retain?.() ? scheduleIdle(proc) : retire(proc), idleMs)
    if (typeof idleTimer.unref === 'function') idleTimer.unref()
  }

  function retire(proc) {
    if (!proc || proc !== child || queue.length > 0) return
    clearIdle()
    child = null
    try { proc.stdin.end() } catch {}
    const force = setTimeout(() => {
      try { proc.kill() } catch {}
    }, 1000)
    if (typeof force.unref === 'function') force.unref()
  }

  function close(proc) {
    if (!proc || proc !== child) return
    clearIdle()
    child = null
    try { proc.kill() } catch {}
    again = Date.now() + 1500
    queue.splice(0).forEach(done => done(null))
  }

  function ask(line, timeoutMs) {
    clearIdle()
    if (!child) {
      if (Date.now() < again) return Promise.resolve(null)
      const proc = (child = spawn(exe, args, {
        windowsHide: true,
        stdio: ['pipe', 'pipe', 'ignore'],
      }))
      proc.stdin.on('error', () => close(proc))
      proc.on('exit', () => close(proc)).on('error', () => close(proc))
      createInterface({ input: proc.stdout }).on('line', raw => {
        if (child !== proc) return
        try {
          const data = JSON.parse(raw.replace(/^\uFEFF/, ''))
          if (data?.event && event) { event(data.event); return }
          queue.shift()?.(data)
          scheduleIdle(proc)
        } catch {
          close(proc)
        }
      })
    }
    const proc = child
    return new Promise(resolve => {
      const fallbackMs = line === 'get' ? 7000 : line === 'radios' ? 10000 : 20000
      const timeout = setTimeout(() => close(proc), timeoutMs ?? fallbackMs)
      queue.push(value => {
        clearTimeout(timeout)
        resolve(value)
      })
      proc.stdin.write(line + '\n')
    })
  }

  return {
    ask,
    stop: () => close(child),
  }
}

const folder = path.join(__dirname, 'native')
const controlsExe = path.join(folder, 'Controls.exe')
const initial = {
  volume: null,
  muted: null,
  brightness: null,
  wifi: null,
  bluetooth: null,
  awake: false,
}

function controller({ powerSaveBlocker, notify, onVolumeChange, onOutputs, readonly = false, factory = channel }) {
  // Controls.exe handles one command at a time. A radio permission prompt must
  // never block the audio queue or let an audio timeout cancel a radio change.
  const helpers = { av: factory(controlsExe, ['--watch'], {event(kind) {
    if (stopped) return
    if (kind === 'outputs') {
      update('av', 'rebind')
      onOutputs?.()
    } else update('av', 'get')
  }}), radio: factory(controlsExe, [], {event:()=>update("radio","radios")}) }
  const state = { ...initial }
  const busy = new Set()
  const pending = new Map()
  let blocker = null
  let stopped = false
  let timer = null

  function emit() {
    if (!stopped) notify({ ...state })
  }

  async function update(slot, cmd) {
    if (stopped) return
    const readCmd = slot === 'av' ? 'get' : 'radios'
    cmd = cmd || readCmd
    if (busy.has(slot)) {
      if (cmd !== readCmd) pending.get(slot).set(cmd.split(' ')[0], cmd)
      return
    }
    busy.add(slot)
    pending.set(slot, new Map())
    try {
      do {
        const controls = helpers[slot]
        // WinRT can take 8 s to enumerate, 15 s for permission and 15 s per target.
        const timeout = slot === 'radio' ? (cmd === 'radios' ? 10000 : 60000) : undefined
        let data = await controls.ask(cmd, timeout)
        if (slot === 'radio' && cmd !== 'radios' && data && !data.error) {
          await new Promise(resolve => setTimeout(resolve, 650))
          if (stopped) return
          data = await controls.ask('radios', 10000)
        }
        if (stopped) return
        const previousVolume = state.volume
        const keys = slot === 'av' ? ['volume', 'muted'] : ['wifi', 'bluetooth']
        if (slot === 'av' && pending.get(slot).has('volume') && cmd.startsWith('volume ')) {
          cmd = pending.get(slot).get('volume')
          pending.get(slot).delete('volume')
          continue
        }
        for (const key of keys) state[key] = data?.[key] ?? null
        if (cmd !== readCmd && cmd !== 'rebind') {
          const [key, value] = cmd.split(' ')
          const actual = state[key === 'mute' ? 'muted' : key]
          const mismatch =
            actual == null ||
            Math.abs(Number(actual) - Number(value)) > (typeof actual === 'number' ? 1 : 0)
          state.error = mismatch ? data?.error || '系统未应用更改，请检查设备权限。' : null
          if (key === 'volume' && !mismatch && !data?.error && state.muted === false &&
              actual > 0 && actual !== previousVolume) {
            onVolumeChange?.(actual)
          }
        }
        if (slot === 'av') {
          if (cmd === 'get' || cmd === 'rebind') state.audioError = data?.error || (data?.volume == null ? '无法读取系统音量。' : null)
          else state.audioError = state.error
        }
        emit()
        const next = pending.get(slot).entries().next().value
        cmd = next?.[1]
        if (next) pending.get(slot).delete(next[0])
      } while (cmd)
    } finally {
      busy.delete(slot)
    }
  }

  function read() {
    update('av', 'get')
    update('radio', 'radios')
  }

  function set({ key, value } = {}) {
    if (readonly || stopped) return false
    if (key === 'awake' && typeof value === 'boolean') {
      if (value && !blocker) blocker = powerSaveBlocker.start('prevent-display-sleep')
      if (!value && blocker) {
        powerSaveBlocker.stop(blocker)
        blocker = null
      }
      state.awake = value
      state.error = null
      emit()
      return true
    }
    if (!Object.hasOwn(initial, key) || state[key] == null) return false
    if (key === 'brightness' || key === 'brightnessWritable') return false
    if (key === 'volume') {
      if (!Number.isFinite(value)) return false
      value = Math.max(0, Math.min(100, Math.round(value)))
    } else if (typeof value !== 'boolean') {
      return false
    }
    const slot = key === 'wifi' || key === 'bluetooth' ? 'radio' : 'av'
    update(slot, (key === 'muted' ? 'mute' : key) + ' ' + Number(value))
    return true
  }

  return {
    state,
    read,
    set,
    start() {
      read()
      timer = setInterval(read, 30000) // recover if a native notification source exits
    },
    stop() {
      stopped = true
      clearInterval(timer)
      for (const helper of Object.values(helpers)) helper.stop()
      if (blocker) powerSaveBlocker.stop(blocker)
    },
  }
}

module.exports = { controller, channel }
