use crate::*;
use semver::Version;
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    io::{Read, Write},
    process::Command,
};
const REPO: &str = "ZhangStudyLife/LumaDock";
#[derive(Clone)]
pub struct Release {
    pub version: String,
    size: u64,
    digest: String,
}
fn filename(v: &str) -> String {
    if cfg!(windows) {
        format!(
            "LumaDock-{v}-win-{}.zip",
            if cfg!(target_pointer_width = "32") {
                "x86"
            } else {
                "x64"
            }
        )
    } else {
        format!("lumadock_{v}_amd64.deb")
    }
}
fn parse(tag: &str) -> Result<Version> {
    let v = Version::parse(tag.strip_prefix('v').ok_or("版本格式无效")?)?;
    if !v.pre.is_empty() || !v.build.is_empty() {
        return Err("只支持正式版本".into());
    }
    Ok(v)
}
fn info(data: &Value) -> Result<Release> {
    if data["draft"] != false || data["prerelease"] != false {
        return Err("非正式版本".into());
    }
    let version = parse(data["tag_name"].as_str().ok_or("缺少 Tag")?)?.to_string();
    let name = filename(&version);
    let asset = data["assets"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|v| v["state"] == "uploaded" && v["name"] == name)
        })
        .ok_or("缺少当前平台安装包")?;
    let size = asset["size"]
        .as_u64()
        .filter(|n| (1..=536870912).contains(n))
        .ok_or("包大小异常")?;
    let digest = asset["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or("缺少 SHA-256")?
        .to_lowercase();
    Ok(Release {
        version,
        size,
        digest,
    })
}
fn release(id: &str) -> Result<Release> {
    info(
        &service::client()
            .get(format!("https://api.github.com/repos/{REPO}/releases/{id}"))
            .call()?
            .body_mut()
            .read_json()?,
    )
}
pub fn latest() -> Result<Option<Release>> {
    let r = match release("latest") {
        Ok(r) => r,
        Err(e)
            if matches!(
                e.downcast_ref::<ureq::Error>(),
                Some(ureq::Error::StatusCode(404))
            ) =>
        {
            return Ok(None)
        }
        Err(e) => return Err(e),
    };
    Ok((Version::parse(&r.version)? > Version::parse(VERSION)?).then_some(r))
}
fn verify(path: &Path, v: &Release) -> Result<()> {
    let mut f = fs::File::open(path)?;
    let mut h = Sha256::new();
    let n = std::io::copy(&mut f, &mut h)?;
    if n != v.size || format!("{:x}", h.finalize()) != v.digest {
        return Err("安装包校验失败".into());
    }
    Ok(())
}
fn fetch(dest: &Path, v: &Release, tx: &Sender, cancel: &AtomicBool) -> Result<()> {
    let url = format!(
        "https://github.com/{REPO}/releases/download/v{}/{}",
        v.version,
        filename(&v.version)
    );
    if cancel.load(Ordering::Relaxed) {
        return Err("下载已取消".into());
    }
    let mut reply = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(1200)))
        .build()
        .new_agent()
        .get(url)
        .call()?;
    let mut body = reply.body_mut().as_reader();
    let mut file = fs::File::create_new(dest)?;
    let mut buf = [0; 65536];
    let mut count = 0;
    let mut last = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("下载已取消".into());
        }
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > v.size {
            return Err("长度异常".into());
        }
        file.write_all(&buf[..n])?;
        let pc = count * 100 / v.size;
        if pc != last {
            tx.send(Event::Progress(format!("下载 v{}    {pc}%", v.version)));
            last = pc
        }
    }
    file.sync_all()?;
    drop(file);
    verify(dest, v)
}
#[cfg(windows)]
fn windows_exe(file: &Path, work: &Path, version: &str) -> Result<()> {
    use std::io::{Seek, SeekFrom};
    let mut archive = zip::ZipArchive::new(fs::File::open(file)?)?;
    let manifest: Value = serde_json::from_reader(archive.by_name("manifest.json")?.take(4096))?;
    let arch = if cfg!(target_pointer_width = "32") {
        "win-x86"
    } else {
        "win-x64"
    };
    if manifest["name"] != "lumadock" || manifest["version"] != version || manifest["arch"] != arch
    {
        return Err("发行包版本或架构不匹配".into());
    }
    let mut entry = archive.by_name("LumaDock.exe")?;
    if entry.size() < 64 || entry.size() > 268435456 {
        return Err("程序长度异常".into());
    }
    let mut out = fs::File::options()
        .create_new(true)
        .write(true)
        .read(true)
        .open(work.join("new.exe"))?;
    std::io::copy(&mut entry, &mut out)?;
    out.sync_all()?;
    out.seek(SeekFrom::Start(0x3c))?;
    let mut offset = [0; 4];
    out.read_exact(&mut offset)?;
    out.seek(SeekFrom::Start(u32::from_le_bytes(offset) as u64))?;
    let mut pe = [0; 6];
    out.read_exact(&mut pe)?;
    let machine = if arch == "win-x86" { 0x14c } else { 0x8664 };
    if &pe[..4] != b"PE\0\0" || u16::from_le_bytes([pe[4], pe[5]]) != machine {
        return Err("程序架构不匹配".into());
    }
    Ok(())
}

pub fn prepare(v: &Release, tx: &Sender, cancel: &AtomicBool) -> Result<PathBuf> {
    if Version::parse(&v.version)? <= Version::parse(VERSION)? {
        return Err("目标版本过旧".into());
    }
    let exe = std::env::current_exe()?;
    #[cfg(windows)]
    let base = exe.parent().unwrap().to_path_buf();
    #[cfg(not(windows))]
    let base = {
        if exe != Path::new("/usr/bin/lumadock") {
            return Err("仅支持 deb 安装的应用内升级".into());
        }
        data_path()
    };
    let work = tempfile::Builder::new()
        .prefix(".luma-update-")
        .tempdir_in(base)?;
    let path = work.path().join(filename(&v.version));
    fetch(&path, v, tx, cancel)?;
    #[cfg(windows)]
    windows_exe(&path, work.path(), &v.version)?;
    #[cfg(not(windows))]
    {
        let old = release(&format!("tags/v{VERSION}"))?;
        if old.version != VERSION {
            return Err("回退包版本不符".into());
        }
        fetch(&work.path().join(filename(VERSION)), &old, tx, cancel)?;
        fs::write(work.path().join("rollback.sha256"), &old.digest)?;
        for r in [v, &old] {
            let deb = work.path().join(filename(&r.version));
            for (field, expected) in [
                ("Package", "lumadock"),
                ("Architecture", "amd64"),
                ("Version", r.version.as_str()),
            ] {
                let o = Command::new("dpkg-deb")
                    .arg("-f")
                    .arg(&deb)
                    .arg(field)
                    .output()?;
                if !o.status.success() || String::from_utf8(o.stdout)?.trim() != expected {
                    return Err("deb 包元数据无效".into());
                }
            }
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("下载已取消".into());
    }
    fs::write(work.path().join("package.sha256"), &v.digest)?;
    fs::copy(&exe, work.path().join("updater.exe"))?;
    fs::write(work.path().join("version"), &v.version)?;
    Ok(work.keep())
}
pub fn handoff(work: &Path) -> Result<()> {
    Command::new(work.join("updater.exe"))
        .arg("--apply-update")
        .arg(std::env::current_exe()?)
        .arg(std::process::id().to_string())
        .spawn()?;
    Ok(())
}
pub fn confirm(flag: &Path) -> Result<()> {
    if flag.file_name() != Some(std::ffi::OsStr::new("started"))
        || flag
            .parent()
            .and_then(|d| d.file_name())
            .is_none_or(|n| !n.to_string_lossy().starts_with(".luma-update-"))
    {
        return Err("更新目录无效".into());
    }
    fs::File::create_new(flag)?.write_all(VERSION.as_bytes())?;
    Ok(())
}
#[cfg(not(windows))]
fn install_deb(path: &Path, hash: &Path) -> Result<()> {
    let mut file = fs::File::open(path)?;
    let mut digest = Sha256::new();
    std::io::copy(&mut file, &mut digest)?;
    if format!("{:x}", digest.finalize()) != fs::read_to_string(hash)? {
        return Err("安装前 deb 校验失败".into());
    }
    if !Command::new("pkexec")
        .args([
            "/usr/bin/apt-get",
            "--no-remove",
            "--allow-downgrades",
            "-y",
            "install",
        ])
        .arg(path)
        .status()?
        .success()
    {
        return Err("系统未完成安装或授权被取消".into());
    }
    Ok(())
}
pub fn apply(args: &[OsString]) -> Result<()> {
    let [target, pid] = args else {
        return Err("更新参数无效".into());
    };
    let exe = std::env::current_exe()?;
    let work = exe.parent().unwrap();
    if !work
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .starts_with(".luma-update-")
    {
        return Err("更新目录错误".into());
    }
    let version = fs::read_to_string(work.join("version"))?;
    if Version::parse(&version)? <= Version::parse(VERSION)? {
        return Err("目标版本不匹配".into());
    }
    let pid = pid.to_string_lossy().parse::<u32>()?;
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::*};
        let proc = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !proc.is_null() {
            let status = WaitForSingleObject(proc, 30000);
            CloseHandle(proc);
            if status != 0 {
                return Err("旧程序未退出".into());
            }
        }
    }
    #[cfg(not(windows))]
    {
        if Path::new(target) != Path::new("/usr/bin/lumadock") {
            return Err("仅支持 deb 安装".into());
        }
        for _ in 0..300 {
            if !Path::new(&format!("/proc/{pid}")).exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100))
        }
    }
    #[cfg(not(windows))]
    if Path::new(&format!("/proc/{pid}")).exists() {
        return Err("旧程序未退出".into());
    }
    #[cfg(windows)]
    {
        if Path::new(target).parent() != work.parent() {
            return Err("更新目标错误".into());
        }
        fs::rename(target, work.join("previous.exe"))?;
    }
    let attempt = || -> Result<()> {
        #[cfg(windows)]
        fs::rename(work.join("new.exe"), target)?;
        #[cfg(not(windows))]
        install_deb(&work.join(filename(&version)), &work.join("package.sha256"))?;
        let flag = work.join("started");
        let mut child = Command::new(target).arg("--updated").arg(&flag).spawn()?;
        for _ in 0..240 {
            if child.try_wait()?.is_some() {
                return Err("新版退出".into());
            }
            if fs::read_to_string(&flag).is_ok_and(|s| s == version) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        child.kill()?;
        child.wait()?;
        Err("新版启动超时".into())
    };
    if let Err(e) = attempt() {
        #[cfg(windows)]
        {
            if Path::new(target).exists() {
                fs::rename(target, work.join("failed.exe"))?
            }
            fs::rename(work.join("previous.exe"), target)?;
        }
        #[cfg(not(windows))]
        {
            let current = Command::new("dpkg-query")
                .args(["-W", "-f=${Version} ${db:Status-Status}", "lumadock"])
                .output()?;
            if String::from_utf8_lossy(&current.stdout) != format!("{VERSION} installed") {
                install_deb(&work.join(filename(VERSION)), &work.join("rollback.sha256"))?;
            }
        }
        Command::new(target).arg("--rollback").spawn()?;
        return Err(e);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_stable() {
        for tag in ["1.2.3", "v1.2", "v1.2.3-rc.1", "v1.2.3+test", "v1/2/3"] {
            assert!(parse(tag).is_err())
        }
        assert!(parse("v1.10.0").unwrap() > parse("v1.9.9").unwrap())
    }
    #[test]
    fn invalid_asset() {
        let mut r = json!({"tag_name":"v2.0.0","draft":false,"prerelease":false,"assets":[{"name":filename("2.0.0"),"state":"uploaded","size":3,"digest":format!("sha256:{}","0".repeat(64))}]});
        let f = tempfile::NamedTempFile::new().unwrap();
        fs::write(f.path(), b"abc").unwrap();
        assert!(verify(f.path(), &info(&r).unwrap()).is_err());
        r["assets"][0]["name"] = json!("other.zip");
        assert!(info(&r).is_err())
    }
    #[test]
    fn cancel_before_download() {
        let (tx, _) = mpsc::channel();
        let sender = Sender {
            tx,
            wake: Arc::new(|| {}),
        };
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("cancelled");
        let next = Release {
            version: "2.0.0".into(),
            size: 5,
            digest: "0".repeat(64),
        };
        let message = fetch(&dest, &next, &sender, &AtomicBool::new(true))
            .unwrap_err()
            .to_string();
        assert_eq!(message, "下载已取消");
        assert!(!dest.exists())
    }
    #[test]
    fn startup_confirmation_is_bound_to_work_directory() {
        let parent = tempfile::tempdir().unwrap();
        assert!(confirm(&parent.path().join("started")).is_err());
        let work = tempfile::Builder::new()
            .prefix(".luma-update-")
            .tempdir_in(parent.path())
            .unwrap();
        let flag = work.path().join("started");
        confirm(&flag).unwrap();
        assert_eq!(fs::read_to_string(&flag).unwrap(), VERSION);
        assert!(confirm(&flag).is_err());
    }
    #[cfg(windows)]
    #[test]
    fn windows_package_identity() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&file).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("manifest.json", options).unwrap();
        let arch = if cfg!(target_pointer_width = "32") {
            "win-x86"
        } else {
            "win-x64"
        };
        write!(
            zip,
            "{}",
            json!({"version":VERSION,"arch":arch,"name":"lumadock"})
        )
        .unwrap();
        zip.start_file("LumaDock.exe", options).unwrap();
        let mut program = fs::File::open(std::env::current_exe().unwrap()).unwrap();
        std::io::copy(&mut program, &mut zip).unwrap();
        zip.finish().unwrap();
        assert!(windows_exe(&file, dir.path(), "0.0.0").is_err());
        windows_exe(&file, dir.path(), VERSION).unwrap();
        assert!(dir.path().join("new.exe").exists());
    }
}
