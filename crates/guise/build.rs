// Embed the icon and version information in the Windows executable.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon/guise.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon/guise.ico");
        res.set("ProductName", "Guise");
        res.set("FileDescription", "Guise — isolated browser profiles");
        res.set("CompanyName", "Guise");
        res.set("LegalCopyright", "MIT License");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the Windows icon: {e}");
        }
    }
}
