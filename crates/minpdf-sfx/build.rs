fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../assets/brand/icon.ico");

    #[cfg(windows)]
    {
        let pkg_ver = env!("CARGO_PKG_VERSION");
        let file_ver = format!("{pkg_ver}.0");

        let mut res = winresource::WindowsResource::new();
        let icon_path = "../assets/brand/icon.ico";
        if std::path::Path::new(icon_path).exists() {
            res.set_icon(icon_path);
        }
        res.set("ProductName", "MinPDF Studio Installer");
        res.set(
            "FileDescription",
            &format!("MinPDF Studio {pkg_ver} MinSetup Installer"),
        );
        res.set("CompanyName", "MinStudio · Quốc Minh");
        res.set("LegalCopyright", "Copyright (c) 2026 MinStudio · Quốc Minh");
        res.set("FileVersion", &file_ver);
        res.set("ProductVersion", pkg_ver);
        res.set("OriginalFilename", &format!("MinPDF-{pkg_ver}-Setup.exe"));
        res.set_manifest(&format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="{file_ver}" processorArchitecture="amd64" name="MinPDF.Setup.Sfx" type="win32"/>
  <description>MinPDF Studio {pkg_ver} Installer</description>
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
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
    </application>
  </compatibility>
</assembly>"#
        ));
        if let Err(e) = res.compile() {
            panic!("Failed to compile Windows resources/manifest for minpdf-sfx: {e}");
        }
    }
}
