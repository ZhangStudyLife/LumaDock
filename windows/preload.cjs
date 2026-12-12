const { contextBridge, ipcRenderer, webUtils } = require('electron')

contextBridge.exposeInMainWorld('dock', {
  call: (...args) => ipcRenderer.invoke('dock', ...args),
  listen: fn => ipcRenderer.on('state', (_, data) => fn(data)),
  onVolumeFeedback: fn => { ipcRenderer.on('volume-feedback', (_, volume) => fn(volume)) },
  drop: files => ipcRenderer.invoke('dock', 'drop', files.map(f => webUtils.getPathForFile(f))),
})

// Forward only changes to the active region. Windows may continue forwarding
// mouse moves to an otherwise click-through Electron window.
if (location.hash === '#dock' || location.hash === '#finder') {
  let last = '', geo
  ipcRenderer.on('state', (_,state)=>{ geo=state.geo })
  function signal(e){
    if(!geo)return
    const d=geo.side?e.clientX:e.clientY
    const axis=geo.side?e.clientY:e.clientX
    const breadth=geo.side?innerWidth:innerHeight
    const depth=Math.min(d,breadth-d)
    const along=Math.abs(axis-(geo.side?innerHeight:innerWidth)/2)
    const edge=depth<0?0:depth<=3?1:depth<=geo.edge?2:depth<=geo.depth?3:4
    const state=location.hash==='#finder'?(e.clientY<2?'edge':'bar'):String(edge)+':'+Number(along<=geo.span/2+2)
    if(state!==last){last=state;ipcRenderer.send('luma-region')}
  }
  window.addEventListener('mousemove',signal,{passive:true})
  window.addEventListener('mouseleave',()=>{last='';ipcRenderer.send('luma-region')})
}
