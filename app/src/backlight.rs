// Shared with the Electron host. Each request executes on the existing device
// worker; temporary files and physical handles die with the short-lived helper.
use super::*;
use std::{
    io::{Read, Seek, Write},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
};

pub(super) fn query(mode: &str, request: Value) -> Result<Value> {
    let bytes: &[u8] = match mode {
        "brightness" => include_bytes!(concat!(env!("OUT_DIR"), "/Displays.exe")),
        "volume" => include_bytes!(concat!(env!("OUT_DIR"), "/Audio.exe")),
        _ => return Err("未知设备".into()),
    };
    let temp = tempfile::tempdir()?;
    let exe = temp.path().join("LumaDevice.exe");
    fs::write(&exe, bytes)?;
    let mut output = tempfile::tempfile()?;
    let mut child = Command::new(exe)
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(output.try_clone()?)
        .spawn()?;
    let write = writeln!(child.stdin.take().unwrap(), "{request}");
    let started = Instant::now();
    while child.try_wait()?.is_none() {
        if started.elapsed() > Duration::from_secs(15) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("读取设备超时，请刷新".into());
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    write?;
    output.rewind()?;
    let mut text = String::new();
    output.read_to_string(&mut text)?;
    let mut result: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
    if !result["items"].is_array() {
        return Err("无效设备响应".into());
    }
    if mode == "brightness" {
        if let Some(code) = result["error"].as_str() {
            result["error"] = json!(match code {
                "not-found" => "显示器已断开，请刷新列表。",
                "not-writable" => "显示器未开放亮度控制。",
                "ambiguous" => "镜像模式下请单独选择显示器。",
                "write-failed" => "未能写入亮度，请检查显示器控制权限。",
                "readback-failed" => "更改后无法读取亮度。",
                "readback-mismatch" => "显示器没有应用目标亮度，已显示回读值。",
                _ => "无法读取显示器信息。",
            });
        }
    }
    Ok(result)
}

pub(super) fn brightness(cmd: &str, out: &mut Value) -> Result<()> {
    let req = if let Some(id_value) = cmd.strip_prefix("set:display:") {
        let (id, value) = id_value.rsplit_once(':').ok_or("无效显示器")?;
        json!({"action":"set","id":id,"value":value.parse::<u8>()?})
    } else if let Some(value) = cmd.strip_prefix("set:brightness:") {
        let list = query("brightness", json!({"action":"list"}))?;
        let mut primary = list["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["primary"] == true);
        let id = primary.next().ok_or("没有主屏")?["id"]
            .as_str()
            .ok_or("未识别主屏")?;
        if primary.next().is_some() {
            return Err("镜像模式下请单独选择显示器".into());
        }
        json!({"action":"set","id":id,"value":value.parse::<u8>()?})
    } else if let Some(delta) = cmd.strip_prefix("brightness:") {
        json!({"action":"adjust","delta":delta.parse::<i32>()?})
    } else if matches!(cmd, "controls" | "brightness" | "status") {
        json!({"action":"list"})
    } else {
        return Err("无效亮度指令".into());
    };
    let response = query("brightness", req)?;
    let list = response["items"].as_array().unwrap();
    let item = list.iter().find(|p| p["primary"] == true);
    out["brightness"] = item.map_or(Value::Null, |p| p["value"].clone());
    out["brightnessWritable"] = json!(
        item.is_some_and(|p| p["writable"] == true)
            && list.iter().filter(|p| p["primary"] == true).count() == 1
    );
    out["hardware"]["brightness"] = response;
    Ok(())
}
