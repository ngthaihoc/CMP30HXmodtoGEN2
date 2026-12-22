fn main() {
    println!("cargo:rerun-if-changed=assets/icons/icon.ico");
    println!("cargo:rerun-if-changed=resources/drivers/WinRing0x64.sys");
    println!("cargo:rerun-if-changed=resources/drivers/ThrottleStop.sys");
    println!("cargo:rerun-if-changed=resources/efi/40HXUNLK.EFI");
    println!("cargo:rerun-if-changed=resources/efi/40HXUNLK_GEN3.EFI");

    #[cfg(target_os = "windows")]
    {
        if std::path::Path::new("assets/icons/icon.ico").exists() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/icons/icon.ico");
            res.set("ProductName", "CMP Unlock Control Center");
            res.set("FileDescription", "CMP Unlock 4.0 — NVIDIA CMP 30HX & 40HX");
            res.set("InternalName", "CMPUnlock.exe");
            res.set("OriginalFilename", "CMPUnlock.exe");
            if let Err(err) = res.compile() {
                panic!("Failed to compile Windows resources: {err}");
            }
        }
    }
}
