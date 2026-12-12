// Cost of a resident D3D11 context, DComp swap chain, DWrite layout and a
// two-input animated optical pass. No input injection, windows or screen capture.
#include <windows.h>
#include <dcomp.h>
#include <d3d11.h>
#include <d3dcompiler.h>
#include <dwrite.h>
#include <dxgi1_2.h>
#include <wrl/client.h>
#include <filesystem>
#include <fstream>
#include <vector>
#include <string>
using Microsoft::WRL::ComPtr;
namespace fs = std::filesystem;
void check(HRESULT result){ if(FAILED(result)) throw result; }
#include "control.h"
#include "lens-trace.h"
const char shader[]=R"(
struct Vertex {float4 p:SV_Position;float2 uv:TEXCOORD0;};
Vertex vs(uint i:SV_VertexID) {
    Vertex v;
    float2 uv=float2((i<<1)&2,i&2);
    v.p=float4(uv*float2(2,-2)+float2(-1,1),0,1);
    v.uv=float2(uv.x,1-uv.y);
    return v;
})";
int main()try{
    auto root=fs::temp_directory_path()/("luma-audit-"+std::to_string(GetCurrentProcessId()));
    if(!fs::create_directory(root)) return 2;
    auto phase=[&](const char *s){ std::ofstream(root/"phase")<<s; };
    phase("startup");
    ComPtr<ID3D11Device> dev;
    ComPtr<ID3D11DeviceContext> ctx;
    D3D_FEATURE_LEVEL level;
    check(D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_HARDWARE,nullptr,D3D11_CREATE_DEVICE_BGRA_SUPPORT,nullptr,0,D3D11_SDK_VERSION,&dev,&level,&ctx));
    ComPtr<IDXGIDevice> dx; check(dev.As(&dx));
    ComPtr<IDXGIAdapter> adapter; check(dx->GetAdapter(&adapter));
    ComPtr<IDXGIFactory2> factory; check(adapter->GetParent(IID_PPV_ARGS(&factory)));
    ComPtr<IDCompositionDevice> comp;check(DCompositionCreateDevice(dx.Get(),IID_PPV_ARGS(&comp)));
    ComPtr<IDCompositionVisual> visual;check(comp->CreateVisual(&visual));
    DXGI_SWAP_CHAIN_DESC1 d={};d.Width=372;d.Height=512;d.Format=DXGI_FORMAT_B8G8R8A8_UNORM;d.BufferCount=2;
    d.BufferUsage=DXGI_USAGE_RENDER_TARGET_OUTPUT;d.SampleDesc.Count=1;
    d.SwapEffect=DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;d.AlphaMode=DXGI_ALPHA_MODE_PREMULTIPLIED;
    ComPtr<IDXGISwapChain1> swap;check(factory->CreateSwapChainForComposition(dev.Get(),&d,nullptr,&swap));
    check(visual->SetContent(swap.Get()));check(comp->Commit());
    ComPtr<IDWriteFactory> write;
    check(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED,__uuidof(IDWriteFactory),reinterpret_cast<IUnknown**>(write.GetAddressOf())));
    ComPtr<IDWriteTextFormat> format;
    check(write->CreateTextFormat(L"Microsoft YaHei UI",nullptr,DWRITE_FONT_WEIGHT_SEMI_BOLD,DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STRETCH_NORMAL,14,L"zh-CN",&format));
    ComPtr<IDWriteTextLayout> layout;check(write->CreateTextLayout(L"显示器亮度",5,format.Get(),340,35,&layout));
    DWRITE_TEXT_METRICS metrics;check(layout->GetMetrics(&metrics));
    ComPtr<ID3D11Texture2D> target;check(swap->GetBuffer(0,IID_PPV_ARGS(&target)));
    ComPtr<ID3D11RenderTargetView> output;check(dev->CreateRenderTargetView(target.Get(),nullptr,&output));
    ComPtr<ID3DBlob> vs;
    check(D3DCompile(shader,sizeof(shader)-1,nullptr,nullptr,nullptr,"vs","vs_5_0",0,0,&vs,nullptr));
    ComPtr<ID3D11VertexShader> vertex;ComPtr<ID3D11PixelShader> pixel;
    check(dev->CreateVertexShader(vs->GetBufferPointer(),vs->GetBufferSize(),nullptr,&vertex));
    check(dev->CreatePixelShader(control,sizeof(control),nullptr,&pixel));
    D3D11_TEXTURE2D_DESC td={};td.Width=372;td.Height=512;td.MipLevels=td.ArraySize=td.SampleDesc.Count=1;
    td.Format=d.Format;td.BindFlags=D3D11_BIND_SHADER_RESOURCE;
    ComPtr<ID3D11ShaderResourceView> inputs[2];
    for(UINT i=0;i<2;i++){
        std::vector<UINT> data(372*512);
        for(UINT n=0;n<data.size();n++)data[n]=i?0:(abs(int(n/372)-422)<4?(n%372<186?0xff2676ed:0xffc6c5c9):0xffdedfe2);
        D3D11_SUBRESOURCE_DATA init={data.data(),372*4,0};
        ComPtr<ID3D11Texture2D> image;check(dev->CreateTexture2D(&td,&init,&image));
        check(dev->CreateShaderResourceView(image.Get(),nullptr,&inputs[i]));ctx->PSSetShaderResources(i+1,1,inputs[i].GetAddressOf());
    }
    D3D11_SAMPLER_DESC sd={};sd.Filter=D3D11_FILTER_MIN_MAG_MIP_LINEAR;sd.AddressU=sd.AddressV=sd.AddressW=D3D11_TEXTURE_ADDRESS_CLAMP;sd.MaxLOD=1;sd.ComparisonFunc=D3D11_COMPARISON_NEVER;
    ComPtr<ID3D11SamplerState> sampler;check(dev->CreateSamplerState(&sd,&sampler));for(UINT slot: {1u,2u})ctx->PSSetSamplers(slot,1,sampler.GetAddressOf());
    D3D11_BUFFER_DESC bd={};bd.ByteWidth=sizeof(trace[0]);bd.BindFlags=D3D11_BIND_CONSTANT_BUFFER;
    ComPtr<ID3D11Buffer> buffer;check(dev->CreateBuffer(&bd,nullptr,&buffer));ctx->PSSetConstantBuffers(0,1,buffer.GetAddressOf());
    D3D11_VIEWPORT vp={0,0,372,512,0,1};ctx->RSSetViewports(1,&vp);
    ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ctx->VSSetShader(vertex.Get(),nullptr,0);ctx->PSSetShader(pixel.Get(),nullptr,0);
    ComPtr<ID3D11Texture2D> sample;
    td.Usage=D3D11_USAGE_STAGING;td.BindFlags=0;td.CPUAccessFlags=D3D11_CPU_ACCESS_READ;
    check(dev->CreateTexture2D(&td,nullptr,&sample));
    unsigned hashes[2]={};
    auto draw=[&](int i){
        const auto& u=trace[i%120];
        ctx->UpdateSubresource(buffer.Get(),0,nullptr,u,0,0);
        ctx->OMSetRenderTargets(1,output.GetAddressOf(),nullptr);
        ctx->Draw(3,0);
        if(i==0 || i==40){
            ctx->CopyResource(sample.Get(),target.Get());
            D3D11_MAPPED_SUBRESOURCE m{};
            check(ctx->Map(sample.Get(),0,D3D11_MAP_READ,0,&m));
            auto& hash=hashes[i==40];
            for(UINT y=0;y<512;y++){
                auto pixels=(const BYTE*)m.pData+y*m.RowPitch;
                for(UINT n=0;n<372*4;n++) hash=(hash^pixels[n])*16777619u;
            }
            ctx->Unmap(sample.Get(),0);
        }
        check(swap->Present(0,0));
    };
    draw(0);phase("idle");Sleep(12000);
    phase("motion");
    for(int i=0;i<600;i++){draw(i);Sleep(16);}
    ctx->Flush();
    if(hashes[0]==hashes[1])return 3;
    std::ofstream(root/"result.json")<<"{\"feature\":"<<level<<",\"layoutWidth\":"<<metrics.width<<",\"rest\":"<<hashes[0]<<",\"held\":"<<hashes[1]<<",\"draws\":601}";
    return 0;
}catch(HRESULT result){return result;}
