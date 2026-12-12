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
# Build an in-application pass for the capture-only diagnostic.
# It independently validates the texture and constant bindings used by the lens.
file=Path('control.hlsl')
s=file.read_text()
prefix=re.search(r'float2 (\w+_)uSize : packoffset',s)[1]
cut=s.index('SPIRV_Cross_Output main(')
Path('inspect.hlsl').write_text(s[:cut]+"""
float4 main(float4 position:SV_Position,float2 uv:TEXCOORD0):SV_Target{
    float4 a=uBack.Load(int3(position.xy,0));
    float4 b=uFront.Load(int3(position.xy,0));
    if(position.y<8)return float4(uv,1,1);
    if(position.y<16)return float4(UuUnit,UuSize.x/500,UuSize.y/500,1);
    if(position.y<24)return uBack.Sample(_uBack_sampler,float2(uv.x,1-uv.y));
    return b+a*(1-b.a);
}
""".replace("Uu",prefix+"u"))
# The fullscreen VS emits SV_Position in register zero. Do not assume the
# GLSL-derived pixel signature (TEXCOORD0 only) has a matching register.
s=s.replace('SPIRV_Cross_Output main(SPIRV_Cross_Input stage_input)','SPIRV_Cross_Output main(float4 pos : SV_Position)')
s=s.replace('vUv = stage_input.vUv;',f'vUv = float2(pos.x/{prefix}uSize.x,1.0-pos.y/{prefix}uSize.y);')
assert 'stage_input.vUv' not in s
file.write_text(s)
