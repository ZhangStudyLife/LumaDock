import React from 'react'
import {AppWindow,Settings2} from 'lucide-react'
import {Brand,hasBrand} from './brands'
import './dock-icons.css'

export const dockPacks=[['original','应用原图'],['aurora','流光渐变'],['porcelain','白瓷彩印'],['night','暗夜霓虹'],['mono','墨色圆章']]
const colors=[
 [/explorer|访达|资源管理器/i,'#ffcf5c','#e97812','#e58916','#ffbe4e'],
 [/msedge|microsoft edge/i,'#37e9bd','#0758d7','#008ab8','#48e4cb'],
 [/dingtalk|钉钉/i,'#52c5ff','#1550ee','#1477e7','#72baff'],
 [/^qq$|[/\\]qq\.exe$/i,'#627696','#0e162d','#26364a','#ffffff'],
 [/bili|哔哩/i,'#ff9bbd','#ee3477','#ed4f87','#ff83ae'],
 [/douyin|抖音|tiktok/i,'#32324e','#09091b','#171832','#66f5ed'],
 [/wechat|weixin|微信/i,'#68e87f','#00a458','#0caa57','#61eda0'],
 [/music|音乐|网易云/i,'#ff9374','#d72141','#d32b51','#ff7c8b'],
 [/calendar/i,'#ff9681','#e72c48','#eb4158','#ff858d'],
 [/github|terminal/i,'#766fbc','#28204f','#44396b','#c6aaff']
]
function palette(item){
 const match=colors.find(([re])=>re.test(item.name)||re.test(item.path)||re.test(item.key))
 const [,a,b,c,d]=match||[null,'#82bfff','#5150da','#435dd4','#9bbaff']
 return {'--start':a,'--end':b,'--ink':c,'--neon':d}
}
export default function DockIcon({item,pack,children}){
 const {name='',path='',icon,key}=item
 const original=icon?<img alt="" draggable={false} src={icon}/>:<AppWindow size="74%"/>
 if(!pack||pack==='original')return children||(!icon&&hasBrand(name,path)?<Brand name={name} path={path}/>:original)
 const branded=!key&&hasBrand(name,path)
 return <span aria-hidden="true" className={'tile tile-'+pack+(key==='calendar'?' tile-date':'')} style={palette(item)}>
   {key==='settings'?<Settings2/>:key==='calendar'?children:branded?<Brand name={name} path={path}/>:original}
 </span>
}
