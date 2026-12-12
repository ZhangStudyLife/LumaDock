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
    if env::var_os("CARGO_FEATURE_NATIVE_GPU").is_some()
        && env::var("CARGO_CFG_TARGET_OS").unwrap() == "windows"
    {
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
