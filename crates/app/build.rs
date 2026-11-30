//! On Windows: put the app icon and version details into rgdraw.exe.
//! If the Windows SDK's resource compiler isn't installed the build still works,
//! just without them.

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/icons/rgdraw.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../packaging/icons/rgdraw.ico")
            .set("FileDescription", "RGDraw")
            .set("ProductName", "RGDraw")
            .set("OriginalFilename", "rgdraw.exe")
            .set("LegalCopyright", "Copyright the RGDraw authors. MIT or Apache-2.0 licence.");
        if let Err(e) = res.compile() {
            println!("cargo:warning=rgdraw.exe built without its icon (no Windows resource compiler: {e})");
        }
    }
}
