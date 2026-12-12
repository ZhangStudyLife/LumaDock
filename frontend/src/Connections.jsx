import { useEffect, useRef, useState } from 'react'
import {
  Bluetooth, BluetoothOff, Check, Headphones, Keyboard, LoaderCircle, LockKeyhole,
  Mouse, ChevronLeft, RefreshCw, Smartphone, Speaker, Wifi, WifiHigh, WifiLow, WifiOff, X,
} from './icons/system'
import { GlassButton } from '@/components/liquid-glass'
import { GlassInput } from '@/components/liquid-glass/glass-input'
import { Switch } from '@/components/liquid-glass/controls/Switch'
import './connections.css'

const verbs = { connect: '连接', disconnect: '断开', pair: '配对' }
const deviceIcons = {
  audio: Headphones, headphones: Headphones, headset: Headphones, speaker: Speaker,
  input: Keyboard, mouse: Mouse, keyboard: Keyboard, phone: Smartphone,
}

function sections(items, wifi) {
  const groups = wifi ? ['当前网络', '已保存的网络', '其他网络'] : ['已配对的设备', '其他设备']
  const rows = groups.map(title => ({ title, entries: [] }))
  for (const item of items) {
    const index = wifi ? (item.connected ? 0 : item.saved ? 1 : 2) : (item.paired ? 0 : 1)
    rows[index].entries.push(item)
  }
  for (const { entries } of rows) {
    entries.sort((a, b) => Number(!!b.connected) - Number(!!a.connected)
      || (wifi ? (b.signal ?? -1) - (a.signal ?? -1) : Number(!!b.canConnect) - Number(!!a.canConnect))
      || (a.name || '').localeCompare(b.name || '', 'zh-CN'))
  }
  return rows.filter(row => row.entries.length)
}

function availableAction(item, wifi) {
  if (item.connected) return (item.canDisconnect ?? wifi) ? 'disconnect' : null
  if (item.unsupported) return null
  if (!wifi && !item.paired && item.canPair) return 'pair'
  return (item.canConnect ?? wifi) ? 'connect' : null
}

function PasswordEntry({ onCancel, onConnect }) {
  const container = useRef(null)
  const [filled, setFilled] = useState(false)
  useEffect(() => {
    const input = container.current.querySelector('input')
    input.focus({ preventScroll: true })
    container.current.scrollIntoView({ block: 'nearest' })
    return () => { input.value = '' }
  }, [])
  function submit() {
    const input = container.current.querySelector('input')
    if (!input.value) return
    onConnect(input.value)
    input.value = ''
  }
  return <div ref={container} className="conn-key">
    <GlassInput type="password" aria-label="网络密码" placeholder="输入网络密码" maxLength={128}
      autoComplete="off" spellCheck={false} autoCapitalize="off" clearable={false}
      material="tinted" className="w-full bg-slate-100 text-slate-900"
      onValueChange={value => setFilled(value.length > 0)}
      onKeyDown={event => {
        if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
          event.preventDefault()
          submit()
        }
      }} />
    <div>
      <button type="button" onClick={onCancel}>取消</button>
      <GlassButton type="button" disabled={!filled} material="tinted"
        className="bg-blue-600 text-white" onClick={submit}>连接</GlassButton>
    </div>
  </div>
}

function ConnectionRow({ item, wifi, pending, editing, onEdit, run }) {
  const action = availableAction(item, wifi)
  const name = item.name || (wifi ? '隐藏网络' : '未命名设备')
  const signal = item.signal
  const kind = String(item.kind).toLowerCase()
  const systemInput = !wifi && ['input', 'mouse', 'keyboard', 'hid'].includes(kind)
  const Icon = wifi
    ? (signal == null || signal >= 75 ? Wifi : signal >= 40 ? WifiHigh : WifiLow)
    : deviceIcons[kind] || Bluetooth
  const waiting = pending?.id === item.id
  const password = wifi && action === 'connect' && (item.needsPassword ?? (item.secure && !item.saved))
  const state = item.connected ? '已连接' : !action && systemInput ? '由系统自动连接' :
    wifi && item.unsupported ? '暂不支持' : !action ? '仅显示状态' : !wifi && item.paired ? '未连接' : ''
  return <div className="conn-entry">
    <button type="button" className="conn-row" data-connected={!!item.connected}
      disabled={!action || !!pending || editing}
      onClick={() => password ? onEdit(item.id) : run(action, item.id)}>
      <span className="conn-icon"><Icon size={18} aria-hidden="true" /></span>
      <span className="conn-text">
        <bdi>{name}</bdi>
        {state && <small>{item.connected && <Check size={12} />}{state}</small>}
      </span>
      {wifi && item.secure && <LockKeyhole size={13} aria-label="需要密码" />}
      {waiting ? <LoaderCircle className="conn-spin" size={16} aria-label="正在处理" />
        : action && !editing && <span className="conn-action">{verbs[action]}</span>}
    </button>
    {editing && <PasswordEntry onCancel={() => onEdit(null)}
      onConnect={value => run('connect', item.id, value)} />}
  </div>
}

function Panel({ mode, devices, call, onClose, onBack }) {
  const wifi = mode === 'wifi'
  const title = wifi ? 'Wi-Fi' : '蓝牙'
  const enabled = devices[mode]
  const [items, setItems] = useState([])
  const [error, setError] = useState('')
  const [pending, setPending] = useState(null)
  const [editing, setEditing] = useState(null)
  const [switching, setSwitching] = useState(null)
  const request = useRef(0)
  const callRef = useRef(call)
  callRef.current = call

  async function run(action, id, password) {
    const ticket = ++request.current
    setPending({ action, id })
    setError('')
    setEditing(null)
    try {
      const payload = { mode, action }
      if (id != null) payload.id = id
      if (password != null) payload.password = password
      const result = await callRef.current('connections', payload)
      if (ticket !== request.current) return
      if (!Array.isArray(result?.items) && !result?.error) throw new Error()
      if (result.error) {
        setError(password ? '连接失败，请检查密码或网络状态后重试。' : String(result.error))
      }
      if (result.items?.length || !result.error) setItems(result.items)
      if (wifi && action === 'list' && !result.error && result.items.every(item => item.connected)) {
        await run('scan')
      }
    } catch {
      if (ticket === request.current) setError('操作未完成，请检查设备状态后重试。')
    } finally {
      if (ticket === request.current) setPending(null)
    }
  }

  useEffect(() => {
    setPending(null)
    setError('')
    setItems([])
    setEditing(null)
    setSwitching(null)
    if (enabled) run('list')
    return () => { request.current++ }
  }, [enabled])

  useEffect(() => {
    if (switching === null) return
    const timer = setTimeout(() => {
      setSwitching(null)
      setError('开关未生效，请检查系统权限后重试。')
    }, 12000)
    return () => clearTimeout(timer)
  }, [switching])

  async function toggle(value) {
    setSwitching(value)
    setEditing(null)
    setError('')
    const ticket = ++request.current
    setPending(null)
    try {
      if (await call('device', { key: mode, value }) === false) throw new Error()
    } catch {
      if (ticket !== request.current) return
      setSwitching(null)
      setError('无法更改开关，请检查设备或系统权限。')
    }
  }

  const busy = !!pending || switching !== null
  const scanning = ['list', 'scan'].includes(pending?.action)
  const Icon = wifi ? (enabled ? Wifi : WifiOff) : (enabled ? Bluetooth : BluetoothOff)
  const empty = enabled == null ? '此设备暂不可用' : !enabled ? title + ' 已关闭'
    : scanning ? '正在查找附近的' + (wifi ? '网络' : '设备') + '…'
      : wifi ? '未找到附近的网络' : '未找到设备，请让设备进入配对模式'
  return <section className="connections" aria-label={title}>
    <div className="conn-head">
      {onBack && <button className="conn-close" type="button" aria-label="返回控制中心" onClick={onBack}><ChevronLeft size={17}/></button>}
      <h1>{title}</h1>
      <button type="button" className="conn-refresh" disabled={!enabled || busy || editing !== null}
        onClick={() => run('scan')} aria-label="重新扫描">
        <RefreshCw size={14} className={scanning ? 'conn-spin' : ''} />
        {scanning ? '正在扫描' : '刷新'}
      </button>
      <button type="button" className="conn-close" aria-label="关闭" onClick={onClose}><X size={17} /></button>
    </div>
    <div className="conn-toggle">
      <span className="conn-icon" data-on={!!enabled}><Icon size={19} /></span>
      <Switch name={mode} labelSide="left" theme="light" size="sm" color="#2676ed"
        label={switching !== null ? (switching ? '正在开启…' : '正在关闭…') : enabled == null ? '不可用' : enabled ? '已开启' : '已关闭'}
        checked={switching ?? !!enabled} disabled={enabled == null || switching !== null || (!!pending && !scanning)}
        onChange={toggle} />
    </div>
    {error && <p role="alert" className="conn-error">{error}</p>}
    <div className="conn-list" aria-busy={busy}>
      {enabled && sections(items, wifi).map(({ title, entries }) =>
        <div key={title} className="conn-group">
          <h2>{title}</h2>
          <div className="conn-rows">
            {entries.map(item => <ConnectionRow key={item.id} item={item} wifi={wifi}
              pending={pending || (switching !== null ? {} : null)}
              editing={editing === item.id} onEdit={setEditing} run={run} />)}
          </div>
        </div>
      )}
      {(!enabled || !items.length) && !error && <div className="conn-empty" role="status">
        {scanning ? <LoaderCircle className="conn-spin" size={26} /> : <Icon size={30} />}
        {empty}
      </div>}
    </div>
  </section>
}

export default function Connections(props) {
  return <Panel key={props.mode} {...props} />
}
