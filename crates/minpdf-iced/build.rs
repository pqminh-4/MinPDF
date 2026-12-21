use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        let icon_path = "../../src-tauri/icons/icon.ico";
        if std::path::Path::new(icon_path).exists() {
            res.set_icon(icon_path);
        }
        res.set("ProductName", "MinPDF Studio");
        res.set("FileDescription", "MinPDF Studio 3.1.1 — Pure Rust Native PDF Studio");
        res.set("CompanyName", "MinPDF Studio");
        res.set("FileVersion", "3.1.1.0");
        res.set("ProductVersion", "3.1.1");
        res.set_manifest(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="3.1.1.0" processorArchitecture="amd64" name="MinPDF.Studio" type="win32"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>"#,
        );
        if let Err(e) = res.compile() {
            println!("cargo:warning=winresource compile skipped: {e}");
        }
    }

    // Automatically place x64 pdfium.dll next to the compiled target binary for seamless cargo run/test
    let vendor_pdfium = PathBuf::from("../vendor/win-x64/pdfium.dll");
    if vendor_pdfium.is_file() {
        if let Ok(out_dir) = env::var("OUT_DIR") {
            let out_path = PathBuf::from(out_dir);
            // OUT_DIR is target/{debug|release}/build/minpdf-iced-.../out -> walk up 3 levels
            if let Some(target_profile_dir) = out_path.ancestors().nth(3) {
                let dst = target_profile_dir.join("pdfium.dll");
                if !dst.exists() {
                    let _ = fs::copy(&vendor_pdfium, &dst);
                }
            }
        }
    }
    println!("cargo:rerun-if-changed=../vendor/win-x64/pdfium.dll");
}
