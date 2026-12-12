const path = require('node:path')
const { channel } = require('./devices.cjs')

const programs = {
  volume: 'Audio',
  brightness: 'Displays',
  battery: 'PowerMode',
}
const IDLE_MS = 45000
const DISPLAY_IDLE_MS = 6500
const BACKGROUND_READ_MS = 16000
const BRIGHTNESS_ERRORS = {
  'ambiguous': '主屏包含多个镜像设备，请在列表中选择具体显示器。',
  'readback-mismatch': '显示器未应用目标亮度，已恢复实际读数。',
  'not-found': '显示器已断开，请刷新列表。',
  'not-writable': '显示器未开放亮度控制。',
  'readback-failed': '更改后无法读取亮度。',
  'write-failed': '未能写入亮度，请检查显示器控制权限。',
  'display-query-failed': '无法读取显示器信息。',
}

function create({ notify, readonly = false, factory = channel, watchBrightness = () => true }) {
  const state = {}
  const helpers = {}
  const pending = {}
  const working = new Set()
  let closed = false
  let timer = null
  let backgroundRead = null
  let tick = 0
  let visible = null
  const requested = new Map()

  function stopPolling() {
    if (timer) {
      clearInterval(timer)
      timer = null
    }
  }

  function startPolling() {
    stopPolling()
    if (closed || !visible) return
    tick = 0
    timer = setInterval(() => {
      tick++
      if (visible === 'volume') run({ mode: 'volume' })
      if (visible === 'battery' && tick % 3 === 0) run({ mode: 'battery' })
      if ((visible === 'brightness' || visible === 'controls') && tick % 3 === 0) {
        run({ mode: 'brightness' })
      }
    }, 1600)
  }

  async function drain(mode) {
    if (working.has(mode) || closed) return
    working.add(mode)
    try {
      const helper = (helpers[mode] ??= factory(
        path.join(__dirname, 'native', programs[mode] + '.exe'),
        mode === 'brightness' ? ['--watch'] : [],
        { idleMs: mode === 'brightness' ? DISPLAY_IDLE_MS : IDLE_MS,
          retain:()=>mode==='brightness' && !closed && watchBrightness(),
          event:()=>run({mode}) },
      ))
      while (pending[mode].size && !closed) {
        const [key, req] = pending[mode].entries().next().value
        pending[mode].delete(key)
        let result
        try {
          result = await helper.ask(JSON.stringify(req), mode === 'brightness' ? 15000 : 8000)
        } catch {}
        if (closed) return
        if (!result || (mode !== 'battery' && !Array.isArray(result.items))) {
          result = { items: [], error: '暂时无法读取设备，请刷新重试。' }
        }
        if (mode === 'brightness' && result.error) {
          result.error =
            BRIGHTNESS_ERRORS[result.error] || '未能确认目标亮度，已重新读取显示器。'
        }
        // Relative changes are verified in Displays.exe against its fresh reading.
        if (mode !== 'battery' && req.action !== 'list' && req.action !== 'adjust' && !result.error) {
          const target = result.items.find(item => item.id === req.id)
          if (mode === 'volume' && !target?.active) {
            result.error = '默认输出没有切换，请确认设备仍然在线。'
          }
          if (
            mode === 'brightness' &&
            (target?.value == null || Math.abs(target.value - req.value) > 2)
          ) {
            result.error = '显示器没有应用目标亮度，已显示回读值。'
          }
        }
        if (mode === 'brightness' && req.action === 'set' && !pending[mode].has(req.id)) requested.delete(req.id)
        // Never replace the previous confirmed UI with a superseded I/O reply.
        if ((req.action !== 'list' && pending[mode].has(key)) || (mode === 'brightness' &&
            (pending[mode].has('adjust') || (req.action === 'adjust' && pending[mode].size)))) continue
        if (mode === 'brightness') {
          for (const item of result.items) {
            if (requested.has(item.id)) item.requested = requested.get(item.id)
          }
        }
        if (mode === 'volume') {
          for (const item of result.items) {
            item.monitor = !!state.brightness?.items?.some(p => !p.internal && p.name &&
              item.name.toLowerCase().startsWith(p.name.toLowerCase() + ' ('))
          }
        }
        state[mode] = result
        notify(mode, req.action)
      }
    } finally {
      working.delete(mode)
    }
  }

  function run({ mode, action = 'list', id, value, delta } = {}) {
    if (closed || !Object.hasOwn(programs, mode)) return false
    const queue = (pending[mode] ??= new Map())
    if (mode === 'brightness' && action === 'adjust') {
      if (readonly || !Number.isInteger(delta) || !delta || Math.abs(delta) > 100) return false
      // Keep the first write responsive and coalesce ticks arriving during DDC/WMI I/O.
      const sum = (queue.get('adjust')?.delta || 0) + delta
      if (sum) queue.set('adjust', { action, delta: Math.max(-100, Math.min(100, sum)) })
      else queue.delete('adjust')
      drain(mode)
      return true
    }
    const req = { action }
    if (action !== 'list') {
      if (readonly || typeof id !== 'string') return false
      if (mode === 'battery') {
        const data = state.battery
        if (!data?.schemeId) return false
        if (action === 'mode') {
          if (!data.profile || data.saver || !['efficiency', 'balanced', 'performance'].includes(id)) {
            return false
          }
        } else if (action === 'scheme') {
          if (!Object.hasOwn(data.plans || {}, id)) return false
        } else if (action === 'threshold') {
          if (data.threshold == null || !/^(100|[1-9]?\d)$/.test(id)) return false
        } else {
          return false
        }
        req.scheme = data.schemeId
      } else {
        const target = state[mode]?.items?.find(item => item.id === id)
        if (!target) return false
        if (mode === 'brightness' && action === 'set' && target.writable && Number.isFinite(value)) {
          req.value = Math.max(0, Math.min(100, Math.round(value)))
          if (target.primary) queue.delete('adjust')
          requested.set(id, req.value)
          target.requested = req.value
          notify(mode, 'pending')
        } else if (mode !== 'volume' || action !== 'select') {
          return false
        }
      }
      req.id = id
    }
    if (action === 'list' && working.has(mode) && mode !== 'volume') return true
    queue.set(action === 'list' ? 'list' : mode === 'battery' ? action : id, req)
    drain(mode)
    return true
  }

  function primary() {
    const items = state.brightness?.items || []
    const main = items.filter(item => item.primary)
    return main.length === 1 ? main[0] : undefined
  }

  function open(mode) {
    visible = mode
    if (mode === 'controls') run({ mode: 'brightness' })
    else if (Object.hasOwn(programs, mode)) run({ mode })
    if (mode) startPolling()
    else stopPolling()
  }

  return {
    run,
    primary,
    state,
    open,
    start() {
      if (closed || backgroundRead) return
      run({ mode: 'brightness' })
      // The helper can exit between reads. Open panels already poll more frequently.
      backgroundRead = setInterval(() => {
        if (visible !== 'brightness' && visible !== 'controls' && watchBrightness()) {
          run({ mode: 'brightness' })
        }
      }, BACKGROUND_READ_MS)
      backgroundRead.unref?.()
    },
    stop() {
      closed = true
      clearInterval(backgroundRead)
      stopPolling()
      for (const helper of Object.values(helpers)) helper.stop()
    },
  }
}

module.exports = { create }
