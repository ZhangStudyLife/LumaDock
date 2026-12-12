use super::*;
use windows::{
    core::{w, BSTR},
    Win32::System::{Variant::*, Wmi::*},
};
use windows_sys::Win32::Devices::Display::*;

fn adjustment(cmd: &str, screen: &str, pc: i32) -> Option<i32> {
    let n = if let Some(s) = cmd.strip_prefix("set:brightness:") {
        s.parse().ok()?
    } else if let Some(s) = cmd.strip_prefix("brightness:") {
        pc + s.parse::<i32>().ok()?
    } else {
        let (target, amount) = cmd.strip_prefix("display:")?.split_once(':')?;
        if screen != target {
            return None;
        }
        pc + amount.parse::<i32>().ok()?
    };
    Some(n.clamp(0, 100))
}
unsafe fn internal(cmd: &str) -> Result<i32> {
    let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
    let empty = BSTR::new();
    let service = locator.ConnectServer(
        &BSTR::from(r"ROOT\WMI"),
        &empty,
        &empty,
        &empty,
        0,
        &empty,
        None,
    )?;
    let query = |name: &str| -> Result<IWbemClassObject> {
        let items = service.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(format!("SELECT * FROM {name} WHERE Active=TRUE")),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )?;
        let mut objects = [None];
        let mut count = 0;
        items.Next(1500, &mut objects, &mut count).ok()?;
        objects[0].take().ok_or_else(|| "无内置显示器".into())
    };
    let panel = query("WmiMonitorBrightness")?;
    let mut value = VARIANT::default();
    panel.Get(w!("CurrentBrightness"), 0, &mut value, None, None)?;
    let pc = VariantToUInt32(&value)? as i32;
    let Some(v) = adjustment(cmd, "internal", pc) else {
        return Ok(pc);
    };
    let method = query("WmiMonitorBrightnessMethods")?;
    let mut path = VARIANT::default();
    method.Get(w!("__PATH"), 0, &mut path, None, None)?;
    let obj = VariantToStringAlloc(&path)?;
    let obj_path = BSTR::from(obj.to_string()?);
    CoTaskMemFree(Some(obj.as_ptr().cast()));
    let mut class = None;
    service.GetObject(
        &BSTR::from("WmiMonitorBrightnessMethods"),
        WBEM_GENERIC_FLAG_TYPE(0),
        None,
        Some(&mut class),
        None,
    )?;
    let mut params = None;
    class.ok_or("没有 WMI 亮度接口")?.GetMethod(
        w!("WmiSetBrightness"),
        0,
        &mut params,
        null_mut(),
    )?;
    let args = params.ok_or("亮度参数不可用")?.SpawnInstance(0)?;
    args.Put(w!("Brightness"), 0, &VARIANT::from(v as u8), 0)?;
    args.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0)?;
    service.ExecMethod(
        &obj_path,
        &BSTR::from("WmiSetBrightness"),
        WBEM_GENERIC_FLAG_TYPE(0),
        None,
        &args,
        None,
        None,
    )?;
    Ok(v)
}
unsafe extern "system" fn screens(m: HMONITOR, _: HDC, _: *mut RECT, param: LPARAM) -> i32 {
    let monitors = &mut *(param as *mut Vec<HMONITOR>);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(m, &mut info) != 0 && info.dwFlags & 1 != 0 {
        monitors.insert(0, m)
    } else {
        monitors.push(m)
    }
    1
}
pub fn brightness(cmd: &str, out: &mut Value) -> Result<()> {
    let details = cmd == "brightness" || cmd.starts_with("display:");
    let mut rows = vec![];
    let mut primary = None;
    let mut add = |name: &str, id: &str, v: i32| {
        if primary.is_none() {
            primary = Some(v)
        }
        if details {
            for (d, label) in [(-2, "−"), (2, "＋")] {
                rows.push(json!([
                    format!("{name}   {v}%     {label} 2%"),
                    format!("device:display:{id}:{d}")
                ]));
            }
        }
    };
    unsafe {
        let mut handles: Vec<HMONITOR> = vec![];
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(screens),
            &mut handles as *mut _ as isize,
        );
        let mut primary_handled = false;
        for (screen, m) in handles.iter().enumerate() {
            if screen > 0 && !details {
                break;
            }
            let mut count = 0;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(*m, &mut count) != 0 && count > 0 {
                let mut list = vec![PHYSICAL_MONITOR::default(); count as usize];
                if GetPhysicalMonitorsFromHMONITOR(*m, count, list.as_mut_ptr()) != 0 {
                    for (i, item) in list.iter().enumerate() {
                        let (mut lo, mut val, mut hi) = (0, 0, 0);
                        if GetMonitorBrightness(item.hPhysicalMonitor, &mut lo, &mut val, &mut hi)
                            == 0
                            || hi <= lo
                        {
                            continue;
                        }
                        let id = format!("{screen}-{i}");
                        let mut pc = ((val.saturating_sub(lo)) * 100 / (hi - lo)) as i32;
                        if details || !primary_handled {
                            if let Some(v) = adjustment(cmd, &id, pc) {
                                if SetMonitorBrightness(
                                    item.hPhysicalMonitor,
                                    lo + (hi - lo) * v as u32 / 100,
                                ) != 0
                                {
                                    pc = v
                                }
                            }
                        }
                        add(&format!("显示器 {}", screen + 1), &id, pc);
                        if screen == 0 {
                            primary_handled = true
                        }
                    }
                    DestroyPhysicalMonitors(count, list.as_ptr());
                }
            }
            if screen == 0 && (!primary_handled || details) {
                if let Ok(v) = internal(cmd) {
                    add("内置屏幕", "internal", v)
                }
            }
        }
    }
    out["brightness"] = json!(primary);
    if details {
        out["brightnessList"] = Value::Array(rows)
    }
    if primary.is_none() {
        return Err("显示器没有提供可读的 WMI 或 DDC/CI 亮度接口".into());
    }
    Ok(())
}
