const two = number => String(number).padStart(2,'0')

export function formatDate(date,format){
  const year=date.getFullYear(),month=date.getMonth()+1,day=date.getDate()
  switch(format){
    case 'none': return ''
    case 'long': return year+'年'+month+'月'+day+'日'
    case 'iso': return [year,two(month),two(day)].join('-')
    case 'slash': return [year,two(month),two(day)].join('/')
    case 'md': return two(month)+'/'+two(day)
    default: return month+'月'+day+'日'
  }
}

export function formatClock(now,{dateFormat,timeFormat,showWeekday=true,showSeconds=false}={}){
  const date=formatDate(now,dateFormat)
  const weekday=showWeekday?'周'+'日一二三四五六'[now.getDay()]:''
  const hour=now.getHours(),twelve=timeFormat==='12'
  const prefix=twelve?(hour<12?'上午 ':'下午 '):''
  const parts=[twelve?hour%12||12:two(hour),two(now.getMinutes())]
  if(showSeconds)parts.push(two(now.getSeconds()))
  return {date:[date,weekday].filter(Boolean).join(' '),time:prefix+parts.join(':')}
}
