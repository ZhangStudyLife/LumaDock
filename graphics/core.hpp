#pragma once
#include "icons.hpp"
#include <thread>
#include <memory>
#include <deque>
#include <map>
#include <utility>
#include <set>
#include <atomic>
#include <mutex>
#include <condition_variable>
namespace luma
{
enum class Service
{
    windows,
    display,
    audio,
    volume,
    wireless,
    radio
};
static constexpr UINT deviceMessage = WM_APP + 21;
static constexpr UINT artMessage = WM_APP + 22;
inline std::string stringOf(const json &obj, const char *name, std::string empty = "")
{
    return obj.is_object() && obj.contains(name) && obj.at(name).is_string() ? obj.at(name).get<std::string>()
                                                                             : empty;
}
struct Reply
{
    Service service;
    uint64_t generation;
    json data;
};
struct Request
{
    std::string key, line;
    bool write = false;
};
// Channels use the same line-oriented helper contracts as the React host.
// No raw Wi-Fi credentials ever appear in a command line or diagnostics.
struct DeviceBus
{
    HWND receiver;
    HANDLE proc = nullptr, input = nullptr, output = nullptr;
    std::thread reader;
    uint64_t generation = 0;
    explicit DeviceBus(HWND hwnd) : receiver(hwnd) {}
    ~DeviceBus() { close(); }
    void close()
    {
        generation++;
        if (input)
            CloseHandle(input);
        if (proc)
        {
            if (WaitForSingleObject(proc, 50) == WAIT_TIMEOUT)
                TerminateProcess(proc, 1);
            CloseHandle(proc);
        }
        if (reader.joinable())
            reader.join();
        if (output)
            CloseHandle(output);
        input = output = proc = nullptr;
    }
    void start(const fs::path &root)
    {
        auto file = root / L"native" / L"DeviceHub.exe";
        auto line = L"\"" + file.wstring() + L"\"";
        SECURITY_ATTRIBUTES attr{sizeof(attr), nullptr, TRUE};
        HANDLE inRead = nullptr, outWrite = nullptr;
        if (!CreatePipe(&inRead, &input, &attr, 32768))
            throw std::runtime_error("input pipe");
        if (!CreatePipe(&output, &outWrite, &attr, 0))
        {
            CloseHandle(inRead);
            close();
            throw std::runtime_error("output pipe");
        }
        SetHandleInformation(input, HANDLE_FLAG_INHERIT, 0);
        SetHandleInformation(output, HANDLE_FLAG_INHERIT, 0);
        STARTUPINFOW si = {};
        si.cb = sizeof(si);
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdInput = inRead;
        si.hStdOutput = outWrite;
        si.hStdError = outWrite;
        PROCESS_INFORMATION pi{};
        BOOL ok = CreateProcessW(file.c_str(), line.data(), nullptr, nullptr, TRUE, CREATE_NO_WINDOW, nullptr,
                                 root.c_str(), &si, &pi);
        CloseHandle(inRead);
        CloseHandle(outWrite);
        if (!ok)
        {
            close();
            throw std::runtime_error("device helper could not start");
        }
        CloseHandle(pi.hThread);
        proc = pi.hProcess;
        auto stamp = ++generation;
        reader = std::thread([stamp, pipe = output, hwnd = receiver] {
            auto post = [&](Service id, json value) {
                auto data = new Reply{id, stamp, std::move(value)};
                if (!PostMessageW(hwnd, deviceMessage, 0, LPARAM(data)))
                    delete data;
            };
            std::string pending;
            char buffer[8192];
            DWORD n;
            while (ReadFile(pipe, buffer, sizeof(buffer), &n, nullptr) && n)
            {
                pending.append(buffer, n);
                size_t end;
                while ((end = pending.find('\n')) != pending.npos)
                {
                    if (end < 3 || pending[1] != '\t' || pending[0] < '0' || pending[0] > '5')
                    {
                        pending.erase(0, end + 1);
                        continue;
                    }
                    auto lane = Service(pending[0] - '0');
                    auto obj = json::parse(pending.begin() + 2, pending.begin() + end, nullptr, false);
                    pending.erase(0, end + 1);
                    if (!obj.is_discarded())
                        post(lane, std::move(obj));
                }
            }
            post(Service::windows, {{"event", "disconnected"}});
        });
    }
};
struct Channel
{
    Service type;
    DeviceBus &bus;
    uint64_t started = 0, idle = 0;
    std::deque<Request> queue;
    Request current;
    bool busy = false;
    Channel(Service t, DeviceBus &shared) : type(t), bus(shared) {}
    void close()
    {
        busy = false;
        current = {};
        queue.clear();
    }
    void pump(const fs::path &root)
    {
        if (busy || queue.empty())
            return;
        if (!bus.proc)
            bus.start(root);
        current = std::move(queue.front());
        queue.pop_front();
        std::string line = std::to_string(int(type)) + "\t" + current.line;
        current.line.clear();
        line.push_back('\n');
        DWORD n = 0;
        bool ok = line.size() < 16384 && WriteFile(bus.input, line.data(), DWORD(line.size()), &n, nullptr) &&
                  n == line.size();
        SecureZeroMemory(line.data(), line.size());
        if (!ok)
        {
            close();
            throw std::runtime_error("device pipe closed");
        }
        busy = true;
        started = GetTickCount64();
    }
    void enqueue(const fs::path &root, Request request)
    {
        for (auto &pending : queue)
        {
            if (pending.key == request.key)
            {
                if (request.write)
                    pending = std::move(request);
                return;
            }
        }
        queue.push_back(std::move(request));
        pump(root);
    }
    bool superseded(const std::string &key) const
    {
        return std::any_of(queue.begin(), queue.end(),
                           [&](const auto &item) { return item.write && item.key == key; });
    }
    void complete(const fs::path &root)
    {
        busy = false;
        current = {};
        idle = GetTickCount64();
        pump(root);
    }
};
struct Art
{
    std::string key;
    IconResult icon;
};
class Resolver
{
    HWND hwnd;
    std::thread worker;
    std::mutex lock;
    std::condition_variable wake;
    bool stopping = false;
    std::deque<std::pair<std::string, json>> requests;

  public:
    explicit Resolver(HWND owner) : hwnd(owner)
    {
        worker = std::thread([this] {
            CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
            try
            {
                Icons icons;
                for (;;)
                {
                    std::unique_lock guard(lock);
                    wake.wait(guard, [&] { return stopping || !requests.empty(); });
                    if (stopping)
                        break;
                    auto item = std::move(requests.front());
                    requests.pop_front();
                    guard.unlock();
                    try
                    {
                        auto art = new Art{item.first, icons.get(item.second)};
                        if (!PostMessageW(hwnd, artMessage, 0, LPARAM(art)))
                            delete art;
                    }
                    catch (const std::exception &)
                    {
                    }
                }
            }
            catch (const std::exception &)
            {
            }
            CoUninitialize();
        });
    }
    ~Resolver()
    {
        {
            std::lock_guard guard(lock);
            stopping = true;
        }
        wake.notify_all();
        worker.join();
    }
    void queue(const std::string &key, json req)
    {
        std::lock_guard guard(lock);
        requests.emplace_back(key, std::move(req));
        wake.notify_one();
    }
};
struct State
{
    json prefs, pins, windows = json::array(), displays = json::array(), outputs = json::array(),
                      networks = json::array();
    int volume = -1, brightness = -1;
    bool muted = false;
    int wifi = -1, bluetooth = -1;
    std::map<Service, std::string> errors;
    std::string pendingOutput;
    std::string networkPending;
    State(json spec, const fs::path &config)
    {
        prefs = spec.at("bar");
        prefs.update({{"size", 52},
                      {"zoom", 1.7},
                      {"gap", 10},
                      {"position", "bottom"},
                      {"theme", "ocean"},
                      {"hide", false},
                      {"motion", true},
                      {"bounce", true},
                      {"calendar", true},
                      {"top", true},
                      {"showRunning", true},
                      {"barOpacity", 28},
                      {"dockOpacity", 48},
                      {"barLayout", spec.at("layout")}});
        std::ifstream f(config);
        if (f)
        {
            auto saved = json::parse(f, nullptr, false);
            if (saved.is_object())
            {
                if (saved["prefs"].is_object())
                    prefs.update(saved["prefs"]);
                if (saved["pins"].is_array())
                    pins = saved["pins"];
            }
        }
        if (!pins.is_array())
        {
            pins = json::array();
            wchar_t sys[MAX_PATH]{};
            GetWindowsDirectoryW(sys, MAX_PATH);
            for (auto name : {L"explorer.exe", L"System32\\notepad.exe", L"System32\\calc.exe",
                              L"System32\\cmd.exe", L"System32\\Taskmgr.exe"})
            {
                fs::path path = fs::path(sys) / name;
                pins.push_back({{"name", utf(path.stem().wstring())}, {"path", utf(path.wstring())}});
            }
        }
    }
    bool apply(Service id, const json &data)
    {
        if (data.is_object())
        {
            errors[id] = stringOf(data, "error");
            if (data.contains("items") && !data["items"].is_array())
                return false;
        }
        switch (id)
        {
        case Service::windows:
            if (!data.is_array() || windows == data)
                return false;
            windows = data;
            break;
        case Service::display:
            displays = data.value("items", json::array());
            brightness = -1;
            for (auto &screen : displays)
                if (screen.value("primary", false) && screen["value"].is_number())
                    brightness = screen["value"].get<int>();
            break;
        case Service::audio:
            outputs = data.value("items", json::array());
            pendingOutput.clear();
            break;
        case Service::volume:
            volume = data.contains("volume") && data["volume"].is_number() ? data["volume"].get<int>() : -1;
            muted = data.contains("muted") && data["muted"] == true;
            break;
        case Service::radio:
            if (data.contains("wifi") && data["wifi"].is_boolean())
                wifi = data["wifi"] == true;
            if (data.contains("bluetooth") && data["bluetooth"].is_boolean())
                bluetooth = data["bluetooth"] == true;
            break;
        case Service::wireless:
            networks = data.value("items", json::array());
            std::stable_sort(networks.begin(), networks.end(), [](const json &a, const json &b) {
                auto order = [](const json &x) {
                    return x.value("connected", false) ? 0 : x.value("saved", false) ? 1 : 2;
                };
                return order(a) == order(b) ? a.value("signal", 0) > b.value("signal", 0)
                                            : order(a) < order(b);
            });
            networkPending.clear();
            break;
        }
        return true;
    }
};
} // namespace luma
