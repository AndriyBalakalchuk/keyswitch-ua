//! Links AppKit into `KeySwitch`. The menu bar item and the Settings window reach AppKit's classes (`NSApplication`,
//! `NSStatusBar`, `NSWindow`) only through the Objective-C runtime, so no symbol of AppKit is named in the code and the
//! linker leaves the framework out: the program then stops at start with "class NSApplication could not be found".

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-lib=framework=AppKit");
    }
}
