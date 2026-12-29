//! Compiles the Windows icon and version resource so `lumen.exe` carries the app
//! icon and metadata in Explorer. Other targets have nothing to embed.
#![expect(
    clippy::disallowed_methods,
    reason = "a build script reads Cargo's variables and runs the resource compiler; the app's \
              login-shell overlay does not exist here"
)]

fn main() {
    println!("cargo:rerun-if-env-changed=RC");
    println!("cargo:rerun-if-env-changed=WindowsSdkDir");
    println!("cargo:rerun-if-env-changed=WindowsSdkVerBinPath");
    println!("cargo:rerun-if-env-changed=WindowsSDKVersion");
    println!("cargo:rerun-if-changed=../../assets/lumen.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest =
        std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let root = manifest
        .parent()
        .and_then(std::path::Path::parent)
        .map_or_else(|| manifest.clone(), std::path::Path::to_path_buf);
    let icon = root.join("assets/lumen.ico");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let parts: Vec<u16> = version.split('.').filter_map(|p| p.parse().ok()).collect();
    let (a, b, c, d) = (
        parts.first().copied().unwrap_or(0),
        parts.get(1).copied().unwrap_or(0),
        parts.get(2).copied().unwrap_or(0),
        parts.get(3).copied().unwrap_or(0),
    );
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default());
    let rc = out_dir.join("lumen.rc");
    let res = out_dir.join("lumen.res");
    let rc_text = format!(
        "1 ICON \"{}\"\n1 VERSIONINFO\nFILEVERSION {a},{b},{c},{d}\nPRODUCTVERSION {a},{b},{c},{d}\nFILEOS 0x40004\nFILETYPE 0x1\nBEGIN\n  BLOCK \"StringFileInfo\"\n  BEGIN\n    BLOCK \"040904B0\"\n    BEGIN\n      VALUE \"CompanyName\", \"Lumen contributors\"\n      VALUE \"FileDescription\", \"Lumen\"\n      VALUE \"FileVersion\", \"{version}\"\n      VALUE \"InternalName\", \"lumen\"\n      VALUE \"OriginalFilename\", \"lumen.exe\"\n      VALUE \"ProductName\", \"Lumen\"\n      VALUE \"ProductVersion\", \"{version}\"\n    END\n  END\n  BLOCK \"VarFileInfo\"\n  BEGIN\n    VALUE \"Translation\", 0x409, 1200\n  END\nEND\n",
        icon.display().to_string().replace('\\', "/")
    );
    if std::fs::write(&rc, rc_text).is_err() {
        return;
    }
    let rc_tool = std::env::var("RC")
        .ok()
        .map(std::path::PathBuf::from)
        .or_else(|| {
            let sdk_bin = std::env::var("WindowsSdkVerBinPath")
                .ok()
                .map(std::path::PathBuf::from);
            let sdk_dir = std::env::var("WindowsSdkDir")
                .ok()
                .map(std::path::PathBuf::from);
            let sdk_ver = std::env::var("WindowsSDKVersion").unwrap_or_default();
            let mut candidates = Vec::new();
            if let Some(p) = sdk_bin {
                candidates.push(p.join("x64/rc.exe"));
                candidates.push(p.join("x86/rc.exe"));
            }
            if let Some(d) = sdk_dir {
                candidates.push(d.join(format!("bin/{sdk_ver}x64/rc.exe")));
                candidates.push(d.join(format!("bin/{sdk_ver}x86/rc.exe")));
            }
            if let Some(found) = candidates.into_iter().find(|p| p.is_file()) {
                return Some(found);
            }
            let path = std::env::var_os("PATH")?;
            std::env::split_paths(&path)
                .map(|dir| dir.join("rc.exe"))
                .find(|candidate| candidate.is_file())
        });
    let Some(rc_tool) = rc_tool else {
        // A cross-check from another system has no `rc.exe` by design; only a Windows host
        // that lacks it is missing something.
        if cfg!(windows) {
            println!("cargo:warning=rc.exe not found; building without the Windows resource");
        }
        return;
    };
    let status = std::process::Command::new(rc_tool)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res)
        .arg(&rc)
        .status();
    if status.is_ok_and(|s| s.success()) {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
}
