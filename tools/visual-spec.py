"""Generate the native interface directly from the controlled React sources."""
from pathlib import Path
import re,json,subprocess
src=Path('frontend/src')
root=src/'components/liquid-glass/controls'
spec={}
def value(name,source,pattern):
    found=re.search(pattern,source)
    if not found: raise ValueError('Missing visual rule '+name)
    spec[name]=float(found.group(1))
def css(name,file,selector,field):
    raw=(src/file).read_text()
    rule=re.search(re.escape(selector)+r'\s*\{([^}]+)\}',raw).group(1)
    value(name,rule,re.escape(field)+r'\s*:\s*([\d.]+)px')
css('cardRadius','hardware.css','.hw-card','border-radius')
css('cardGap','hardware.css','.hw-screens','gap')
css('audioRow','hardware.css','.hw-output','min-height')
css('wifiRadius','connections.css','.connections .conn-rows','border-radius')
css('wifiRow','connections.css','.connections .conn-row','min-height')
css('panelInset','finder.css','.panel-content','padding')
css('panelGap','finder.css','.panel-content','gap')
css('headingSize','finder.css','.quick h1','font-size')
css('headingButton','finder.css','.quick footer button','width')
css('dockInset','base.css','.shelf.bottom','bottom')
slider=(root/'RangeSlider.tsx').read_text()
physics=(root/'glass/physics.ts').read_text()
for field in ['TRACK','PRESS_LEAD','motionStretch','motionSmoothing']:
    value(field,slider,field+r'\s*=\s*([\d.]+)')
for group in ['LENS','REST']:
    for field in ['w','h']:
        value(group+field,slider,group+r' = \{[^}]*'+field+r': ([\d.]+)')
for key in ['omega','zeta']:
    value('press'+key,physics,r'const PRESS = \{[^}]*'+key+r': ([\d.]+)')
for key,v in re.findall(r'(\w+): ([\d.]+),',physics.split('export const sliderOptics: GlassOptics = {')[1].split('}')[0]):
    spec[key]=float(v)
base=(src/'base.css').read_text()
value('easeSeconds',base,r'transform ([\d.]+)s cubic-bezier')
value('bounceSeconds',base,r'bounce ([\d.]+)s')
for n,c in enumerate(re.search(r'transform [\d.]+s cubic-bezier\(([^)]+)',base).group(1).split(',')):
    spec['ease'+str(n)]=float(c)
for name,file in [('bar','Finder.jsx'),('dock','main.jsx')]:
    text=(src/file).read_text()
    for theme,color in re.findall(r"(\w+): 'bg-\[#(\w{6})\]'",text):
        spec[name+theme]=int(color,16)
for name,file in [('panel','finder.css'),('hardware','hardware.css'),('wifi','connections.css'),('dock','base.css')]:
    spec[name+'CSS']=(src/file).read_text()
card=(root.parent/'glass-card.tsx').read_text()
value("cardLight",card,r'light: ([0-9.]+)')
value("cardShine",card,r'shadow: ([0-9.]+)')
original=subprocess.check_output(['git','show','3520caddaf2f958fad52d388becba942b7446d67:connections.cjs'],text=True)
spec['messages']=dict(re.findall(r"^\s*'?([\w-]+)'?: '([^']+)',",original,re.M))
for name,reason in re.findall(r"^\s*'([\w-]+)': '([^']+)',",Path('windows/hardware.cjs').read_text(),re.M):
    spec['messages'].setdefault(name,reason)
spec['svg']=json.loads(Path('app/icons.json').read_text())
spec['layout']=json.loads(Path('bar-layout.json').read_text())
spec['bar']=json.loads(Path('bar-style.json').read_text())
Path('visual.json').write_text(json.dumps(spec,ensure_ascii=False))
header=['#pragma once','namespace design {']
for k,v in spec.items():
    if type(v)==float: header.append('constexpr float %s=%.9ff;'%(k,v))
    if type(v)==int: header.append('constexpr unsigned %s=0x%x;'%(k,v))
Path('design.h').write_text('\n'.join(header+['}']))
