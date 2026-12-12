// Keep the original renderer in the executable so portable updates remain atomic.
use std::{env, fmt::Write, fs, path::Path};
fn collect(dir: &Path, root: &Path, out: &mut String) {
    let mut paths: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect(&path, root, out);
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap()
            .to_str()
            .unwrap()
            .replace('\\', "/");
        writeln!(out,"({rel:?},include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"),\"/../frontend/dist/{rel}\"))),").unwrap();
    }
}
fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let dir = env::var_os("OUT_DIR").unwrap();
        let compiler = Path::new(&env::var_os("SystemRoot").unwrap())
            .join("Microsoft.NET/Framework/v4.0.30319/csc.exe");
        for helper in ["Audio", "Displays"] {
            let source = Path::new(&env::var_os("CARGO_MANIFEST_DIR").unwrap())
                .parent()
                .unwrap()
                .join("windows")
                .join("native")
                .join(format!("{helper}.cs"));
            println!("cargo:rerun-if-changed={}", source.display());
            let out = Path::new(&dir).join(format!("{helper}.exe"));
            assert!(std::process::Command::new(&compiler)
                .args([
                    "/nologo",
                    "/target:exe",
                    "/platform:anycpu",
                    "/optimize+",
                    "/codepage:65001",
                    "/reference:System.Management.dll",
                    "/reference:System.Web.Extensions.dll"
                ])
                .arg(format!("/out:{}", out.display()))
                .arg(source)
                .status()
                .unwrap()
                .success());
        }
    }
    if env::var_os("CARGO_FEATURE_NATIVE_GPU").is_some() {
        fs::write(
            Path::new(&env::var_os("OUT_DIR").unwrap()).join("renderer.rs"),
            "static ASSETS:&[(&str,&[u8])]=&[];",
        )
        .unwrap();
        return;
    }
    let dir = Path::new("../frontend/dist");
    println!("cargo:rerun-if-changed=../frontend/dist");
    assert!(
        dir.join("index.html").is_file(),
        "Build frontend first: npm ci --ignore-scripts && npm run build"
    );
    let mut table = String::from("static ASSETS:&[(&str,&[u8])]=&[\n");
    collect(dir, dir, &mut table);
    table.push_str("];\n");
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("renderer.rs"),
        table,
    )
    .unwrap();
}
