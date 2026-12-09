fn main() {
    // The shared engine files use Tauri's `desktop` cfg; `oval_next` hides the
    // few functions that need a Tauri webview window.
    println!("cargo:rustc-cfg=desktop");
    println!("cargo:rustc-cfg=oval_next");
    println!("cargo:rerun-if-changed=../../src");
    println!("cargo:rerun-if-changed=../../engine_plugins");

    slint_build::compile_with_config(
        "ui/app.slint",
        slint_build::CompilerConfiguration::new().with_style("fluent".into())
            // icons and images travel inside the executable
            .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles),
    )
    .expect("compile ui/app.slint");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../icons/icon.ico");
        let _ = res.compile();
    }
}
