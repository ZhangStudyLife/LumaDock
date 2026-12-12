// Controlled slider trace for the D3D probe. Uses the original springs and
// std140 Lens buffer layout, not screenshots or OS pointer input.
import { PRESS, pressedLens, stepSpring, saturate } from '../frontend/src/components/liquid-glass/controls/glass/physics.ts'
import { writeFileSync } from 'node:fs'
const frames = []
const press = {x:0,v:0}, value={x:0,v:0}
let stretch=0
const unit=8/32
const length=(372-160*unit)/unit
for(let i=0;i<120;i++){
  const target=i<10?0:i<70?(i-10)/60:1
  stepSpring(value,target,30,1,1/60)
  stepSpring(press,i>=10 && i<78 ? 1:0,PRESS.omega,PRESS.zeta,1/60)
  stretch+=(Math.min(.04,Math.max(-.04,value.v*length*3e-5*3))-stretch)*.3
  const p=saturate(press.x)
  const lens=pressedLens(press.x,{w:132,h:68},{w:245,h:120},1)
  const inset=lens.hx*(1-.44*p)
  const x=80+Math.min(length-inset,Math.max(inset,value.x*length-22*p))
  const u=[
    372,512,unit,0, x,360,1+Math.abs(stretch),1-Math.abs(stretch)*.45,
    lens.hx,lens.hy,lens.radius,lens.bevel,lens.refract,0,stretch*-60,0,
    lens.mag,lens.disp,lens.blurCenter,lens.blurEdge, Math.log2(unit/2.27),0,0,0,
    222/255,223/255,226/255,lens.topRefl,1,1,1,0,233/255,235/255,239/255,lens.frost,
    lens.inner,0,-.7071,-.7071,p,1/unit,lens.rim,lens.caustic,0,0,80,p*.18,
    1,0,lens.shadowSoftness,lens.shadowOffset,lens.shadowOpacity,0,0,0
  ]
  if(u.length!==56 || !u.every(Number.isFinite))throw Error('invalid lens block')
  frames.push('{'+u.map(n=>n.toFixed(8)+'f').join(',')+'}')
}
writeFileSync('lens-trace.h','const float trace[120][56]={\n'+frames.join(',\n')+'\n};\n')
