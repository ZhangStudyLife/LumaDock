from pathlib import Path
import re
# HLSL textures and SV_Position have their origin at the upper left. The GL
# vertex convention is unchanged; invert only on reads at the API boundary.
for name in ('control','card'):
    file=Path(name+'.hlsl')
    text=file.read_text()
    if name=='card':
        field=re.search(r'float2 (\w+_uSize) : packoffset\(c0\)',text)[1]
        text=text.replace('gl_FragCoord = stage_input.gl_FragCoord;',f'gl_FragCoord = stage_input.gl_FragCoord; gl_FragCoord.y = {field}.y - gl_FragCoord.y;')
        assert 'uLight : packoffset(c32)' in text and 'uNearFade : packoffset(c84)' in text
    else:
        for key in ['stBack','stR','stG','stB','stFront']:
            text,n=re.subn(r'(_sampler, )'+key+r'([,)])',r'\1float2('+key+r'.x, 1.0 - '+key+r'.y)\2',text)
            assert n==1,(key,n)
    file.write_text(text)
