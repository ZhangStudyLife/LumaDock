struct Vertex {float4 p:SV_Position;float2 uv:TEXCOORD0;};
Vertex main(uint i:SV_VertexID) {
    Vertex v;
    float2 uv=float2((i<<1)&2,i&2);
    v.p=float4(uv*float2(2,-2)+float2(-1,1),0,1);
    v.uv=float2(uv.x,1-uv.y);
    return v;
}
