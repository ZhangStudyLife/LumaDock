#pragma once
#include "icons.hpp"
#include "design.h"
#include <d3d11.h>
#include <d2d1_3.h>
#include <d2d1_1helper.h>
#include <dcomp.h>
#include <dwrite.h>
#include <dxgi1_2.h>
#include <shlwapi.h>
#include <map>
#include <array>
#include "card.h"
#include "control.h"
#include "inspect.h"
#include "vert.h"
#pragma comment(lib, "d3d11.lib")
#pragma comment(lib, "d2d1.lib")
#pragma comment(lib, "dwrite.lib")
#pragma comment(lib, "dcomp.lib")
#pragma comment(lib, "dxgi.lib")
#pragma comment(lib, "shlwapi.lib")
namespace luma
{
inline void check(HRESULT hr)
{
    if (FAILED(hr))
        throw std::runtime_error("HRESULT " + std::to_string(hr));
}
struct Rect
{
    float x = 0, y = 0, w = 0, h = 0;
    bool has(float px, float py) const { return px >= x && px < x + w && py >= y && py < y + h; }
    D2D1_RECT_F bounds() const { return {x, y, x + w, y + h}; }
};
inline float sat(float v)
{
    return std::clamp(v, 0.f, 1.f);
}
inline float lerp(float a, float b, float t)
{
    return a + (b - a) * t;
}
// Analytical solution from controls/glass/physics.ts.
struct Spring
{
    float x = 0, v = 0;
    bool step(float target, float omega, float zeta, float dt)
    {
        float d = x - target;
        if (zeta > .9995f)
        {
            float b = v + omega * d, e = expf(-omega * dt);
            x = target + (d + b * dt) * e;
            v = (v - omega * b * dt) * e;
        }
        else
        {
            float wd = omega * sqrtf(1 - zeta * zeta), b = (v + zeta * omega * d) / wd;
            float e = expf(-zeta * omega * dt), c = cosf(wd * dt), s = sinf(wd * dt);
            x = target + (d * c + b * s) * e;
            v = e * wd * (b * c - d * s) - zeta * omega * (x - target);
        }
        if (fabsf(x - target) < .0005f && fabsf(v) < .005f)
        {
            x = target;
            v = 0;
            return false;
        }
        return true;
    }
};
struct Lens
{
    Spring position, press;
    float target = 0, stretch = 0;
    bool held = false, toggle = false, initialized = false;
    Rect track;
    bool step(float dt)
    {
        using namespace design;
        bool moving = position.step(target, toggle ? (held ? 40 : 15) : motionSmoothing,
                                    toggle && !held ? .7f : 1.f, dt);
        float speed = position.v * track.w / .25f;
        float deformation = toggle ? 0 : std::clamp(speed * 3e-5f * motionStretch, -.04f, .04f);
        stretch += (deformation - stretch) * std::min(1.f, dt * 18);
        bool pressing = press.step(held || (toggle && fabsf(position.x - target) > .08f) ? 1.f : 0.f,
                                   pressomega, presszeta, dt);
        return moving || pressing || fabsf(stretch) > .0001f;
    }
    void pack(float *u, float dpi) const
    {
        using namespace design;
        float p = std::clamp(press.x, -.12f, 1.15f), pc = sat(press.x), frost = 1 - pc;
        float unit = toggle ? track.h / 60 : track.h / TRACK;
        float k = toggle ? 51 * 1.55f / 120 : 1;
        float hx = lerp(toggle ? 81 : RESTw, toggle ? 81 * 1.55f : LENSw, p) / 2;
        float hy = lerp(toggle ? 51 : RESTh, toggle ? 51 * 1.55f : LENSh, p) / 2;
        float inset = hx * (1 - .44f * pc);
        float pos =
            toggle ? 45 + position.x * 56
                   : std::clamp(position.x * track.w / unit - PRESS_LEAD * pc, inset, track.w / unit - inset);
        u[2] = dpi * unit;
        u[4] = track.x / unit + pos;
        u[5] = (track.y + track.h * .5f) / unit;
        u[6] = 1 + fabsf(stretch);
        u[7] = 1 - fabsf(stretch) * .45f;
        u[8] = hx;
        u[9] = hy;
        u[10] = std::min(lerp(toggle ? 25.5f : RESTh * .5f, toggle ? 999 : cornerRadius, pc),
                         std::min(hx, hy) - 1);
        u[11] = std::max(lerp((toggle ? 51 : RESTh) * .42f, bevelWidth * k, pc), 2.f);
        u[12] = lerp(restRefraction * k, toggle ? 26 : refraction, pc) * lerp(.06f, 1, pc);
        u[14] = -60 * stretch;
        u[16] = magnification * pc;
        u[17] = dispersion * pc;
        u[18] = lerp(blurCenter, frostBlur, frost) * k;
        u[19] = lerp(blurEdge, frostBlur, frost) * k;
        u[20] = log2f(u[2] / 2.27f);
        u[24] = 222.f / 255;
        u[25] = 223.f / 255;
        u[26] = 226.f / 255;
        u[27] = topReflection * pc;
        u[28] = u[29] = u[30] = 1;
        u[32] = 233.f / 255;
        u[33] = 235.f / 255;
        u[34] = 239.f / 255;
        u[35] = frost;
        u[36] = innerShading * pc;
        u[38] = u[39] = -.7071f;
        u[40] = pc;
        u[41] = 1 / u[2];
        u[42] = rimIntensity * lerp(.04f, 1, pc);
        u[43] = causticStrength * pc;
        u[46] = 80;
        u[47] = pc * .18f;
        u[48] = 1;
        u[50] = shadowSoftness * k * lerp(.6f, 1, pc);
        u[51] = shadowOffset * k * lerp(.5f, 1, pc);
        u[52] = shadowOpacity * lerp(.55f, 1, pc) * pc;
    }
};
struct GPU
{
    ComPtr<ID3D11Device> dev;
    ComPtr<ID3D11DeviceContext> ctx;
    ComPtr<IDXGIFactory2> factory;
    ComPtr<IDCompositionDevice> comp;
    ComPtr<ID2D1DeviceContext5> dc;
    ComPtr<IDWriteFactory> writer;
    ComPtr<ID2D1SolidColorBrush> brush;
    ComPtr<ID3D11Buffer> buffer;
    ComPtr<ID3D11SamplerState> sampler;
    ComPtr<ID3D11VertexShader> vertex;
    ComPtr<ID3D11PixelShader> plate, control, inspect;
    ComPtr<ID3D11BlendState> opacity;
    ComPtr<ID3D11RasterizerState> raster;
    std::map<std::pair<int, int>, ComPtr<IDWriteTextFormat>> fonts;
    std::map<std::string, ComPtr<ID2D1SvgDocument>> glyphs;
    json spec;
    GPU(const fs::path &base)
    {
        std::ifstream(base / "visual.json") >> spec;
        D3D_FEATURE_LEVEL level;
        check(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                                nullptr, 0, D3D11_SDK_VERSION, &dev, &level, &ctx));
        ComPtr<IDXGIDevice> dx;
        check(dev.As(&dx));
        ComPtr<IDXGIAdapter> adapter;
        check(dx->GetAdapter(&adapter));
        check(adapter->GetParent(IID_PPV_ARGS(&factory)));
        check(DCompositionCreateDevice(dx.Get(), IID_PPV_ARGS(&comp)));
        ComPtr<ID2D1Device> device;
        check(D2D1CreateDevice(dx.Get(), nullptr, &device));
        ComPtr<ID2D1DeviceContext> context;
        check(device->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &context));
        check(context.As(&dc));
        check(dc->CreateSolidColorBrush(D2D1::ColorF(0u), &brush));
        check(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED, __uuidof(IDWriteFactory),
                                  reinterpret_cast<IUnknown **>(writer.GetAddressOf())));
        check(dev->CreateVertexShader(vsLuma, sizeof(vsLuma), nullptr, &vertex));
        check(dev->CreatePixelShader(psCard, sizeof(psCard), nullptr, &plate));
        check(dev->CreatePixelShader(psControl, sizeof(psControl), nullptr, &control));
        check(dev->CreatePixelShader(psInspect, sizeof(psInspect), nullptr, &inspect));
        D3D11_SAMPLER_DESC sd = {};
        sd.Filter = D3D11_FILTER_MIN_MAG_MIP_LINEAR;
        sd.AddressU = sd.AddressV = sd.AddressW = D3D11_TEXTURE_ADDRESS_CLAMP;
        sd.MaxLOD = D3D11_FLOAT32_MAX;
        sd.ComparisonFunc = D3D11_COMPARISON_NEVER;
        check(dev->CreateSamplerState(&sd, &sampler));
        D3D11_BUFFER_DESC bd = {};
        bd.ByteWidth = sizeof(float) * 340;
        bd.BindFlags = D3D11_BIND_CONSTANT_BUFFER;
        check(dev->CreateBuffer(&bd, nullptr, &buffer));
        D3D11_BLEND_DESC blend = {};
        auto &rt = blend.RenderTarget[0];
        rt.BlendEnable = TRUE;
        rt.SrcBlend = rt.SrcBlendAlpha = D3D11_BLEND_BLEND_FACTOR;
        rt.DestBlend = rt.DestBlendAlpha = D3D11_BLEND_ZERO;
        rt.BlendOp = rt.BlendOpAlpha = D3D11_BLEND_OP_ADD;
        rt.RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL;
        check(dev->CreateBlendState(&blend, &opacity));
        D3D11_RASTERIZER_DESC rd = {};
        rd.CullMode = D3D11_CULL_NONE;
        rd.FillMode = D3D11_FILL_SOLID;
        rd.ScissorEnable = true;
        rd.DepthClipEnable = true;
        check(dev->CreateRasterizerState(&rd, &raster));
    }
    void fill(Rect r, float radius, UINT color, float alpha = 1)
    {
        if (r.w <= 0 || r.h <= 0)
            return;
        brush->SetColor(D2D1::ColorF(color, alpha));
        D2D1_ROUNDED_RECT box = {r.bounds(), radius, radius};
        dc->FillRoundedRectangle(&box, brush.Get());
    }
    void text(const std::wstring &value, Rect rect, float size, UINT color, int weight = 500,
              DWRITE_TEXT_ALIGNMENT align = DWRITE_TEXT_ALIGNMENT_LEADING)
    {
        if (rect.w <= 0 || value.empty())
            return;
        auto &font = fonts[{int(size * 10), weight}];
        if (!font)
        {
            check(writer->CreateTextFormat(L"Segoe UI Variable", nullptr, DWRITE_FONT_WEIGHT(weight),
                                           DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size,
                                           L"zh-CN", &font));
            font->SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            font->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            DWRITE_TRIMMING trim = {DWRITE_TRIMMING_GRANULARITY_CHARACTER, 0, 0};
            ComPtr<IDWriteInlineObject> mark;
            writer->CreateEllipsisTrimmingSign(font.Get(), &mark);
            font->SetTrimming(&trim, mark.Get());
        }
        font->SetTextAlignment(align);
        brush->SetColor(D2D1::ColorF(color));
        dc->DrawText(value.c_str(), UINT(value.size()), font.Get(), rect.bounds(), brush.Get(),
                     D2D1_DRAW_TEXT_OPTIONS_CLIP);
    }
    void symbol(std::string name, Rect r, UINT color)
    {
        auto key = "original/" + name;
        if (!spec["svg"].contains(key))
            return;
        auto &glyph = glyphs[key + std::to_string(color)];
        if (!glyph)
        {
            char hex[10];
            sprintf_s(hex, "#%06x", color);
            auto body = spec["svg"][key].get<std::string>();
            size_t at;
            while ((at = body.find("currentColor")) != std::string::npos)
                body.replace(at, 12, hex);
            auto xml = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"24\" "
                       "height=\"24\">" +
                       body + "</svg>";
            ComPtr<IStream> stream;
            stream.Attach(SHCreateMemStream((const BYTE *)xml.data(), UINT(xml.size())));
            if (!stream || FAILED(dc->CreateSvgDocument(stream.Get(), D2D1::SizeF(24, 24), &glyph)))
                return;
        }
        auto m = D2D1::Matrix3x2F::Scale(r.w / 24, r.h / 24) * D2D1::Matrix3x2F::Translation(r.x, r.y);
        dc->SetTransform(m);
        dc->DrawSvgDocument(glyph.Get());
        dc->SetTransform(D2D1::Matrix3x2F::Identity());
    }
};
struct Surface
{
    GPU &g;
    HWND window;
    UINT width = 0, height = 0;
    float dpi = 1;
    ComPtr<IDXGISwapChain1> swap;
    ComPtr<IDCompositionVisual> visual;
    ComPtr<IDCompositionTarget> destination;
    ComPtr<ID3D11Texture2D> target, back, front;
    ComPtr<ID3D11ShaderResourceView> backInput, frontInput;
    ComPtr<ID3D11RenderTargetView> output;
    ComPtr<ID2D1Bitmap1> layer, overlay;
    Surface(GPU &gpu, HWND hwnd) : g(gpu), window(hwnd)
    {
        check(g.comp->CreateTargetForHwnd(hwnd, TRUE, &destination));
        check(g.comp->CreateVisual(&visual));
        check(destination->SetRoot(visual.Get()));
    }
    void configure(UINT w, UINT h, float scale)
    {
        if (width == w && height == h && dpi == scale)
            return;
        width = w;
        height = h;
        dpi = scale;
        g.dc->SetTarget(nullptr);
        g.ctx->ClearState();
        layer.Reset();
        overlay.Reset();
        target.Reset();
        front.Reset();
        back.Reset();
        backInput.Reset();
        frontInput.Reset();
        output.Reset();
        if (swap)
            check(swap->ResizeBuffers(2, w, h, DXGI_FORMAT_UNKNOWN, 0));
        else
        {
            DXGI_SWAP_CHAIN_DESC1 desc = {};
            desc.Width = w;
            desc.Height = h;
            desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
            desc.SampleDesc.Count = 1;
            desc.BufferCount = 2;
            desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
            desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL;
            desc.AlphaMode = DXGI_ALPHA_MODE_PREMULTIPLIED;
            check(g.factory->CreateSwapChainForComposition(g.dev.Get(), &desc, nullptr, &swap));
            check(visual->SetContent(swap.Get()));
            check(g.comp->Commit());
        }
        check(swap->GetBuffer(0, IID_PPV_ARGS(&target)));
        check(g.dev->CreateRenderTargetView(target.Get(), nullptr, &output));
        layer = wrap(target.Get());
    }
    ComPtr<ID2D1Bitmap1> wrap(ID3D11Texture2D *texture)
    {
        ComPtr<IDXGISurface> surface;
        check(texture->QueryInterface(IID_PPV_ARGS(&surface)));
        auto prop = D2D1::BitmapProperties1(
            D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED), 96 * dpi, 96 * dpi);
        ComPtr<ID2D1Bitmap1> b;
        check(g.dc->CreateBitmapFromDxgiSurface(surface.Get(), &prop, &b));
        return b;
    }
    void begin(bool foreground = false)
    {
        g.ctx->OMSetRenderTargets(0, nullptr, nullptr);
        g.dc->SetTarget(foreground ? overlay.Get() : layer.Get());
        g.dc->SetDpi(96 * dpi, 96 * dpi);
        g.dc->BeginDraw();
        if (foreground)
            g.dc->Clear(D2D1::ColorF(0u, 0));
    }
    void end()
    {
        check(g.dc->EndDraw());
        g.dc->SetTarget(nullptr);
    }
    void pass(ID3D11PixelShader *shader, const float *block, Rect clip, float alpha)
    {
        D3D11_VIEWPORT view = {0, 0, float(width), float(height), 0, 1};
        D3D11_RECT region = {LONG(floorf(clip.x * dpi)), LONG(floorf(clip.y * dpi)),
                             LONG(ceilf((clip.x + clip.w) * dpi)), LONG(ceilf((clip.y + clip.h) * dpi))};
        auto ctx = g.ctx.Get();
        ctx->ClearState();
        ctx->RSSetViewports(1, &view);
        ctx->RSSetState(g.raster.Get());
        ctx->RSSetScissorRects(1, &region);
        ctx->UpdateSubresource(g.buffer.Get(), 0, nullptr, block, 0, 0);
        ctx->IASetInputLayout(nullptr);
        ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx->VSSetShader(g.vertex.Get(), nullptr, 0);
        ctx->PSSetShader(shader, nullptr, 0);
        ctx->PSSetConstantBuffers(0, 1, g.buffer.GetAddressOf());
        for (UINT i = 1; i <= 4; i++)
            ctx->PSSetSamplers(i, 1, g.sampler.GetAddressOf());
        float blend[] = {alpha, alpha, alpha, alpha};
        ctx->OMSetBlendState(shader == g.plate.Get() ? g.opacity.Get() : nullptr, blend, 0xffffffff);
        ctx->OMSetRenderTargets(1, output.GetAddressOf(), nullptr);
        if (shader != g.plate.Get())
        {
            ID3D11ShaderResourceView *layers[] = {backInput.Get(), frontInput.Get()};
            ctx->PSSetShaderResources(1, 2, layers);
        }
        ctx->Draw(3, 0);
        ctx->OMSetRenderTargets(0, nullptr, nullptr);
    }
    void card(Rect r, float radius, UINT color, float alpha, float lightX, float lightY)
    {
        float u[340] = {};
        float unit = std::min(r.w, r.h) / 120;
        float rad = std::min(radius / unit, 59.f);
        u[0] = float(width);
        u[1] = float(height);
        u[2] = (r.x + r.w / 2) / unit;
        u[3] = (r.y + r.h / 2) / unit;
        u[4] = r.w / (2 * unit);
        u[5] = r.h / (2 * unit);
        u[6] = u[7] = -.7071f;
        u[8] = unit * dpi;
        u[9] = 1 / u[8];
        u[10] = rad;
        u[11] = std::clamp(rad * 1.2f, 2.f, 50.4f);
        u[13] = 12.348f;
        u[14] = rad;
        std::fill(u + 16, u + 24, rad);
        float strength = std::max(.0001f, design::cardLight);
        u[58] = .55f * strength;
        u[59] = .08f * strength;
        u[60] = .10f * strength;
        u[61] = .30f * strength;
        u[62] = .02f * strength;
        u[63] = 1;
        u[64] = .02f;
        u[66] = 20;
        u[69] = .94f;
        u[70] = .2f;
        u[72] = u[73] = u[74] = 1;
        u[76] = float(color >> 16 & 255) / 255;
        u[77] = float(color >> 8 & 255) / 255;
        u[78] = float(color & 255) / 255;
        u[103] = 1;
        u[104] = 1.5f;
        u[105] = 12;
        u[106] = .245f;
        u[114] = 1;
        u[116] = 0;
        u[128] = lightX / unit - u[2];
        u[129] = lightY / unit - u[3];
        u[130] = 80 / unit;
        u[131] = 0; // Original tinted cards opt out of cursorLight.
        u[134] = 1.6f;
        u[135] = .35f;
        u[143] = 1;
        u[149] = 1 / unit;
        u[154] = u[155] = 1;
        u[162] = 10;
        u[170] = 1;
        u[173] = 1;
        pass(g.plate.Get(), u, {0, 0, width / dpi, height / dpi}, alpha);
    }
    // Shared textures are allocated only while the panel has active lenses.
    void restoreBackground()
    {
        g.ctx->OMSetRenderTargets(0, nullptr, nullptr);
        g.ctx->CopySubresourceRegion(target.Get(), 0, 0, 0, 0, back.Get(), 0, nullptr);
    }
    void prepareInputs()
    {
        if (!back)
        {
            D3D11_TEXTURE2D_DESC td = {};
            td.Width = width;
            td.Height = height;
            td.ArraySize = td.SampleDesc.Count = 1;
            td.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
            td.BindFlags = D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET;
            td.MiscFlags = D3D11_RESOURCE_MISC_GENERATE_MIPS;
            check(g.dev->CreateTexture2D(&td, nullptr, &back));
            check(g.dev->CreateShaderResourceView(back.Get(), nullptr, &backInput));
            td.MipLevels = 1;
            td.MiscFlags = 0;
            check(g.dev->CreateTexture2D(&td, nullptr, &front));
            check(g.dev->CreateShaderResourceView(front.Get(), nullptr, &frontInput));
            overlay = wrap(front.Get());
        }
        g.ctx->ClearState();
        g.ctx->CopySubresourceRegion(back.Get(), 0, 0, 0, 0, target.Get(), 0, nullptr);
        g.ctx->GenerateMips(backInput.Get());
    }
    void inspect(const Lens &l, const fs::path &file)
    {
        float u[340] = {};
        u[0] = float(width);
        u[1] = float(height);
        l.pack(u, dpi);
        pass(g.inspect.Get(), u, {0, 0, width / dpi, height / dpi}, 1);
        capture(file);
    }
    void lenses(const std::vector<Lens *> &controls)
    {
        bool first = true;
        for (auto lens : controls)
        {
            float u[340] = {};
            u[0] = float(width);
            u[1] = float(height);
            lens->pack(u, dpi);
            auto track = lens->track;
            Rect clip = first ? Rect{0, 0, width / dpi, height / dpi}
                              : Rect{track.x - 16, track.y - 20, track.w + 32, track.h + 45};
            pass(g.control.Get(), u, clip, 1);
            first = false;
        }
        ID3D11ShaderResourceView *empty[2] = {};
        g.ctx->PSSetShaderResources(1, 2, empty);
    }
    // Diagnostics only. Never read back a normal animation frame.
    void capture(const fs::path &file, ID3D11Texture2D *src = nullptr)
    {
        D3D11_TEXTURE2D_DESC td;
        target->GetDesc(&td);
        td.Usage = D3D11_USAGE_STAGING;
        td.BindFlags = td.MiscFlags = 0;
        td.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
        ComPtr<ID3D11Texture2D> copy;
        check(g.dev->CreateTexture2D(&td, nullptr, &copy));
        g.ctx->CopySubresourceRegion(copy.Get(), 0, 0, 0, 0, src ? src : target.Get(), 0, nullptr);
        D3D11_MAPPED_SUBRESOURCE map{};
        check(g.ctx->Map(copy.Get(), 0, D3D11_MAP_READ, 0, &map));
        std::ofstream stream(file, std::ios::binary);
        for (UINT y = 0; y < height; ++y)
            stream.write(reinterpret_cast<char *>(map.pData) + map.RowPitch * y, width * 4);
        g.ctx->Unmap(copy.Get(), 0);
    }
    void present() { check(swap->Present(1, 0)); }
};
} // namespace luma
