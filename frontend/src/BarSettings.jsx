import useFreeBarPositions from './useFreeBarPositions'
import { moveBarItem } from './bar-layout.mjs'
import React,{useState,useLayoutEffect,useRef} from 'react'
import {Music2,FolderOpen,AppWindow,CalendarDays,ChevronUp,ChevronDown,ArrowLeft,ArrowRight,GripVertical,RotateCcw} from 'lucide-react'
import {Orbit,Monitor,Settings2,Sun,Volume2,Bluetooth,Wifi,BatteryFull,SlidersHorizontal} from './icons/system'
import {GlassCard} from '@/components/liquid-glass'
import {Switch} from '@/components/liquid-glass/controls/Switch'
import {RangeSlider} from '@/components/liquid-glass/controls/RangeSlider'
import styleDefaults from '../bar-style.json'
import useStatus from './useStatus'
import {formatClock,formatDate} from './clock.mjs'
import defaults from '../bar-layout.json'
import './bar-settings.css'

const entries={
  menu:['Luma 菜单',Orbit],active:['应用名称',AppWindow],desktop:['显示桌面',Monitor],
  media:['简易播放器',Music2],folders:['常用文件夹',FolderOpen],settings:['偏好设置',Settings2],brightness:['亮度',Sun],volume:['音量',Volume2],
  bluetooth:['蓝牙',Bluetooth],wifi:['Wi-Fi',Wifi],battery:['电池',BatteryFull],
  controls:['控制中心',SlidersHorizontal],calendar:['日期时间',CalendarDays]
}
const sides=['left','right']
const names={left:'左侧',right:'右侧'}

const percentKeys=['brightness','volume','battery']
export function BarPreview({prefs,devices}){
  const {now,power}=useStatus(prefs.showSeconds&&!prefs.barLayout.hidden.includes('calendar'))
  const clock=formatClock(now,prefs)
  const centered=prefs.centerClock&&!prefs.barLayout.hidden.includes('calendar')
  const preview=useRef(null)
  useLayoutEffect(()=>{
    const bar=preview.current
    const groups=[...bar.querySelectorAll(':scope > .sample-group')]
    const center=bar.querySelector('.sample-clock')
    function fit(){
      const total=groups.reduce((sum,node)=>sum+node.offsetWidth,0)
      const half=(bar.clientWidth-36-(center?.offsetWidth||0))/2
      for(const group of groups){
        const scale=center?half/Math.max(1,group.offsetWidth):(bar.clientWidth-36)/Math.max(1,total)
        group.style.transform='scale('+Math.min(1,scale)+')'
      }
    }
    fit()
    const observer=new ResizeObserver(fit)
    for(const node of [bar,...groups])observer.observe(node)
    if(center)observer.observe(center)
    return ()=>observer.disconnect()
  },[centered,prefs.barIconSize,prefs.barGap,prefs.barLayout,prefs.dateFormat,prefs.timeFormat,prefs.showWeekday,prefs.showSeconds,devices.brightness,devices.volume,devices.muted,power?.value])
  const percentages={brightness:(devices.brightness??'–')+'%',volume:devices.muted?'静音':(devices.volume??'–')+'%',battery:power&&power.value+'%'}
  const layout=prefs.barLayout
  useFreeBarPositions(preview, !prefs.barDragSnap, layout, centered, 11)
  return <div ref={preview} className="sample-bar" data-free={!prefs.barDragSnap || undefined}>
    <GlassCard material="tinted" className="sample-surface rounded-[11px]" style={{opacity:prefs.barOpacity/100}}/>
    {centered&&<span className="sample-clock bar-example" data-action="calendar"><time data-clock-preview>{[clock.date,clock.time].filter(Boolean).join(' ')}</time></span>}
    {sides.map(side=><span className="sample-group" data-side={side} key={side} style={{gap:prefs.barGap*.42}}>
      {layout[side].filter(id=>!layout.hidden.includes(id)&&!(centered&&id==='calendar')).map(id=>{
        const [label,Icon]=entries[id]
        return <span key={id} data-action={id} title={label} className="bar-example">
          {id==='calendar'?<time data-clock-preview>{[clock.date,clock.time].filter(Boolean).join(' ')}</time>:id==='active'?'Luma Dock':<Icon size={Math.round(prefs.barIconSize*.76)}/>}
          {prefs[id+'Percent']&&percentages[id]}
        </span>
      })}
    </span>)}
  </div>
}
function ClockSettings({prefs,call}){
  const today=new Date()
  return <div className="bar-clock" role="group" aria-label="日期和时间">
    <label>日期
      <select data-date-format value={prefs.dateFormat} onChange={e=>call('pref',{dateFormat:e.target.value})}>
        {['short','long','iso','slash','md','none'].map(key=>
          <option key={key} value={key}>{formatDate(today,key)||'不显示'}</option>)}
      </select>
    </label>
    <label>时间
      <select data-time-format value={prefs.timeFormat} onChange={e=>call('pref',{timeFormat:e.target.value})}>
        <option value="24">24 小时制</option>
        <option value="12">12 小时制</option>
      </select>
    </label>
    <div className="clock-options">
    {[['showWeekday','星期'],['showSeconds','秒'],['centerClock','日期时间居中']].map(([key,label])=>
      <div key={key} data-clock={key}>
        <Switch label={label} labelSide="left" name={key} size="sm" theme="light" color="#2676ed"
          checked={prefs[key]} onChange={value=>call('pref',{[key]:value})}/>
      </div>)}
    </div>
  </div>
}
export default function BarSettings({prefs,call,devices}){
  const layout=prefs.barLayout??defaults
  const [drag,setDrag]=useState(null)
  const [target,setTarget]=useState(null)
  const save=barLayout=>call('pref',{barLayout})
  const visible=id=>!layout.hidden.includes(id)
  function move(id,side,index){
    save(moveBarItem(layout,id,side,index))
  }
  function finish(){setDrag(null);setTarget(null)}
  function destination(e,side){
    const rows=[...e.currentTarget.querySelectorAll('[data-item]')]
    const before=rows.find(row=>{
      const box=row.getBoundingClientRect()
      return e.clientY<box.y+box.height/2
    })
    return before?rows.indexOf(before):layout[side].length
  }
  function over(e,side){
    if(!drag)return
    e.preventDefault()
    e.dataTransfer.dropEffect='move'
    const index=destination(e,side)
    if(target?.index!==index||target?.side!==side)setTarget({side,index})
  }
  function drop(e,side){
    if(!drag)return
    e.preventDefault()
    const index=destination(e,side),old=layout[side].indexOf(drag)
    move(drag,side,old>=0&&old<index?index-1:index)
    finish()
  }
  function row(id,index,side){
    const [name,Icon]=entries[id],other=side==='left'?'right':'left'
    const label=id==='calendar'&&prefs.centerClock&&visible(id)?'时间居中':name
    const Across=side==='left'?ArrowRight:ArrowLeft
    const actions=[
      ['up',ChevronUp,'上移',index===0,()=>move(id,side,index-1)],
      ['down',ChevronDown,'下移',index===layout[side].length-1,()=>move(id,side,index+1)],
      ['side',Across,'移到'+names[other],false,()=>move(id,other,layout[other].length)]
    ]
    return <li key={id} data-item={id} className="bar-entry" data-visible={visible(id)} data-dragging={id===drag}
      data-before={target?.side===side&&target.index===index}>
      <div className="bar-grip" draggable title={'拖动排列'+label}
        onDragStart={e=>{
          e.dataTransfer.effectAllowed='move'
          e.dataTransfer.setData('text/plain',id)
          setDrag(id)
        }} onDragEnd={finish}>
        <GripVertical size={14}/><Icon size={17}/>{label}
      </div>
      <div className="bar-arrows">
        {actions.map(([key,Glyph,name,disabled,run])=>
          <button key={key} type="button" data-move={key} title={name} aria-label={label+' · '+name}
            disabled={disabled} onClick={run}><Glyph size={15}/></button>)}
      </div>
      <Switch size="sm" theme="light" color="#2676ed" label={'显示'+label} name={'bar-'+id}
        checked={visible(id)} onChange={on=>save({...layout,hidden:on?layout.hidden.filter(k=>k!==id):[...layout.hidden,id]})}/>
    </li>
  }
  return <section className="bar-editor" aria-label="顶部栏">
    <div className="bar-heading">
      <h2>顶部栏布局</h2>
      <button type="button" data-reset-bar onClick={()=>call('pref',{barLayout:defaults,...styleDefaults})}><RotateCcw size={13}/>恢复默认布局</button>
    </div>
    <div className="dock-sample bar-demo" aria-label="顶部栏布局预览">
      <BarPreview devices={devices} prefs={prefs}/>
    </div>
    <div className="bar-style">
      <div className="bar-ranges">
        {[[ 'barIconSize','图标大小',12,26 ],['barGap','图标间距',4,32]].map(([key,label,min,max])=>
          <div key={key} className="range-row" data-range={key}>
            <RangeSlider name={key} label={label} size="sm" color="#2676ed" theme="light"
              min={min} max={max} step={1} showValue={false} value={prefs[key]}
              onChange={v=>call('pref',{[key]:Math.round(v)})}/>
            <output>{prefs[key]} px</output>
          </div>)}
      </div>
      <div className="bar-percent" role="group" aria-label="显示百分比">
        <b>显示百分比</b>
        {percentKeys.map(id=><div key={id} data-percent={id}>
          <Switch label={entries[id][0]} labelSide="left" name={id+'Percent'} size="sm" theme="light" color="#2676ed"
            checked={prefs[id+'Percent']} onChange={v=>call('pref',{[id+'Percent']:v})}/>
        </div>)}
      </div>
      <div className="toggle-row">
        <Switch label="拖动图标时吸附" labelSide="left" name="barDragSnap" size="sm" theme="light"
          color="#2676ed" checked={prefs.barDragSnap} onChange={on=>call('pref',{barDragSnap:on})}/>
      </div>
      <ClockSettings prefs={prefs} call={call}/>
    </div>
    <p>{prefs.top?'拖动项目调整顺序或移到另一侧，开关控制是否显示。':'顶部栏已关闭。可在「位置与行为」中开启，当前布局会保留。'}</p>
    <div className="bar-columns">
      {sides.map(side=><div className="bar-side" key={side}>
        <h3>{names[side]}<span>已显示 {layout[side].filter(visible).length} 项</span></h3>
        <ol data-side={side} aria-label={names[side]} onDragOver={e=>over(e,side)} onDrop={e=>drop(e,side)}
          data-end={target?.side===side&&target.index===layout[side].length}>
          {layout[side].map((id,index)=>row(id,index,side))}
          {!layout[side].length&&<li className="bar-empty">将项目拖到这里</li>}
        </ol>
      </div>)}
    </div>
  </section>
}
