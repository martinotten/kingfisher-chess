//! Puts the icon into the Windows program; the other systems take it from the package.

fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=icons/icon.ico");
        // GPUI loads the icon of its windows from resource 1.
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon_with_id("icons/icon.ico", "1");
        if let Err(error) = resource.compile() {
            println!("cargo:warning=no program icon: {error}");
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
}
