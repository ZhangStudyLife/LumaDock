#pragma once
#define NOMINMAX
#include <windows.h>
#include <appmodel.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <commoncontrols.h>
#include <initguid.h>
#include <propkey.h>
#include <guiddef.h>
#include <propsys.h>
#include <wincodec.h>
#include <wincrypt.h>
#include <wrl/client.h>
#include <nlohmann/json.hpp>
#include <algorithm>
#include <filesystem>
#include <fstream>
#include <regex>
#include <vector>
#include <list>
#include <chrono>
#include <string>
#include <cmath>
#pragma comment(lib, "windowscodecs.lib")
#pragma comment(lib, "shell32.lib")
#pragma comment(lib, "ole32.lib")
#pragma comment(lib, "user32.lib")
#pragma comment(lib, "gdi32.lib")
#pragma comment(lib, "propsys.lib")
#pragma comment(lib, "crypt32.lib")
#pragma comment(lib, "comctl32.lib")
#pragma comment(lib, "uuid.lib")
namespace luma
{
using Microsoft::WRL::ComPtr;
namespace fs = std::filesystem;
using json = nlohmann::json;
using namespace std::chrono;
inline std::wstring wide(const std::string &s)
{
    int n = MultiByteToWideChar(CP_UTF8, 0, s.data(), int(s.size()), nullptr, 0);
    std::wstring out(n, 0);
    MultiByteToWideChar(CP_UTF8, 0, s.data(), int(s.size()), out.data(), n);
    return out;
}
inline std::string utf(const std::wstring &s)
{
    int n = WideCharToMultiByte(CP_UTF8, 0, s.data(), int(s.size()), nullptr, 0, nullptr, nullptr);
    std::string out(n, 0);
    WideCharToMultiByte(CP_UTF8, 0, s.data(), int(s.size()), out.data(), n, nullptr, nullptr);
    return out;
}
inline std::wstring lower(std::wstring s)
{
    CharLowerBuffW(s.data(), DWORD(s.size()));
    return s;
}
inline int required(double logical, double dpi, double zoom)
{
    return int(std::ceil(logical * dpi * zoom));
}
struct Picture
{
    UINT w = 0, h = 0, left = 0, top = 0, right = 0, bottom = 0;
    std::vector<BYTE> bytes;
    std::string origin;
    UINT effective() const { return std::max(right - left, bottom - top); }
    void inspect()
    {
        left = w;
        top = h;
        for (UINT y = 0; y < h; y++)
            for (UINT x = 0; x < w; x++)
            {
                BYTE *px = &bytes[(y * w + x) * 4];
                for (int k = 0; k < 3; k++)
                    px[k] = std::min(px[k], px[3]);
                if (px[3] < 8)
                    continue;
                left = std::min(left, x);
                top = std::min(top, y);
                right = std::max(right, x + 1);
                bottom = std::max(bottom, y + 1);
            }
        if (!right)
            left = top = 0;
    }
};
inline std::string base64(const BYTE *src, DWORD length)
{
    DWORD size = 0;
    DWORD flags = CRYPT_STRING_BASE64 | CRYPT_STRING_NOCRLF;
    CryptBinaryToStringA(src, length, flags, nullptr, &size);
    std::string s(size, 0);
    if (!CryptBinaryToStringA(src, length, flags, s.data(), &size))
        return {};
    s.resize(size);
    return s;
}
struct IconResult
{
    Picture image;
    json info;
};
class Icons
{
    ComPtr<IWICImagingFactory> factory;
    struct Record
    {
        std::string key;
        IconResult result;
        steady_clock::time_point expiry;
    };
    std::list<Record> cache;
    size_t used = 0;
    static constexpr size_t limit = 5 * 1024 * 1024;
    Picture generic;
    Picture decode(IWICBitmapSource *src, const std::string &label)
    {
        Picture p;
        if (!src || FAILED(src->GetSize(&p.w, &p.h)) || !p.w || !p.h || p.w > 4096 || p.h > 4096)
            return {};
        ComPtr<IWICFormatConverter> convert;
        if (FAILED(factory->CreateFormatConverter(&convert)) ||
            FAILED(convert->Initialize(src, GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, nullptr,
                                       0, WICBitmapPaletteTypeCustom)))
            return {};
        p.bytes.resize(p.w * p.h * 4);
        if (FAILED(convert->CopyPixels(nullptr, p.w * 4, UINT(p.bytes.size()), p.bytes.data())))
            return {};
        p.origin = label;
        p.inspect();
        return p;
    }
    Picture bitmap(HICON icon, const std::string &source)
    {
        ComPtr<IWICBitmap> b;
        if (!icon || FAILED(factory->CreateBitmapFromHICON(icon, &b)))
            return {};
        return decode(b.Get(), source);
    }
    Picture shell(std::wstring path)
    {
        ComPtr<IShellItemImageFactory> obj;
        if (FAILED(SHCreateItemFromParsingName(path.c_str(), nullptr, IID_PPV_ARGS(&obj))))
            return {};
        HBITMAP h = nullptr;
        if (FAILED(obj->GetImage({256, 256}, SIIGBF(SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK), &h)))
            return {};
        ComPtr<IWICBitmap> b;
        auto hr = factory->CreateBitmapFromHBITMAP(h, nullptr, WICBitmapUsePremultipliedAlpha, &b);
        DeleteObject(h);
        if (FAILED(hr))
            return {};
        return decode(b.Get(), path.find(L"shell:") == 0 ? "AppsFolder" : "IShellItemImageFactory");
    }
    Picture jumbo(const std::wstring &path, bool probe = false)
    {
        SHFILEINFOW info{};
        auto flags = SHGFI_SYSICONINDEX | (probe ? SHGFI_USEFILEATTRIBUTES : 0);
        if (!SHGetFileInfoW(path.c_str(), FILE_ATTRIBUTE_NORMAL, &info, sizeof(info), flags))
            return {};
        ComPtr<IImageList> images;
        if (FAILED(SHGetImageList(SHIL_JUMBO, IID_PPV_ARGS(&images))))
            return {};
        HICON h = nullptr;
        if (FAILED(images->GetIcon(info.iIcon, ILD_TRANSPARENT, &h)))
            return {};
        auto result = bitmap(h, "SHIL_JUMBO");
        DestroyIcon(h);
        return result;
    }
    // Check actual resource sizes before decoding. Never request a scaled HICON.
    Picture resource(const std::wstring &path, int index, int target)
    {
        HMODULE mod =
            LoadLibraryExW(path.c_str(), nullptr, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE);
        if (!mod)
            return {};
        struct Group
        {
            int skip;
            HRSRC handle;
        };
        Group group{index, nullptr};
        if (index < 0)
            group.handle = FindResourceW(mod, MAKEINTRESOURCEW(-index), RT_GROUP_ICON);
        else
            EnumResourceNamesW(
                mod, RT_GROUP_ICON,
                [](HMODULE m, LPCWSTR type, LPWSTR name, LONG_PTR ptr) -> BOOL {
                    auto &g = *reinterpret_cast<Group *>(ptr);
                    if (g.skip-- != 0)
                        return TRUE;
                    g.handle = FindResourceW(m, name, type);
                    return FALSE;
                },
                reinterpret_cast<LONG_PTR>(&group));
        Picture result;
        if (group.handle)
        {
            auto data = static_cast<BYTE *>(LockResource(LoadResource(mod, group.handle)));
            DWORD len = SizeofResource(mod, group.handle);
            if (data && len >= 6)
            {
                int n = data[4] + 256 * data[5], chosen = 0, best = INT_MAX;
                for (int i = 0; i < n && 6 + (i + 1) * 14 <= int(len); i++)
                {
                    auto entry = data + 6 + 14 * i;
                    int size = entry[0] ? entry[0] : 256;
                    int score = size >= target ? size - target : 1024 - size;
                    if (score < best)
                    {
                        best = score;
                        chosen = entry[12] + 256 * entry[13];
                    }
                }
                auto res = FindResourceW(mod, MAKEINTRESOURCEW(chosen), RT_ICON);
                if (res)
                {
                    auto ptr = static_cast<BYTE *>(LockResource(LoadResource(mod, res)));
                    auto size = SizeofResource(mod, res);
                    HICON h = ptr ? CreateIconFromResourceEx(ptr, size, TRUE, 0x30000, 0, 0, LR_DEFAULTCOLOR)
                                  : nullptr;
                    result = bitmap(h, "PE/RT_ICON");
                    if (h)
                        DestroyIcon(h);
                }
            }
        }
        FreeLibrary(mod);
        return result;
    }
    Picture file(const fs::path &path, int index, int target)
    {
        const auto ext = lower(path.extension().wstring());
        if (ext == L".exe" || ext == L".dll" || ext == L".icl")
            return resource(path.wstring(), index, target);
        ComPtr<IWICBitmapDecoder> d;
        if (FAILED(factory->CreateDecoderFromFilename(path.c_str(), nullptr, GENERIC_READ,
                                                      WICDecodeMetadataCacheOnDemand, &d)))
            return {};
        UINT count = 0;
        d->GetFrameCount(&count);
        ComPtr<IWICBitmapFrameDecode> best;
        int score = INT_MAX;
        for (UINT i = 0; i < count; i++)
        {
            ComPtr<IWICBitmapFrameDecode> frame;
            UINT w, h;
            if (FAILED(d->GetFrame(i, &frame)) || FAILED(frame->GetSize(&w, &h)))
                continue;
            int size = int(std::max(w, h)), v = size >= target ? size - target : 8192 - size;
            if (v < score)
            {
                score = v;
                best = frame;
            }
        }
        return decode(best.Get(), "WIC" + utf(ext));
    }
    Picture scale(const Picture &p, UINT target)
    {
        if (!p.effective())
            return {};
        UINT maxdim = std::max(p.w, p.h);
        if (maxdim <= target)
            return p;
        ComPtr<IWICBitmap> original;
        if (FAILED(factory->CreateBitmapFromMemory(p.w, p.h, GUID_WICPixelFormat32bppPBGRA, p.w * 4,
                                                   UINT(p.bytes.size()), const_cast<BYTE *>(p.bytes.data()),
                                                   &original)))
            return p;
        ComPtr<IWICBitmapScaler> scaler;
        UINT w = std::max(1u, (p.w * target + maxdim / 2) / maxdim),
             h = std::max(1u, (p.h * target + maxdim / 2) / maxdim);
        if (FAILED(factory->CreateBitmapScaler(&scaler)) ||
            FAILED(scaler->Initialize(original.Get(), w, h, WICBitmapInterpolationModeFant)))
            return p;
        return decode(scaler.Get(), p.origin);
    }
    bool placeholder(const Picture &p)
    {
        if (!generic.effective() || !p.effective())
            return false;
        auto a = scale(p, 32), b = scale(generic, 32);
        if (a.w != b.w || a.h != b.h)
            return false;
        uint64_t diff = 0;
        for (size_t i = 0; i < a.bytes.size(); ++i)
            diff += abs(int(a.bytes[i]) - int(b.bytes[i]));
        return diff < 3 * a.bytes.size();
    }
    static std::wstring identity(IPropertyStore *properties)
    {
        PROPVARIANT id{};
        std::wstring s;
        if (properties && SUCCEEDED(properties->GetValue(PKEY_AppUserModel_ID, &id)) && id.vt == VT_LPWSTR &&
            id.pwszVal)
            s = id.pwszVal;
        PropVariantClear(&id);
        return s;
    }
    static std::wstring windowApp(HWND window)
    {
        if (!window || !IsWindow(window))
            return {};
        ComPtr<IPropertyStore> store;
        SHGetPropertyStoreForWindow(window, IID_PPV_ARGS(&store));
        auto app = identity(store.Get());
        if (!app.empty())
            return app;
        DWORD pid = 0;
        GetWindowThreadProcessId(window, &pid);
        HANDLE proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
        if (!proc)
            return {};
        WCHAR value[512]{};
        UINT32 size = 512;
        if (GetApplicationUserModelId(proc, &size, value) == ERROR_SUCCESS)
            app = value;
        CloseHandle(proc);
        return app;
    }
    static std::wstring manifest(const fs::path &app)
    {
        for (auto dir = app.parent_path(); !dir.empty() && dir != dir.root_path(); dir = dir.parent_path())
        {
            if (lower(dir.parent_path().filename().wstring()) != L"windowsapps")
                continue;
            auto name = dir.filename().wstring();
            if (name.find(L'_') == name.npos)
                break;
            std::ifstream input(dir / L"AppxManifest.xml");
            std::string xml((std::istreambuf_iterator<char>(input)), {});
            static const std::regex entry(R"xx(<Application\s+([^>]+)>)xx", std::regex::icase),
                aid(R"xx(\bId\s*=\s*"([^"]+)")xx", std::regex::icase),
                exe(R"xx(\bExecutable\s*=\s*"([^"]+)")xx", std::regex::icase);
            for (auto it = std::sregex_iterator(xml.begin(), xml.end(), entry); it != std::sregex_iterator();
                 ++it)
            {
                std::string attrs = (*it)[1];
                std::smatch id, path;
                if (!std::regex_search(attrs, id, aid) || !std::regex_search(attrs, path, exe))
                    continue;
                auto rel = wide(path[1].str());
                std::replace(rel.begin(), rel.end(), L'/', L'\\');
                if (lower(rel) == lower(app.lexically_relative(dir).wstring()))
                    return name.substr(0, name.find(L'_')) + name.substr(name.rfind(L'_')) + L"!" +
                           wide(id[1].str());
            }
            break;
        }
        return {};
    }

  public:
    Icons()
    {
        if (FAILED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER,
                                    IID_PPV_ARGS(&factory))))
            throw std::runtime_error("WIC unavailable");
        generic = jumbo(L"unregistered-luma-app.exe", true);
    }
    std::string png(const Picture &p)
    {
        if (!p.w || !p.h)
            return {};
        ComPtr<IWICBitmapEncoder> encoder;
        ComPtr<IStream> stream;
        ComPtr<IWICBitmapFrameEncode> frame;
        if (FAILED(CreateStreamOnHGlobal(nullptr, TRUE, &stream)) ||
            FAILED(factory->CreateEncoder(GUID_ContainerFormatPng, nullptr, &encoder)) ||
            FAILED(encoder->Initialize(stream.Get(), WICBitmapEncoderNoCache)) ||
            FAILED(encoder->CreateNewFrame(&frame, nullptr)) || FAILED(frame->Initialize(nullptr)) ||
            FAILED(frame->SetSize(p.w, p.h)))
            return {};
        auto fmt = GUID_WICPixelFormat32bppBGRA;
        if (FAILED(frame->SetPixelFormat(&fmt)) || fmt != GUID_WICPixelFormat32bppBGRA)
            return {};
        auto bytes = p.bytes;
        for (size_t i = 0; i < bytes.size(); i += 4)
        {
            int a = bytes[i + 3];
            if (a && a != 255)
                for (int k = 0; k < 3; k++)
                    bytes[i + k] = BYTE((bytes[i + k] * 255 + a / 2) / a);
        }
        if (FAILED(frame->WritePixels(p.h, p.w * 4, UINT(bytes.size()), bytes.data())) ||
            FAILED(frame->Commit()) || FAILED(encoder->Commit()))
            return {};
        HGLOBAL buffer = nullptr;
        STATSTG stat{};
        if (FAILED(GetHGlobalFromStream(stream.Get(), &buffer)) ||
            FAILED(stream->Stat(&stat, STATFLAG_NONAME)))
            return {};
        auto ptr = static_cast<BYTE *>(GlobalLock(buffer));
        if (!ptr)
            return {};
        auto data = base64(ptr, stat.cbSize.LowPart);
        GlobalUnlock(buffer);
        return data;
    }
    IconResult get(const json &request)
    {
        const int need =
            required(request.value("size", 52.), request.value("dpi", 1.), request.value("zoom", 1.7));
        const UINT target = UINT(std::clamp(need, 16, 768));
        auto path = wide(request.value("path", "")), custom = wide(request.value("custom", "")),
             actual = wide(request.value("target", ""));
        std::wstring app = wide(request.value("appId", "")), specified;
        HWND window = reinterpret_cast<HWND>(_strtoui64(request.value("hwnd", "0").c_str(), nullptr, 10));
        auto appWindow = windowApp(window);
        if (!appWindow.empty())
            app = appWindow;
        int index = 0;
        if (lower(fs::path(path).extension().wstring()) == L".lnk")
        {
            ComPtr<IShellLinkW> link;
            ComPtr<IPersistFile> file;
            if (SUCCEEDED(
                    CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&link))) &&
                SUCCEEDED(link.As(&file)) && SUCCEEDED(file->Load(path.c_str(), STGM_READ)))
            {
                WCHAR value[32768]{}, expanded[32768]{};
                if (SUCCEEDED(link->GetIconLocation(value, 32768, &index)) && *value)
                {
                    ExpandEnvironmentStringsW(value, expanded, 32768);
                    specified = expanded;
                }
                if (SUCCEEDED(link->GetPath(value, 32768, nullptr, SLGP_RAWPATH)) && *value)
                    actual = value;
                ComPtr<IPropertyStore> props;
                if (app.empty() && SUCCEEDED(link.As(&props)))
                    app = identity(props.Get());
            }
        }
        if (actual.empty())
            actual = path;
        if (app.empty())
            app = manifest(actual);
        // Legacy System32 launchers delegate to installed MSIX applications.
        // Only use an identity when the Shell can resolve it on this machine.
        if (app.empty())
        {
            WCHAR system[MAX_PATH]{};
            GetSystemDirectoryW(system, MAX_PATH);
            auto exe = lower(actual);
            if (exe == lower(std::wstring(system) + L"\\notepad.exe"))
                app = L"Microsoft.WindowsNotepad_8wekyb3d8bbwe!App";
            if (exe == lower(std::wstring(system) + L"\\calc.exe"))
                app = L"Microsoft.WindowsCalculator_8wekyb3d8bbwe!App";
        }
        HICON owned = nullptr;
        if (window && IsWindow(window))
        {
            DWORD_PTR result = 0;
            if (SendMessageTimeoutW(window, WM_GETICON, ICON_BIG, 0, SMTO_ABORTIFHUNG | SMTO_BLOCK, 35,
                                    &result))
                owned = reinterpret_cast<HICON>(result);
            if (!owned)
                owned = reinterpret_cast<HICON>(GetClassLongPtrW(window, GCLP_HICON));
        }
        std::string key = request.dump() + utf(app) + std::to_string(uintptr_t(owned));
        for (auto &f : {actual, specified, custom, path})
        {
            if (f.empty())
                continue;
            std::error_code ec;
            auto t = fs::last_write_time(fs::path(f), ec);
            if (!ec)
                key += std::to_string(t.time_since_epoch().count());
        }
        auto now = steady_clock::now();
        for (auto it = cache.begin(); it != cache.end(); ++it)
            if (it->key == key)
            {
                if (it->expiry > now)
                {
                    cache.splice(cache.begin(), cache, it);
                    auto hit = cache.front().result;
                    hit.info["cacheHit"] = true;
                    return hit;
                }
                used -= it->result.image.bytes.size();
                cache.erase(it);
                break;
            }
        Picture best;
        bool genericHit = false, explicitIcon = false;
        json attempts = json::array();
        auto offer = [&](Picture candidate, const std::string &label, bool fixed = false) {
            if (!candidate.effective())
                return;
            bool common = !fixed && placeholder(candidate);
            attempts.push_back({{"source", label},
                                {"size", {candidate.w, candidate.h}},
                                {"ink", {candidate.right - candidate.left, candidate.bottom - candidate.top}},
                                {"generic", common}});
            if (common)
            {
                genericHit = true;
                return;
            }
            if (!explicitIcon &&
                (fixed || !best.effective() ||
                 (best.effective() < UINT(need) && candidate.effective() > best.effective())))
            {
                candidate.origin = label;
                best = std::move(candidate);
                explicitIcon = fixed;
            }
        };
        if (!custom.empty())
            offer(file(custom, 0, target), "custom", true);
        if (!specified.empty() && !explicitIcon)
            offer(file(specified, index, target), "shortcut:" + std::to_string(index), true);
        if (!explicitIcon)
        {
            if (!app.empty())
                offer(shell(L"shell:AppsFolder\\" + app), "AppsFolder");
            if (owned)
                offer(bitmap(owned, "window"), "window");
            offer(file(actual, 0, target), "file-resource");
            if (best.effective() < target)
                offer(shell(actual), "IShellItemImageFactory");
            if (best.effective() < target)
                offer(jumbo(actual), "SHIL_JUMBO");
            if (path != actual && best.effective() < target)
                offer(shell(path), "shortcut-shell");
        }
        auto image = scale(best, target);
        // A padded jumbo bitmap is not a high-resolution source. Crop only if
        // the shell put a small glyph in a corner of a much larger canvas.
        if (best.effective() && best.effective() * 2 < best.w && best.effective() * 2 < best.h &&
            !explicitIcon)
        {
            Picture crop;
            crop.w = best.right - best.left;
            crop.h = best.bottom - best.top;
            for (UINT y = best.top; y < best.bottom; y++)
            {
                auto row = best.bytes.begin() + 4 * (y * best.w + best.left);
                crop.bytes.insert(crop.bytes.end(), row, row + 4 * crop.w);
            }
            crop.inspect();
            image = scale(crop, target);
        }
        bool known = best.origin == "file-resource" || explicitIcon;
        json info = {{"path", utf(path)},
                     {"identity", utf(actual)},
                     {"appId", utf(app)},
                     {"source", best.origin},
                     {"raw", {best.w, best.h}},
                     {"effective", {best.right - best.left, best.bottom - best.top}},
                     {"decoded", {image.w, image.h}},
                     {"required", need},
                     {"logical", request.value("size", 52.)},
                     {"dpi", request.value("dpi", 1.)},
                     {"zoom", request.value("zoom", 1.7)},
                     {"genericHit", genericHit},
                     {"fallback", genericHit || attempts.size() > 1 || !image.w},
                     {"cacheHit", false},
                     {"resourceDimensionsKnown", known},
                     {"coverage", !image.w                    ? "missing"
                                  : best.effective() < target ? "undersized"
                                  : known                     ? "sufficient"
                                                              : "shell-unverified"},
                     {"candidates", attempts}};
        IconResult result{std::move(image), std::move(info)};
        if (result.image.w)
        {
            used += result.image.bytes.size();
            cache.push_front({key, result, now + minutes(5)});
            while (used > limit || cache.size() > 192)
            {
                used -= cache.back().result.image.bytes.size();
                cache.pop_back();
            }
        }
        return result;
    }
};
} // namespace luma
