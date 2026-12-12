import React, { useEffect, useRef, useState } from 'react'
import { Calculator, ScanLine, Radio, MonitorCheck, Monitor, ChevronRight } from 'lucide-react'
import { BatteryFull, BatteryCharging, Wifi, WifiOff, Bluetooth, BluetoothOff,
  Settings2, X, Sun, Volume2, VolumeX } from './icons/system'
import { GlassButton, GlassCard } from '@/components/liquid-glass'
import { Meter } from './Hardware'
import './control-center.css'

function Tile({ id, label, status, icon: Icon, active, pending, disabled, toggle, detail, detailLabel }) {
  const title = pending ? '正在切换' : active ? '关闭' : '开启'
  return <div className="cc-tile" data-tile={id} data-on={!!active}>
    <button className="cc-toggle" aria-label={title + label} aria-pressed={!!active}
      aria-busy={!!pending} disabled={disabled || pending} onClick={toggle}>
      <span className="cc-symbol"><Icon size={20}/></span>
      <span className="cc-info"><b>{label}</b><small>{pending ? '处理中…' : status}</small></span>
    </button>
    {detail && <button className="cc-detail" title={detailLabel} aria-label={detailLabel}
      onClick={detail}><ChevronRight size={16}/></button>}
  </div>
}

export default function ControlCenter({ d, power, hotspot: hot = {}, call }) {
  const [waiting, setWaiting] = useState({})
  const timers = useRef({})
  const go = mode => call('center-page', mode)
  const action = key => call('center-action', key)
  const write = (key, value) => call('device', { key, value })
  useEffect(() => () => Object.values(timers.current).forEach(clearTimeout), [])
  useEffect(() => {
    for (const [key, next] of Object.entries(waiting)) {
      if (d[key] === next || d.error) {
        clearTimeout(timers.current[key])
        setWaiting(v => { const copy = { ...v }; delete copy[key]; return copy })
      }
    }
  }, [waiting, d.wifi, d.bluetooth, d.error])
  function radio(key) {
    const value = !d[key]
    setWaiting(v => ({ ...v, [key]: value }))
    clearTimeout(timers.current[key])
    timers.current[key] = setTimeout(() => setWaiting(v => {
      const copy = { ...v }; delete copy[key]; return copy
    }), 60000)
    write(key, value)
  }
  const status = value => value == null ? '不可用' : value ? '已开启' : '已关闭'
  const hotStatus = hot.enabled ? (hot.clients ? hot.clients + ' 台已连接' : '已开启')
    : hot.available ? '已关闭' : hot.error ? '暂不可用' : '正在检测'
  const Battery = power?.charging ? BatteryCharging : BatteryFull
  const shortcuts = [
    ['mute', d.muted ? '取消静音' : '静音', d.muted ? VolumeX : Volume2],
    ['screenshot', '截图', ScanLine], ['calculator', '计算器', Calculator], ['desktop', '显示桌面', Monitor],
  ]
  return <main className="quick cc">
    <GlassCard className="panel-glass rounded-[27px] bg-[#edf4ff]/95" material="tinted"/>
    <div className="panel-content cc-content">
      <div className="cc-heading">
        <h1>控制中心</h1>
        <button className="cc-battery" aria-label="电池与电源" onClick={() => go('battery')}>
          <Battery size={19}/>{power ? power.value + '%' : '电源'}
        </button>
        <button aria-label="偏好设置" onClick={() => action('settings')}><Settings2 size={16}/></button>
        <button aria-label="关闭" onClick={() => call('dismiss')}><X size={16}/></button>
      </div>
      <div className="cc-grid">
        {['wifi','bluetooth'].map(key => {
          const label = key === 'wifi' ? 'Wi-Fi' : '蓝牙'
          const Icon = key === 'wifi' ? (d.wifi ? Wifi : WifiOff) : (d.bluetooth ? Bluetooth : BluetoothOff)
          return <Tile key={key} id={key} label={label} active={d[key]} status={status(d[key])}
            icon={Icon} disabled={d[key] == null} pending={key in waiting} toggle={() => radio(key)}
            detailLabel={key === 'wifi' ? '查看 Wi-Fi 网络' : '查看蓝牙设备'} detail={() => go(key)}/>
        })}
        <Tile id="hotspot" label="移动热点" icon={Radio} active={hot.enabled} status={hotStatus}
          pending={hot.busy} disabled={!hot.available || hot.enabled == null}
          toggle={() => call('hotspot', !hot.enabled)} detailLabel="移动热点设置" detail={() => action('hotspot-settings')}/>
        <Tile id="awake" label="屏幕常亮" icon={MonitorCheck} active={d.awake}
          status={status(d.awake)} toggle={() => write('awake', !d.awake)}/>
      </div>
      <section className="cc-levels">
        <Meter label="主屏亮度" value={d.brightness} icon={Sun} disabled={!d.brightnessWritable}
          title="查看所有显示器" action={() => go('brightness')} write={v => write('brightness', v)}/>
        <Meter label={d.muted ? '音量 · 已静音' : '音量'} value={d.volume} icon={d.muted ? VolumeX : Volume2}
          title="选择声音输出" action={() => go('volume')} write={v => write('volume', v)}/>
      </section>
      <div className="cc-actions">
        {shortcuts.map(([key, label, Icon]) => <GlassButton key={key} material="tinted" size="lg"
          data-shortcut={key} className={'rounded-[17px] ' + (key === 'mute' && d.muted ? 'bg-blue-600 text-white' : 'bg-white/85 text-[#294364]')}
          disabled={key === 'mute' && d.muted == null}
          onClick={() => key === 'mute' ? write('muted', !d.muted) : action(key)}>
          <span className="cc-action"><Icon size={19}/>{label}</span>
        </GlassButton>)}
      </div>
      {(d.error || hot.error) && <div className="cc-note" role="status">
        {d.error ? '设备更改未生效，请检查系统权限。' : hot.error}
      </div>}
    </div>
  </main>
}
