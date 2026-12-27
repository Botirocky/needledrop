fn main() {
    println!("cargo:rerun-if-changed=assets/zengo.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/zengo.ico")
            .set("ProductName", "Zengő")
            .set("FileDescription", "Zengő zenelejátszó")
            .compile()
            .expect("ikon beágyazása");
    }
}
