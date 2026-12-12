import React,{useState,useEffect,useRef} from 'react'
import {AudioLines,Check,Headphones,Speaker,Monitor,Sun,Laptop,Volume2,VolumeX,BatteryCharging,BatteryFull,Gauge,Leaf,RefreshCw,X,ChevronLeft} from './icons/system'
import {GlassCard} from '@/components/liquid-glass/glass-card'
import {RangeSlider} from '@/components/liquid-glass/controls/RangeSlider'
import {Switch} from '@/components/liquid-glass/controls/Switch'
import './hardware.css'

const names={volume:'声音输出',brightness:'显示器亮度',battery:'电池与电源'}
export function Meter({label,value,icon:Icon,write,disabled=false,action,title}){
 const [draft,setDraft]=useState(null)
 const expiry=useRef()
 useEffect(()=>()=>clearTimeout(expiry.current),[])
 function change(next){
   if(disabled||value==null)return
   clearTimeout(expiry.current)
   setDraft(next)
   write(next)
   expiry.current=setTimeout(()=>setDraft(null),1000)
 }
 const shown=draft??value
 return <div className="hw-meter">
  <div className="hw-title"><button type="button" disabled={!action} title={title} onClick={action}><Icon size={17}/><span>{label}</span></button>
   <output>{shown==null?'无法读取':shown+'%'}</output></div>
  {value!=null&&!disabled&&<RangeSlider size="sm" color="#2676ed" theme="light" label="" name={label} min={0} max={100} step={1} value={shown} showValue={false} onChange={change}/>}
 </div>
}
function Outputs({data,call,d}){
 const [target,select]=useState(null)
 useEffect(()=>{if(target&&(data?.error||data?.items?.some(i=>i.active&&i.id===target)))select(null)},[data,target])
 useEffect(()=>{if(!target)return;const t=setTimeout(()=>select(null),9000);return()=>clearTimeout(t)},[target])
 return <>
  <div className="hw-card"><Meter label={d.muted?'已静音':'输出音量'} value={d.volume} icon={d.muted?VolumeX:Volume2}
   action={()=>call('device',{key:'muted',value:!d.muted})} title="切换静音" write={value=>call('device',{key:'volume',value})}/></div>
  <div className="hw-caption">播放设备<span>选择设备切换默认输出</span></div>
  <div className="hw-card hw-outputs">
    {data.items?.map(item=>{
      const Icon=/耳机|head(set|phone)|buds|airpods/i.test(item.name)?Headphones:item.monitor||/HDMI|显示器|Display Audio/i.test(item.name)?Monitor:Speaker
      return <button className="hw-output" key={item.id} disabled={item.active||!!target} aria-pressed={item.active}
       onClick={async()=>{select(item.id);if(!await call('hardware',{mode:'volume',action:'select',id:item.id}))select(null)}}>
       <i><Icon size={18}/></i>
       <span title={item.name}>{item.name}
         {(item.active||item.playing||target===item.id)&&<small>{target===item.id?'正在切换…':item.active?'默认输出':''}{item.playing&&<><AudioLines size={14}/>正在播放</>}</small>}
       </span>
       {item.active&&<Check size={17}/>}
      </button>
    })}
    {!data.items?.length&&!data.error&&<p>未检测到可用的播放设备</p>}
  </div>
 </>
}
function Displays({data,call}){
 return <div className="hw-screens">
  {data.items?.map(item=><section className="hw-card" key={item.id}>
    <div className="hw-screen-type"><span>{item.internal?'内置显示器':'外接显示器'}{item.primary?' · 主屏':''}</span>
     <em>{item.method||'未提供控制接口'}</em></div>
    <Meter icon={item.internal?Laptop:Monitor} label={item.name} value={item.requested??item.value} disabled={!item.writable}
     write={value=>call('hardware',{mode:'brightness',action:'set',id:item.id,value})}/>
    {(!item.writable||item.value==null)&&<p>{item.reason||(item.internal?'内屏当前无法调节，请确认屏幕已启用。':'请在显示器菜单中开启 DDC/CI，再点刷新。')}</p>}
   </section>)}
   {!data.items?.length&&!data.error&&<p>当前没有可用的显示器</p>}
 </div>
}
function Power({data,d,call}){
 const Icon=data.ac?BatteryCharging:BatteryFull
 const Saving=data.saver||/节能|续航|效率/.test(data.mode)
 const Mode=Saving?Leaf:Gauge
 const plans=Object.entries(data.plans||{})
 const [pending,wait]=useState(null)
 useEffect(()=>{
   if(!pending)return
   if(data.error||String(data[pending.key])===pending.id){wait(null);return}
   const t=setTimeout(()=>wait(null),2500)
   return ()=>clearTimeout(t)
 },[pending,data.error,data.profile,data.threshold,data.schemeId])
 function set(action,id){
   if(pending)return
   const key={mode:'profile',scheme:'schemeId',threshold:'threshold'}[action]
   if(String(data[key])===id)return
   wait({key,id})
   call('hardware',{mode:'battery',action,id})
 }
 const thresholds=[...new Set([0,10,20,30,40,50,60,70,80,90,100,data.threshold])].filter(n=>n!=null).sort((a,b)=>a-b)
 return <>
  <section className="hw-power">
    <div><Icon size={28}/><strong>{data.percent==null?'—':data.percent+'%'}</strong>
    <span>{data.ac==null?'电源状态未知':data.ac?'已接通电源':'电池供电'}</span></div>
    <div className="hw-charge"><i style={{width:(data.percent??0)+'%'}}/></div>
  </section>
  <section className="hw-card hw-details">
    <div title={data.source}><span>当前工作模式</span><b><Mode size={16}/>{data.mode||'无法读取'}</b></div>
    <div className="power-modes" role="group" aria-label="工作模式">
     {Object.entries({efficiency:'最佳能效',balanced:'平衡',performance:'最佳性能'}).map(([id,label])=>
       <button type="button" key={id} data-power-mode={id} aria-pressed={data.profile===id} disabled={!data.profile||!!data.saver||!!pending}
         onClick={()=>set('mode',id)}>{label}</button>)}
    </div>
    {(!data.profile||data.saver)&&<p>{data.saver?'节电模式下暂不可切换工作模式。':'当前计划未提供工作模式切换。'}</p>}
    <div><span>电源计划</span>
     <select aria-label="电源计划" data-power-plan value={data.schemeId||''} disabled={plans.length<2||!!pending} onChange={e=>set('scheme',e.target.value)}>
      {!plans.length&&<option value={data.schemeId||''}>{data.scheme||'无法读取'}</option>}
      {plans.map(([id,name])=><option key={id} value={id}>{name}{plans.length===1?'（仅此一项）':''}</option>)}
     </select>
    </div>
    <div><span>节电模式</span><b>{data.saver==null?'未知':data.saver?'已开启':data.ac?'接电时关闭':'已关闭'}</b></div>
    <div><span>电池供电时自动节电</span>
     <select aria-label="自动节电" data-power-threshold value={data.threshold??''} disabled={data.threshold==null||!!pending} onChange={e=>set('threshold',e.target.value)}>
      {data.threshold==null?<option value="">不可用</option>:thresholds.map(n=><option key={n} value={n}>{n===100?'始终':n===0?'从不':n+'% 以下'}</option>)}
     </select>
    </div>
    {!data.ac&&data.minutes>0&&<div><span>预计剩余</span><b>{Math.floor(data.minutes/60)} 小时 {data.minutes%60} 分钟</b></div>}
  </section>
  <section className="mini-switches"><Switch label="保持屏幕常亮" checked={!!d.awake} onChange={value=>call('device',{key:'awake',value})} name="keep-awake" theme="light" size="sm" labelSide="left"/></section>
 </>
}
export default function Hardware({mode,data,call,d,onBack}){
 const View={volume:Outputs,brightness:Displays,battery:Power}[mode]
 return <main className="quick">
  <GlassCard className="panel-glass rounded-[25px] bg-[#f2f7ff]/95" material="tinted"/>
  <div className="panel-content hw" data-panel={mode}>
   <div className="quick-heading">{onBack&&<button className="center-back" aria-label="返回控制中心" onClick={onBack}><ChevronLeft size={17}/></button>}<h1>{names[mode]}</h1>
    <button aria-label="刷新" onClick={()=>call('hardware',{mode,action:'list'})}><RefreshCw size={15}/></button>
    <button aria-label="关闭" onClick={()=>call('dismiss')}><X size={17}/></button>
   </div>
   {data?.error&&<p className="problem" role="alert">{data.error}</p>}
   {data?<View data={data} d={d} call={call}/>:<p className="hw-loading">正在读取…</p>}
  </div>
 </main>
}
