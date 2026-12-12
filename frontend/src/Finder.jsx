import useFreeBarPositions from './useFreeBarPositions'
import useBarDrag from './useBarDrag'
import MediaPlayer, { MediaDetails } from './MediaPlayer'
import FolderPanel from './FolderPanel'
import { FolderOpen } from 'lucide-react'
import { playIconClick } from './icon-click'
import CalendarPanel from './CalendarPanel'
import React, { useRef } from 'react'
import {
  BatteryFull,
  BatteryCharging,
  Bluetooth,
  BluetoothOff,
  Monitor,
  Orbit,
  Sun,
  Volume2,
  VolumeX,
  Wifi,
  WifiOff,
  SlidersHorizontal,
} from './icons/system'
import { GlassCard } from '@/components/liquid-glass'
import ControlCenter from './ControlCenter'
import './finder.css'
import settingsLinks from '../settings-links.json'
import Connections from './Connections'
import Hardware from './Hardware'
import useStatus from './useStatus'
import { formatClock } from './clock.mjs'

const colors = {
  ocean: 'bg-[#19324c]',
  pearl: 'bg-[#f4f8ff]',
  ink: 'bg-[#10121b]',
}

function useDirect(devices, call) {
  const recent = useRef({})
  return (key, value, relative = false) => {
    if (devices[key] == null) return
    const prior = recent.current[key]
    const now = Date.now()
    if (relative) {
      const base = prior && now - prior.time < 450 ? prior.value : devices[key]
      value = Math.max(0, Math.min(100, value + base))
    }
    recent.current[key] = { value, time: now }
    call('device', { key, value })
  }
}

export default function Finder({ active, media, devices: d, call, prefs, quickOpen, quickMode }) {
  const { now, power } = useStatus(prefs.showSeconds && !prefs.barLayout.hidden.includes('calendar'))
  const set = useDirect(d, call)
  const clock = formatClock(now, prefs)
  const open = (e, mode = 'controls') => {
    const r = e.currentTarget.getBoundingClientRect()
    call('quick', { mode, x: r.left + r.width / 2 })
  }
  const wheel = (key, e) => {
    if (!e.deltaY) return
    const delta = e.deltaY < 0 ? 2 : -2
    if (key === 'brightness') return call('device', { key, delta })
    set(key, delta, true)
  }
  const muted = d.muted || d.volume === 0
  const selected = key => ({ 'aria-pressed': quickOpen && quickMode === key })
  const skin = prefs.theme === 'pearl' && prefs.barOpacity > 45 ? 'light' : 'dark'

  const { left, right, hidden } = prefs.barLayout
  const centered = prefs.centerClock && !hidden.includes('calendar')
  const { preview, handlers } = useBarDrag(prefs.barLayout, centered, prefs.barDragSnap, change => call('pref',change))

  function button(action, tooltip, Icon, fn, children, extra = {}) {
    const reading =
      action === 'brightness'
        ? d.brightness
        : action === 'volume'
          ? d.volume
          : action === 'battery'
            ? power?.value
            : null
    if (reading != null && !prefs[action + 'Percent']) {
      const value = action === 'volume' && d.muted ? '静音' : reading + '%'
      tooltip = value + ' · ' + tooltip
    }
    return (
      <button
        key={action}
        data-action={action}
        data-moving={preview?.id === action || undefined}
        aria-label={tooltip}
        title={tooltip + ' · 拖动调整位置 · 右键打开' + settingsLinks[action][0] + '设置'}
        onClick={event => {
          fn(event)
          playIconClick(event.currentTarget, prefs.clickMotion)
        }}
        onContextMenu={e => {
          e.preventDefault()
          call('settings-link', action)
        }}
        {...extra}
      >
        {Icon && <Icon size={prefs.barIconSize} strokeWidth={2.05} />}
        {children}
      </button>
    )
  }

  const entries = {
    media: <MediaPlayer clickMotion={prefs.clickMotion} media={media} size={prefs.barIconSize} moving={preview?.id === 'media'} expanded={quickOpen && quickMode === 'media'} onOpen={e => open(e, 'media')} call={call} />,
    active: (
      <strong key="active" data-action="active" title="拖动调整位置" data-moving={preview?.id === "active" || undefined}>
        {active === '桌面' ? '访达' : active || 'Luma Dock'}
      </strong>
    ),
    menu: button('menu', 'Luma 菜单', Orbit, () => call('system', 'menu')),
    desktop: button('desktop', '显示桌面', Monitor, () => call('system', 'desktop'), <span>显示桌面</span>),
    folders: button('folders', '常用文件夹', FolderOpen, e => open(e, 'folders'), null, selected('folders')),
    settings: button('settings', 'Luma 外观与行为', null, () => call('system', 'settings'), '偏好设置'),
    brightness: button(
      'brightness',
      '查看所有显示器，滚轮调主屏亮度',
      Sun,
      e => open(e, 'brightness'),
      prefs.brightnessPercent && <span>{d.brightness ?? '–'}%</span>,
      { ...selected('brightness'), onWheel: e => wheel('brightness', e) },
    ),
    volume: button(
      'volume',
      '选择声音输出，滚轮调节音量',
      muted ? VolumeX : Volume2,
      e => open(e, 'volume'),
      prefs.volumePercent && <span>{d.muted ? '静音' : (d.volume ?? '–') + '%'}</span>,
      { ...selected('volume'), onWheel: e => wheel('volume', e) },
    ),
    bluetooth: button(
      'bluetooth',
      '查看蓝牙设备与连接',
      d.bluetooth ? Bluetooth : BluetoothOff,
      e => open(e, 'bluetooth'),
      null,
      selected('bluetooth'),
    ),
    wifi: button(
      'wifi',
      '查看和切换 Wi-Fi 网络',
      d.wifi ? Wifi : WifiOff,
      e => open(e, 'wifi'),
      null,
      selected('wifi'),
    ),
    battery: button(
      'battery',
      '查看当前工作模式与电源计划',
      power?.charging ? BatteryCharging : BatteryFull,
      e => open(e, 'battery'),
      prefs.batteryPercent && power && <span>{power.value}%</span>,
      selected('battery'),
    ),
    controls: button('controls', '控制中心', SlidersHorizontal, e => open(e), null, selected('controls')),
    calendar: button(
      'calendar',
      '月历',
      null,
      e => open(e, 'calendar'),
      <>
        {clock.date && <span>{clock.date}</span>}
        <time>{clock.time}</time>
      </>,
    ),
  }

  const barRef = useRef(null)
  React.useLayoutEffect(() => {
    if (!centered) return
    const bar = barRef.current
    const clock = bar.querySelector('[data-action=calendar]')
    const groups = [...bar.querySelectorAll('nav')]
    // Scale only a crowded side. Neither group can displace or cover the clock.
    function fit() {
      const available = Math.max(0, (bar.clientWidth - clock.offsetWidth) / 2 - 20)
      for (const group of groups) {
        const scale = Math.min(1, available / Math.max(1, group.offsetWidth))
        group.style.setProperty('--side-scale', String(scale))
      }
    }
    fit()
    const observer = new ResizeObserver(fit)
    for (const node of [bar, clock, ...groups]) observer.observe(node)
    return () => observer.disconnect()
  }, [centered])

  useFreeBarPositions(barRef, !prefs.barDragSnap, prefs.barLayout, centered, 12)

  function group(keys) {
    const visible = keys.filter(key => !hidden.includes(key) && !(centered && key === 'calendar'))
    return visible.map((key, index) => (
      <React.Fragment key={key}>
        {index > 0 && (key === 'calendar' || visible[index - 1] === 'active') && <i />}
        {entries[key]}
      </React.Fragment>
    ))
  }

  return (
    <header ref={barRef} {...handlers} data-free={!prefs.barDragSnap || undefined} data-dragging={!!preview || undefined} className={'finder ' + skin + (centered ? ' clock-centered' : '')} style={{ '--bar-gap': prefs.barGap + 'px', '--bar-drag-x': (preview?.dx || 0) + 'px' }}>
      <GlassCard
        material="tinted"
        className={'finder-glass rounded-[12px] ' + colors[prefs.theme]}
        style={{ opacity: prefs.barOpacity / 100 }}
      />
      <nav data-side="left">{group(left)}</nav>
      {centered && entries.calendar}
      <nav data-side="right" className="right-tools">
        {d.error && <button onClick={e => open(e)}>未应用更改</button>}
        {group(right)}
      </nav>
      {preview?.marker != null && <span className="finder-insertion" aria-hidden="true" style={{left:preview.marker}}/>}
    </header>
  )
}

export function QuickPanel({ devices: d, call, quickMode, quickOpen, media, hardware, hotspot, fromCenter, prefs, activeFolderShortcut, folderPaths = [] }) {
  const { now, power } = useStatus()
  const onBack = fromCenter ? () => call('center-page', 'controls') : undefined
  if (!quickOpen) return null
  if (quickMode === 'controls') {
    return <ControlCenter d={d} power={power} hotspot={hotspot} call={call} />
  }
  if (['volume', 'brightness', 'battery'].includes(quickMode)) {
    return <Hardware key={quickMode} mode={quickMode} data={hardware?.[quickMode]} call={call} d={d} onBack={onBack} />
  }
  const calendar = quickMode === 'calendar'
  return (
    <main className={'quick' + (calendar ? ' calendar-panel' : '')}>
      <GlassCard className={`panel-glass bg-[#f2f7ff]/95 ${quickMode === 'folders' ? 'rounded-[15px]' : 'rounded-[25px]'}`} material="tinted" />
      {quickMode === 'media' ? <MediaDetails clickMotion={prefs.clickMotion} media={media} call={call}/> : quickMode === 'folders' ? <FolderPanel shortcut={activeFolderShortcut} paths={folderPaths} call={call}/> : calendar ? <CalendarPanel now={now} city={prefs.weatherCity} call={call}/> : <Connections key={quickMode} mode={quickMode} devices={d} call={call}
        onBack={onBack} onClose={() => call('dismiss')} />}
    </main>
  )
}
