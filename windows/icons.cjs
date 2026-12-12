const fs = require('node:fs')
const path = require('node:path')
const { channel } = require('./devices.cjs')
const limit = 5 * 1024 * 1024
const entries = new Map()
const inflight = new Map()
const worker = channel(path.join(__dirname,'native','Icons.exe'),[],{idleMs: 8000})
let used=0
const watched=new Map()
function observe(items,refresh){
  const files=new Set(items.flatMap(item=>[item.path,item.target,item.icon]).filter(value=>value&&path.isAbsolute(value)))
  for(const [name,watch] of watched)if(!files.has(name)){watch.close();watched.delete(name)}
  for(const file of files)if(!watched.has(file)){
    try{
      const watcher=fs.watch(file,{persistent:false},()=>{
        watcher.close()
        watched.delete(file)
        for(const [key,entry] of entries)if(entry.files.includes(file)){
          entries.delete(key)
          used-=entry.cost
        }
        refresh()
      })
      watcher.on('error',()=>{watcher.close();watched.delete(file)})
      watched.set(file,watcher)
    }catch{}
  }
}

function resolve(entry, prefs, dpi) {
  const custom = entry.icon ? path.isAbsolute(entry.icon) ? entry.icon :
    path.join(__dirname,'personal-icons',path.basename(entry.icon)) : ''
  const request = {path:entry.path,target:entry.target||'',custom,appId:entry.appId||entry.aumid||'',
    hwnd:String(entry.wins?.[0]?.hwnd||0),size:prefs.size,dpi,zoom:prefs.zoom}
  if(custom && path.extname(custom).toLowerCase()==='.svg'){
    return fs.promises.readFile(custom).then(data=>({source:'SVG',vector:data.toString('base64'),
      required:Math.ceil(prefs.size*dpi*prefs.zoom),path:entry.path,identity:entry.target||entry.path,coverage:'vector'}))
      .catch(()=>resolve({...entry,icon:''},prefs,dpi))
  }
  const key = JSON.stringify(request)
  const old=entries.get(key)
  if(old){
    entries.delete(key)
    used-=old.cost
    if(old.expires>Date.now()){
      used+=old.cost
      entries.set(key,old)
      return Promise.resolve({...old.result,cacheHit:true})
    }
  }
  if(inflight.has(key)) return inflight.get(key)
  const work=worker.ask(key,18000).then(response=>{
    const result=response||{error:'icon-service',path:entry.path}
    if(!result.png)return result
    const cost=result.png.length*2+result.decoded[0]*result.decoded[1]*4
    while(entries.size && used+cost>limit){
      const first=entries.keys().next().value
      used-=entries.get(first).cost
      entries.delete(first)
    }
    if(cost<=limit){
      entries.set(key,{files:[entry.path,entry.target,entry.icon],cost,expires:Date.now()+60000,result})
      used+=cost
    }
    return result
  }).finally(()=>inflight.delete(key))
  inflight.set(key,work)
  return work
}
function invalidate(){
  entries.clear()
  used=0
}
async function diagnostics(items,prefs,dpi,output,app,nativeImage){
  const width=240,stride=108
  const sheet=Buffer.alloc(width*stride*items.length*4)
  for(let y=0;y<stride*items.length;y++) for(let x=0;x<width;x++){
    const shade=((x>>3)^(y>>3))&1?211:236
    sheet.writeUInt32LE(0xff000000+shade*0x10101,(y*width+x)*4)
  }
  function cell(image,row,column){
    if(!image||image.isEmpty())return
    const {width:w,height:h}=image.getSize()
    const edge=Math.min(100,Math.ceil(prefs.size*prefs.zoom*dpi))
    const scaled=image.resize({width:Math.round(edge*w/Math.max(w,h)),quality:'best'})
    const {width:sw,height:sh}=scaled.getSize()
    const data=scaled.toBitmap()
    for(let y=0;y<sh;y++)for(let x=0;x<sw;x++){
      const i=(y*sw+x)*4
      const j=((row*stride+y+Math.floor((stride-sh)/2))*width+column*120+x+Math.floor((120-sw)/2))*4
      for(let c=0;c<3;c++)sheet[j+c]=Math.min(255,data[i+c]+Math.round(sheet[j+c]*(1-data[i+3]/255)))
    }
  }
  const rows=[], previous=new Map()
  for(const [i,item] of items.entries()){
    const {png,...detail}=await resolve(item,prefs,dpi)
    let old
    try{old=await app.getFileIcon(item.path,{size:'large'})}catch{}
    if(old && !old.isEmpty()){
      const key=old.toPNG().toString('base64')
      if(previous.has(key))detail.samePreviousAs=previous.get(key)
      else previous.set(key,i+1)
    }
    detail.requestedPhysicalSize=Math.ceil(prefs.size*dpi*prefs.zoom)
    detail.displayPhysicalSize=prefs.size*dpi
    cell(old,i,0)
    if(png)cell(nativeImage.createFromBuffer(Buffer.from(png,'base64')),i,1)
    const cached=await resolve(item,prefs,dpi)
    rows.push({name:item.name,previous:old?.getSize(),...detail,cacheRepeat:cached.cacheHit})
  }
  fs.writeFileSync(path.join(output,'icons.json'),JSON.stringify(rows,null,2))
  if(items.length)fs.writeFileSync(path.join(output,'icons.png'),nativeImage.createFromBitmap(sheet,{width,height:stride*items.length}).toPNG())
}
module.exports={resolve,diagnostics,observe,invalidate,stop:()=>{for(const watcher of watched.values())watcher.close();worker.stop()}}
