use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=../../assets/branding/lancast.ico");
    println!("cargo:rerun-if-changed=../../assets/branding/lancast-viewer.ico");
    println!("cargo:rerun-if-env-changed=RC");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let role = if env::var_os("CARGO_FEATURE_VIEWER_ONLY").is_some() {
        "lancast-viewer"
    } else {
        "lancast"
    };
    let icon = root.join(format!("../../assets/branding/{role}.ico"));
    let resource = out.join("lancast.rc");
    let compiled = out.join("lancast.res");
    let icon = icon.to_string_lossy().replace('\\', "/");
    fs::write(
        &resource,
        format!("#pragma code_page(65001)\n1 ICON \"{icon}\"\n"),
    )
    .unwrap();
    let candidates = env::var_os("RC").map_or_else(
        || vec!["rc.exe".into(), "llvm-rc".into()],
        |path| vec![path],
    );
    for tool in candidates {
        match Command::new(&tool)
            .arg("/nologo")
            .arg("/fo")
            .arg(&compiled)
            .arg(&resource)
            .output()
        {
            Ok(result) => {
                assert!(
                    result.status.success(),
                    "Icon resource compilation failed: {}",
                    String::from_utf8_lossy(&result.stderr)
                );
                println!("cargo:rustc-link-arg={}", compiled.display());
                return;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => panic!("Cannot run Windows resource compiler: {error}"),
        }
    }
    panic!(
        "Windows icon resources need rc.exe from the Windows SDK or llvm-rc. Set RC to its path."
    );
}
