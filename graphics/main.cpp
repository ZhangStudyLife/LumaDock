#include "gpu.hpp"
#include "core.hpp"
#include <windowsx.h>
#include <dwmapi.h>
#include <shellapi.h>
#include <sstream>
#pragma comment(lib, "dwmapi.lib")
namespace luma
{
enum Kind
{
    Dock,
    Bar,
    Panel
};
struct Hit
{
    Rect rect;
    std::string command, id;
};
struct View
{
    Kind kind;
    HWND hwnd = nullptr;
    int x = 0, y = 0;
    float w = 0, h = 0, dpi = 1, px = -1, py = -1;
    bool dirty = true, inside = false;
    std::unique_ptr<Surface> surface;
    std::vector<Hit> hits;
    std::string captureName;
    Hit hit(float a, float b) const
    {
        for (auto it = hits.rbegin(); it != hits.rend(); ++it)
            if (it->rect.has(a, b))
                return *it;
        return {};
    }
    void add(Rect r, std::string action, std::string id = "") { hits.push_back({r, action, id}); }
};
struct Tile
{
    std::string name, path, actual, icon, key;
    std::vector<HWND> windows;
    float zoom = 0, shift = 0, startZoom = 0, startShift = 0;
};
struct Texture
{
    ComPtr<ID2D1Bitmap1> bitmap;
    UINT w = 0, h = 0;
};
constexpr UINT animate = WM_APP + 30;
inline float curve(float x, float a, float b, float c, float d)
{
    auto cubic = [](float t, float a, float b) {
        return 3 * (1 - t) * (1 - t) * t * a + 3 * (1 - t) * t * t * b + t * t * t;
    };
    if (x <= 0 || x >= 1)
        return sat(x);
    float left = 0, right = 1;
    for (int i = 0; i < 13; i++)
    {
        float t = (left + right) * .5f;
        if (cubic(t, a, c) < x)
            left = t;
        else
            right = t;
    }
    return cubic((left + right) * .5f, b, d);
}
inline std::wstring percent(int n)
{
    return n < 0 ? L"–" : std::to_wstring(n) + L"%";
}
struct App;
static App *app = nullptr;
LRESULT CALLBACK dispatch(HWND, UINT, WPARAM, LPARAM);
struct App
{
    fs::path base, report;
    bool test, exportFrames;
    GPU gpu;
    State state;
    View dock{Dock}, bar{Bar}, panel{Panel};
    std::unique_ptr<Resolver> resolver;
    std::map<std::string, Texture> bitmaps;
    std::unique_ptr<DeviceBus> bus;
    std::map<Service, std::unique_ptr<Channel>> channels;
    std::vector<Tile> tiles;
    int hover = -1, clicked = -1, scroll = 0, maxScroll = 0, anchor = 0;
    float step = 62, iconSize = 52, thick = 78, span = 0, zoom = 1.7f;
    bool side = false, left = false, hidden = false, tucked = false, full = false, above = false,
         framePending = false, registered = false;
    MONITORINFO screen{sizeof(MONITORINFO)};
    std::string mode, pressed, activeSlider, selectedNetwork;
    std::wstring password;
    Hit down;
    std::map<std::string, Lens> knobs;
    std::vector<Lens *> drawn;
    uint64_t motionTime = 0, clickTime = 0, lastFrame = 0, start = 0;
    int frames = 0, lastPhase = -1;
    std::vector<double> timings;
    int expectedVolume = -1, expectedRadio = -1;
    std::string hoverCommand, hoverId;
    uint64_t lastWrite = 0;
    float grabX = 0;
    bool swiped = false;
    HMONITOR selected = nullptr;
    json measurements = json::object();
    std::wstring clockText, activeTitle;
    App(fs::path dir, fs::path profile, fs::path out, bool captures)
        : base(dir), report(out), test(!out.empty()), exportFrames(captures), gpu(base),
          state(gpu.spec, profile)
    {
    }
    void create(View &v)
    {
        DWORD ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW;
        if (test)
            ex |= WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
        else
            ex |= WS_EX_TOPMOST | (v.kind == Panel ? 0 : WS_EX_NOACTIVATE);
        v.hwnd = CreateWindowExW(ex, L"Luma.Native.Alpha7",
                                 v.kind == Panel  ? L"Luma Dock"
                                 : v.kind == Dock ? L"Luma Dock · Dock"
                                                  : L"Luma Dock · Finder",
                                 WS_POPUP, 0, 0, 1, 1, nullptr, nullptr, GetModuleHandleW(nullptr), &v);
        if (!v.hwnd)
            throw std::runtime_error("CreateWindowEx");
        v.surface = std::make_unique<Surface>(gpu, v.hwnd);
    }
    void place(View &v, int x, int y, float w, float h)
    {
        v.x = x;
        v.y = y;
        v.w = w;
        v.h = h;
        v.dpi = dock.dpi;
        UINT width = UINT(std::max(1L, lround(w * v.dpi))), height = UINT(std::max(1L, lround(h * v.dpi)));
        v.surface->configure(width, height, v.dpi);
        SetWindowPos(v.hwnd, test ? HWND_BOTTOM : HWND_TOPMOST, x, y, width, height,
                     SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
        v.dirty = true;
    }
    void rects()
    {
        const auto &p = state.prefs;
        auto a = screen.rcWork;
        float dpi = dock.dpi;
        auto pos = p.value("position", "bottom");
        side = pos != "bottom";
        left = pos == "left";
        zoom = std::clamp(p.value("zoom", 1.7f), 1.f, 2.5f);
        float limit = (side ? a.bottom - a.top : a.right - a.left) / dpi;
        float size = p.value("size", 52.f), gap = p.value("gap", 10.f);
        float margin = ceilf(size * (zoom - 1) * .8f) + 14;
        step = std::min(size + gap, floorf((limit - 38 - margin * 2) / std::max(1.f, float(tiles.size()))));
        step = std::max(8.f, step);
        iconSize = std::min(size, std::max(6.f, step - 4));
        span = step * tiles.size() + 38;
        thick = iconSize + 26;
        float length = std::min(limit, span + margin * 2), depth = hidden ? 3.f : thick + 208;
        int x = side ? (left ? a.left : a.right - lroundf(depth * dpi))
                     : lroundf((a.left + a.right - length * dpi) * .5f);
        int y = side ? lroundf((a.top + a.bottom - length * dpi) * .5f) : a.bottom - lroundf(depth * dpi);
        place(dock, x, y, side ? depth : length, side ? length : depth);
        auto r = screen.rcMonitor;
        if (p.value("top", true))
            place(bar, r.left, r.top, (r.right - r.left) / dpi, tucked ? 2 : 39);
        else
            ShowWindow(bar.hwnd, SW_HIDE);
        if (!mode.empty())
            positionPanel();
    }
    void positionPanel()
    {
        auto a = screen.rcMonitor;
        float dpi = dock.dpi;
        float w = 372;
        float h = mode == "volume" ? 512
                  : mode == "wifi"
                      ? 524
                      : std::clamp(102.f + 112 * std::max(1.f, float(state.displays.size())), 208.f, 560.f);
        h = std::min(h, (a.bottom - a.top) / dpi - 48);
        int x =
            std::clamp(anchor - int(w * dpi / 2), int(a.left), std::max(int(a.left), int(a.right - w * dpi)));
        place(panel, x, a.top + lroundf((state.prefs.value("top", true) ? 39 : 8) * dpi), w, h);
    }
    void monitor()
    {
        auto primary = MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY);
        HMONITOR m = selected ? selected : primary;
        std::wstring selector = wide(state.prefs.value("display", "primary"));
        if (!selected && selector != L"primary")
        {
            std::pair<std::wstring, HMONITOR> target{selector, nullptr};
            EnumDisplayMonitors(
                nullptr, nullptr,
                [](HMONITOR id, HDC, LPRECT, LPARAM p) -> BOOL {
                    auto &value = *reinterpret_cast<std::pair<std::wstring, HMONITOR> *>(p);
                    MONITORINFOEXW info{};
                    info.cbSize = sizeof(info);
                    GetMonitorInfoW(id, &info);
                    if (value.first == info.szDevice)
                    {
                        value.second = id;
                        return FALSE;
                    }
                    return TRUE;
                },
                LPARAM(&target));
            if (target.second)
                m = target.second;
        }
        if (!GetMonitorInfoW(m, &screen))
        {
            m = primary;
            selected = nullptr;
            GetMonitorInfoW(m, &screen);
        }
        UINT x = 96, y = 96;
        using GetDpi = HRESULT(WINAPI *)(HMONITOR, int, UINT *, UINT *);
        static auto get =
            reinterpret_cast<GetDpi>(GetProcAddress(LoadLibraryW(L"shcore.dll"), "GetDpiForMonitor"));
        if (get)
            get(m, 0, &x, &y);
        dock.dpi = x / 96.f;
    }
    void request(Service id, std::string line, std::string key = "", bool write = false)
    {
        if (test && write)
            return;
        auto &c = channels[id];
        if (!c)
            c = std::make_unique<Channel>(id, *bus);
        if (key.empty())
            key = line;
        if (!write && c->busy && c->current.key == key && key == "list" && id != Service::windows)
            return;
        c->enqueue(base, {std::move(key), std::move(line), write});
    }
    void read(Service id)
    {
        if (id == Service::windows)
            request(id, "list");
        else if (id == Service::volume)
            request(id, "get");
        else if (id == Service::radio)
            request(id, "radios");
        else
            request(id, R"({"action":"list"})", "list");
    }
    void refresh()
    {
        if (mode == "brightness")
            read(Service::display);
        if (mode == "volume")
        {
            read(Service::audio);
            read(Service::volume);
        }
        if (mode == "wifi")
        {
            read(Service::radio);
            read(Service::wireless);
        }
    }
    void closePanel()
    {
        if (mode.empty())
            return;
        mode.clear();
        password.clear();
        panel.px = panel.py = -1;
        panel.inside = false;
        selectedNetwork.clear();
        activeSlider.clear();
        drawn.clear();
        opticalFrame = false;
        knobs.clear();
        down = {};
        panel.hits.clear();
        bar.dirty = true;
        ShowWindow(panel.hwnd, SW_HIDE);
        panel.surface.reset();
    }
    void open(std::string next, int x)
    {
        if (next == mode)
        {
            closePanel();
            return;
        }
        closePanel();
        if (!panel.surface)
            panel.surface = std::make_unique<Surface>(gpu, panel.hwnd);
        anchor = x;
        mode = next;
        scroll = 0;
        positionPanel();
        bar.dirty = true;
        if (!test)
            SetForegroundWindow(panel.hwnd);
        refresh();
    }
    void rebuild()
    {
        if (preview)
            forgetPreview();
        auto old = std::move(tiles);
        tiles.clear();
        auto norm = [](const std::string &s) {
            auto p = lower(wide(s));
            if (fs::path(p).filename() == L"dingtalklauncher.exe")
                p = (fs::path(p).parent_path() / L"dingtalk.exe").wstring();
            return p;
        };
        std::map<std::wstring, size_t> slots;
        for (auto &p : state.pins)
        {
            const auto path = stringOf(p, "path");
            if (path.empty())
                continue;
            const auto actual = stringOf(p, "target", path);
            slots[norm(actual)] = tiles.size();
            tiles.push_back({stringOf(p, "name"), path, actual, stringOf(p, "icon")});
        }
        for (auto &w : state.windows)
        {
            auto path = stringOf(w, "path");
            if (path.empty() || w.value("pid", 0u) == GetCurrentProcessId())
                continue;
            auto id = norm(path);
            if (!slots.count(id))
            {
                if (!state.prefs.value("showRunning", true) || tiles.size() >= state.pins.size() + 10)
                    continue;
                slots[id] = tiles.size();
                tiles.push_back({utf(fs::path(wide(path)).stem().wstring()), path, path});
            }
            tiles[slots[id]].windows.push_back(
                HWND(uintptr_t(_strtoui64(stringOf(w, "hwnd").c_str(), nullptr, 10))));
        }
        if (state.prefs.value("calendar", true))
            tiles.push_back({"calendar"});
        tiles.push_back({"settings"});
        if (hover >= int(tiles.size()))
            hover = -1;
        rects();
        std::set<std::string> keep;
        for (auto &tile : tiles)
        {
            if (tile.path.empty())
                continue;
            const auto hwnd = tile.windows.empty() ? 0 : uintptr_t(tile.windows.front());
            json req = {{"path", tile.path},
                        {"target", tile.actual},
                        {"custom", tile.icon},
                        {"hwnd", std::to_string(hwnd)},
                        {"size", state.prefs.value("size", 52)},
                        {"zoom", zoom},
                        {"dpi", dock.dpi}};
            tile.key = req.dump();
            keep.insert(tile.key);
            for (auto &prev : old)
                if (tile.key == prev.key)
                {
                    tile.zoom = prev.zoom;
                    tile.shift = prev.shift;
                    tile.startZoom = prev.startZoom;
                    tile.startShift = prev.startShift;
                }
            if (!bitmaps.count(tile.key))
                resolver->queue(tile.key, req);
        }
        for (auto it = bitmaps.begin(); it != bitmaps.end();)
            if (!keep.count(it->first))
                it = bitmaps.erase(it);
            else
                ++it;
    }
    void upload(Art &art)
    {
        auto &p = art.icon.image;
        if (!p.w || !p.h)
            return;
        Texture tex;
        tex.w = p.w;
        tex.h = p.h;
        auto props = D2D1::BitmapProperties1(
            D2D1_BITMAP_OPTIONS_NONE,
            D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED));
        check(gpu.dc->CreateBitmap(D2D1::SizeU(p.w, p.h), p.bytes.data(), p.w * 4, &props, &tex.bitmap));
        bitmaps[art.key] = std::move(tex);
        dock.dirty = true;
    }
    void artPosition(int next)
    {
        if (next == hover)
            return;
        forgetPreview();
        page = 0;
        if (next >= 0)
            SetTimer(dock.hwnd, 8, 460, nullptr);
        for (auto &t : tiles)
        {
            t.startZoom = t.zoom;
            t.startShift = t.shift;
        }
        hover = next;
        motionTime = GetTickCount64();
        schedule();
    }
    void schedule()
    {
        if (!framePending)
        {
            framePending = true;
            PostMessageW(dock.hwnd, animate, 0, 0);
        }
    }
    bool opticalFrame = false, trackMoved = false;
    int reusedLayers = 0;
    void motion()
    {
        auto now = GetTickCount64();
        float dt = std::min(.05f, (now - lastFrame) * .001f);
        lastFrame = now;
        bool moving = false;
        if (motionTime)
        {
            float x = curve(float(now - motionTime) / (design::easeSeconds * 1000), design::ease0,
                            design::ease1, design::ease2, design::ease3);
            if (!state.prefs.value("motion", true))
                x = 1;
            for (int i = 0; i < int(tiles.size()); i++)
            {
                int dist = abs(i - hover);
                float factor = hover < 0 || preview ? 0 : dist == 0 ? 1.f : dist == 1 ? .36f : 0;
                float shift =
                    preview || hover < 0 || i == hover ? 0 : (i < hover ? -1 : 1) * (dist == 1 ? .57f : .73f);
                auto &t = tiles[i];
                t.zoom = lerp(t.startZoom, factor, x);
                t.shift = lerp(t.startShift, shift, x);
            }
            dock.dirty = true;
            if (x >= 1)
                motionTime = 0;
            else
                moving = true;
        }
        if (clicked >= 0)
        {
            if (now - clickTime > design::bounceSeconds * 1000)
                clicked = -1;
            else
                moving = true;
            dock.dirty = true;
        }
        // Re-evaluate the live lens on every animation frame. Reuse the
        // GPU foreground and hit map unless the content or pointer changed.
        bool lensMoving = false;
        trackMoved = false;
        for (auto &entry : knobs)
        {
            auto &lens = entry.second;
            float previous = lens.position.x;
            bool active = lens.step(dt);
            trackMoved |= previous != lens.position.x;
            lensMoving |= active || trackMoved;
        }
        if (lensMoving)
        {
            opticalFrame = !panel.dirty && !drawn.empty() && panel.surface && panel.surface->front;
            moving = true;
            panel.dirty = true;
        }
        if (moving)
            schedule();
    }
    HTHUMBNAIL thumbnail = nullptr;
    bool preview = false;
    int page = 0;
    std::wstring caption;
    void forgetPreview()
    {
        KillTimer(dock.hwnd, 8);
        preview = false;
        if (thumbnail)
        {
            DwmUnregisterThumbnail(thumbnail);
            thumbnail = nullptr;
        }
    }
    Rect tipRect() const
    {
        float d = (side ? dock.h : dock.w) * .5f - span * .5f + 19 + (hover + .5f) * step;
        float w = preview ? 230 : std::clamp(22.f + float(tiles[hover].name.size()) * 8, 55.f, 180.f);
        float h = preview ? (side ? 145.f : 158.f) : 29;
        float away = thick + 8 + (preview ? 12 : iconSize * (zoom - 1) + 14);
        if (side)
            return {left ? away : dock.w - away - w, std::clamp(d - h / 2, 0.f, std::max(0.f, dock.h - h)), w,
                    h};
        return {std::clamp(d - w / 2, 0.f, std::max(0.f, dock.w - w)), dock.h - away - h, w, h};
    }
    void startPreview()
    {
        forgetPreview();
        if (hover < 0 || hover >= int(tiles.size()) || hidden || !state.prefs.value("preview", true))
            return;
        auto &item = tiles[hover];
        if (item.windows.empty() && !test)
            return;
        if (page >= int(item.windows.size()))
            page = 0;
        HWND source = test ? bar.hwnd : item.windows[page];
        if (!IsWindow(source))
            return;
        preview = true;
        caption = wide(item.name);
        for (auto &w : state.windows)
            if (stringOf(w, "hwnd") == std::to_string(uintptr_t(source)))
                caption = wide(stringOf(w, "title", item.name));
        auto r = tipRect();
        if (SUCCEEDED(DwmRegisterThumbnail(dock.hwnd, source, &thumbnail)))
        {
            SIZE sz{};
            if (SUCCEEDED(DwmQueryThumbnailSourceSize(thumbnail, &sz)) && sz.cx > 0 && sz.cy > 0)
            {
                float ratio = std::min((r.w - 16) / sz.cx, (r.h - 40) / sz.cy);
                float x = r.x + (r.w - ratio * sz.cx) / 2, y = r.y + 8 + (r.h - 40 - ratio * sz.cy) / 2;
                DWM_THUMBNAIL_PROPERTIES props{};
                props.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY;
                props.rcDestination = {lroundf(x * dock.dpi), lroundf(y * dock.dpi),
                                       lroundf((x + ratio * sz.cx) * dock.dpi),
                                       lroundf((y + ratio * sz.cy) * dock.dpi)};
                props.fVisible = TRUE;
                props.opacity = 255;
                auto result = DwmUpdateThumbnailProperties(thumbnail, &props);
                if (test)
                    measurements["thumbnailBound"] = SUCCEEDED(result);
                if (FAILED(result))
                {
                    DwmUnregisterThumbnail(thumbnail);
                    thumbnail = nullptr;
                }
            }
        }
        motionTime = GetTickCount64();
        for (auto &t : tiles)
        {
            t.startZoom = t.zoom;
            t.startShift = t.shift;
        }
        dock.dirty = true;
        schedule();
    }
    void drawTip()
    {
        if (hover < 0 || hover >= int(tiles.size()) || hidden)
            return;
        auto r = tipRect();
        gpu.fill(r, preview ? 16 : 11, 0x182439, .93f);
        if (!preview)
        {
            gpu.text(wide(tiles[hover].name), {r.x + 10, r.y, r.w - 20, r.h}, 13, 0xffffff, 400,
                     DWRITE_TEXT_ALIGNMENT_CENTER);
            return;
        }
        Rect shot = {r.x + 8, r.y + 8, r.w - 16, r.h - 40};
        gpu.fill(shot, 9, 0x101727);
        if (!thumbnail)
            gpu.text(L"点击切换窗口", shot, 13, 0xffffff, 400, DWRITE_TEXT_ALIGNMENT_CENTER);
        dock.add({r.x - 8, r.y - 8, r.w + 16, r.h + 22}, "preview");
        gpu.text(caption, {r.x + 31, r.y + r.h - 29, r.w - 62, 22}, 13, 0xffffff, 400,
                 DWRITE_TEXT_ALIGNMENT_CENTER);
        if (tiles[hover].windows.size() > 1)
        {
            for (int n = 0; n < 2; n++)
            {
                Rect button = {r.x + (n ? r.w - 28 : 4), r.y + r.h - 31, 24, 25};
                gpu.symbol(n ? "ChevronRight" : "ChevronLeft", {button.x + 4, button.y + 4, 16, 16},
                           0xffffff);
                dock.add(button, n ? "next" : "previous");
            }
        }
    }

    void drawDock()
    {
        auto &v = dock;
        auto &s = *v.surface;
        auto &p = state.prefs;
        if (hidden)
        {
            s.card({0, 0, v.w, v.h}, 1, 0, 0.01f, -1, -1);
            v.add({0, 0, v.w, v.h}, "wake");
            return;
        }
        float length = side ? v.h : v.w, depth = side ? v.w : v.h;
        float edge = left ? design::dockInset : depth - thick - design::dockInset;
        auto orient = [&](float a, float b, float w, float h) -> Rect {
            return side ? Rect{b, a, h, w} : Rect{a, b, w, h};
        };
        auto slab = orient((length - span) / 2, edge, span, thick);
        std::string theme = p.value("theme", "ocean");
        s.card(slab, 26,
               theme == "pearl" ? design::dockpearl
               : theme == "ink" ? design::dockink
                                : design::dockocean,
               p.value("dockOpacity", 48.f) / 100, v.px, v.py);
        s.begin();
        gpu.fill({slab.x + 26, slab.y, slab.w - 52, 1}, 0, 0xffffff, .53f);
        for (int i = 0; i < int(tiles.size()); i++)
        {
            auto &t = tiles[i];
            float z = iconSize * (1 + t.zoom * (zoom - 1));
            float anchor = (length - span) * .5f + 19 + (i + .5f) * step;
            float axis = anchor + t.shift * iconSize * (zoom - 1);
            float mid = edge + thick * .5f + (left ? 1 : -1) * (z - iconSize) / 2;
            auto r = orient(axis - z / 2, mid - z / 2, z, z);
            if (i == clicked)
            {
                float elapsed = float(GetTickCount64() - clickTime) / (design::bounceSeconds * 1000);
                constexpr float times[] = {0, .36f, .72f, .85f, 1}, lift[] = {0, .30f, .05f, .10f, 0};
                for (int j = 1; j < 5; j++)
                    if (elapsed < times[j])
                    {
                        float q = (elapsed - times[j - 1]) / (times[j] - times[j - 1]);
                        r.y -= z * lerp(lift[j - 1], lift[j], curve(q, 0, 0, .58f, 1));
                        break;
                    }
            }
            if (!motionTime && i != clicked)
            {
                r.x = roundf(r.x * v.dpi) / v.dpi;
                r.y = roundf(r.y * v.dpi) / v.dpi;
            }
            if (t.path.empty())
            {
                Rect tile = {r.x + .04f * z, r.y + .04f * z, z * .92f, z * .92f};
                if (t.name == "calendar")
                {
                    SYSTEMTIME local;
                    GetLocalTime(&local);
                    gpu.fill(tile, z * .22f, 0xfefefe);
                    gpu.fill({tile.x, tile.y, tile.w, z * .27f}, z * .13f, 0xf64d54);
                    gpu.fill({tile.x, tile.y + z * .14f, tile.w, z * .13f}, 0, 0xf64d54);
                    auto day = std::wstring(L"星期") + L"日一二三四五六"[local.wDayOfWeek];
                    gpu.text(day, {tile.x, tile.y, tile.w, z * .27f}, z * .16f, 0xffffff, 650,
                             DWRITE_TEXT_ALIGNMENT_CENTER);
                    gpu.text(std::to_wstring(local.wDay), {tile.x, tile.y + .27f * z, tile.w, .65f * z},
                             .48f * z, 0x1a2133, 550, DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                else
                {
                    gpu.fill(tile, z * .22f, 0x347de4);
                    gpu.symbol("Settings2", {r.x + z * .155f, r.y + z * .155f, z * .69f, z * .69f}, 0xffffff);
                }
            }
            else if (bitmaps.count(t.key))
            {
                auto &image = bitmaps.at(t.key);
                float k = z / std::max(image.w, image.h);
                auto bounds = D2D1::RectF(r.x + (z - k * image.w) / 2, r.y + (z - k * image.h) / 2,
                                          r.x + (z + k * image.w) / 2, r.y + (z + k * image.h) / 2);
                gpu.dc->DrawBitmap(image.bitmap.Get(), bounds, 1, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC);
            }
            else
                gpu.symbol("Monitor", r, 0xffffff);
            if (!t.windows.empty())
                gpu.fill(orient(axis - 2.5f, left ? edge + 4 : edge + thick - 9, 5, 5), 2.5f, 0xf6faff);
            v.add(orient(axis - std::max(step, z) / 2, left ? edge : edge - z + iconSize, std::max(step, z),
                         thick + z - iconSize),
                  "item", std::to_string(i));
        }
        drawTip();
        s.end();
    }
    void drawBar()
    {
        auto &s = *bar.surface;
        auto &p = state.prefs;
        if (tucked)
        {
            s.card({0, 0, bar.w, 2}, 1, 0, .01f, -1, -1);
            return;
        }
        auto theme = p.value("theme", "ocean");
        auto ink = theme == "pearl" && p.value("barOpacity", 28) > 45 ? 0x13243cu : 0xffffffu;
        s.card({0, 0, bar.w, 34}, 12,
               theme == "pearl" ? design::barpearl
               : theme == "ink" ? design::barink
                                : design::barocean,
               p.value("barOpacity", 28.f) / 100, bar.px, bar.py);
        s.begin();
        float symbol = p.value("barIconSize", 16.f), gap = p.value("barGap", 17.f);
        float x = 12;
        auto button = [&](const std::string &key, std::string glyph, std::wstring label, float textWidth,
                          bool right) {
            float width = gap + (glyph.empty() ? 0 : symbol + (label.empty() ? 0 : 5)) + textWidth;
            if (right)
                x -= width;
            Rect r{x, 2, width, 30};
            if (r.has(bar.px, bar.py) || mode == key)
                gpu.fill(r, 8, ink, .21f);
            float left = x + gap / 2;
            if (!glyph.empty())
            {
                gpu.symbol(glyph, {left, 17 - symbol / 2, symbol, symbol}, ink);
                left += symbol + 5;
            }
            if (!label.empty())
                gpu.text(label, {left, 1, textWidth, 32}, key == "calendar" ? 14 : 13, ink,
                         key == "active" || key == "calendar" ? 650 : 500);
            bar.add(r, key);
            if (!right)
                x += width;
        };
        auto renderItem = [&](std::string key, bool right) {
            if (key == "menu")
                button(key, "Orbit", L"", 0, right);
            if (key == "active")
                button(key, "", activeTitle, std::min(bar.w * .28f, 12.f + float(activeTitle.size()) * 9),
                       right);
            if (key == "desktop")
                button(key, "Monitor", L"显示桌面", 58, right);
            if (key == "folders")
                button(key, "Laptop", L"", 0, right);
            if (key == "settings")
                button(key, "", L"偏好设置", 60, right);
            if (key == "calendar")
                button(key, "", clockText, clockText.size() * 9.5f, right);
            if (key == "controls")
                button(key, "SlidersHorizontal", L"", 0, right);
            if (key == "battery")
            {
                SYSTEM_POWER_STATUS battery{};
                GetSystemPowerStatus(&battery);
                bool show = p.value("batteryPercent", true) && battery.BatteryLifePercent <= 100;
                button(key, battery.ACLineStatus == 1 ? "BatteryCharging" : "Battery",
                       show ? percent(battery.BatteryLifePercent) : L"", show ? 36 : 0, right);
            }
            if (key == "wifi")
                button(key, state.wifi == 0 ? "WifiOff" : "Wifi", L"", 0, right);
            if (key == "bluetooth")
                button(key, state.bluetooth == 0 ? "BluetoothOff" : "Bluetooth", L"", 0, right);
            if (key == "brightness" || key == "volume")
            {
                bool show = p.value(key + "Percent", true);
                button(key,
                       key == "brightness" ? "Sun"
                       : state.muted       ? "VolumeX"
                                           : "Volume2",
                       show ? percent(key == "brightness" ? state.brightness : state.volume) : L"",
                       show ? 36 : 0, right);
            }
        };
        auto layout = p["barLayout"];
        for (auto &k : layout["left"])
            renderItem(k.get<std::string>(), false);
        x = bar.w - 12;
        auto &group = layout["right"];
        for (auto i = group.rbegin(); i != group.rend(); ++i)
            renderItem(i->get<std::string>(), true);
        s.end();
    }
    void head()
    {
        bool wifi = mode == "wifi";
        gpu.text(wifi               ? L"Wi-Fi"
                 : mode == "volume" ? L"声音输出"
                                    : L"显示器亮度",
                 {28, 20, 195, 32}, design::headingSize, 0x1d2f49, 650);
        for (int i = 0; i < 2; i++)
        {
            float d = design::headingButton;
            Rect r = {318 - i * 37.f, 23, d, d};
            if (i && wifi)
            {
                r = {233, 22, 77, 28};
                gpu.symbol("RefreshCw", {242, 29, 14, 14}, 0x1762c7);
                gpu.text(channels[Service::wireless] && channels[Service::wireless]->busy ? L"扫描中"
                                                                                          : L"刷新",
                         {260, 23, 50, 26}, 13, 0x1762c7);
            }
            else
            {
                gpu.fill(r, d / 2, 0x1c4666, r.has(panel.px, panel.py) ? .15f : .067f);
                gpu.symbol(i ? "RefreshCw" : "X", {r.x + 6, r.y + 6, 15, 15}, 0x1d2f49);
            }
            panel.add(r, i ? "refresh" : "close");
        }
    }
    void paintTrack(const Lens &l)
    {
        auto r = l.track;
        bool toggle = l.toggle;
        gpu.fill(r, r.h / 2, 0xc6c5c9);
        Rect filled = r;
        if (!toggle)
            filled.w = std::max(r.h, r.w * sat(l.position.x));
        gpu.fill(filled, r.h / 2, 0x2676ed, toggle ? sat(l.position.x) : 1);
    }
    void slider(std::string id, Rect r, float value, bool toggle = false)
    {
        auto &l = knobs[id];
        l.track = r;
        l.toggle = toggle;
        auto svc = toggle ? Service::radio : mode == "volume" ? Service::volume : Service::display;
        bool pending =
            channels.count(svc) && channels[svc] && channels[svc]->busy && channels[svc]->current.write;
        if (!l.initialized)
        {
            l.initialized = true;
            l.target = l.position.x = value;
        }
        else if (!l.held && !pending && fabsf(l.target - value) > .0001f)
        {
            l.target = value;
            schedule();
        }
        paintTrack(l);
        drawn.push_back(&l);
        panel.add({r.x, r.y - 9, r.w, r.h + 18}, "slider", id);
    }
    void panelBody(bool front)
    {
        float y = 62;
        auto &v = panel;
        auto title = [&](const std::string &glyph, std::wstring name, int amount, float yy) {
            gpu.symbol(glyph, {41, yy + 2, 17, 17}, 0x273a53);
            gpu.text(name, {66, yy, 192, 21}, 14, 0x1d2f49, 600);
            gpu.text(amount < 0 ? L"无法读取" : percent(amount), {255, yy, 76, 21}, 13, 0x31619b, 650,
                     DWRITE_TEXT_ALIGNMENT_TRAILING);
        };
        auto row = [&](float top, float h, float radius = design::cardRadius) {
            gpu.fill({26, top, 320, h}, radius, 0xffffff, .92f);
            gpu.fill({27, top + 1, 318, h - 2}, radius - 1, 0xfafcff, .95f);
        };
        auto amount = [&](const std::string &key, int value) {
            if (knobs.count(key) && knobs.at(key).held)
                return int(std::round(knobs.at(key).target * 100));
            return value;
        };
        if (front)
            head();
        auto service = mode == "wifi"         ? Service::wireless
                       : mode == "brightness" ? Service::display
                                              : Service::audio;
        auto error = state.errors[service];
        if (gpu.spec["messages"].contains(error))
            error = gpu.spec["messages"][error].get<std::string>();
        if (mode == "volume" && !state.errors[Service::volume].empty())
            error = state.errors[Service::volume];
        if (mode == "wifi" && !state.errors[Service::radio].empty())
            error = state.errors[Service::radio];
        if (!error.empty())
        {
            if (front)
                gpu.text(wide(error), {26, y, 320, 26}, 12, 0x9f342a);
            y += 30;
        }
        if (mode == "brightness")
        {
            gpu.dc->PushAxisAlignedClip(D2D1::RectF(8, y, 364, v.h - 14), D2D1_ANTIALIAS_MODE_ALIASED);
            float rowY = y - scroll;
            for (auto &item : state.displays)
            {
                auto id = stringOf(item, "id");
                int value = item["value"].is_number() ? item["value"].get<int>() : -1;
                bool internal = item["internal"] == true;
                bool writable = item["writable"] == true && value >= 0;
                if (rowY + 110 > y && rowY < v.h - 14)
                {
                    if (!front)
                    {
                        row(rowY, writable ? 100 : 106);
                        if (writable && rowY + 76 >= y && rowY + 76 < v.h - 14)
                            slider(id, {41, rowY + 72, 290, 8}, value / 100.f);
                    }
                    else
                    {
                        auto caption = std::wstring(internal ? L"内置显示器" : L"外接显示器") +
                                       (item["primary"] == true ? L" · 主屏" : L"");
                        gpu.text(caption, {41, rowY + 12, 174, 18}, 12, 0x516887);
                        gpu.text(wide(stringOf(item, "method")), {200, rowY + 12, 131, 18}, 11, 0x516887, 500,
                                 DWRITE_TEXT_ALIGNMENT_TRAILING);
                        title(internal ? "Laptop" : "Monitor", wide(stringOf(item, "name")),
                              amount(id, value), rowY + 39);
                        if (!writable)
                            gpu.text(wide(stringOf(item, "reason", "无法调节亮度")), {41, rowY + 73, 290, 24},
                                     12, 0x516887);
                    }
                }
                rowY += (writable ? 100 : 106) + design::cardGap;
            }
            if (front && state.displays.empty())
                gpu.text(L"正在读取…", {26, y, 320, 26}, 13, 0x516887);
            gpu.dc->PopAxisAlignedClip();
            maxScroll = std::max(0, int(rowY + scroll - v.h + 14));
        }
        else if (mode == "volume")
        {
            if (!front)
            {
                row(y, 73);
                if (state.volume >= 0)
                    slider("volume", {41, y + 44, 290, 8}, state.volume / 100.f);
                row(y + 111, v.h - y - 138);
            }
            else
            {
                title(state.muted ? "VolumeX" : "Volume2", state.muted ? L"已静音" : L"输出音量",
                      amount("volume", state.volume), y + 9);
                panel.add({41, y + 6, 170, 26}, "mute");
                gpu.text(L"播放设备", {30, y + 80, 120, 24}, 12, 0x516887);
                gpu.text(L"选择设备切换默认输出", {148, y + 80, 192, 24}, 12, 0x516887, 500,
                         DWRITE_TEXT_ALIGNMENT_TRAILING);
                float top = y + 115 - scroll;
                gpu.dc->PushAxisAlignedClip(D2D1::RectF(34, y + 115, 338, v.h - 31),
                                            D2D1_ANTIALIAS_MODE_ALIASED);
                for (auto &item : state.outputs)
                {
                    auto name = wide(stringOf(item, "name"));
                    auto id = stringOf(item, "id");
                    bool active = item["active"] == true, playing = item["playing"] == true,
                         pending = state.pendingOutput == id;
                    Rect rr = {34, top, 304, design::audioRow};
                    if (rr.has(panel.px, panel.py))
                        gpu.fill(rr, 12, 0x2676ed, .07f);
                    gpu.fill({41, top + 8, 32, 32}, 16, active ? 0x2376ee : 0xeaf1fb);
                    bool monitor = false;
                    for (auto &display : state.displays)
                        if (!display.value("internal", false) &&
                            name.find(wide(stringOf(display, "name"))) == 0)
                            monitor = true;
                    std::string sym =
                        std::regex_search(
                            utf(name), std::regex("耳机|headset|headphone|airpods|buds", std::regex::icase))
                            ? "Headphones"
                        : monitor ? "Monitor"
                                  : "Speaker";
                    gpu.symbol(sym, {48, top + 15, 18, 18}, active ? 0xffffff : 0x506788);
                    gpu.text(
                        name,
                        {83, top + (active || playing || pending ? 4.f : 13.f), active ? 219.f : 245.f, 22},
                        13, 0x273a53);
                    if (active)
                        gpu.symbol("Check", {314, top + 16, 17, 17}, 0x2376ee);
                    if (active || pending)
                        gpu.text(pending ? L"正在切换…" : L"默认输出", {83, top + 25, 78, 18}, 11, 0x2068c9);
                    if (playing)
                    {
                        float start = active ? 139.f : 83.f;
                        gpu.symbol("AudioLines", {start, top + 27, 14, 14}, 0x2068c9);
                        gpu.text(L"正在播放", {start + 17, top + 25, 90, 18}, 11, 0x2068c9);
                    }
                    if (!active && state.pendingOutput.empty() && top + rr.h > y + 115 && top < v.h - 31)
                    {
                        float clip = std::max(top, y + 115);
                        panel.add({34, clip, 304, std::min(top + rr.h, v.h - 31) - clip}, "output", id);
                    }
                    top += rr.h;
                }
                if (state.outputs.empty())
                    gpu.text(L"未检测到可用的播放设备", {43, top, 283, 36}, 13, 0x516887);
                gpu.dc->PopAxisAlignedClip();
                maxScroll = std::max(0, int(top + scroll - v.h + 31));
            }
        }
        else
            wifi(front, y, row);
    }
    template <class Row> void wifi(bool front, float y, Row row)
    {
        bool enabled = state.wifi == 1;
        if (!front)
        {
            row(y, 54, design::wifiRadius);
            if (state.wifi != -1)
                slider("wifi", {281, y + 16, 50.23f, 22},
                       expectedRadio < 0 ? float(enabled) : float(expectedRadio), true);
        }
        else
        {
            gpu.fill({39, y + 11, 32, 32}, 16, enabled ? 0x2476ea : 0xeaf0f8);
            gpu.symbol(enabled ? "Wifi" : "WifiOff", {46, y + 18, 18, 18}, enabled ? 0xffffff : 0x486887);
            std::wstring status = expectedRadio < 0 ? (enabled          ? L"已开启"
                                                       : state.wifi < 0 ? L"不可用"
                                                                        : L"已关闭")
                                                    : (expectedRadio ? L"正在开启…" : L"正在关闭…");
            gpu.text(status, {81, y, 174, 54}, 14, 0x20334e, 600);
        }
        float clipTop = y + 66;
        if (!enabled || state.networks.empty())
        {
            if (front)
                gpu.text(!enabled ? (state.wifi < 0 ? L"此设备暂不可用" : L"Wi-Fi 已关闭")
                                  : L"正在查找附近的网络…",
                         {32, clipTop + 80, 306, 60}, 13, 0x647990, 500, DWRITE_TEXT_ALIGNMENT_CENTER);
            return;
        }
        gpu.dc->PushAxisAlignedClip(D2D1::RectF(22, clipTop, 350, panel.h - 19), D2D1_ANTIALIAS_MODE_ALIASED);
        float top = clipTop - scroll;
        for (int group = 0; group < 3; group++)
        {
            std::vector<const json *> entries;
            for (auto &network : state.networks)
            {
                if ((network.value("connected", false) ? 0 : network.value("saved", false) ? 1 : 2) == group)
                    entries.push_back(&network);
            }
            if (entries.empty())
                continue;
            if (front)
                gpu.text(group == 0   ? L"当前网络"
                         : group == 1 ? L"已保存的网络"
                                      : L"其他网络",
                         {34, top, 240, 18}, 12, 0x536985, 600);
            top += 24;
            float size = entries.size() * design::wifiRow;
            for (auto item : entries)
                if (stringOf(*item, "id") == selectedNetwork)
                    size += 72;
            if (!front)
                row(top, size, design::wifiRadius);
            for (auto ptr : entries)
            {
                auto &network = *ptr;
                bool connected = network.value("connected", false);
                auto id = stringOf(network, "id");
                bool unsupported = network.value("unsupported", false);
                auto visible = [&](Rect r, std::string cmd) {
                    float bottom = std::min(r.y + r.h, panel.h - 19);
                    r.y = std::max(r.y, clipTop);
                    r.h = bottom - r.y;
                    if (r.h > 0)
                        panel.add(r, cmd, id);
                };
                if (front)
                {
                    int signal = network.value("signal", 0);
                    Rect bounds = {26, top, 320, design::wifiRow};
                    if (bounds.has(panel.px, panel.py))
                        gpu.fill(bounds, 15, 0x2676ed, .055f);
                    gpu.fill({38, top + 11, 32, 32}, 16, connected ? 0x2476ea : 0xeaf0f8);
                    gpu.symbol(signal >= 75   ? "Wifi"
                               : signal >= 40 ? "WifiHigh"
                                              : "WifiLow",
                               {45, top + 18, 18, 18}, connected ? 0xffffff : 0x486887);
                    gpu.text(wide(stringOf(network, "name")),
                             {79, top + (connected || unsupported ? 7.f : 16.f), 163, 23}, 13, 0x20334e);
                    if (connected || unsupported)
                        gpu.text(connected ? L"已连接" : L"暂不支持", {79, top + 28, 130, 17}, 11, 0x1362c2);
                    if (network.value("secure", false))
                        gpu.symbol("LockKeyhole", {252, top + 20, 13, 13}, 0x607995);
                    if (!unsupported && id != selectedNetwork)
                    {
                        gpu.fill({275, top + 14, 58, 27}, 13, connected ? 0xedf2f8 : 0xe8f1ff);
                        gpu.text(state.networkPending == id ? L"处理中"
                                 : connected                ? L"断开"
                                                            : L"连接",
                                 {275, top + 14, 58, 27}, 12, 0x155fbc, 600, DWRITE_TEXT_ALIGNMENT_CENTER);
                        if (state.networkPending.empty() && selectedNetwork.empty())
                            visible(bounds, "network");
                    }
                }
                top += design::wifiRow;
                if (id == selectedNetwork)
                {
                    if (front)
                    {
                        gpu.fill({40, top, 290, 30}, 10, 0xe8f1ff);
                        gpu.text(password.empty() ? L"输入网络密码" : std::wstring(password.size(), L'•'),
                                 {48, top, 268, 30}, 13, 0x273a53);
                        for (int j = 0; j < 2; j++)
                        {
                            Rect b = {198 + j * 68.f, top + 34, 62, 28};
                            gpu.text(j ? L"连接" : L"取消", b, 13, 0x155fbc, 600,
                                     DWRITE_TEXT_ALIGNMENT_CENTER);
                            visible(b, j ? "connect" : "cancel");
                        }
                    }
                    top += 72;
                }
            }
            top += 14;
        }
        maxScroll = std::max(0, int(top + scroll - panel.h + 12));
        gpu.dc->PopAxisAlignedClip();
    }
    void drawPanel()
    {
        auto &s = *panel.surface;
        if (opticalFrame)
        {
            opticalFrame = false;
            ++reusedLayers;
            if (trackMoved)
            {
                // Redraw just the track into the retained back texture. Labels,
                // cards and icons stay live on the unmodified front texture.
                s.restoreBackground();
                s.begin();
                for (auto lens : drawn)
                    paintTrack(*lens);
                s.end();
                s.prepareInputs();
            }
            s.lenses(drawn);
            return;
        }
        s.card({8, 5, panel.w - 16, panel.h - 14}, 25, 0xf2f7ff, .95f, panel.px, panel.py);
        drawn.clear();
        s.begin();
        panelBody(false);
        s.end();
        if (drawn.empty())
        {
            s.begin();
            panelBody(true);
            s.end();
        }
        else
        {
            s.prepareInputs();
            s.begin(true);
            panelBody(true);
            s.end();
            if (exportFrames && panel.captureName == "brightness")
            {
                auto ext = "-" + std::to_string(s.width) + "x" + std::to_string(s.height) + ".bgra";
                s.capture(report / ("background" + ext), s.back.Get());
                s.capture(report / ("foreground" + ext), s.front.Get());
                s.capture(report / ("pre" + ext));
                s.inspect(*drawn[0], report / ("bindings" + ext));
            }
            s.lenses(drawn);
        }
    }
    void draw()
    {
        for (auto v : {&dock, &bar, &panel})
        {
            if (!v->dirty || !v->surface || !v->surface->swap || !IsWindowVisible(v->hwnd))
                continue;
            auto began = steady_clock::now();
            if (v != &panel || !opticalFrame)
                v->hits.clear();
            v->dirty = false;
            if (v == &dock)
                drawDock();
            else if (v == &bar)
                drawBar();
            else
                drawPanel();
            if (exportFrames && !v->captureName.empty())
            {
                auto filename = v->captureName + "-" + std::to_string(v->surface->width) + "x" +
                                std::to_string(v->surface->height) + ".bgra";
                v->surface->capture(report / filename);
                v->captureName.clear();
            }
            if (test && !exportFrames)
                timings.push_back(duration<double, std::milli>(steady_clock::now() - began).count());
            v->surface->present();
            frames++;
        }
    }
    void setValue(const std::string &id, int value)
    {
        if (test)
        {
            measurements["writeBlocked"] = true;
            return;
        }
        value = std::clamp(value, 0, 100);
        if (id == "volume")
        {
            expectedVolume = value;
            request(Service::volume, "volume " + std::to_string(value), "volume", true);
            return;
        }
        if (id == "wifi")
        {
            expectedRadio = value >= 50;
            if (state.wifi >= 0)
                request(Service::radio, value >= 50 ? "wifi 1" : "wifi 0", "wifi", true);
            return;
        }
        for (auto &item : state.displays)
            if (stringOf(item, "id") == id && item.value("writable", false))
            {
                request(Service::display, json{{"action", "set"}, {"id", id}, {"value", value}}.dump(), id,
                        true);
                return;
            }
    }
    void network(const std::string &id, bool submit)
    {
        for (auto &item : state.networks)
        {
            if (stringOf(item, "id") != id || item.value("unsupported", false))
                continue;
            bool connected = item.value("connected", false);
            if (!connected && item.value("needsPassword", false) && !submit)
            {
                selectedNetwork = id;
                password.clear();
                panel.dirty = true;
                return;
            }
            if (submit && password.empty())
                return;
            json args = {{"action", connected ? "disconnect" : "connect"}, {"id", id}};
            if (submit)
                args["password"] = utf(password);
            state.networkPending = id;
            request(Service::wireless, args.dump(), "connect", true);
            selectedNetwork.clear();
            password.clear();
            return;
        }
    }
    void action(View &v, const Hit &hit)
    {
        auto cmd = hit.command;
        if (cmd == "brightness" || cmd == "volume" || cmd == "wifi")
        {
            open(cmd, v.x + lroundf((hit.rect.x + hit.rect.w / 2) * v.dpi));
            return;
        }
        if (test)
        {
            if (cmd == "refresh")
            {
                measurements["refreshDispatched"] = true;
                refresh();
            }
            return;
        }
        if (cmd == "close")
            closePanel();
        else if (cmd == "refresh")
        {
            if (mode == "wifi" && state.wifi == 1)
                request(Service::wireless, R"({"action":"scan"})", "scan");
            else
                refresh();
        }
        else if (cmd == "output")
        {
            state.pendingOutput = hit.id;
            request(Service::audio, json{{"action", "select"}, {"id", hit.id}}.dump(), "output", true);
        }
        else if (cmd == "mute")
            request(Service::volume, state.muted ? "mute 0" : "mute 1", "mute", true);
        else if (cmd == "network" || cmd == "connect")
            network(hit.id, cmd == "connect");
        else if (cmd == "cancel")
        {
            selectedNetwork.clear();
            password.clear();
        }
        else if (cmd == "preview" || cmd == "next" || cmd == "previous")
        {
            if (hover < 0 || tiles[hover].windows.empty())
                return;
            auto &wins = tiles[hover].windows;
            if (cmd == "preview")
            {
                HWND target = wins.at(page);
                forgetPreview();
                request(Service::windows, "toggle " + std::to_string(uintptr_t(target)), "toggle", true);
                artPosition(-1);
            }
            else
            {
                page = (page + (cmd == "next" ? 1 : int(wins.size()) - 1)) % int(wins.size());
                startPreview();
            }
        }
        else if (cmd == "item")
        {
            forgetPreview();
            int index = std::stoi(hit.id);
            if (index >= int(tiles.size()))
                return;
            auto &tile = tiles[index];
            if (tile.path.empty())
            {
                menu(v);
                return;
            }
            if (!tile.windows.empty())
            {
                HWND target = tile.windows.front();
                if (tile.windows.size() > 1)
                {
                    HMENU choices = CreatePopupMenu();
                    int n = 1;
                    for (auto w : tile.windows)
                    {
                        WCHAR title[256]{};
                        GetWindowTextW(w, title, 256);
                        AppendMenuW(choices, MF_STRING, n++, title);
                    }
                    POINT pt;
                    GetCursorPos(&pt);
                    int chosen =
                        TrackPopupMenu(choices, TPM_RETURNCMD | TPM_NONOTIFY, pt.x, pt.y, 0, v.hwnd, nullptr);
                    DestroyMenu(choices);
                    if (!chosen)
                        return;
                    target = tile.windows[chosen - 1];
                }
                if (IsWindow(target))
                    request(Service::windows, "toggle " + std::to_string(uintptr_t(target)), "toggle", true);
            }
            else
            {
                auto path = wide(tile.path);
                ShellExecuteW(v.hwnd, L"open", path.c_str(), nullptr, nullptr, SW_SHOWNORMAL);
                if (state.prefs.value("bounce", true))
                {
                    clicked = index;
                    clickTime = GetTickCount64();
                    schedule();
                }
            }
        }
        else if (cmd == "desktop")
            request(Service::windows, "minimize-all", "desktop", true);
        else if (!cmd.empty())
            menu(v);
        v.dirty = true;
    }
    void menu(View &v)
    {
        if (test)
            return;
        HMENU popup = CreatePopupMenu();
        for (auto pair : {std::pair{1, L"显示器亮度"}, std::pair{2, L"声音输出"}, std::pair{3, L"Wi-Fi"},
                          std::pair{4, L"退出 Luma Dock"}})
            AppendMenuW(popup, MF_STRING, pair.first, pair.second);
        POINT pt;
        GetCursorPos(&pt);
        std::vector<HMONITOR> monitors;
        EnumDisplayMonitors(
            nullptr, nullptr,
            [](HMONITOR id, HDC, LPRECT, LPARAM l) -> BOOL {
                reinterpret_cast<std::vector<HMONITOR> *>(l)->push_back(id);
                return TRUE;
            },
            LPARAM(&monitors));
        for (size_t i = 0; i < monitors.size(); i++)
        {
            MONITORINFOEXW info{};
            info.cbSize = sizeof(info);
            if (GetMonitorInfoW(monitors[i], &info))
                AppendMenuW(popup, MF_STRING, 100 + i, info.szDevice);
        }
        int selected = TrackPopupMenu(popup, TPM_RETURNCMD | TPM_NONOTIFY, pt.x, pt.y, 0, v.hwnd, nullptr);
        DestroyMenu(popup);
        if (selected >= 100)
        {
            closePanel();
            reserve(false);
            this->selected = monitors.at(selected - 100);
            monitor();
            reserve(state.prefs.value("top", true));
            rebuild();
        }
        else if (selected == 4)
            PostQuitMessage(0);
        else if (selected)
            open(selected == 1 ? "brightness" : selected == 2 ? "volume" : "wifi", pt.x);
    }
    void pointer(View &v, UINT msg, float x, float y)
    {
        auto previous = v.hit(v.px, v.py);
        v.px = x;
        v.py = y;
        auto h = v.hit(x, y);
        if (msg == WM_MOUSEMOVE)
        {
            if (!v.inside)
            {
                v.inside = true;
                if (!test)
                {
                    TRACKMOUSEEVENT track{sizeof(track), TME_LEAVE, v.hwnd, 0};
                    TrackMouseEvent(&track);
                }
                if (v.kind == Dock && hidden)
                {
                    hidden = false;
                    rects();
                }
                if (v.kind == Bar && tucked && (!full || test))
                    SetTimer(bar.hwnd, 6, 400, nullptr);
            }
            if (v.kind == Dock)
            {
                KillTimer(v.hwnd, 5);
                KillTimer(v.hwnd, 9);
                if (h.command == "item")
                    artPosition(std::stoi(h.id));
                else if (h.command.empty() && hover >= 0)
                    SetTimer(v.hwnd, 9, 110, nullptr);
            }
            if (previous.command != h.command || previous.id != h.id)
                v.dirty = true;
        }
        if (msg == WM_LBUTTONDOWN)
        {
            down = h;
            pressed = h.command;
            if (!test)
                SetCapture(v.hwnd);
            if (h.command == "slider")
            {
                activeSlider = h.id;
                knobs[h.id].held = true;
                grabX = x;
                swiped = false;
                v.dirty = true;
                schedule();
            }
        }
        if (!activeSlider.empty() && v.kind == Panel)
        {
            auto &l = knobs.at(activeSlider);
            if (msg == WM_MOUSEMOVE && fabsf(x - grabX) > 4)
                swiped = true;
            if (!l.toggle || swiped)
            {
                float next = sat((x - l.track.x) / l.track.w);
                if (std::round(next * 100) != std::round(l.target * 100))
                    v.dirty = true;
                l.target = next;
                if (!test && !l.toggle && msg == WM_MOUSEMOVE && GetTickCount64() - lastWrite > 60)
                {
                    lastWrite = GetTickCount64();
                    setValue(activeSlider, int(lroundf(l.target * 100)));
                }
                schedule();
            }
        }
        if (msg == WM_LBUTTONUP)
        {
            auto was = down;
            if (!activeSlider.empty())
            {
                auto &l = knobs.at(activeSlider);
                if (l.toggle)
                    l.target = swiped ? (l.target >= .5f ? 1.f : 0.f) : (state.wifi == 1 ? 0.f : 1.f);
                l.held = false;
                setValue(activeSlider, int(lroundf(l.target * 100)));
                activeSlider.clear();
                v.dirty = true;
                schedule();
            }
            pressed.clear();
            down = {};
            if (!test && GetCapture() == v.hwnd)
                ReleaseCapture();
            if (was.command != "slider" && was.command == h.command && was.id == h.id)
                action(v, h);
        }
    }
    void events(Reply &r)
    {
        auto &c = channels[r.service];
        if (!c || bus->generation != r.generation)
            return;
        auto evt = stringOf(r.data, "event");
        if (!evt.empty())
        {
            if (evt == "disconnected")
            {
                c->close();
                state.errors[r.service] = "设备服务已停止";
                panel.dirty = true;
                return;
            }
            if (evt == "windows")
            {
                read(Service::windows);
                request(Service::windows, "front-frame");
            }
            if (evt == "frame")
                request(Service::windows, "front-frame");
            if (evt == "outputs")
            {
                request(Service::volume, "rebind");
                if (mode == "volume")
                    read(Service::audio);
            }
            if (evt == "volume")
                read(Service::volume);
            if (evt == "network" || evt == "radio")
            {
                read(Service::radio);
                if (mode == "wifi")
                    read(Service::wireless);
            }
            if (evt == "brightness")
                read(Service::display);
            return;
        }
        auto key = c->current.key;
        const bool writing = c->current.write;
        if (r.service == Service::windows && key == "front-frame")
        {
            bool previous = full;
            full = r.data.is_object() && r.data.value("fullscreen", false);
            above = r.data.is_object() &&
                    r.data.value("top", INT_MAX) < screen.rcMonitor.top + 34 * dock.dpi &&
                    r.data.value("bottom", INT_MIN) > screen.rcMonitor.top;
            bool hideBar = (full || above) && mode.empty() && !bar.inside;
            if (hideBar != tucked || previous != full)
            {
                tucked = hideBar;
                hidden = (state.prefs.value("hide", false) || full) && !dock.inside;
                rects();
            }
        }
        else if (!c->superseded(key))
        {
            bool changed = state.apply(r.service, r.data);
            if (r.service == Service::wireless && key == "list" && !test && mode == "wifi" &&
                state.errors[Service::wireless].empty() &&
                std::all_of(state.networks.begin(), state.networks.end(),
                            [](const json &n) { return n.value("connected", false); }))
            {
                request(Service::wireless, R"({"action":"scan"})", "scan");
            }
            if (r.service == Service::windows)
            {
                auto hwnd = std::to_string(uintptr_t(GetForegroundWindow()));
                std::wstring name = L"桌面";
                for (auto &w : state.windows)
                    if (stringOf(w, "hwnd") == hwnd)
                        name = fs::path(wide(stringOf(w, "path"))).stem().wstring();
                if (name != activeTitle)
                {
                    activeTitle = name;
                    bar.dirty = true;
                }
                if (changed)
                    rebuild();
            }
            else if (changed)
            {
                if (r.service == Service::volume && writing && key == "volume" && expectedVolume >= 0)
                {
                    if (abs(expectedVolume - state.volume) > 1)
                        state.errors[r.service] = "音量回读与目标不一致";
                    expectedVolume = -1;
                }
                if (r.service == Service::radio && !writing && expectedRadio != -1)
                {
                    if (state.wifi != expectedRadio)
                        state.errors[r.service] = "开关未生效，请检查系统权限后重试。";
                    expectedRadio = -1;
                }
                if (r.service == Service::display && mode == "brightness")
                    positionPanel();
                if (r.service != Service::audio && r.service != Service::wireless)
                    bar.dirty = true;
                panel.dirty = true;
                if (r.service == Service::audio && c->current.write)
                    read(Service::volume);
                if (r.service == Service::radio && c->current.write)
                    SetTimer(dock.hwnd, 11, 650, nullptr);
            }
        }
        c->complete(base);
    }
    void reserve(bool enabled)
    {
        if (test)
            return;
        APPBARDATA ab{sizeof(ab)};
        ab.hWnd = bar.hwnd;
        ab.uCallbackMessage = WM_APP + 47;
        if (!enabled)
        {
            if (registered)
                SHAppBarMessage(ABM_REMOVE, &ab);
            registered = false;
            return;
        }
        if (!registered)
            registered = SHAppBarMessage(ABM_NEW, &ab) != 0;
        if (!registered)
            return;
        ab.uEdge = ABE_TOP;
        ab.rc = screen.rcMonitor;
        ab.rc.bottom = ab.rc.top + lroundf(39 * dock.dpi);
        SHAppBarMessage(ABM_QUERYPOS, &ab);
        ab.rc.bottom = ab.rc.top + lroundf(39 * dock.dpi);
        SHAppBarMessage(ABM_SETPOS, &ab);
        screen.rcWork.top = std::max(screen.rcWork.top, ab.rc.bottom);
    }
    void time()
    {
        SYSTEMTIME t;
        GetLocalTime(&t);
        auto two = [](int n) { return (n < 10 ? L"0" : L"") + std::to_wstring(n); };
        auto &p = state.prefs;
        auto type = p.value("dateFormat", "short");
        auto year = std::to_wstring(t.wYear), month = std::to_wstring(t.wMonth),
             day = std::to_wstring(t.wDay);
        std::wstring date;
        if (type == "iso")
            date = year + L"-" + two(t.wMonth) + L"-" + two(t.wDay);
        else if (type == "slash")
            date = year + L"/" + two(t.wMonth) + L"/" + two(t.wDay);
        else if (type == "md")
            date = two(t.wMonth) + L"/" + two(t.wDay);
        else if (type != "none")
            date = (type == "long" ? year + L"年" : L"") + month + L"月" + day + L"日";
        if (p.value("showWeekday", true))
            date += std::wstring(L" 周") + L"日一二三四五六"[t.wDayOfWeek];
        bool twelve = p.value("timeFormat", "24") == "12";
        auto hours = twelve ? std::wstring(t.wHour < 12 ? L"上午 " : L"下午 ") +
                                  std::to_wstring(t.wHour % 12 ? t.wHour % 12 : 12)
                            : two(t.wHour);
        bool seconds = p.value("showSeconds", false);
        clockText = date + L"  " + hours + L":" + two(t.wMinute) + (seconds ? L":" + two(t.wSecond) : L"");
        bar.dirty = true;
        SetTimer(bar.hwnd, 3, (seconds ? 1000 : 60000 - t.wSecond * 1000) - t.wMilliseconds, nullptr);
    }
    void verifyEdge()
    {
        // A user's fullscreen application must never be changed by this test.
        // Exercise the same edge entry path used by a pointer in the real window.
        if (hidden || !dock.inside)
            pointer(dock, WM_MOUSEMOVE, dock.w / 2, dock.h / 2);
        if (tucked || !bar.inside)
            pointer(bar, WM_MOUSEMOVE, bar.w / 2, 1);
    }
    void verify()
    {
        auto elapsed = GetTickCount64() - start;
        int phase = int(elapsed / 1000);
        if (phase == lastPhase)
            return;
        lastPhase = phase;
        auto mark = [&](const char *name) { std::ofstream(report / "phase") << name; };
        auto capture = [&](View &v, const char *name) {
            v.captureName = name;
            v.dirty = true;
        };
        if (phase == 0)
            mark("startup");
        if (phase == 2)
        {
            measurements["initiallyTucked"] = tucked;
            measurements["initiallyHidden"] = hidden;
            verifyEdge();
        }
        if (phase == 4)
        {
            measurements["dockHeight"] = dock.h;
            measurements["barHeight"] = bar.h;
            mark("idle");
            capture(dock, "dock");
            capture(bar, "bar");
        }
        if (phase == 20)
        {
            mark("hover");
            int i = std::min(2, int(tiles.size()) - 1);
            for (auto hit : dock.hits)
                if (hit.command == "item" && hit.id == std::to_string(i))
                {
                    pointer(dock, WM_MOUSEMOVE, hit.rect.x + hit.rect.w / 2, hit.rect.y + hit.rect.h / 2);
                    measurements["hoverHit"] = hover == i;
                    break;
                }
            SetTimer(dock.hwnd, 10, 290, nullptr);
        }
        if (phase == 21)
        {
            capture(dock, "preview");
        }
        if (phase == 22)
            artPosition(-1);
        if (phase == 23)
        {
            mark("brightness");
            for (auto h : bar.hits)
                if (h.command == "brightness")
                {
                    float x = h.rect.x + h.rect.w / 2;
                    pointer(bar, WM_LBUTTONDOWN, x, 14);
                    pointer(bar, WM_LBUTTONUP, x, 14);
                    break;
                }
            measurements["barBrightnessHit"] = mode == "brightness";
            if (mode.empty())
                open("brightness", screen.rcMonitor.right - int(316 * dock.dpi));
        }
        if (phase == 27)
        {
            capture(panel, "brightness");
            measurements["brightness"] = state.displays.size();
            for (auto &element : knobs)
                if (!element.second.toggle)
                {
                    auto r = element.second.track;
                    pointer(panel, WM_LBUTTONDOWN, r.x + 2, r.y + 3);
                    pointer(panel, WM_MOUSEMOVE, r.x + r.w * .5f, r.y + 3);
                    measurements["brightnessHit"] = !activeSlider.empty();
                    break;
                }
        }
        if (phase == 28)
            capture(panel, "pressed");
        if (phase == 29 && !activeSlider.empty())
        {
            auto r = knobs[activeSlider].track;
            pointer(panel, WM_LBUTTONUP, r.x + r.w * .5f, r.y + 3);
        }
        if (phase == 30)
            capture(panel, "released");
        if (phase == 31)
        {
            mark("volume");
            open("volume", screen.rcMonitor.right - int(250 * dock.dpi));
        }
        if (phase == 36)
        {
            capture(panel, "volume");
            measurements["outputs"] = state.outputs.size();
            measurements["volume"] = state.volume;
        }
        if (phase == 37 && knobs.count("volume"))
        {
            auto r = knobs["volume"].track;
            pointer(panel, WM_LBUTTONDOWN, r.x + r.w * .7f, r.y + 3);
            measurements["volumeHit"] = activeSlider == "volume";
        }
        if (phase == 38 && !activeSlider.empty())
        {
            auto r = knobs[activeSlider].track;
            pointer(panel, WM_LBUTTONUP, r.x + r.w * .7f, r.y + 3);
        }
        if (phase == 39)
        {
            mark("wifi");
            open("wifi", screen.rcMonitor.right - int(190 * dock.dpi));
        }
        if (phase == 44)
        {
            measurements["wifi"] = state.wifi;
            measurements["networks"] = state.networks.size();
            measurements["wifiError"] = state.errors[Service::wireless];
            measurements["anchorBefore"] = panel.x;
            pointer(panel, WM_LBUTTONDOWN, 273, 35);
            pointer(panel, WM_LBUTTONUP, 273, 35);
        }
        if (phase == 46)
            capture(panel, "wifi");
        if (phase == 47)
        {
            measurements["anchorAfter"] = panel.x;
            mark("recovery");
            closePanel();
        }
        if (phase >= 57)
        {
            measurements["reusedLayers"] = reusedLayers;
            measurements["frames"] = frames;
            measurements["iconCount"] = bitmaps.size();
            measurements["dpi"] = dock.dpi;
            measurements["visible"] = bool(IsWindowVisible(dock.hwnd) && IsWindowVisible(bar.hwnd));
            for (auto &entry : state.errors)
                measurements["errors"][std::to_string(int(entry.first))] = entry.second;
            if (!timings.empty())
            {
                std::sort(timings.begin(), timings.end());
                measurements["drawSubmitP95Ms"] = timings[timings.size() * 95 / 100];
            }
            std::ofstream(report / "result.json") << measurements.dump();
            PostQuitMessage(0);
        }
    }
    LRESULT message(View &v, UINT m, WPARAM wp, LPARAM lp)
    {
        HWND w = v.hwnd;
        if (m == deviceMessage)
        {
            std::unique_ptr<Reply> data(reinterpret_cast<Reply *>(lp));
            events(*data);
            return 0;
        }
        if (m == artMessage)
        {
            std::unique_ptr<Art> data(reinterpret_cast<Art *>(lp));
            upload(*data);
            return 0;
        }
        if (m == animate)
        {
            framePending = false;
            motion();
            return 0;
        }
        if (m == WM_ERASEBKGND)
            return 1;
        if (m == WM_PAINT)
        {
            PAINTSTRUCT ps;
            BeginPaint(w, &ps);
            EndPaint(w, &ps);
            v.dirty = true;
            return 0;
        }
        if (m == WM_DISPLAYCHANGE || m == WM_DPICHANGED || (m == WM_SETTINGCHANGE && wp == SPI_SETWORKAREA))
        {
            SetTimer(dock.hwnd, 4, 150, nullptr);
            return 0;
        }
        if (m == WM_APP + 47 && wp == ABN_POSCHANGED)
        {
            SetTimer(dock.hwnd, 4, 150, nullptr);
            return 0;
        }
        if (m == WM_TIMER)
        {
            if (wp == 1 && test)
                verify();
            if (wp == 3)
                time();
            if (wp == 11)
            {
                KillTimer(w, 11);
                read(Service::radio);
                if (mode == "wifi")
                    read(Service::wireless);
            }
            if (wp == 8)
                startPreview();
            if (wp == 10)
            {
                KillTimer(w, 10);
                dock.dirty = true;
                dock.captureName = "hover";
            }
            if (wp == 9)
            {
                KillTimer(w, 9);
                artPosition(-1);
            }
            if (wp == 4)
            {
                KillTimer(w, 4);
                monitor();
                rebuild();
                read(Service::display);
            }
            if (wp == 5)
            {
                KillTimer(w, 5);
                if (!dock.inside && mode.empty() && (full || state.prefs.value("hide", false)))
                {
                    hidden = true;
                    rects();
                }
            }
            if (wp == 6)
            {
                KillTimer(w, 6);
                if (bar.inside && (!full || test))
                {
                    tucked = false;
                    rects();
                }
            }
            if (wp == 7)
            {
                for (auto &e : channels)
                {
                    if (!e.second)
                        continue;
                    auto &c = *e.second;
                    if (c.busy && GetTickCount64() - c.started > 20000)
                    {
                        c.close();
                        state.errors[e.first] = "设备响应超时，请刷新";
                        panel.dirty = true;
                        state.pendingOutput.clear();
                        state.networkPending.clear();
                    }
                }
                if (mode == "volume" && channels[Service::audio] && !channels[Service::audio]->busy)
                    read(Service::audio);
            }
            return 0;
        }
        if (test && (m == WM_MOUSEACTIVATE || m == WM_NCHITTEST))
            return m == WM_MOUSEACTIVATE ? MA_NOACTIVATE : HTTRANSPARENT;
        if (test)
            return DefWindowProcW(w, m, wp, lp);
        if (m == WM_CLOSE)
        {
            if (v.kind == Panel)
                closePanel();
            else
                PostQuitMessage(0);
            return 0;
        }
        if (m == WM_ACTIVATE && v.kind == Panel && LOWORD(wp) == WA_INACTIVE && !mode.empty())
        {
            closePanel();
            return 0;
        }
        if (m == WM_MOUSEACTIVATE && v.kind != Panel)
            return MA_NOACTIVATE;
        if (m == WM_NCHITTEST && v.kind == Dock)
        {
            POINT pt{GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
            ScreenToClient(w, &pt);
            if (!hidden && v.hit(pt.x / v.dpi, pt.y / v.dpi).command.empty())
            {
                auto along = side ? pt.y / v.dpi : pt.x / v.dpi;
                if (hover < 0 || fabsf(along - (side ? v.h : v.w) / 2) > span / 2 + 8)
                    return HTTRANSPARENT;
            }
            return HTCLIENT;
        }
        if (m == WM_MOUSEMOVE || m == WM_LBUTTONDOWN || m == WM_LBUTTONUP)
        {
            pointer(v, m, GET_X_LPARAM(lp) / v.dpi, GET_Y_LPARAM(lp) / v.dpi);
            return 0;
        }
        if (m == WM_MOUSELEAVE)
        {
            v.px = v.py = -1;
            v.inside = false;
            v.dirty = true;
            if (v.kind == Dock)
            {
                SetTimer(w, 9, 110, nullptr);
                SetTimer(w, 5, 650, nullptr);
            }
            if (v.kind == Bar && above && !tucked && mode.empty())
            {
                tucked = true;
                rects();
            }
            return 0;
        }
        if (m == WM_CANCELMODE || m == WM_CAPTURECHANGED)
        {
            if (!activeSlider.empty())
            {
                knobs[activeSlider].held = false;
                activeSlider.clear();
                schedule();
                v.dirty = true;
            }
            down = {};
            pressed.clear();
        }
        if (m == WM_RBUTTONUP)
        {
            menu(v);
            return 0;
        }
        if (m == WM_MOUSEWHEEL)
        {
            int delta = GET_WHEEL_DELTA_WPARAM(wp) > 0 ? 2 : -2;
            if (v.kind == Panel)
            {
                scroll = std::clamp(scroll - delta * 22, 0, maxScroll);
                v.dirty = true;
            }
            if (v.kind == Bar)
            {
                POINT pt{GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
                ScreenToClient(w, &pt);
                auto hit = v.hit(pt.x / v.dpi, pt.y / v.dpi);
                if (hit.command == "volume" && state.volume >= 0)
                    setValue("volume", state.volume + delta);
                if (hit.command == "brightness")
                    request(Service::display, json{{"action", "adjust"}, {"delta", delta}}.dump(), "wheel",
                            true);
            }
            return 0;
        }
        if (m == WM_KEYDOWN && wp == VK_ESCAPE)
        {
            if (!selectedNetwork.empty())
            {
                password.clear();
                selectedNetwork.clear();
                panel.dirty = true;
            }
            else
                closePanel();
            return 0;
        }
        if (m == WM_CHAR && v.kind == Panel && !selectedNetwork.empty())
        {
            if (wp == 13)
                network(selectedNetwork, true);
            else if (wp == 8)
            {
                if (!password.empty())
                    password.pop_back();
            }
            else if (wp >= 32 && password.size() < 64)
                password += WCHAR(wp);
            panel.dirty = true;
            return 0;
        }
        return DefWindowProcW(w, m, wp, lp);
    }
    int run()
    {
        app = this;
        WNDCLASSW wc{};
        wc.lpfnWndProc = dispatch;
        wc.hInstance = GetModuleHandleW(nullptr);
        wc.lpszClassName = L"Luma.Native.Alpha7";
        wc.hCursor = LoadCursor(nullptr, IDC_ARROW);
        if (!RegisterClassW(&wc))
            throw std::runtime_error("register");
        create(dock);
        create(bar);
        create(panel);
        bus = std::make_unique<DeviceBus>(dock.hwnd);
        resolver = std::make_unique<Resolver>(dock.hwnd);
        start = lastFrame = GetTickCount64();
        monitor();
        reserve(state.prefs.value("top", true));
        rebuild();
        time();
        read(Service::windows);
        read(Service::display);
        read(Service::volume);
        read(Service::radio);
        if (test)
            SetTimer(dock.hwnd, 1, 50, nullptr);
        else
            SetTimer(dock.hwnd, 5, 650, nullptr);
        SetTimer(dock.hwnd, 7, 1600, nullptr);
        draw();
        MSG msg;
        while (GetMessageW(&msg, nullptr, 0, 0) > 0)
        {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            draw();
            if (msg.message == animate && framePending)
                DwmFlush();
        }
        reserve(false);
        forgetPreview();
        channels.clear();
        bus.reset();
        resolver.reset();
        app = nullptr;
        return int(msg.wParam);
    }
};
LRESULT CALLBACK dispatch(HWND hwnd, UINT message, WPARAM w, LPARAM l)
{
    if (message == WM_NCCREATE)
    {
        auto view = static_cast<View *>(reinterpret_cast<CREATESTRUCTW *>(l)->lpCreateParams);
        view->hwnd = hwnd;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, LONG_PTR(view));
    }
    auto view = reinterpret_cast<View *>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    if (!view || !app)
        return DefWindowProcW(hwnd, message, w, l);
    try
    {
        return app->message(*view, message, w, l);
    }
    catch (const std::exception &e)
    {
        if (app->test)
            std::ofstream(app->report / "error.txt") << e.what();
        PostQuitMessage(1);
        return 0;
    }
}
} // namespace luma
int WINAPI wWinMain(HINSTANCE, HINSTANCE, PWSTR, int)
{
    using namespace luma;
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    wchar_t module[32768];
    GetModuleFileNameW(nullptr, module, 32768);
    fs::path base = fs::path(module).parent_path();
    bool test = wcsstr(GetCommandLineW(), L"--audit-readonly") != nullptr;
    fs::path output;
    try
    {
        if (test)
        {
            output = fs::temp_directory_path() / ("luma-audit-" + std::to_string(GetCurrentProcessId()));
            if (!fs::create_directory(output))
                return 2;
        }
        auto profile = fs::path(_wgetenv(L"APPDATA")) / L"Luma Dock" / L"dock.json";
        HANDLE single = test ? nullptr : CreateMutexW(nullptr, FALSE, L"Local\\Luma.Native.Alpha7");
        if (!test && single && GetLastError() == ERROR_ALREADY_EXISTS)
            return 0;
        App program(base, profile, output, test && wcsstr(GetCommandLineW(), L"--audit-render"));
        return program.run();
    }
    catch (const std::exception &e)
    {
        if (test)
            std::ofstream(output / "error.txt") << e.what();
        else
            MessageBoxA(nullptr, e.what(), "Luma Dock", MB_OK | MB_ICONERROR);
        return 1;
    }
}
