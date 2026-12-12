import React,{createContext,useContext} from 'react'
import DeviceIcon from './DeviceIcon'
export const IconPack=createContext('original')
function icon(name){
  function SystemGlyph(props){
    const pack=useContext(IconPack)
    return <DeviceIcon pack={pack} name={name} {...props}/>
  }
  SystemGlyph.displayName=name
  return SystemGlyph
}
export const Orbit=icon('Orbit'),Monitor=icon('Monitor'),Sun=icon('Sun'),Volume2=icon('Volume2'),VolumeX=icon('VolumeX'),
  Wifi=icon('Wifi'),WifiOff=icon('WifiOff'),WifiLow=icon('WifiLow'),WifiHigh=icon('WifiHigh'),
  Bluetooth=icon('Bluetooth'),BluetoothOff=icon('BluetoothOff'),BatteryCharging=icon('BatteryCharging'),BatteryFull=icon('BatteryFull'),
  SlidersHorizontal=icon('SlidersHorizontal'),Settings2=icon('Settings2'),Headphones=icon('Headphones'),Speaker=icon('Speaker'),
  Laptop=icon('Laptop'),AudioLines=icon('AudioLines'),Mouse=icon('Mouse'),Keyboard=icon('Keyboard'),Smartphone=icon('Smartphone'),
  Gauge=icon('Gauge'),Leaf=icon('Leaf')
export const Check=icon('Check'),ChevronLeft=icon('ChevronLeft'),ChevronRight=icon('ChevronRight'),LoaderCircle=icon('LoaderCircle'),LockKeyhole=icon('LockKeyhole'),RefreshCw=icon('RefreshCw'),X=icon('X')
