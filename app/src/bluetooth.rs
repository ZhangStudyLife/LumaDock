use super::*;
use windows::{
    core::GUID,
    Devices::{
        Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice},
        Enumeration::DeviceInformation,
    },
    Win32::Media::KernelStreaming::IKsControl,
};

fn endpoints(address: &str) -> Result<Vec<String>> {
    let mut matches = vec![];
    unsafe {
        let api: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let endpoints = api.EnumAudioEndpoints(
            eAll,
            DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0),
        )?;
        for n in 0..endpoints.GetCount()? {
            let Ok(end) = endpoints.Item(n) else { continue };
            let Ok(topology) = end.Activate::<IDeviceTopology>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(connector) = topology.GetConnector(0) else {
                continue;
            };
            let Ok(raw) = connector.GetDeviceIdConnectedTo() else {
                continue;
            };
            let filter = raw.to_string();
            CoTaskMemFree(Some(raw.as_ptr().cast()));
            if let Ok(filter) = filter {
                let normalized = filter.to_ascii_uppercase();
                if (normalized.contains("BTHENUM") || normalized.contains("BTHHFENUM"))
                    && normalized.contains(address)
                    && !matches.contains(&filter)
                {
                    matches.push(filter)
                }
            }
        }
    }
    Ok(matches)
}

pub fn connect(address: &str, on: bool) -> Result<()> {
    if address.len() != 12 || !address.bytes().all(|v| v.is_ascii_hexdigit()) {
        return Err("蓝牙地址无效".into());
    }
    #[repr(C)]
    struct Request {
        set: GUID,
        id: u32,
        flags: u32,
    }
    let request = Request {
        set: GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d),
        id: u32::from(!on),
        flags: 1,
    };
    let mut ok = false;
    unsafe {
        let api: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        for filter in endpoints(address)? {
            let Ok(dev) = api.GetDevice(PCWSTR(wide(&filter).as_ptr())) else {
                continue;
            };
            let Ok(control) = dev.Activate::<IKsControl>(CLSCTX_ALL, None) else {
                continue;
            };
            let mut count = 0;
            if control
                .KsProperty(
                    (&request as *const Request).cast(),
                    size_of::<Request>() as u32,
                    null_mut(),
                    0,
                    &mut count,
                )
                .is_ok()
            {
                ok = true
            }
        }
    }
    if !ok {
        return Err("当前设备由 Windows 管理连接".into());
    }
    Ok(())
}

pub fn list() -> Result<Value> {
    let mut rows = vec![];
    for paired in [true, false] {
        let selectors = [
            BluetoothDevice::GetDeviceSelectorFromPairingState(paired)?,
            BluetoothLEDevice::GetDeviceSelectorFromPairingState(paired)?,
        ];
        for (kind, query) in selectors.iter().enumerate() {
            for device in DeviceInformation::FindAllAsyncAqsFilter(query)?.join()? {
                let name = device.Name()?.to_string();
                if name.is_empty() {
                    continue;
                }
                let device_id = device.Id()?;
                let mut label = "配对";
                let mut command = format!("device:pair:{device_id}");
                if paired {
                    label = "已配对 · 系统设置";
                    command = "system:bluetooth".to_owned();
                    if kind == 0 {
                        if let Ok(dev) = BluetoothDevice::FromIdAsync(&device_id)?.join() {
                            let address = format!("{:012X}", dev.BluetoothAddress()?);
                            if endpoints(&address).is_ok_and(|v| !v.is_empty()) {
                                let connected =
                                    dev.ConnectionStatus()? == BluetoothConnectionStatus::Connected;
                                label = if connected { "断开" } else { "连接" };
                                command = format!(
                                    "device:{}:{address}",
                                    if connected { "bt-off" } else { "bt-on" }
                                );
                            }
                        }
                    }
                } else if !device.Pairing()?.CanPair()? {
                    continue;
                }
                let row = json!([format!("{name}    {label}"), command]);
                if !rows.contains(&row) {
                    rows.push(row)
                }
            }
        }
    }
    Ok(Value::Array(rows))
}
