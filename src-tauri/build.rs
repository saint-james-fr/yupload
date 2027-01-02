fn main() {
    // Code that reaches Tauri links Windows dialog functions, which only exist in Common
    // Controls 6: without that manifest a program fails with STATUS_ENTRYPOINT_NOT_FOUND.
    // tauri-build embeds it in the app only, and Cargo cannot target unit tests, so the linker
    // embeds it in every program instead.
    let mut attributes = tauri_build::Attributes::new();
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        attributes = attributes.windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'");
    }

    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
