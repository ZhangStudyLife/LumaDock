import {
  Orbit, Monitor, Sun, Volume2, VolumeX, Wifi,
  WifiOff, Bluetooth, BluetoothOff, BatteryCharging, BatteryFull, SlidersHorizontal,
  Settings2, Headphones, Speaker, Laptop, AudioLines, Mouse,
  Keyboard, Smartphone, WifiLow, WifiHigh, Gauge, Leaf,
  Check, RefreshCw, X, LockKeyhole, LoaderCircle, ChevronLeft,
  ChevronRight, Battery, BatteryLow, BatteryMedium, Volume1, Volume,
  WifiZero,
} from 'lucide-react'
import { tabler, solid, duotone, fluent } from './glyphs'

const original = {
  Orbit, Monitor, Sun, Volume2, VolumeX, Wifi,
  WifiOff, Bluetooth, BluetoothOff, BatteryCharging, BatteryFull, SlidersHorizontal,
  Settings2, Headphones, Speaker, Laptop, AudioLines, Mouse,
  Keyboard, Smartphone, WifiLow, WifiHigh, Gauge, Leaf,
  Check, RefreshCw, X, LockKeyhole, LoaderCircle, ChevronLeft,
  ChevronRight, Battery, BatteryLow, BatteryMedium, Volume1, Volume,
  WifiZero,
}
const packs = { tabler, solid, duotone, fluent }

export default function DeviceIcon({ pack = 'original', name, size = 16, className, ...props }) {
  const Fallback = Object.hasOwn(original, name) ? original[name] : null
  if (!Fallback) return null
  if (!Object.hasOwn(packs, pack)) {
    return <Fallback size={size} className={className} {...props} />
  }

  const viewBox = pack === 'solid' || pack === 'duotone' ? '0 0 256 256' : '0 0 24 24'
  const labelled = props['aria-label'] || props['aria-labelledby']
  return (
    <svg xmlns="http://www.w3.org/2000/svg" width={size} height={size} viewBox={viewBox}
      aria-hidden={labelled ? undefined : true} focusable="false" className={className} {...props}>
      {packs[pack][name]}
    </svg>
  )
}
