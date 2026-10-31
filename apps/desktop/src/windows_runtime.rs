//! Deterministic packaged runtime, including direct EXE launches.
use anyhow::{Context, Result, bail};
use std::{ffi::OsString, path::PathBuf};

pub fn show_error(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let title: Vec<u16> = "LANCast".encode_utf16().chain(Some(0)).collect();
    let text: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    // Both NUL-terminated strings remain alive for this synchronous dialog.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

pub fn configure() -> Result<()> {
    let exe = std::env::current_exe()?;
    let bin = exe
        .parent()
        .context("Cannot locate the application directory.")?;
    let runtime = bin
        .parent()
        .context("Cannot locate the runtime directory.")?;
    let root = runtime
        .parent()
        .context("Cannot locate the package directory.")?;
    // Unbundled native developer builds may use their configured SDK/runtime.
    if !root.join("runtime-manifest.json").is_file() {
        return Ok(());
    }
    let plugins = runtime.join("lib/gstreamer-1.0");
    let scanner = runtime.join("libexec/gstreamer-1.0/gst-plugin-scanner.exe");
    if !plugins.is_dir() || !scanner.is_file() {
        bail!("The private LANCast runtime is incomplete. Reinstall the offline package.");
    }
    let registry_dir = lancast_storage::data_dir()?.join("gstreamer");
    lancast_storage::protect_dir(&registry_dir)?;
    let registry = registry_dir.join("registry-x86_64.bin");
    let system = PathBuf::from(
        std::env::var_os("SystemRoot").context("Windows system directory is unavailable.")?,
    );
    let path = std::env::join_paths([bin, &system.join("System32"), &system])?;
    let variables: [(&str, OsString); 9] = [
        ("PATH", path),
        ("GST_PLUGIN_PATH", OsString::new()),
        ("GST_PLUGIN_PATH_1_0", OsString::new()),
        ("GST_PLUGIN_SYSTEM_PATH", plugins.clone().into_os_string()),
        ("GST_PLUGIN_SYSTEM_PATH_1_0", plugins.into_os_string()),
        ("GST_PLUGIN_SCANNER", scanner.clone().into_os_string()),
        ("GST_PLUGIN_SCANNER_1_0", scanner.into_os_string()),
        ("GST_REGISTRY", registry.clone().into_os_string()),
        ("GST_REGISTRY_1_0", registry.into_os_string()),
    ];
    for (key, value) in variables {
        // Windows process environment mutation is safe; this runs at main entry
        // before initializing GStreamer, iced or the app's worker runtimes.
        unsafe {
            std::env::set_var(key, value);
        }
    }
    Ok(())
}
