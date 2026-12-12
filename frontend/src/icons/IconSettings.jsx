import React from 'react'
import {Check,RotateCcw} from 'lucide-react'
import DeviceIcon from './DeviceIcon'
import DockIcon,{dockPacks} from './DockIcon'
import './icon-settings.css'

const systemPacks=[['original','经典线条','Lucide'],['tabler','轻盈细线','Tabler'],['fluent','柔和圆角','Fluent'],['solid','实心剪影','Phosphor'],['duotone','双色层次','Phosphor']]
const devices=['Monitor','Headphones','Volume2','Sun','Wifi','Bluetooth','BatteryCharging','SlidersHorizontal']
function Option({id,label,source,selected,apply,children}){
 return <button type="button" className="pack-choice" data-pack={id} aria-label={label} aria-pressed={selected} onClick={()=>apply(id)}>
   <span className="pack-name">{label}{source&&<small>{source}</small>}</span>
   <span className="pack-demo" aria-hidden="true">{children}</span>
   <span className="pack-check">{selected&&<Check size={13} strokeWidth={3}/>}</span>
 </button>
}
export default function IconSettings({prefs,call,apps}){
 const {devicePack='original',dockPack='original'}=prefs
 const reset=()=>call('pref',{devicePack:'original',dockPack:'original'})
 return <section className="icon-library" aria-label="图标预设">
  <div className="pack-heading"><h2>顶部栏与设备面板</h2>
  <button type="button" className="pack-reset" onClick={reset} disabled={devicePack==='original'&&dockPack==='original'}><RotateCcw size={13}/>恢复原图标</button></div>
  <div className="pack-grid system-packs">
   {systemPacks.map(([id,label,source])=><Option key={id} id={id} label={label} source={source} selected={devicePack===id} apply={devicePack=>call('pref',{devicePack})}>
    {devices.map(name=><DeviceIcon key={name} pack={id} name={name} size={20}/>)}
   </Option>)}
  </div>
  <div className="pack-heading"><h2>Dock 应用图标</h2><span>两组可自由搭配，选择后自动保存</span></div>
  <div className="pack-grid app-packs">
    {dockPacks.map(([id,label])=><Option key={id} id={id} label={label} selected={dockPack===id} apply={dockPack=>call('pref',{dockPack})}>
      {apps.map(item=><span className="pack-app" key={item.path}><DockIcon pack={id} item={item}/></span>)}
    </Option>)}
  </div>
 </section>
}
