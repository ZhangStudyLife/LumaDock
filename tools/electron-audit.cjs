// Only this process's own surfaces, with isolated profile, system commands blocked.
const fs = require('node:fs')
const path = require('node:path')
const wait = ms => new Promise(resolve => setTimeout(resolve, ms))
module.exports = async function run({ app, dock, topbar, hardware, devices, showQuick, closeQuick, preferences, getQuick, getSettings }) {
  const out = app.getPath('userData')
  const save = (file,data) => fs.writeFileSync(path.join(out,file),JSON.stringify(data))
  const phase = name => fs.writeFileSync(path.join(out,'phase'),name)
  const frames = []
  async function capture(name, win) {
    let picture
    if (win.webContents.isOffscreen()) {
      win.webContents.invalidate()
      await wait(180)
    }
    try {
      picture = win.auditFrame || await win.webContents.capturePage(undefined,{stayHidden:true,stayAwake:true})
      if (picture.isEmpty()) throw Error('Empty surface '+name)
    } catch (error) {
      frames.push({name,visible:win.isVisible(),bounds:win.getBounds(),error:String(error)})
      return
    }
    fs.writeFileSync(path.join(out,name+'.png'),picture.toPNG())
    frames.push({name,visible:win.isVisible(),bounds:win.getBounds(),pixels:picture.getSize()})
  }
  const deadline=setTimeout(()=>app.quit(),105000)
  try {
    phase('warm')
    await wait(5500)
    await capture('dock',dock)
    await capture('finder',topbar)
    save('gpu.json',{features:app.getGPUFeatureStatus(),versions:process.versions})
    phase('idle')
    await wait(16000)
    for(const mode of ['brightness','volume','controls','settings']){
      phase(mode)
      if(mode==='settings') preferences()
      else showQuick({mode,x:250})
      await wait(6500)
      const win=mode==='settings'?getSettings():getQuick()
      await capture(mode,win)
      if(mode==='volume'||mode==='brightness') {
        save(mode+'.json',{...hardware.state[mode],volume:devices.state.volume,muted:devices.state.muted})
      }
      if(mode==='settings') win.close()
      else closeQuick()
      await wait(1000)
    }
    phase('recovery')
    await wait(9500)
    save('result.json',frames)
  } finally {
    clearTimeout(deadline)
    app.quit()
  }
}
