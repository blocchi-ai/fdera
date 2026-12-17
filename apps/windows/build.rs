fn main() {
    #[cfg(windows)]
    {
        let icon = "../desktop/src-tauri/icons/icon.ico";
        println!("cargo:rerun-if-changed={icon}");
        tauri_winres::WindowsResource::new()
            .set_icon(icon)
            .compile()
            .expect("Failed to embed the Fdera icon");
    }
}
