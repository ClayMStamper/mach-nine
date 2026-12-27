//! Version 6 of the common controls is what gives Windows real dialogs.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/mach9.ico");
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon_with_id("assets/mach9.ico", "1");
    resource.set("ProductName", "Mach Nine");
    resource.set("FileDescription", "Mach Nine");
    resource.compile().expect("the icon could not be added");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTDEPENDENCY:type='win32' \
         name='Microsoft.Windows.Common-Controls' version='6.0.0.0' \
         processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
    );
}
