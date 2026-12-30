/// Gives the Windows program its icon and version, which the installer compares.
fn main() {
    const ICON: &str = "assets/branding/HermuxCode.ico";
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon(ICON).set("ProductName", "HermuxCode (Rust)").set("FileDescription", "HermuxCode (Rust)");
        resource.compile().expect("the Windows resources can be compiled");
    }
}
