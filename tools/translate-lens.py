"""Validate the pinned shader interfaces and translate them for the Windows probe."""
import re
from pathlib import Path
from subprocess import run

root = Path('frontend/src/components/liquid-glass')
for name, file in [('control','controls/glass/runtime.ts'),('card','engine.ts')]:
    source = (root/file).read_text(encoding='utf8')
    glsl = source.split('const FRAGMENT = '+chr(96))[1].split(chr(96))[0].replace('#version 300 es','#version 450')
    if name=='card':
        fields = re.findall(r'^uniform (?!sampler).*?;',glsl,re.M)
        glsl = re.sub(r'^uniform (?!sampler).*?;', '', glsl,flags=re.M)
        block = '\n'.join(field[8:] for field in fields)
        glsl = glsl.replace('#version 450','#version 450\nlayout(std140) uniform Card {\n'+block+'\n};')
    Path(name+'.frag').write_text(glsl)
    run(['glslangValidator','-V','--auto-map-bindings','--auto-map-locations',name+'.frag','-o',name+'.spv'],check=True)
    run(['spirv-cross',name+'.spv','--hlsl','--shader-model','50','--output',name+'.hlsl'],check=True)
    run(['glslangValidator','-V','-D','-S','frag','-e','main',name+'.hlsl','-o',name+'.check'],check=True)
    if name=='control':
        hlsl=Path('control.hlsl').read_text()
        for binding in ['Lens : register(b0)','uBack : register(t1)','uFront : register(t2)','uShOp : packoffset(c13)']:
            assert binding in hlsl,binding
