"""Assemble the fixed upstream runtime without modifying its branch or a user installation."""
import hashlib, io, json, re, shutil, subprocess, sys, zipfile
from pathlib import Path
BASE='3520caddaf2f958fad52d388becba942b7446d67'
stage=Path(sys.argv[1]).resolve()
stage.mkdir(parents=True,exist_ok=False)
baseline='--baseline' in sys.argv
with zipfile.ZipFile(io.BytesIO(subprocess.check_output(['git','archive','--format=zip',BASE]))) as archive:
    archive.extractall(stage)
if not baseline:
    shutil.copytree('windows',stage,dirs_exist_ok=True)
    for source in (stage/'src').rglob('*'):
        if source.is_file():
            current=Path('frontend')/source.relative_to(stage)
            relative=source.relative_to(stage/'src').as_posix()
            exceptions=json.loads(Path('tools/ui-deltas.json').read_text(encoding='utf8'))
            if source.read_bytes()!=current.read_bytes() and (relative not in exceptions or
                    hashlib.sha256(current.read_bytes().replace(b'\r\n',b'\n')).hexdigest()!=exceptions[relative]['sha256']):
                raise ValueError('Unexpected upstream UI change: '+str(current))
            shutil.copyfile(current,source)
    pkg=stage/'package.json'
    meta=json.loads(pkg.read_bytes())
    meta['version']=sys.argv[2]
    pkg.write_text(json.dumps(meta,ensure_ascii=False,indent=2),encoding='utf8')
# Same read-only instrument on the reference and candidate. Not an input simulator.
main=stage/'main.cjs'
s=main.read_text(encoding='utf8')
def replace(old,new):
    global s
    if s.count(old)!=1: raise ValueError(old)
    s=s.replace(old,new)
replace("const smoke = process.argv.includes('--smoke-test')","const audit = process.argv.includes('--audit-readonly')\nconst smoke = audit")
replace("  app.setPath('userData', fs.mkdtempSync(path.join(app.getPath('temp'), 'luma-test-')))","""  app.setPath('userData', fs.mkdtempSync(path.join(app.getPath('temp'), 'luma-audit-')))
  app.setPath('sessionData', app.getPath('userData'))
  fs.writeFileSync(path.join(app.getPath('userData'),'pid'),String(process.pid))""")
replace("    dialog.showErrorBox('Luma Dock', err.message)","    if (audit) log(err); else dialog.showErrorBox('Luma Dock', err.message)")
replace("      sandbox: true,", """      sandbox: true,
      offscreen: audit && process.argv.includes('--audit-render'),""")
replace('  if (!normal) win.setAlwaysOnTop',"""  if (audit) {
    const created=performance.now()
    win.webContents.once('did-finish-load',()=>{win.auditLoad=performance.now()-created})
    win.setAlwaysOnTop(false)
    win.setSkipTaskbar(true)
    win.setFocusable(false)
    win.setIgnoreMouseEvents(true)
    if (win.webContents.isOffscreen()) {
      win.webContents.on('paint',(_,dirty,image)=>{win.auditFrame=image})
    }
    const bounds = win.setBounds.bind(win)
    win.setBounds = r => bounds({...r,x:Math.max(...screen.getAllDisplays().map(d=>d.bounds.x+d.bounds.width))+64,y:0})
    win.setBounds(win.getBounds())
    const inactive = win.showInactive.bind(win)
    win.showInactive = () => {
      const r=win.getBounds()
      if (screen.getAllDisplays().every(d=>r.x>=d.bounds.x+d.bounds.width)) inactive()
    }
    win.show = win.showInactive
    win.focus = () => {}
  } else if (!normal) win.setAlwaysOnTop""")
replace("  const item = items.find(p => p.path === arg)","  if (audit && !['ready','dock-started','refresh','unpreview'].includes(cmd)) return false\n  const item = items.find(p => p.path === arg)")
replace("  tray = new Tray(","""  if (audit) {
    if (typeof observeDesktop==='undefined') poll()
    return require('./audit.cjs')({app,dock,topbar,hardware,devices,showQuick,closeQuick,preferences,
      getQuick:()=>quick,getSettings:()=>settings})
  }
  tray = new Tray(""")
s=s[:s.index("  if (smoke) {\n    require('./smoke.cjs')")] + s[s.index("\n}\n\napp.on('before-quit'"):]
main.write_text(s,encoding='utf8')
shutil.copyfile('tools/electron-audit.cjs',stage/'audit.cjs')
pack=stage/'scripts/pack.cjs'
extras="'audit.cjs'" if baseline else "'audit.cjs','icons.cjs','native/Icons.exe'"
pack.write_text(pack.read_text(encoding='utf8').replace("'smoke.cjs'",extras),encoding='utf8')
