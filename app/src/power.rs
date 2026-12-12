use super::*;
use windows_sys::core::GUID;

const SAVER: GUID = GUID::from_u128(0xde830923_a562_41af_a086_e3a2c6bad2da);
const LEVEL: GUID = GUID::from_u128(0xe69653ca_cf7f_4f05_aa73_cb833fa90ad4);
fn check(code: u32) -> Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(code as i32).into())
    }
}
fn equal(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}
fn id(g: &GUID) -> String {
    format!(
        "{:08x}{:04x}{:04x}{:016x}",
        g.data1,
        g.data2,
        g.data3,
        u64::from_be_bytes(g.data4)
    )
}

fn overlay() -> Option<&'static str> {
    use windows_sys::Win32::System::LibraryLoader::*;
    unsafe {
        let lib = LoadLibraryExW(
            wide("powrprof.dll").as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if lib.is_null() {
            return None;
        }
        let mut mode = GUID::from_u128(0);
        let code =
            GetProcAddress(lib, c"PowerGetActualOverlayScheme".as_ptr().cast()).map(|entry| {
                let read: unsafe extern "system" fn(*mut GUID) -> u32 = std::mem::transmute(entry);
                read(&mut mode)
            });
        FreeLibrary(lib);
        if code != Some(0) {
            return None;
        }
        if equal(
            &mode,
            &GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a),
        ) {
            Some("efficiency")
        } else if equal(
            &mode,
            &GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238),
        ) {
            Some("performance")
        } else if equal(&mode, &GUID::from_u128(0)) {
            Some("balanced")
        } else {
            None
        }
    }
}

pub fn plans(key: &str, arg: &str, out: &mut Value) -> Result<()> {
    unsafe {
        out["profile"] = json!(overlay());
        let mut ptr = null_mut();
        check(PowerGetActiveScheme(null_mut(), &mut ptr))?;
        let mut active = *ptr;
        LocalFree(ptr.cast());
        let mut rows = vec![];
        let mut index = 0;
        let mut matched = false;
        loop {
            let mut guid = GUID::from_u128(0);
            let mut bytes = size_of::<GUID>() as u32;
            let status = PowerEnumerate(
                null_mut(),
                null(),
                null(),
                ACCESS_SCHEME,
                index,
                (&mut guid as *mut GUID).cast(),
                &mut bytes,
            );
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            check(status)?;
            index += 1;
            let mut text = [0u16; 1024];
            bytes = (text.len() * 2) as u32;
            if PowerReadFriendlyName(
                null_mut(),
                &guid,
                null(),
                null(),
                text.as_mut_ptr().cast(),
                &mut bytes,
            ) != 0
            {
                continue;
            }
            let name = String::from_utf16_lossy(&text[..bytes as usize / 2]);
            let identity = id(&guid);
            if key == "scheme" && arg == identity {
                check(PowerSetActiveScheme(null_mut(), &guid))?;
                active = guid;
                matched = true
            }
            rows.push((guid, name.trim_end_matches('\0').to_owned(), identity))
        }
        if key == "scheme" && !matched {
            return Err("电源计划已变化".into());
        }
        let mut index = 0;
        if PowerReadDCValueIndex(null_mut(), &active, &SAVER, &LEVEL, &mut index) == 0 {
            if key == "threshold" {
                let (scheme, amount) = arg.split_once(':').ok_or("电源参数错误")?;
                if scheme != id(&active) {
                    return Err("当前电源计划已变化，请刷新".into());
                }
                index = amount.parse::<u32>()?.min(100);
                check(PowerWriteDCValueIndex(
                    null_mut(),
                    &active,
                    &SAVER,
                    &LEVEL,
                    index,
                ))?;
                check(PowerSetActiveScheme(null_mut(), &active))?;
            }
            out["threshold"] = json!(index);
            out["schemeId"] = json!(id(&active));
        } else {
            out["threshold"] = Value::Null;
        }
        out["batteryList"] = Value::Array(
            rows.into_iter()
                .map(|(g, name, k)| {
                    let marker = if equal(&g, &active) { "✓  " } else { "" };
                    json!([format!("{marker}{name}"), format!("device:scheme:{k}")])
                })
                .collect(),
        );
    }
    Ok(())
}
