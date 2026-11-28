fn main() {
    // The app binary's link settings (Swift rpath, deployment target).
    prism_build::link_app();

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // Carbon: RegisterEventHotKey (global hotkeys). ApplicationServices: AXUIElement.
        for framework in [
            "Carbon",
            "ApplicationServices",
            "CoreGraphics",
            "CoreServices",
            "AppKit",
            "ServiceManagement",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Prism.toml");
}
