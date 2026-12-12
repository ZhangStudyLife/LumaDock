import React, { useEffect, useRef, useState } from 'react'
import { ArrowLeft, ChevronLeft, ChevronRight, Cloud, CloudFog, CloudLightning, CloudRain, CloudSnow, CloudSun, MapPin, Search, Sun, X } from 'lucide-react'
import './calendar.css'

function dateKey(date) {
  return [date.getFullYear(), String(date.getMonth()+1).padStart(2,'0'), String(date.getDate()).padStart(2,'0')].join('-')
}
const fullDate = new Intl.DateTimeFormat('zh-CN', { month:'long', day:'numeric', weekday:'long' })
const lunar = new Intl.DateTimeFormat('zh-CN-u-ca-chinese', {month:'long',day:'numeric'})
function lunarDate(date) {
  const parts = lunar.formatToParts(date)
  const month = parts.find(p=>p.type==='month')?.value
  const day = Number(parts.find(p=>p.type==='day')?.value)
  if (!month || !day) return lunar.format(date)
  const whole = {10:'初十',20:'二十',30:'三十'}
  const text = whole[day] || ['初','十','廿'][Math.floor(day/10)] + '〇一二三四五六七八九'[day%10]
  return month + text
}
function weatherLook(code) {
  if (code === 0) return [Sun,'晴']
  if (code === 1 || code === 2) return [CloudSun,code === 1 ? '大部晴朗' : '多云']
  if (code === 3) return [Cloud,'阴']
  if ([45,48].includes(code)) return [CloudFog,'有雾']
  if ([95,96,99].includes(code)) return [CloudLightning,'雷暴']
  if ([71,73,75,77,85,86].includes(code)) return [CloudSnow,'降雪']
  if ([56,57,66,67].includes(code)) return [CloudRain,'冻雨']
  if ([51,53,55].includes(code)) return [CloudRain,'毛毛雨']
  if ([61,63,65,80,81,82].includes(code)) return [CloudRain,'降雨']
  return [Cloud,'天气']
}

function CitySearch({ call, onBack }) {
  const [query,setQuery] = useState('')
  const [list,setList] = useState([])
  const [status,setStatus] = useState('')
  const revision = useRef(0)
  async function search(event) {
    event.preventDefault()
    if (!query.trim()) return
    const token = ++revision.current
    setList([])
    setStatus('正在查找城市…')
    try {
      const cities = await call('weather-search',query.trim())
      if (token !== revision.current) return
      if (!Array.isArray(cities)) throw Error()
      setList(cities)
      setStatus(cities.length ? '' : '没有找到该城市，可试试拼音或英文名。')
    } catch { if (token === revision.current) setStatus('城市查询失败，请检查网络后重试。') }
  }
  return <div className="cal-search">
    <div className="cal-header"><button aria-label="返回日历" onClick={onBack}><ArrowLeft size={17}/></button><h1>选择天气城市</h1></div>
    <form onSubmit={search}><input aria-label="城市名称" placeholder="城市名称或拼音" autoFocus maxLength={80} value={query}
      onChange={e=>{revision.current++;setQuery(e.target.value);setList([]);setStatus('')}}/>
      <button aria-label="搜索城市" disabled={!query.trim()}><Search size={17}/></button></form>
    <div role="status">{status}</div>
    {list.map(city=><button className="cal-result" key={city.lat+','+city.lon+city.name} onClick={async()=>{
      if (await call('weather-city',city)) onBack()
    }}><MapPin size={17}/><span><strong>{city.name}</strong><small>{city.region}</small></span><ChevronRight size={15}/></button>)}
  </div>
}

function temperatures(weather) {
  return Math.round(weather.min) + '° – ' + Math.round(weather.max) + '°'
}

function precipitation(weather) {
  if (Number.isFinite(weather?.probability)) return Math.round(weather.probability) + '%'
  if (Number.isFinite(weather?.rain)) return weather.rain + ' mm'
  return '—'
}

function WeekForecast({city, now, call, onBack}) {
  const [attempt, retry] = useState(0)
  const [result, setResult] = useState(null)
  const today = now.toLocaleDateString('sv-SE',{timeZone:city.zone || 'UTC'})
  const key = [city.lat, city.lon, today, attempt].join('/')
  useEffect(() => {
    let active = true
    call('weather-week').then(days => {
      if (active) setResult({key, days})
    }).catch(() => { if (active) setResult({key, days:null}) })
    return () => { active = false }
  }, [key, call])
  const current = result?.key === key
  const days = current && result.days
  const first = days?.[0]
  const [TodayIcon, description] = weatherLook(first?.weather?.code)
  const weekday = new Intl.DateTimeFormat('zh-CN',{weekday:'short',timeZone:'UTC'})
  return <section className="cal-week">
    <div className="cal-header">
      <button autoFocus aria-label="返回日历" onClick={onBack}><ArrowLeft size={17}/></button>
      <h1>未来 7 天</h1>
      <span className="week-city"><MapPin size={14}/>{city.name}</span>
    </div>
    {!current ? <p role="status">正在查询天气…</p> : !first ?
      <p role="status">天气查询失败。 <button className="week-retry" onClick={()=>retry(attempt+1)}>重试</button></p> : <>
      <div className="week-today">
        <div><strong>今天</strong><time dateTime={first.date}>{first.date.slice(5).replace('-','/')}</time></div>
        {first.weather ? <>
          <div className="week-summary"><TodayIcon size={28}/><b>{description}</b><strong>{temperatures(first.weather)}C</strong></div>
          <small>{Number.isFinite(first.weather.probability) ? '降水概率' : '降水量'} {precipitation(first.weather)}</small>
        </> : <p>暂无预报数据</p>}
      </div>
      <div className="week-table" role="table" aria-label="未来六天预报">
        <div className="week-row week-labels" role="row">{['日期','天气','降水','低温 / 高温'].map(v=><span key={v} role="columnheader">{v}</span>)}</div>
        {days.slice(1).map(({date,weather},i)=>{
          const [Icon,label] = weatherLook(weather?.code)
          return <div className="week-row" key={date} role="row">
            <div role="cell"><b>{i===0?'明天':weekday.format(new Date(date))}</b><time dateTime={date}>{date.slice(5).replace('-','/')}</time></div>
            <span className="week-condition" role="cell">{weather ? <><Icon size={16}/>{label}</> : '暂无'}</span>
            <span role="cell">{precipitation(weather)}</span>
            <span className="week-temps" role="cell">{weather ? temperatures(weather) : '—'}</span>
          </div>
        })}
      </div>
    </>}
    <small className="cal-source">天气数据 · <button onClick={()=>call('weather-source')}>Open-Meteo</button></small>
  </section>
}

function Forecast({ city, date, call, choose, openWeek }) {
  const [result,update] = useState(null)
  const [retry,refresh] = useState(0)
  const key = [city?.lat,city?.lon,city?.zone,date,retry].join('/')
  useEffect(()=>{
    if (!city) return
    let live=true
    const timer=setTimeout(async()=>{
      try {
        const data=await call('weather-day', date)
        if (live) update({ key, data })
      } catch { if (live) update({key, data:null}) }
    },150)
    return ()=>{live=false;clearTimeout(timer)}
  },[key,call])
  const done = result?.key === key
  const data = done && result.data
  const [Icon,label]=weatherLook(data?.code)
  return <section className="cal-weather" aria-label="天气">
    <div className="cal-weather-head"><strong>{data?.kind || '天气'}</strong>
      <button onClick={choose}><MapPin size={14}/>{city?.name || '选择城市'}<ChevronRight size={13}/></button></div>
    <div aria-live="polite">
      {!city ? <p>选择城市后即可查看当天的天气。</p> : !done ? <p>正在查询天气…</p> : !data ? <p>天气查询失败。 <button onClick={()=>refresh(retry+1)}>重试</button></p> :
        data.message ? <p>{data.message}</p> :
        <><div className="cal-reading"><Icon size={26}/><b>{label}</b><strong>{Math.round(data.min)}° – {Math.round(data.max)}°C</strong></div>
        <small>{Number.isFinite(data.probability) ? '降水概率 '+Math.round(data.probability)+'%' : Number.isFinite(data.rain) ? '降水量 '+data.rain+' mm' : ''}</small></>}
    </div>
    <div className="cal-weather-foot">{city && <button className="week-link" onClick={openWeek}>未来 7 天<ChevronRight size={14}/></button>}
    <small className="cal-source">天气数据 · <button onClick={()=>call('weather-source')}>Open-Meteo</button></small></div>
  </section>
}

export default function CalendarPanel({now,city,call}) {
  const [date,select]=useState(()=>new Date(now.getFullYear(),now.getMonth(),now.getDate(),12))
  const [page, setPage] = useState('calendar')
  const year=date.getFullYear(), month=date.getMonth()
  const selected=dateKey(date), today=dateKey(now)
  const offset=(new Date(year,month,1).getDay()+6)%7
  function shift(delta) {
    const last=new Date(year,month+delta+1,0).getDate()
    select(new Date(year,month+delta,Math.min(date.getDate(),last),12))
  }
  return <div className="panel-content cal-content">
    {page === 'week' && city ? <WeekForecast city={city} now={now} call={call} onBack={()=>setPage('calendar')}/> :
      page === 'city' ? <CitySearch call={call} onBack={()=>setPage('calendar')}/> : <>
      <div className="cal-header"><h1>日历</h1><button className="cal-today" onClick={()=>select(new Date(now))}>今天</button>
        <button aria-label="关闭日历" onClick={()=>call('dismiss')}><X size={16}/></button></div>
      <div className="cal-nav"><label title="跳转到指定日期">{year} 年 {month+1} 月
        <input aria-label="跳转日期" type="date" value={selected} onClick={e=>e.currentTarget.showPicker?.()} onChange={e=>{
          const v=e.target.value;if (/^\d{4}-\d{2}-\d{2}$/.test(v)) select(new Date(v+'T12:00:00'))
        }}/></label>
        <button aria-label="上月" onClick={()=>shift(-1)}><ChevronLeft size={17}/></button>
        <button aria-label="下月" onClick={()=>shift(1)}><ChevronRight size={17}/></button></div>
      <div className="cal-grid">{Array.from('一二三四五六日',s=><span key={s}>{s}</span>)}
        {Array.from({length:42},(_,i)=>{
          const day=new Date(year,month,i-offset+1,12), id=dateKey(day)
          return <button key={id} aria-label={id} aria-pressed={id===selected} aria-current={id===today?'date':undefined}
            className={day.getMonth()!==month?'outside':''} onClick={()=>select(day)}>{day.getDate()}</button>
        })}
      </div>
      <div className="cal-detail"><strong>{fullDate.format(date)}</strong><small>农历{lunarDate(date)}</small></div>
      <Forecast city={city} date={selected} call={call} choose={()=>setPage('city')} openWeek={()=>setPage('week')}/>
    </>}
  </div>
}
