fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-env-changed=GPC_BUILD_CHANNEL");
    println!("cargo:rerun-if-env-changed=GPC_BUILD_NUMBER");
    let version = std::env::var("CARGO_PKG_VERSION").expect("package version");
    let release = std::env::var("GPC_BUILD_CHANNEL").as_deref() == Ok("release");
    println!("cargo:rustc-check-cfg=cfg(gpc_dev_build)");
    if !release {
        println!("cargo:rustc-cfg=gpc_dev_build");
    }
    let display = if release {
        version
    } else {
        let number = std::env::var("GPC_BUILD_NUMBER").unwrap_or_else(|_| "local".into());
        format!("{version}-dev.{number}")
    };
    println!("cargo:rustc-env=GPC_DISPLAY_VERSION={display}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/app.ico")
            .set("ProductName", "GimpPaletteConverter")
            .set("FileDescription", "GimpPaletteConverter")
            .set("ProductVersion", &display)
            .compile()
            .expect("Windows application resources");
    }
}
