import {useState,useEffect} from 'react'
export default function useStatus(seconds=false){
 const [now,time]=useState(new Date()),[power,set]=useState(null)
 useEffect(()=>{
   const interval=seconds?1000:60000
   let timer
   function tick(){
     clearTimeout(timer)
     const current=new Date()
     time(current)
     timer=setTimeout(tick,interval-current.getTime()%interval+5)
   }
   tick()
   document.addEventListener('visibilitychange',tick)
   return ()=>{clearTimeout(timer);document.removeEventListener('visibilitychange',tick)}
 },[seconds])
 useEffect(()=>{
   let b,done=false
   const read=()=>set({value:Math.round(b.level*100),charging:b.charging})
   navigator.getBattery?.().then(v=>{if(done)return;b=v;read();b.onlevelchange=b.onchargingchange=read}).catch(()=>{})
   return()=>{done=true;if(b)b.onlevelchange=b.onchargingchange=null}
 },[])
 return {now,power}
}
