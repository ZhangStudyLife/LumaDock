use super::*;
use windows::{
    core::HSTRING,
    Devices::Radios::{Radio, RadioKind, RadioState},
    Media::Control::GlobalSystemMediaTransportControlsSessionManager as Sessions,
    Networking::{
        Connectivity::NetworkInformation,
        NetworkOperators::{NetworkOperatorTetheringManager, TetheringOperationalState},
    },
    Win32::{
        Media::Audio::{Endpoints::IAudioEndpointVolume, *},
        System::Com::*,
    },
};
use windows_sys::Win32::System::{Power::*, Registry::*};
pub fn defaults() -> Vec<Pin> {
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    [
        ("文件资源管理器", "explorer.exe"),
        ("记事本", "System32\\notepad.exe"),
        ("计算器", "System32\\calc.exe"),
        ("画图", "System32\\mspaint.exe"),
        ("终端", "System32\\cmd.exe"),
        ("任务管理器", "System32\\Taskmgr.exe"),
    ]
    .into_iter()
    .map(|(n, p)| Pin {
        name: n.into(),
        path: format!("{dir}\\{p}"),
        ..Default::default()
    })
    .filter(|p| Path::new(&p.path).exists())
    .collect()
}
pub fn pin(path: String) -> Pin {
    let mut p = Pin::from(path);
    if p.path.to_lowercase().ends_with(".lnk") {
        if let Ok(target) = shortcut_target(&p.path) {
            p.extra.insert("target".into(), json!(target));
        }
    }
    p
}
fn shortcut_target(path: &str) -> Result<String> {
    use windows::{
        core::{Interface, PCWSTR},
        Win32::UI::Shell::{IShellLinkW, ShellLink},
    };
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file: IPersistFile = link.cast()?;
        file.Load(PCWSTR(wide(path).as_ptr()), STGM_READ)?;
        let mut target = [0u16; 4096];
        link.GetPath(&mut target, null_mut(), 0)?;
        Ok(String::from_utf16_lossy(&target)
            .trim_end_matches('\0')
            .to_string())
    }
}
pub fn launch(p: &Pin) -> Result<()> {
    let args = p
        .args
        .iter()
        .map(|s| format!("\"{}\"", s.replace('"', "\\\"")))
        .collect::<Vec<_>>()
        .join(" ");
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            wide(&p.path).as_ptr(),
            wide(&args).as_ptr(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize <= 32 {
        return Err("无法启动程序".into());
    }
    Ok(())
}
pub fn catalog() -> Result<Vec<Pin>> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let mut paths = Vec::new();
    let mut dirs: Vec<_> = ["APPDATA", "ProgramData"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|v| PathBuf::from(v).join(r"Microsoft\Windows\Start Menu\Programs"))
        .collect();
    while let Some(dir) = dirs.pop() {
        for f in fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = f.path();
            if f.file_type()?.is_symlink() {
                continue;
            }
            if p.is_dir() {
                dirs.push(p)
            } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                paths.push(pin(p.to_string_lossy().to_string()))
            }
        }
    }
    paths.sort_by(|a, b| a.name.cmp(&b.name));
    paths.dedup_by(|a, b| a.name == b.name);
    Ok(paths)
}
pub fn folders() -> Result<Vec<String>> {
    pick(true)
}
pub fn pick_apps() -> Result<Vec<String>> {
    pick(false)
}
fn pick(dirs_only: bool) -> Result<Vec<String>> {
    use windows::Win32::UI::Shell::*;
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let picker: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let flags = FOS_ALLOWMULTISELECT | FOS_FORCEFILESYSTEM;
        picker.SetOptions(if dirs_only {
            flags | FOS_PICKFOLDERS
        } else {
            flags | FOS_FILEMUSTEXIST
        })?;
        if picker.Show(None).is_err() {
            return Ok(vec![]);
        }
        let results = picker.GetResults()?;
        let mut dirs = vec![];
        for i in 0..results.GetCount()? {
            let ptr = results.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            dirs.push(ptr.to_string()?);
            CoTaskMemFree(Some(ptr.as_ptr().cast()))
        }
        Ok(dirs)
    }
}
pub fn startup_enabled() -> Result<bool> {
    let current = std::env::current_exe()?;
    // Respect Task Manager even when dock.json predates a user disabling startup.
    for name in ["LumaDock.Desktop", "electron.app.Electron"] {
        let mut path = vec![0u16; 32768];
        let mut n = (path.len() * 2) as u32;
        let ok = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(r"Software\Microsoft\Windows\CurrentVersion\Run").as_ptr(),
                wide(name).as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                path.as_mut_ptr().cast(),
                &mut n,
            )
        };
        if ok != 0 {
            continue;
        }
        let raw = String::from_utf16_lossy(&path[..n as usize / 2]);
        let path = Path::new(raw.trim_end_matches('\0').trim_matches('"'));
        if !path
            .file_name()
            .is_some_and(|v| v.eq_ignore_ascii_case("LumaDock.exe"))
        {
            continue;
        }
        let mut bytes = [0u8; 32];
        let mut count = bytes.len() as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run")
                    .as_ptr(),
                wide(name).as_ptr(),
                RRF_RT_REG_BINARY,
                null_mut(),
                bytes.as_mut_ptr().cast(),
                &mut count,
            )
        };
        if status == 0 && bytes[0] & 1 != 0 {
            return Ok(false);
        }
        if path != current || name != "LumaDock.Desktop" {
            startup(true)?;
        }
        if name == "electron.app.Electron" {
            unsafe {
                RegDeleteKeyValueW(
                    HKEY_CURRENT_USER,
                    wide(r"Software\Microsoft\Windows\CurrentVersion\Run").as_ptr(),
                    wide(name).as_ptr(),
                );
            }
        }
        return Ok(true);
    }
    Ok(false)
}
pub fn startup(on: bool) -> Result<()> {
    unsafe {
        let mut key = null_mut();
        let run = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
        if RegOpenKeyExW(HKEY_CURRENT_USER, run.as_ptr(), 0, KEY_SET_VALUE, &mut key) != 0 {
            return Err("无法访问启动项".into());
        }
        let name = wide("LumaDock.Desktop");
        let path = wide(&format!("\"{}\"", std::env::current_exe()?.display()));
        let err = if on {
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                path.as_ptr().cast(),
                (path.len() * 2) as u32,
            )
        } else {
            RegDeleteValueW(key, name.as_ptr())
        };
        RegCloseKey(key);
        if err != 0 && (on || err != ERROR_FILE_NOT_FOUND) {
            return Err("无法修改启动项".into());
        }
    }
    Ok(())
}
fn audio(cmd: &str, out: &mut Value) -> Result<()> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let dev = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let vol: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None)?;
        let old = vol.GetMasterVolumeLevelScalar()?;
        let new = if let Some(s) = cmd.strip_prefix("volume:") {
            Some(old + s.parse::<f32>()? / 100.)
        } else if let Some(s) = cmd.strip_prefix("set:volume:") {
            Some(s.parse::<f32>()? / 100.)
        } else {
            None
        };
        if let Some(v) = new {
            vol.SetMasterVolumeLevelScalar(v.clamp(0., 1.), null())?
        }
        if cmd == "mute" {
            vol.SetMute(!vol.GetMute()?.as_bool(), null())?
        }
        out["volume"] = json!((vol.GetMasterVolumeLevelScalar()? * 100.).round() as i32);
        out["muted"] = json!(vol.GetMute()?.as_bool());
        if cmd == "volume" || cmd == "status" {
            let raw = dev.GetId()?;
            out["activeOutput"] = json!(raw.to_string()?);
            CoTaskMemFree(Some(raw.as_ptr().cast()));
        }
        if cmd == "volume" {
            let mut playing = Vec::new();
            let list = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            let mut entries = vec![];
            for i in 0..list.GetCount()? {
                let device = list.Item(i)?;
                let id = device.GetId()?;
                let id_s = id.to_string()?;
                CoTaskMemFree(Some(id.as_ptr().cast()));
                let store = device.OpenPropertyStore(windows::Win32::System::Com::STGM_READ)?;
                let name = store.GetValue(&windows::Win32::Foundation::PROPERTYKEY {
                    fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
                    pid: 14,
                })?;
                let label =
                    windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc(
                        &name,
                    )?;
                if let Ok(meter) = device
                    .Activate::<windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation>(
                    CLSCTX_ALL, None,
                ) {
                    if meter.GetPeakValue().unwrap_or(0.) > 0.0001 {
                        playing.push(id_s.clone());
                    }
                }
                entries.push(json!([label.to_string()?, format!("device:output:{id_s}")]));
                CoTaskMemFree(Some(label.as_ptr().cast()));
            }
            out["playingOutputs"] = json!(playing);
            out["volumeList"] = json!(entries)
        }
    }
    Ok(())
}
fn media(cmd: &str) -> Result<Value> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    let manager = Sessions::RequestAsync()?.join()?;
    let session = manager.GetCurrentSession()?;
    let info = session.GetPlaybackInfo()?;
    let controls = info.Controls()?;
    let playing = info.PlaybackStatus()? == Status::Playing;
    let source = session.SourceAppUserModelId()?.to_string();
    let mut data = json!({"source":source,"playing":playing,"play":controls.IsPlayEnabled()?||controls.IsPlayPauseToggleEnabled()?,
 "pause":controls.IsPauseEnabled()?||controls.IsPlayPauseToggleEnabled()?,"previous":controls.IsPreviousEnabled()?,
 "next":controls.IsNextEnabled()?,"seek":false,
 "status":match info.PlaybackStatus()?{Status::Playing=>"Playing",Status::Paused=>"Paused",Status::Stopped=>"Stopped",Status::Changing=>"Changing",_=>"Opened"}});
    if let Ok(props) = session
        .TryGetMediaPropertiesAsync()
        .and_then(|op| op.join())
    {
        data["title"] = json!(props.Title()?.to_string());
        data["artist"] = json!(props.Artist()?.to_string());
        data["album"] = json!(props.AlbumTitle()?.to_string());
    }
    let action = match cmd {
        "play" => Some(session.TryTogglePlayPauseAsync()?),
        "previous" if data["previous"] == true => Some(session.TrySkipPreviousAsync()?),
        "next" if data["next"] == true => Some(session.TrySkipNextAsync()?),
        "previous" | "next" => return Err("当前播放源不支持该操作".into()),
        _ => None,
    };
    if let Some(action) = action {
        if !action.join()? {
            return Err("当前播放源不支持该操作".into());
        }
        return media("media");
    }
    if let Ok(times) = session.GetTimelineProperties() {
        let start = times.StartTime()?.Duration;
        let dur = (times.EndTime()?.Duration - start).max(0);
        let pos = (times.Position()?.Duration - start).clamp(0, dur);
        let min = (times.MinSeekTime()?.Duration - start).max(0);
        let max = (times.MaxSeekTime()?.Duration - start).min(dur);
        let seek = controls.IsPlaybackPositionEnabled()? && max > min;
        let target = match cmd {
            "forward" => Some(pos + 50000000),
            "rewind" => Some(pos - 50000000),
            _ if cmd.starts_with("set:media:") => {
                Some((dur as f64 * cmd[10..].parse::<f64>()? / 100.) as i64)
            }
            _ => None,
        };
        if let Some(target) = target {
            if !seek
                || !session
                    .TryChangePlaybackPositionAsync(start + target.clamp(min, max))?
                    .join()?
            {
                return Err("当前媒体不支持跳转".into());
            }
            return media("media");
        }
        data["seek"] = json!(seek);
        data["position"] = json!(pos as f64 / 1e7);
        data["duration"] = json!(dur as f64 / 1e7);
        data["seekMin"] = json!(min as f64 / 1e7);
        data["seekMax"] = json!(max as f64 / 1e7);
        data["updatedAt"] =
            json!((times.LastUpdatedTime()?.UniversalTime - 116444736000000000i64) / 10000);
    }
    Ok(data)
}
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};

#[windows::core::implement(IAudioEndpointVolumeCallback)]
struct SoundEvents(Sender);
impl IAudioEndpointVolumeCallback_Impl for SoundEvents_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if let Some(v) = unsafe { data.as_ref() } {
            self.0.send(Event::Sound(
                (v.fMasterVolume * 100.).round() as i32,
                v.bMuted.as_bool(),
            ));
        }
        Ok(())
    }
}
#[windows::core::implement(IMMNotificationClient)]
struct Endpoints(mpsc::SyncSender<()>);
impl IMMNotificationClient_Impl for Endpoints_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnPropertyValueChanged(
        &self,
        _: &PCWSTR,
        _: &windows::Win32::Foundation::PROPERTYKEY,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        if flow == eRender && role == eMultimedia {
            let _ = self.0.try_send(());
        }
        Ok(())
    }
}
fn sound_events(tx: Sender) -> Result<()> {
    unsafe {
        windows::Win32::System::WinRT::RoInitialize(
            windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
        )?;
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let (signal, rx) = mpsc::sync_channel(1);
        let outputs: IMMNotificationClient = Endpoints(signal).into();
        enumerator.RegisterEndpointNotificationCallback(&outputs)?;
        let cb: IAudioEndpointVolumeCallback = SoundEvents(tx.clone()).into();
        loop {
            let vol = enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .and_then(|endpoint| endpoint.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None));
            if let Ok(v) = &vol {
                v.RegisterControlChangeNotify(&cb)?;
            }
            rx.recv()?;
            if let Ok(v) = vol {
                let _ = v.UnregisterControlChangeNotify(&cb);
            }
            tx.send(Event::Activity);
        }
    }
}
fn media_events(tx: Sender) -> Result<()> {
    use windows::Foundation::TypedEventHandler;
    unsafe {
        windows::Win32::System::WinRT::RoInitialize(
            windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
        )?;
    }
    let manager = Sessions::RequestAsync()?.join()?;
    let (signal, rx) = mpsc::sync_channel(1);
    let next = signal.clone();
    manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
        let _ = next.try_send(true);
        Ok(())
    }))?;
    loop {
        let Ok(session) = manager.GetCurrentSession() else {
            tx.send(Event::Media(Value::Null));
            rx.recv()?;
            continue;
        };
        let notify = signal.clone();
        let properties = session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            let _ = notify.try_send(false);
            Ok(())
        }))?;
        let notify = signal.clone();
        let playback = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = notify.try_send(false);
            Ok(())
        }))?;
        let notify = signal.clone();
        let timeline =
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = notify.try_send(false);
                Ok(())
            }))?;
        loop {
            tx.send(Event::Media(media("media").unwrap_or_default()));
            if rx.recv()? {
                break;
            }
        }
        let _ = session.RemoveMediaPropertiesChanged(properties);
        let _ = session.RemovePlaybackInfoChanged(playback);
        let _ = session.RemoveTimelinePropertiesChanged(timeline);
    }
}
pub fn subscribe(tx: Sender) {
    let audio = tx.clone();
    std::thread::spawn(move || sound_events(audio));
    std::thread::spawn(move || media_events(tx));
}
pub fn feedback() {
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
    unsafe {
        PlaySoundW(
            wide("SystemDefault").as_ptr(),
            null_mut(),
            SND_ALIAS | SND_ASYNC | SND_NODEFAULT,
        );
    }
}
fn radio(wifi: bool) -> Result<()> {
    let _ = Radio::RequestAccessAsync()?.join()?;
    for r in Radio::GetRadiosAsync()?.join()? {
        if r.Kind()?
            == if wifi {
                RadioKind::WiFi
            } else {
                RadioKind::Bluetooth
            }
        {
            let new = if r.State()? == RadioState::On {
                RadioState::Off
            } else {
                RadioState::On
            };
            r.SetStateAsync(new)?.join()?;
            return Ok(());
        }
    }
    Err("找不到无线设备".into())
}
#[path = "backlight.rs"]
mod backlight;
#[path = "bluetooth.rs"]
mod bluetooth;
#[path = "power.rs"]
mod power;
use backlight::brightness;
pub fn device(cmd: &str) -> Result<Value> {
    unsafe {
        windows::Win32::System::WinRT::RoInitialize(
            windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
        )?;
    }
    let mut v = json!({});
    let (key, arg) = cmd.split_once(':').unwrap_or((cmd, ""));
    match key {
        "status" | "controls" => {
            let _ = audio(cmd, &mut v);
            let _ = brightness(cmd, &mut v);
            v["media"] = media(cmd).unwrap_or_default();
        }
        "battery" | "scheme" | "threshold" => power::plans(key, arg, &mut v)?,
        "wifi" => wifi(None, &mut v)?,
        "connect" => wifi(Some(arg), &mut v)?,
        "output" => {
            switch_output(arg)?;
            audio("volume", &mut v)?;
        }
        "power" => {
            mode(arg)?;
            power::plans("battery", "", &mut v)?;
        }
        "mute" | "volume" => audio(cmd, &mut v)?,
        "set" if arg.starts_with("volume:") => audio(cmd, &mut v)?,
        "brightness" | "display" => brightness(cmd, &mut v)?,
        "set" if arg.starts_with("brightness:") => brightness(cmd, &mut v)?,
        "set" | "media" | "previous" | "next" | "play" | "forward" | "rewind" => {
            v["media"] = media(cmd)?
        }
        "radio-wifi" | "radio-bt" => radio(key == "radio-wifi")?,
        "hotspot" => {
            let profile = NetworkInformation::GetInternetConnectionProfile()?;
            let net = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile)?;
            if net.TetheringOperationalState()? == TetheringOperationalState::On {
                net.StopTetheringAsync()?.join()?;
            } else {
                net.StartTetheringAsync()?.join()?;
            }
        }
        "calculator" => launch(&Pin::from("calc.exe".into()))?,
        "screenshot" => launch(&Pin::from("ms-screenclip:".into()))?,
        "desktop" => unsafe {
            let _ = SendMessageW(
                FindWindowW(wide("Shell_TrayWnd").as_ptr(), null()),
                WM_COMMAND,
                419,
                0,
            );
        },
        "system" => {
            let links: Value = serde_json::from_str(include_str!("../../settings-links.json"))?;
            if let Some(url) = links[arg][1].as_str() {
                launch(&Pin::from(url.into()))?
            }
        }
        "bluetooth" => v["bluetoothList"] = bluetooth::list()?,
        "bt-on" | "bt-off" => {
            bluetooth::connect(arg, key == "bt-on")?;
            v["bluetoothList"] = bluetooth::list()?;
        }
        "pair" => {
            let d = windows::Devices::Enumeration::DeviceInformation::CreateFromIdAsync(
                &HSTRING::from(arg),
            )?
            .join()?;
            if !d.Pairing()?.IsPaired()? {
                d.Pairing()?.PairAsync()?.join()?;
            } else {
                launch(&Pin::from("ms-settings:bluetooth".into()))?
            }
        }
        _ => return Err("当前系统不支持此操作".into()),
    }
    let mut power = SYSTEM_POWER_STATUS::default();
    unsafe {
        if GetSystemPowerStatus(&mut power) != 0 {
            if power.BatteryLifePercent <= 100 {
                v["battery"] = json!(power.BatteryLifePercent)
            }
            if power.ACLineStatus <= 1 {
                v["ac"] = json!(power.ACLineStatus == 1)
            }
            v["saver"] = json!(power.SystemStatusFlag != 0);
            if power.BatteryLifeTime != u32::MAX {
                v["minutes"] = json!(power.BatteryLifeTime / 60)
            }
        }
    }
    Ok(v)
}

fn wifi(request: Option<&str>, out: &mut Value) -> Result<()> {
    use windows::Devices::WiFi::*;
    use windows::Security::Credentials::PasswordCredential;
    if WiFiAdapter::RequestAccessAsync()?.join()? != WiFiAccessStatus::Allowed {
        return Err("请在系统设置中允许 Wi-Fi 和位置访问".into());
    }
    let mut found = Vec::new();
    for adapter in WiFiAdapter::FindAllAdaptersAsync()?.join()? {
        if request.is_none() {
            adapter.ScanAsync()?.join()?;
        }
        for net in adapter.NetworkReport()?.AvailableNetworks()? {
            let ssid = net.Ssid()?.to_string();
            if ssid.is_empty() {
                continue;
            }
            if let Some(req) = request {
                let Some(password) = req.strip_prefix(&format!("{ssid}\n")) else {
                    continue;
                };
                let kind = WiFiReconnectionKind::Manual;
                let result = if password.is_empty() {
                    adapter.ConnectAsync(&net, kind)?.join()?
                } else {
                    let cred = PasswordCredential::new()?;
                    cred.SetPassword(&HSTRING::from(password))?;
                    adapter
                        .ConnectWithPasswordCredentialAsync(&net, kind, &cred)?
                        .join()?
                };
                if result.ConnectionStatus()? != WiFiConnectionStatus::Success {
                    return Err("Wi-Fi 连接失败".into());
                }
                return Ok(());
            }
            let item = json!([ssid, format!("network:{ssid}")]);
            if !found.contains(&item) {
                found.push(item)
            }
        }
    }
    if request.is_some() {
        return Err("网络已不可用，请刷新".into());
    }
    out["wifiList"] = Value::Array(found);
    Ok(())
}
// Same policy interface and method order used by the original Audio.cs.
fn switch_output(id: &str) -> Result<()> {
    use windows::core::{IUnknown, Interface, GUID};
    #[repr(C)]
    struct PolicyVtable {
        base: windows::core::IUnknown_Vtbl,
        unused: [usize; 10],
        set_default: unsafe extern "system" fn(
            *mut std::ffi::c_void,
            *const u16,
            i32,
        ) -> windows::core::HRESULT,
    }
    let cls = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    let iid = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    unsafe {
        let policy: IUnknown = CoCreateInstance(&cls, None, CLSCTX_ALL)?;
        let mut pointer = null_mut();
        policy.query(&iid, &mut pointer).ok()?;
        let vtable = &**(pointer as *const *const PolicyVtable);
        let _guard = IUnknown::from_raw(pointer);
        let endpoint = wide(id);
        for role in 0..3 {
            (vtable.set_default)(pointer, endpoint.as_ptr(), role).ok()?;
        }
    }
    Ok(())
}
fn mode(key: &str) -> Result<()> {
    use windows::core::GUID;
    use windows_sys::Win32::System::LibraryLoader::*;
    let guid = match key {
        "power-saver" => GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a),
        "performance" => GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238),
        "balanced" => GUID::zeroed(),
        _ => return Err("未知电源模式".into()),
    };
    let status = unsafe {
        let lib = LoadLibraryExW(
            wide("powrprof.dll").as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if lib.is_null() {
            return Err("系统电源服务不可用".into());
        }
        let result = GetProcAddress(lib, c"PowerSetActiveOverlayScheme".as_ptr().cast()).map(|p| {
            let call: unsafe extern "system" fn(*const GUID) -> u32 = std::mem::transmute(p);
            call(&guid)
        });
        FreeLibrary(lib);
        result
    };
    if status != Some(0) {
        return Err("当前系统或电源计划不支持此模式".into());
    }
    Ok(())
}

// Run on the message-loop thread. Windows clears the execution state on thread exit.
pub fn keep_awake(on: bool) -> Result<()> {
    let flags = if on {
        ES_CONTINUOUS | ES_DISPLAY_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    if unsafe { SetThreadExecutionState(flags) } == 0 {
        return Err("无法设置屏幕常亮".into());
    }
    Ok(())
}

pub fn cover(_source: &str) -> Result<Vec<u8>> {
    use windows::Graphics::Imaging::*;
    let props = Sessions::RequestAsync()?
        .join()?
        .GetCurrentSession()?
        .TryGetMediaPropertiesAsync()?
        .join()?;
    let stream = props.Thumbnail()?.OpenReadAsync()?.join()?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
    let transform = BitmapTransform::new()?;
    transform.SetScaledWidth(64)?;
    transform.SetScaledHeight(64)?;
    let data = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .join()?;
    Ok(data.DetachPixelData()?.to_vec())
}
