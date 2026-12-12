const {
  app,
  powerSaveBlocker,
  globalShortcut,
  BrowserWindow,
  ipcMain,
  Menu,
  Tray,
  screen,
  shell,
  dialog,
  nativeImage,
} = require('electron')
const { spawn } = require('node:child_process')
const fs = require('node:fs')
const path = require('node:path')
const host = require('./host.cjs')
const workspace = require('./workspace.cjs')
const weatherService = require('./weather.cjs')
const weather = weatherService.create()

const smoke = process.argv.includes('--smoke-test')
app.setName('Luma Dock')
if (smoke) {
  app.setPath('userData', fs.mkdtempSync(path.join(app.getPath('temp'), 'luma-test-')))
}

if (!app.requestSingleInstanceLock()) {
  app.quit()
} else {
  app.whenReady().then(start).catch(err => {
    dialog.showErrorBox('Luma Dock', err.message)
    app.quit()
  })
}

const file = path.join(app.getPath('userData'), 'dock.json')
const barLayout = require('./bar-layout.json')
const barKeys = [...barLayout.left, ...barLayout.right]
const barStyle = require('./bar-style.json')
const settingsLinks = require('./settings-links.json')

function validBar(value) {
  if (!Array.isArray(value?.left) || !Array.isArray(value.right) || !Array.isArray(value.hidden)) {
    return false
  }
  const keys = [...value.left, ...value.right]
  return (
    (value.positions === undefined || (value.positions && typeof value.positions === 'object' &&
      !Array.isArray(value.positions) && Object.entries(value.positions).every(([key, x]) =>
        barKeys.includes(key) && Number.isFinite(x) && x >= 0 && x <= 1))) &&
    keys.length === barKeys.length &&
    barKeys.every(key => keys.includes(key)) &&
    new Set(value.hidden).size === value.hidden.length &&
    value.hidden.every(key => barKeys.includes(key))
  )
}

function validStyle(key, value) {
  if (key === 'dateFormat') return ['short', 'long', 'iso', 'slash', 'md', 'none'].includes(value)
  if (key === 'timeFormat') return ['12', '24'].includes(value)
  if (key === 'barIconSize') return Number.isInteger(value) && value >= 12 && value <= 26
  if (key === 'barGap') return Number.isInteger(value) && value >= 4 && value <= 32
  return typeof value === 'boolean'
}

function sameWindows(a, b) {
  if (a.length !== b.length) return false
  for (let i = 0; i < a.length; i++) {
    const x = a[i]
    const y = b[i]
    if (
      x.hwnd !== y.hwnd ||
      x.pid !== y.pid ||
      x.path !== y.path ||
      x.title !== y.title ||
      x.maximized !== y.maximized ||
      x.fullscreen !== y.fullscreen
    ) {
      return false
    }
  }
  return true
}

const folderShortcuts = require('./folder-shortcuts.json')
const defaults = {
  folderShortcut: folderShortcuts[0],
  ...barStyle,
  barLayout,
  devicePack: 'original',
  dockPack: 'original',
  size: 52,
  zoom: 1.7,
  gap: 10,
  position: 'bottom',
  hide: false,
  top: true,
  bounce: true,
  clickMotion: true,
  preview: true,
  volumeFeedback: true,
  autoUpdates: true,
  showRunning: true,
  calendar: true,
  autoStart: false,
  display: 'primary',
  theme: 'ocean',
  motion: true,
  minimize: true,
  barOpacity: 28,
  dockOpacity: 48,
}

let prefs = { ...defaults }
let folderPaths = []
let folderPickerOpen = false
let activeFolderShortcut = null

function registerFolderShortcut() {
  if (activeFolderShortcut) globalShortcut.unregister(activeFolderShortcut)
  activeFolderShortcut = null
  if (smoke || prefs.folderShortcut === 'off') return
  const key = prefs.folderShortcut
  if (globalShortcut.register(key, () => {
    if (!closing && !folderPickerOpen) showQuick({ mode: 'folders', x: barBounds().width / 2 })
  })) activeFolderShortcut = key
}
let pins = require('./default-pins.cjs')
let dock = null
let topbar = null
let settings = null
let tray = null
let items = []
let active = ''
let windows = []
let hidden = false
let hover = false
let menuOpen = false
let closing = false
let loaded = false

const tested = []
const connections = require('./connections.cjs').create({ readonly: smoke })

let quick = null
let quickOpen = false
let quickMode = 'controls'
let calendarFromDock = false
let quickX = 0
let fromCenter = false
const media = require('./media.cjs').create({ readonly: smoke, notify() {
  if (quickOpen && quickMode === 'media') positionQuick()
  send()
} })
function syncMedia() {
  media.enable(!closing && prefs.top && !topTucked && !prefs.barLayout.hidden.includes('media'))
}

const hotspot = require('./hotspot.cjs').create({
  readonly: smoke,
  notify: refreshControls,
})

const devices = require('./devices.cjs').controller({
  powerSaveBlocker,
  onOutputs() {
    if (quickOpen && quickMode === 'volume') hardware.run({mode:'volume'})
  },
  onVolumeChange: volume => {
    if (prefs.volumeFeedback && !closing && topbar && !topbar.isDestroyed()) {
      topbar.webContents.send('volume-feedback', volume)
    }
  },
  readonly: smoke,
  notify: refreshControls,
})

function refreshControls() {
  if (!loaded || closing) return
  if (quickOpen && quickMode === 'controls') positionQuick()
  send()
}

const hardware = require('./hardware.cjs').create({
  watchBrightness: () => prefs.top && !prefs.barLayout.hidden.includes('brightness') && !topTucked,
  readonly: smoke,
  notify(mode, action) {
    if (!loaded || closing) return
    if (mode === 'brightness') {
      const current = hardware.primary()
      devices.state.brightness = current?.requested ?? current?.value ?? null
      devices.state.brightnessWritable = !!current?.writable
      if (quickOpen && quickMode === 'brightness') positionQuick()
    }
    if (mode === 'battery' && quickOpen && quickMode === 'battery') positionQuick()
    if (mode === 'volume' && action === 'select') devices.read()
    send()
  },
})

const panelHeights = {
  media: 132,
  folders: 94,
  controls: 464,
  calendar: 484,
  wifi: 524,
  bluetooth: 524,
  volume: 512,
  brightness: 415,
  battery: 454,
}

let releaseQuick
function closeQuick() {
  if (!quickOpen) return
  quickOpen = false
  fromCenter = false
  hotspot.open(false)
  hardware.open(null)
  quick?.hide()
  passthrough()
  const old = quick
  clearTimeout(releaseQuick)
  releaseQuick = setTimeout(() => {
    if (!quickOpen && quick === old && old && !old.isDestroyed()) old.destroy()
  }, 2400)
  send()
}

function positionQuick() {
  if (!quick || quick.isDestroyed()) return
  const a = barBounds()
  const rows = hardware.state.brightness?.items?.length || 2
  let desired =
    quickMode === 'brightness'
      ? Math.min(560, Math.max(208, 102 + rows * 112))
      : panelHeights[quickMode]
  if (quickMode === 'media' && media.state.source) {
    const { album, duration } = media.state
    desired = 263 + (album ? 23 : 0) + (duration > 0 ? 45 : 0)
  }
  if (quickMode === 'folders' && folderPaths.length) desired = 85 + Math.min(6, Math.ceil(folderPaths.length / 2)) * 31
  if (quickMode === 'controls' && (devices.state.error || hotspot.state.error)) desired += 30
  const power = hardware.state.battery
  if (quickMode === 'battery' && power) {
    if (!power.ac && power.minutes > 0) desired += 40
    if (!power.profile || power.saver) desired += 28
    if (power.error) desired += 44
  }
  const panelWidth = { folders: folderPaths.length > 1 ? 368 : 268, controls: 396 }[quickMode] || 372
  const width = Math.min(panelWidth, a.width)
  const height = Math.min(desired, monitor().workArea.height - 40)
  const x = a.x + Math.round(Math.max(0, Math.min(a.width - width, quickX - width / 2)))
  if (calendarFromDock) {
    const area = monitor().workArea
    const g = geometry()
    const clamp = (v, low, high) => Math.max(low, Math.min(v, high))
    const dockX = prefs.position === 'left' ? area.x + g.thick + 8 : area.x + area.width - g.thick - width - 8
    const px = g.side ? dockX : a.x + quickX - width / 2
    const py = g.side ? g.y + g.h / 2 - height / 2 : area.y + area.height - g.thick - height - 8
    quick.setBounds({ x: Math.round(clamp(px,area.x,area.x+area.width-width)), y: Math.round(clamp(py,area.y,area.y+area.height-height)), width, height })
  } else quick.setBounds({ x, y: prefs.top ? a.y + a.height : monitor().workArea.y + 8, width, height })
}

function showQuick({ mode, x }, viaCenter = false, dockCalendar = false) {
  if (!Object.hasOwn(panelHeights, mode) || !Number.isFinite(x)) return
  if (quickOpen && quick && !quick.isDestroyed() && quick.isVisible() && quickMode === mode && calendarFromDock === dockCalendar) {
    return closeQuick()
  }
  clearTimeout(releaseQuick)
  calendarFromDock = dockCalendar
  fromCenter = viaCenter
  quickX = x
  quickMode = mode
  quickOpen = true
  if (!quick || quick.isDestroyed()) {
    quick = create('quick')
    quick.on('blur', () => {
      if (quickOpen && !smoke && !folderPickerOpen) closeQuick()
    })
    quick.on('close', event => {
      if (!closing) {
        event.preventDefault()
        closeQuick()
      }
    })
    quick.webContents.on('before-input-event', (_, input) => {
      if (input.type === 'keyDown' && input.key === 'Escape' && !input.isAutoRepeat) {
        if (fromCenter) showQuick({ mode: 'controls', x: quickX })
        else closeQuick()
      }
    })
  }
  hotspot.open(mode === 'controls')
  positionQuick()
  hardware.open(mode)
  send()
  devices.read()
  quick.show()
  quick.focus()
}

const icons = require('./icons.cjs')
const winset = new Set()
const lower = s => s.toLowerCase()

function log(err) {
  try {
    fs.appendFileSync(
      path.join(app.getPath('userData'), 'errors.log'),
      new Date().toISOString() + ' ' + String(err) + '\n',
    )
  } catch {}
}

const startup = require('./startup.cjs').create(app, process.execPath)
let loginRevision = 0
function syncAutoStart(requested) {
  if (smoke || !app.isPackaged) return
  try {
    if (requested !== undefined) startup.set(requested)
    prefs.autoStart = startup.enabled()
    if (requested !== undefined && prefs.autoStart !== requested) {
      throw Error('Windows did not confirm the startup setting')
    }
  } catch (err) {
    log(err)
    try { prefs.autoStart = startup.enabled() } catch { prefs.autoStart = false }
    loginRevision++
    if (requested !== undefined) dialog.showErrorBox('Luma Dock', '未能确认开机自启更改，请检查 Windows 的启动应用设置。')
  }
}

function save() {
  try {
    fs.writeFileSync(file + '.tmp', JSON.stringify({ prefs, pins, folderPaths }, null, 2))
    fs.renameSync(file + '.tmp', file)
    return true
  } catch (err) {
    log(err)
    dialog.showErrorBox('保存设置失败', err.message)
    return false
  }
}

let geometryMonitor
function monitor(){
  return geometryMonitor ??= readMonitor()
}
function readMonitor() {
  if (prefs.display === 'primary') return screen.getPrimaryDisplay()
  return (
    screen.getAllDisplays().find(d => String(d.id) === prefs.display) || screen.getPrimaryDisplay()
  )
}

function geometry() {
  const a = monitor().workArea
  const side = prefs.position !== 'bottom'
  const length = side ? a.height : a.width
  const n = Math.max(1, items.length + 1 + Number(prefs.calendar))
  const margin = Math.ceil(prefs.size * (prefs.zoom - 1) * 0.8) + 14
  const step = Math.min(prefs.size + prefs.gap, Math.floor((length - 38 - 2 * margin) / n))
  const size = Math.min(prefs.size, Math.max(12, step - 4))
  const span = n * step + 38
  const thick = size + 26
  const depth = thick + 208
  const w = side ? depth : Math.min(length, span + 2 * margin)
  const h = side ? Math.min(length, span + 2 * margin) : depth
  const edge = hidden ? 3 : thick + 8
  const x = side
    ? prefs.position === 'left'
      ? a.x
      : a.x + a.width - w
    : a.x + Math.round((a.width - w) / 2)
  const y = side ? a.y + Math.round((a.height - h) / 2) : a.y + a.height - h
  return { x, y, w, h, side, step, size, span, thick, edge, depth }
}

let barRect = null
function barBounds() {
  const d = monitor()
  const a = d.workArea
  if (barRect && screen.getDisplayMatching(barRect).id === d.id) return barRect
  return { x: a.x, y: a.y, width: a.width, height: 39 }
}

const reservation = workspace(
  screen,
  rect => {
    barRect = rect
    if (loaded && !closing) layout()
  },
  log,
)

function layout() {
  geometryMonitor=null
  if (!dock || closing) return
  host.request('unpreview')
  if (!smoke) reservation.sync(prefs.top ? monitor() : null)
  const { x, y, w, h } = geometry()
  dock.setBounds({ x, y, width: w, height: h })
  topbar.setBounds(barBounds())
  if (quickOpen) {
    if (!prefs.top && !calendarFromDock && quickMode !== 'folders') closeQuick()
    else positionQuick()
  }
  if (prefs.top && !topTucked && !topbar.isVisible()) topbar.showInactive()
  if (!prefs.top) topbar.hide()
  send()
  passthrough()
}

const delivered = new WeakMap()
function send(force) {
  const displays = screen.getAllDisplays().map((d, i) => ({
    id: String(d.id),
    name: d.label || '显示器 ' + (i + 1),
  }))
  const geo = geometry()
  for (const win of winset) {
    if (win.isDestroyed()) continue
    const payload = win === dock ? { prefs, geo, hidden } : {
      prefs,
      loginRevision,
      updateInfo: win === settings ? updates.state : undefined,
      items: [],
      active,
      hidden,
      geo,
      displays,
      devices: devices.state,
      hardware: win === quick
        ? quickMode === 'volume' && devices.state.audioError
          ? {...hardware.state, volume:{...hardware.state.volume,error:devices.state.audioError}}
          : hardware.state
        : undefined,
      quickOpen,
      quickMode,
      media: win === topbar || (win === quick && quickOpen && quickMode === 'media') ? media.state : undefined,
      activeFolderShortcut,
      folderPaths: win === quick && quickMode === 'folders' ? folderPaths : undefined,
      fromCenter,
      hotspot: win === quick && quickMode === 'controls' ? hotspot.state : undefined,
    }
    // Rebuild replaces the item array. Never hash or resubmit base64 icons
    // on unrelated device, media or quick-panel changes.
    const stamp = JSON.stringify(payload)
    const prev = delivered.get(win)
    if (force !== win.webContents && prev?.stamp === stamp && (win !== dock || prev.items === items)) continue
    delivered.set(win,{stamp,items:win===dock ? items : null})
    if (win===dock) payload.items=items
    win.webContents.send('state',payload)
  }
}

function create(kind, section) {
  const normal = kind === 'settings'
  const win = new BrowserWindow({
    show: false,
    width: normal ? 640 : 500,
    height: normal ? Math.min(730, monitor().workArea.height - 50) : 110,
    useContentSize: true,
    frame: normal,
    transparent: !normal,
    backgroundColor: normal ? '#f3f6fa' : '#00000000',
    alwaysOnTop: !normal,
    skipTaskbar: !normal,
    focusable: normal || kind === 'quick',
    resizable: normal,
    minWidth: normal ? 560 : 0,
    minHeight: normal ? 480 : 0,
    hasShadow: normal,
    autoHideMenuBar: true,
    title: normal ? 'Luma Dock · 设置' : 'Luma Dock',
    webPreferences: {
      preload: path.join(__dirname, 'preload.cjs'),
      sandbox: true,
      contextIsolation: true,
      nodeIntegration: false,
    },
  })
  if (normal) win.on('focus', () => {
    const previous = prefs.autoStart
    syncAutoStart()
    if (previous !== prefs.autoStart) { save(); send() }
  })
  if (!normal) win.setAlwaysOnTop(true, 'floating')
  winset.add(win)
  win.on('closed', () => {
    winset.delete(win)
    if (normal) {
      settings = null
    } else if (kind === 'quick') {
      quick = null
      hotspot.open(false)
      quickOpen = false
      hardware.open(null)
    } else if (!closing) {
      app.quit()
    }
  })

  const wc = win.webContents
  wc.setWindowOpenHandler(() => ({ action: 'deny' }))
  wc.on('will-navigate', event => event.preventDefault())
  wc.on('did-finish-load', () => {
    send(wc)
    if (normal) win.show()
  })

  let crashes = []
  wc.on('render-process-gone', (_, details) => {
    if (closing) return
    if (kind === 'dock') {
      hover = false
      host.request('unpreview')
    }
    log(kind + ' ' + details.reason)
    crashes = crashes.filter(t => Date.now() - t < 60000)
    if (crashes.length < 3) {
      crashes.push(Date.now())
      setTimeout(() => {
        if (!win.isDestroyed()) wc.reload()
      }, 900)
    } else {
      dialog.showErrorBox('Luma Dock', '界面连续异常，已停止自动重载。请从托盘退出后重新打开。')
    }
  })

  if (smoke) {
    wc.on('console-message', (_, details) => {
      if (['error', 'warning'].includes(details.level)) log(details.message)
    })
  }
  win.loadFile(path.join(__dirname, 'dist/index.html'), {
    hash: section ? 'settings-' + section : kind,
  })
  return win
}

function preferences() {
  if (!settings) settings = create('settings')
  else {
    settings.show()
    settings.focus()
  }
}

const updateSource = require('./updates.cjs')
const marker = path.join(app.getPath('userData'), 'notified-version.txt')
function readNotified() {
  try { return fs.readFileSync(marker, 'utf8').trim() } catch { return '' }
}
const updates = updateSource.create({
  lastNotified: readNotified(),
  enabled: () => app.isPackaged && !smoke && prefs.autoUpdates === true,
  changed() {
    const next = updates.state.available
    tray?.setToolTip(next ? 'Luma Dock · 可更新至 v' + next.version : 'Luma Dock · 右键打开菜单')
    send()
  },
  notify(next, manual) {
    if (!manual) {
      tray.displayBalloon({
        title: 'Luma Dock v' + next.version + ' 已发布',
        content: '点击查看更新内容和 Windows 免安装版下载选项。',
        respectQuietTime: true,
      })
    }
    try { fs.writeFileSync(marker, next.version) } catch (err) { log(err) }
  },
})

let installing = null
async function installUpdate(next) {
  if (installing || closing || smoke || !app.isPackaged || path.basename(process.execPath).toLowerCase() !== 'lumadock.exe') return
  const installer = require('./installer.cjs')
  installing = new AbortController()
  function progress(label, percent) {
    updates.state.progress = { label, percent }
    if (!closing) {
      settings?.setProgressBar(percent / 100)
      send()
    }
  }
  try {
    preferences()
    progress('正在连接 GitHub', 0)
    const signal = AbortSignal.any([installing.signal, AbortSignal.timeout(20 * 60000)])
    const work = await installer.prepare(next, path.dirname(process.execPath), progress, signal)
    progress('正在重启', 100)
    await installer.handoff(work, signal)
    app.quit()
  } catch (error) {
    log(error)
    if (!closing && !installing.signal.aborted) {
      const reason = error.code === 'EPERM' || error.code === 'EACCES' ? '当前目录不可写，请把软件移至可写目录。'
        : error.code === 'ENOSPC' ? '磁盘空间不足。'
        : error.name === 'TimeoutError' ? '更新超时，请检查网络后重试。'
        : /[\u4e00-\u9fa5]/.test(error.message) ? error.message : '请检查网络和磁盘空间后重试。'
      dialog.showErrorBox('更新未完成', reason + '\n当前版本仍可正常使用。')
    }
  } finally {
    installing = null
    updates.state.progress = null
    if (!closing) {
      settings?.setProgressBar(-1)
      send()
    }
  }
}

function confirmStartup() {
  if (smoke || !app.isPackaged) return
  const arg = process.argv.find(v => /^--luma-update=\.luma-update-[A-Za-z0-9]{6}$/.test(v))
  if (!arg) return
  const work = path.join(path.dirname(process.execPath), arg.split('=')[1])
  if (fs.existsSync(path.join(work, 'commit'))) {
    try { fs.writeFileSync(path.join(work, 'started'), String(process.pid), { flag: 'wx' }) }
    catch (err) { log(err) }
  }
}

let updateDialog = false
async function reviewUpdate(checkNow = false) {
  if (installing && !closing) return preferences()
  if (smoke || closing || updateDialog) return
  updateDialog = true
  try {
    const { current } = updates.state
    const result = checkNow ? await updates.run(true) : updates.state.available
    if (closing) return
    const next = result && updates.state.available
    const canInstall = next?.download && /^sha256:[a-f0-9]{64}$/.test(next.digest) && app.isPackaged
    const buttons = next
      ? [...(canInstall ? ['下载并更新'] : []), '查看更新内容', '稍后']
      : ['打开发布页', '关闭']
    const { response } = await dialog.showMessageBox({
      title: 'Luma Dock · 软件更新',
      type: 'info',
      message: next ? '发现新版本 v' + next.version : result ? '暂无更新' : '暂时无法检查更新',
      detail: '当前版本 v' + current + '\n' + (next
        ? canInstall ? '下载 ' + Math.ceil(next.size / 1048576) + ' MB，校验并解压后自动重启 Luma Dock。你的设置会保留。' : '暂未提供可自动校验的安装包，请前往发布页查看。'
        : result ? 'GitHub 最新正式版为 v' + result.version : '请检查网络连接，或稍后重试。'),
      buttons, defaultId: next ? buttons.length - 2 : 1, cancelId: buttons.length - 1,
    })
    if (response !== buttons.length - 1 && !closing) {
      if (response === 0 && canInstall) return await installUpdate(next)
      await shell.openExternal(next?.page ?? updateSource.releases)
    }
  } catch (err) {
    log(err)
    if (!closing) dialog.showErrorBox('软件更新', '无法打开 GitHub 发布页，请检查默认浏览器。')
  } finally { updateDialog = false }
}


function mainMenu() {
  return Menu.buildFromTemplate([
    { label: 'Luma Dock 设置…', click: preferences },
    ...(updates.state.available ? [{
      label: '更新至 v' + updates.state.available.version + '…', click: () => reviewUpdate(),
    }] : []),
    { label: updates.state.checking ? '正在检查更新…' : '检查更新…', enabled: !updates.state.checking, click: () => reviewUpdate(true) },
    { label: '添加应用或快捷方式…', click: add },
    {
      label: '自动隐藏',
      type: 'checkbox',
      checked: prefs.hide,
      click: () => change({ hide: !prefs.hide }),
    },
    {
      label: '显示顶部栏',
      type: 'checkbox',
      checked: prefs.top,
      click: () => change({ top: !prefs.top }),
    },
    { type: 'separator' },
    { label: '退出 Luma Dock', click: () => app.quit() },
  ])
}

function popup(menu) {
  menuOpen = true
  host.request('unpreview')
  menu.popup({
    callback: () => {
      menuOpen = false
      hover = false
      passthrough()
    },
  })
}

function change(obj) {
  if (!obj || typeof obj !== 'object') return
  if (Object.keys(obj).some(key => Object.hasOwn(barStyle, key) && !validStyle(key, obj[key]))) {
    return
  }
  if (Object.hasOwn(obj, 'folderShortcut') && obj.folderShortcut !== 'off' && !folderShortcuts.includes(obj.folderShortcut)) return
  if (Object.hasOwn(obj, 'barLayout')) {
    if (!validBar(obj.barLayout)) return
    if (quickOpen) closeQuick()
  }
  if (
    obj.devicePack !== undefined &&
    !['original', 'tabler', 'solid', 'duotone', 'fluent'].includes(obj.devicePack)
  ) {
    return
  }
  if (
    obj.dockPack !== undefined &&
    !['original', 'aurora', 'porcelain', 'night', 'mono'].includes(obj.dockPack)
  ) {
    return
  }

  for (const [k, v] of Object.entries(obj)) {
    if (Object.hasOwn(defaults, k) && typeof v === typeof defaults[k]) {
      prefs[k] = v
    }
  }
  if ('barLayout' in obj || 'top' in obj) syncMedia()
  if (Object.hasOwn(obj, 'folderShortcut')) registerFolderShortcut()
  if (typeof obj.autoUpdates === 'boolean') updates.configure()
  if (typeof obj.autoStart === 'boolean') syncAutoStart(obj.autoStart)

  const lightKeys = key =>
    Object.hasOwn(barStyle, key) ||
    key === 'barLayout' ||
    key === 'folderShortcut' ||
    key === 'devicePack' ||
    key === 'dockPack' ||
    key === 'autoUpdates' ||
    key === 'clickMotion' ||
    key === 'volumeFeedback' ||
    key === 'autoStart'

  if (Object.keys(obj).every(lightKeys)) {
    save()
    send()
    return
  }
  hidden = false
  geometryMonitor=null
  save()
  rebuild()
  layout()
}

async function icon(entry) {
  const result=await icons.resolve(entry,prefs,monitor().scaleFactor)
  if(result.vector)return 'data:image/svg+xml;base64,'+result.vector
  return result.png ? 'data:image/png;base64,'+result.png : ''
}

let rev = 0
async function rebuild() {
  const id = ++rev
  const map = new Map()
  // Normalize known launcher wrappers to their actual running executable name.
  const key = p => lower(p).replace(/dingtalklauncher\.exe$/, 'dingtalk.exe')

  for (const p of pins) {
    map.set(key(p.target || p.path), { ...p, pinned: true, wins: [] })
  }
  for (const w of windows) {
    if (
      !w.path ||
      w.pid === process.pid ||
      /\\(mydock|dock_64|dockmod64|windowhost|shellexperiencehost|startmenuexperiencehost|searchapp)\.exe$/i.test(
        w.path,
      )
    ) {
      continue
    }
    const k = key(w.path)
    let item = map.get(k)
    if (!item && prefs.showRunning && map.size < pins.length + 10) {
      item = { name: path.basename(w.path, '.exe'), path: w.path, wins: [], pinned: false }
      map.set(k, item)
    }
    if (item) item.wins.push({ hwnd: w.hwnd, title: w.title })
  }
  icons.observe([...map.values()],rebuild)
  const next = await Promise.all([...map.values()].map(async p => ({ ...p, icon: await icon(p) })))
  if (id !== rev || closing) return
  const changed = items.length !== next.length
  items = next
  if (loaded && changed) layout()
  else if (loaded) send()
}

async function poll() {
  if (closing) return
  const list = await host.request('list')
  const front = await host.request('foreground')
  if (Array.isArray(list)) {
    const current = list.find(w => w.hwnd === front)
    const name = current?.path ? path.basename(current.path, '.exe') : '桌面'
    const prev = active
    active = pins.find(p => lower(p.path) === lower(current?.path || ''))?.name || name
    if (!sameWindows(list, windows)) {
      windows = list
      await rebuild()
    } else if (active !== prev) {
      send()
    }
  }

}

async function open(entry) {
  const target = typeof entry === 'string' ? entry : entry.path
  const args = Array.isArray(entry?.args) ? entry.args.filter(a => typeof a === 'string') : []
  if (args.length > 0 && /\.exe$/i.test(target)) {
    try {
      const child = spawn(target, args, { detached: true, stdio: 'ignore' })
      child.unref()
      return
    } catch (err) {
      dialog.showErrorBox('无法打开', target + '\n' + err.message)
      return
    }
  }
  const error = await shell.openPath(target)
  if (error) dialog.showErrorBox('无法打开', target + '\n' + error)
}

function pin(paths) {
  for (const p of paths) {
    if (pins.length >= 24) {
      dialog.showMessageBox({ message: '已达到 24 个固定入口，请先移除不常用的应用。' })
      break
    }
    if (
      typeof p !== 'string' ||
      !path.isAbsolute(p) ||
      !fs.existsSync(p) ||
      pins.some(i => lower(i.path) === lower(p))
    ) {
      continue
    }
    if (!/\.(exe|lnk)$/i.test(p) && !fs.statSync(p).isDirectory()) continue
    let target
    if (/\.lnk$/i.test(p)) {
      try {
        target = shell.readShortcutLink(p).target
      } catch {
        continue
      }
    }
    pins.push({ path: p, name: path.parse(p).name, target })
  }
  save()
  return rebuild()
}

async function add() {
  const result = await dialog.showOpenDialog({
    title: '固定到 Luma Dock',
    properties: ['openFile', 'multiSelections'],
    filters: [{ name: '应用与快捷方式', extensions: ['exe', 'lnk'] }],
  })
  if (!result.canceled) await pin(result.filePaths)
}

function context(item) {
  if (!item) return popup(mainMenu())
  const rows = item.wins.map(w => ({
    label: w.title.slice(0, 65).replaceAll('&', '&&'),
    click: () => host.request('toggle ' + w.hwnd),
  }))
  popup(
    Menu.buildFromTemplate([
      ...rows,
      ...(rows.length ? [{ type: 'separator' }] : []),
      { label: '打开 ' + item.name, click: () => open(item) },
      item.pinned
        ? {
            label: '从 Dock 移除',
            click: () => {
              pins = pins.filter(v => v.path !== item.path)
              save()
              rebuild()
            },
          }
        : { label: '固定到 Dock', click: () => pin([item.path]) },
      { type: 'separator' },
      { label: '添加应用…', click: add },
      { label: '设置…', click: preferences },
    ]),
  )
}

async function openSettingsLink(key) {
  if (typeof key !== 'string' || !Object.hasOwn(settingsLinks, key)) return false
  closeQuick()
  const [label, uri] = settingsLinks[key]
  if (smoke) {
    tested.push('settings:' + key + '=' + (uri || 'luma'))
    return true
  }
  if (!uri) {
    preferences()
    return true
  }
  try {
    await shell.openExternal(uri)
    return true
  } catch (err) {
    log(err)
    dialog.showErrorBox('Luma Dock', '未能打开 Windows 的' + label + '设置。')
    return false
  }
}

function system(key) {
  if (key === 'desktop') return host.request('minimize-all')
  if (key === 'menu') return popup(mainMenu())
  if (key === 'settings') return preferences()
  if (key === 'calendar') return showQuick({ mode:'calendar', x:screen.getCursorScreenPoint().x - barBounds().x }, false, true)
}

function mergeFolders(existing, additions) {
  const unique = new Map()
  for (const value of [...existing, ...additions]) {
    if (typeof value !== 'string' || !path.isAbsolute(value)) continue
    const normalized = path.normalize(value)
    const key = normalized.replace(/[\\/]+$/, '').toLowerCase()
    if (!unique.has(key)) unique.set(key, normalized)
  }
  return [...unique.values()]
}

function storeFolders(next) {
  const previous = folderPaths
  folderPaths = next
  if (!save()) {
    folderPaths = previous
    return { message:'文件夹列表保存失败。' }
  }
  positionQuick()
  send()
  return {}
}

async function folderAction(arg) {
  if (arg?.action === 'add' && !folderPickerOpen) {
    folderPickerOpen = true
    try {
      const result = await dialog.showOpenDialog(quick, {
        title:'添加常用文件夹', properties:['openDirectory','multiSelections'],
      })
      if (result.canceled) return {}
      const next = mergeFolders(folderPaths, result.filePaths)
      if (next.length === folderPaths.length) return { message:'所选文件夹已在列表中。' }
      return storeFolders(next)
    } finally {
      folderPickerOpen = false
      if (quickOpen && quickMode === 'folders' && !closing) quick?.focus()
    }
  }
  if (!folderPaths.includes(arg?.path)) return {}
  if (arg.action === 'remove') return storeFolders(folderPaths.filter(p => p !== arg.path))
  if (arg.action === 'open') {
    try {
      if (!(await fs.promises.stat(arg.path)).isDirectory()) throw Error()
      if (await shell.openPath(arg.path)) throw Error()
      if (quickOpen && quickMode === 'folders') closeQuick()
    } catch {
      return { message:'无法打开该文件夹，请检查路径、访问权限或网络连接。' }
    }
  }
  return {}
}

ipcMain.handle('dock', async (event, cmd, arg) => {
  if (closing || ![...winset].some(w => w.webContents === event.sender)) return
  const item = items.find(p => p.path === arg)
  switch (cmd) {
    case 'media-cover':
      if (quickOpen && quickMode === 'media' && event.sender === quick?.webContents) return media.cover(arg)
      return null
    case 'media':
      if (arg?.action === 'seek' && !(quickOpen && quickMode === 'media' && event.sender === quick?.webContents)) return false
      if (event.sender === topbar?.webContents || (quickOpen && quickMode === 'media' && event.sender === quick?.webContents)) {
        return media.control(arg?.action, arg?.source, arg)
      }
      return false
    case 'folder-shortcut':
      if (quickOpen && quickMode === 'folders' && event.sender === quick?.webContents) return folderAction(arg)
      break
    case 'weather-search':
    case 'weather-day':
    case 'weather-week':
    case 'weather-city':
    case 'weather-source': {
      if (event.sender !== quick?.webContents || !quickOpen || quickMode !== 'calendar') return
      if (cmd === 'weather-search') return weather.search(arg)
      if (cmd === 'weather-week') return weather.week(prefs.weatherCity)
      if (cmd === 'weather-day') return weather.day(prefs.weatherCity, arg)
      if (cmd === 'weather-source') return shell.openExternal('https://open-meteo.com/')
      if (!weatherService.validCity(arg)) return false
      prefs.weatherCity = { name:arg.name, region:String(arg.region || '').slice(0,160),
        lat:arg.lat, lon:arg.lon, zone:String(arg.zone || 'UTC').slice(0,80) }
      save()
      send()
      return true
    }
    case 'quick':
      if (event.sender === topbar.webContents) return showQuick(arg)
      break
    case 'center-page':
      if (!quickOpen || quick?.webContents !== event.sender) return false
      if (arg === 'controls' && fromCenter) return showQuick({ mode: arg, x: quickX })
      if (quickMode !== 'controls' || !['wifi', 'bluetooth', 'brightness', 'volume', 'battery'].includes(arg)) return false
      return showQuick({ mode: arg, x: quickX }, true)
    case 'hotspot':
      if (!quickOpen || quickMode !== 'controls' || quick?.webContents !== event.sender || typeof arg !== 'boolean') return false
      if (smoke) { tested.push('hotspot:' + arg); return false }
      return hotspot.set(arg)
    case 'center-action':
      if (!quickOpen || quickMode !== 'controls' || quick?.webContents !== event.sender) return false
      if (!['screenshot', 'calculator', 'desktop', 'settings', 'hotspot-settings'].includes(arg)) return false
      if (smoke) { tested.push('shortcut:' + arg); return true }
      closeQuick()
      try {
        if (arg === 'calculator') return await open(path.join(process.env.SystemRoot, 'System32', 'calc.exe'))
        if (arg === 'screenshot') {
          await new Promise(resolve => setTimeout(resolve, 160))
          return await shell.openExternal('ms-screenclip:')
        }
        if (arg === 'hotspot-settings') return await shell.openExternal('ms-settings:network-mobilehotspot')
        return await system(arg)
      } catch (err) {
        log(err)
        dialog.showErrorBox('控制中心', 'Windows 无法执行此快捷操作，请检查对应的系统组件。')
        return false
      }
    case 'connections':
      if (!quickOpen || quick?.webContents !== event.sender || arg?.mode !== quickMode) {
        return { items: [], error: '请重新打开面板' }
      }
      return connections.run(arg)
    case 'dismiss':
      return closeQuick()
    case 'hardware':
      if (!quickOpen || quick?.webContents !== event.sender || arg?.mode !== quickMode) {
        return false
      }
      if (smoke && arg.action !== 'list') tested.push(arg.mode + ':' + arg.action)
      return hardware.run(arg)
    case 'device':
      if (event.sender === topbar.webContents || event.sender === quick?.webContents) {
        if (smoke) tested.push(arg.key === 'brightness' && arg.delta !== undefined ? 'brightness:adjust:' + arg.delta : arg.key)
        if (arg.key === 'brightness') {
          if (arg.delta !== undefined) {
            return hardware.run({ mode: 'brightness', action: 'adjust', delta: arg.delta })
          }
          return hardware.run({
            mode: 'brightness',
            action: 'set',
            id: hardware.primary()?.id,
            value: arg.value,
          })
        }
        return devices.set(arg)
      }
      break
    case 'refresh':
      devices.read()
      break
    case 'ready':
      send(event.sender)
      break
    case 'dock-started':
      if (event.sender === dock?.webContents) confirmStartup()
      break
    case 'settings-link':
      return event.sender === topbar.webContents && openSettingsLink(arg)
    case 'system':
      return system(arg)
    case 'cancel-update':
      if (event.sender === settings?.webContents && updates.state.progress?.label !== '正在重启') installing?.abort()
      break
    case 'review-update':
      if (event.sender === settings?.webContents) return reviewUpdate(!updates.state.available)
      break
    case 'pref':
      return change(arg)
    case 'add':
      return add()
    case 'drop':
      return pin(arg)
    case 'menu':
      return context(item)
    case 'hover':
      hover = !!arg
      passthrough()
      break
    case 'open':
      if (item) {
        if (item.wins.length > 1) return context(item)
        if (item.wins.length) {
          const target = item.wins[0].hwnd
          if (prefs.minimize) {
            const g = geometry()
            const axis = (g.side ? g.h : g.w) / 2 - g.span / 2 + 19 + (items.indexOf(item) + 0.5) * g.step
            const x = g.side
              ? prefs.position === 'left'
                ? 8 + g.thick / 2
                : g.w - 8 - g.thick / 2
              : axis
            const y = g.side ? axis : g.h - 8 - g.thick / 2
            const hwnd = dock.getNativeWindowHandle().readBigUInt64LE().toString()
            const scale = monitor().scaleFactor
            return host.request(
              ['animate', target, hwnd, Math.round(x * scale), Math.round(y * scale)].join(' '),
            )
          }
          return host.request('toggle ' + target)
        }
        return open(item)
      }
      break
    case 'toggle':
      if (windows.some(w => w.hwnd === arg)) return host.request('toggle ' + arg)
      break
    case 'move': {
      const from = pins.findIndex(p => p.path === arg[0])
      const to = pins.findIndex(p => p.path === arg[1])
      if (from >= 0 && to >= 0) {
        pins.splice(to, 0, ...pins.splice(from, 1))
        save()
        await rebuild()
      }
      break
    }
    case 'unpreview':
      return host.request('unpreview')
    case 'preview': {
      if (!prefs.preview || !windows.some(w => w.hwnd === arg.hwnd)) return false
      const hwnd = dock.getNativeWindowHandle().readBigUInt64LE().toString()
      const scale = monitor().scaleFactor
      return host.request(
        ['preview', arg.hwnd, hwnd, ...arg.rect.map(n => Math.round(n * scale))].join(' '),
      )
    }
  }
})

let overlap = false
let full = false
let topTucked = false
let revealAt = 0

async function watchFrame() {
  if (closing) return
  const frame = await host.request('front-frame')
  if (closing) return
  if (frame?.pid !== process.pid) {
    const bar = screen.dipToScreenRect(null, barBounds())
    const onBar = workspace.intersects(frame, bar)
    full = onBar && frame.fullscreen
    overlap = onBar && !full
  } else if (!quickOpen && !menuOpen) {
    overlap = false
    full = false
  }
  passthrough()
}

let lastInside = 0
let ignored = false

let regionTimer
function passthrough() {
  if (closing || !loaded) return
  const g = geometry()
  const pos = screen.getCursorScreenPoint()
  const x = pos.x - g.x
  const y = pos.y - g.y
  const a = barBounds()
  const inBar = pos.x >= a.x && pos.x < a.x + a.width && pos.y >= a.y && pos.y < a.y + a.height
  if (!inBar || !overlap) revealAt = 0
  else if (!revealAt && pos.y < a.y + 2) revealAt = Date.now() + 400

  const tuck =
    !quickOpen && !menuOpen && !smoke && (full || (overlap && (!revealAt || Date.now() < revealAt)))
  if (tuck !== topTucked) {
    topTucked = tuck
    syncMedia()
    if (prefs.top) {
      topbar.setShape(tuck ? [{x:0,y:0,width:a.width,height:2}] : [])
      if (!topbar.isVisible()) topbar.showInactive()
    }
  }

  const distance = g.side ? (prefs.position === 'left' ? x : g.w - x) : g.h - y
  const axis = g.side ? y : x
  const inside =
    Math.abs(axis - (g.side ? g.h : g.w) / 2) <= g.span / 2 + 2 &&
    distance >= 0 &&
    distance <= (hover ? g.depth : g.edge)

  if (inside || menuOpen) lastInside = Date.now()
  if (!inside && hover && !menuOpen) {
    hover = false
    host.request('unpreview')
  }
  const hide = (prefs.hide || full) && Date.now() - lastInside > 650
  if (hide !== hidden) {
    hidden = hide
    send()
    if (hide) host.request('unpreview')
  }
  if (ignored === inside) {
    ignored = !inside
    if (!smoke) dock.setIgnoreMouseEvents(ignored, { forward: true })
  }
  clearTimeout(regionTimer)
  const deadlines=[]
  if(revealAt>Date.now())deadlines.push(revealAt)
  if(!inside&&!menuOpen&&(prefs.hide||full)&&!hidden)deadlines.push(lastInside+651)
  if(deadlines.length)regionTimer=setTimeout(passthrough,Math.max(1,Math.min(...deadlines)-Date.now()))
}

ipcMain.on('luma-region',event=>{
  if(event.sender===dock?.webContents||event.sender===topbar?.webContents)passthrough()
})
function observeDesktop(){
  let busy=false, again=false, pending=false, fallback
  async function sample(){
    if(closing)return
    if(busy){again=true;return}
    busy=true
    try{
      do{
        again=false
        const list=pending
        pending=false
        await Promise.all([watchFrame(),list?poll():null])
      }while(again&&!closing)
    }finally{busy=false}
  }
  host.subscribe(type=>{
    if(closing)return
    if(type==='network'){devices.read();return}
    if(type==='hooks-unavailable'&&!fallback){
      fallback=setInterval(()=>{pending=true;sample()},1100)
      fallback.unref()
    }
    if(type==='restart'){setTimeout(()=>{pending=true;sample()},3200);return}
    pending ||= type==='windows'
    sample()
  })
  pending=true
  sample()
}


async function start() {
  if (smoke && process.argv.includes('--icon-report')) {
    if(process.env.LUMA_ICON_PROFILE && fs.existsSync(process.env.LUMA_ICON_PROFILE)){
      const input=JSON.parse(fs.readFileSync(process.env.LUMA_ICON_PROFILE,'utf8').replace(/^\uFEFF/,''))
      if(Array.isArray(input.pins))pins=input.pins
      if(input.prefs)prefs={...prefs,...input.prefs}
    }
    const running = await host.request('list') || []
    const samples = new Map(pins.map(item=>[lower(item.target||item.path),{...item,wins:[]}]))
    for(const w of running){
      if(!w.path||w.pid===process.pid)continue
      const key=lower(w.path)
      if(!samples.has(key))samples.set(key,{path:w.path,name:path.basename(w.path),wins:[]})
      samples.get(key).wins.push(w)
    }
    try {
      await icons.diagnostics([...samples.values()],prefs,monitor().scaleFactor,app.getPath('userData'),app,nativeImage)
    } finally {app.quit()}
    return
  }
  Menu.setApplicationMenu(null)
  if (fs.existsSync(file)) {
    try {
      const saved = JSON.parse(fs.readFileSync(file, 'utf8'))
      if (Array.isArray(saved.pins) && saved.pins.every(p => typeof p?.path === 'string')) {
        pins = saved.pins
      }
      prefs = { ...defaults, ...saved.prefs }
      if (Array.isArray(saved.folderPaths)) folderPaths = mergeFolders([], saved.folderPaths)
      if (!validBar(prefs.barLayout)) {
        const layout = prefs.barLayout
        if (Array.isArray(layout?.left) && Array.isArray(layout.right) && Array.isArray(layout.hidden)) {
          const keys = [...layout.left, ...layout.right]
          if (!keys.includes('folders')) layout.left.push('folders')
          if (!keys.includes('media')) {
            layout.right.push('media')
            layout.hidden.push('media')
          }
        }
        prefs.barLayout = validBar(layout) ? layout : barLayout
      }
      for (const key in barStyle) {
        if (!validStyle(key, prefs[key])) prefs[key] = barStyle[key]
      }
    } catch (err) {
      log(err)
    }
  }
  if (!smoke && app.isPackaged) {
    try {
      const paths = await host.request('login-paths')
      if (paths) startup.migrate(paths)
    } catch (err) { log(err) }
    const previous = prefs.autoStart
    syncAutoStart()
    if (previous !== prefs.autoStart) save()
  }

  await rebuild()
  dock = create('dock')
  topbar = create('finder')
  if (prefs.folderShortcut !== 'off' && !folderShortcuts.includes(prefs.folderShortcut)) prefs.folderShortcut = defaults.folderShortcut
  registerFolderShortcut()
  loaded = true
  layout()
  dock.showInactive()
  devices.start()
  hardware.start()
  syncMedia()
  observeDesktop()

  tray = new Tray(
    nativeImage.createFromPath(path.join(__dirname, 'luma.png')).resize({ width: 24, height: 24 }),
  )
  tray.setToolTip('Luma Dock · 右键打开菜单')
  tray.on('balloon-click', () => reviewUpdate())
  updates.start()
  if (!smoke && process.argv.includes('--luma-rollback')) tray.displayBalloon({ title: '更新未完成', content: '已恢复原版本。请稍后重试。' })
  tray.on('click', preferences)
  tray.on('right-click', () => popup(mainMenu()))

  app.on('second-instance', preferences)
  for (const ev of ['display-metrics-changed', 'display-added', 'display-removed']) {
    screen.on(ev, () => {
      layout()
      rebuild()
      hardware.run({ mode: 'brightness' })
    })
  }


  if (!smoke && process.argv.includes('--icons')) settings = create('settings', 'icons')
  else if (!smoke && process.argv.includes('--bar')) settings = create('settings', 'bar')
  if (smoke) {
    require('./smoke.cjs')({
      app,
      dock,
      topbar,
      preferences,
      getSettings: () => settings,
      getQuick: () => quick,
      change,
      host,
      devices,
      tested,
      connections,
    })
  }
}

app.on('before-quit', () => {
  closing = true
  if (activeFolderShortcut) globalShortcut.unregister(activeFolderShortcut)
  installing?.abort()
  updates.stop()
  reservation.stop()
  media.enable(false)
  hardware.stop()
  hotspot.stop()
  connections.stop()
  devices.stop()
  icons.stop()
  host.stop()
})
