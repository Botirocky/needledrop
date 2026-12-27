fn main() {
    println!("cargo:rerun-if-changed=assets/needledrop.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/needledrop.ico")
            .set("ProductName", "Needledrop")
            .set("FileDescription", "Needledrop music player")
            .compile()
            .expect("embed icon");
    }
}
