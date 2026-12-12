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
use windows_sys::Win32::{
    Devices::Display::*,
    System::{Power::*, Registry::*},
};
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
    Pin::from(path)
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
    use windows::Win32::UI::Shell::*;
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let picker: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        picker.SetOptions(FOS_PICKFOLDERS | FOS_ALLOWMULTISELECT | FOS_FORCEFILESYSTEM)?;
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
        if cmd == "volume" {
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
                entries.push(json!([label.to_string()?, format!("device:output:{id_s}")]));
                CoTaskMemFree(Some(label.as_ptr().cast()));
            }
            out["volumeList"] = json!(entries)
        }
    }
    Ok(())
}
fn media(cmd: &str) -> Result<Value> {
    let manager = Sessions::RequestAsync()?.join()?;
    let session = manager.GetCurrentSession()?;
    let times = session.GetTimelineProperties()?;
    let dur = times.EndTime()?.Duration;
    let pos = times.Position()?.Duration;
    let action = match cmd {
        "play" => Some(session.TryTogglePlayPauseAsync()?),
        "previous" => Some(session.TrySkipPreviousAsync()?),
        "next" => Some(session.TrySkipNextAsync()?),
        "forward" | "rewind" => Some(
            session.TryChangePlaybackPositionAsync(
                (pos + if cmd == "forward" {
                    50000000
                } else {
                    -50000000
                })
                .clamp(0, dur.max(0)),
            )?,
        ),
        _ if cmd.starts_with("set:media:") => Some(session.TryChangePlaybackPositionAsync(
            (dur as f64 * cmd[10..].parse::<f64>()? / 100.) as i64,
        )?),
        _ => None,
    };
    if let Some(call) = action {
        if !call.join()? {
            return Err("当前播放源不支持该操作".into());
        }
    }
    let props = session.TryGetMediaPropertiesAsync()?.join()?;
    Ok(
        json!({"title":props.Title()?.to_string(),"artist":props.Artist()?.to_string(),"position":pos as f64/1e7,"duration":dur as f64/1e7}),
    )
}
pub fn subscribe(tx: Sender) {
    std::thread::spawn(move || -> Result<()> {
        unsafe {
            windows::Win32::System::WinRT::RoInitialize(
                windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
            )?;
        }
        let manager = Sessions::RequestAsync()?.join()?;
        let sender = tx.clone();
        manager.CurrentSessionChanged(&windows::Foundation::TypedEventHandler::new(
            move |_, _| {
                sender.send(Event::Activity);
                Ok(())
            },
        ))?;
        if let Ok(session) = manager.GetCurrentSession() {
            session.MediaPropertiesChanged(&windows::Foundation::TypedEventHandler::new(
                move |_, _| {
                    let tx = tx.clone();
                    tx.work(|| Ok(Event::Media(media("media")?)));
                    Ok(())
                },
            ))?;
        }
        loop {
            std::thread::park()
        }
    });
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
fn brightness(cmd: &str, out: &mut Value) -> Result<()> {
    let point = POINT { x: 0, y: 0 };
    unsafe {
        let h = MonitorFromPoint(point, MONITOR_DEFAULTTOPRIMARY);
        let mut count = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(h, &mut count) == 0 {
            return Err("无法读取显示器".into());
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(h, count, monitors.as_mut_ptr()) == 0 {
            return Err("未发现显示器".into());
        }
        for mon in &monitors {
            let (mut min, mut val, mut max) = (0, 0, 0);
            if GetMonitorBrightness(mon.hPhysicalMonitor, &mut min, &mut val, &mut max) != 0
                && max > min
            {
                let pc = ((val - min) * 100 / (max - min)) as i32;
                let v = if let Some(arg) = cmd.strip_prefix("set:brightness:") {
                    arg.parse::<i32>().unwrap_or(pc)
                } else if let Some(arg) = cmd.strip_prefix("brightness:") {
                    pc + arg.parse::<i32>().unwrap_or_default()
                } else {
                    pc
                }
                .clamp(0, 100);
                if v != pc {
                    SetMonitorBrightness(mon.hPhysicalMonitor, min + (max - min) * v as u32 / 100);
                }
                out["brightness"] = json!(v);
                break;
            }
        }
        DestroyPhysicalMonitors(count, monitors.as_ptr());
    }
    if out["brightness"].is_null() {
        return Err("显示器不支持 DDC/CI".into());
    }
    Ok(())
}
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
        "battery" => {}
        "mute" | "volume" => audio(cmd, &mut v)?,
        "set" if arg.starts_with("volume:") => audio(cmd, &mut v)?,
        "brightness" => brightness(cmd, &mut v)?,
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
        "bluetooth" => {
            use windows::Devices::{Bluetooth::BluetoothDevice, Enumeration::DeviceInformation};
            let query = BluetoothDevice::GetDeviceSelector()?;
            let mut items = vec![];
            for d in DeviceInformation::FindAllAsyncAqsFilter(&query)?.join()? {
                items.push(json!([
                    d.Name()?.to_string(),
                    format!("device:pair:{}", d.Id()?)
                ]))
            }
            v["bluetoothList"] = Value::Array(items);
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
        if GetSystemPowerStatus(&mut power) != 0 && power.BatteryLifePercent <= 100 {
            v["battery"] = json!(power.BatteryLifePercent)
        }
    }
    Ok(v)
}
