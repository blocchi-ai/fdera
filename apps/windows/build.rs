fn main() {
    #[cfg(windows)]
    {
        let icon = "../desktop/src-tauri/icons/icon.ico";
        println!("cargo:rerun-if-changed={icon}");
        tauri_winres::WindowsResource::new()
            .set_icon(icon)
            // Common controls v6: themed dialogs and TaskDialog with labelled buttons.
            .set_manifest(MANIFEST)
            .compile()
            .expect("Failed to embed the Fdera icon");
    }
}

#[cfg(windows)]
const MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
</assembly>"#;
