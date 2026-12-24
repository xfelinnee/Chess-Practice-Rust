//! Gives the Windows program its icon and name.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico").set("ProductName", "Chess Practice").set("FileDescription", "Chess Practice");
        if let Err(e) = res.compile() {
            // Cosmetic only: build without an icon if the Windows SDK is missing.
            println!("cargo:warning=no program icon: {e}");
        }
    }
}