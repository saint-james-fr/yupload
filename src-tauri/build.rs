fn main() {
    // Load .env file at build time to inject environment variables into the binary
    // This allows bundled apps to have credentials baked in without needing .env at runtime
    if let Err(e) = dotenvy::dotenv() {
        // .env file is optional - warn but don't fail
        println!("cargo:warning=Could not load .env file: {}", e);
        println!("cargo:warning=Environment variables will be read from system or use defaults");
    }

    // Emit environment variables so they're available at compile time via env!() macro
    // These are baked into the binary during compilation
    if let Ok(client_id) = std::env::var("YOUTUBE_CLIENT_ID") {
        println!("cargo:rustc-env=YOUTUBE_CLIENT_ID_BUILD={}", client_id);
    } else {
        println!("cargo:warning=YOUTUBE_CLIENT_ID not found in .env, will use fallback");
    }

    if let Ok(key) = std::env::var("DISCOGS_CONSUMER_KEY") {
        println!("cargo:rustc-env=DISCOGS_CONSUMER_KEY_BUILD={}", key);
    }

    if let Ok(secret) = std::env::var("DISCOGS_CONSUMER_SECRET") {
        println!("cargo:rustc-env=DISCOGS_CONSUMER_SECRET_BUILD={}", secret);
    }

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
