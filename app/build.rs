fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=../assets/icon.ico");
    // Laying out a deep window takes more stack than the single megabyte Windows gives.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/STACK:{}", 8 * 1024 * 1024);
        println!("cargo:rustc-link-arg-tests=/STACK:{}", 8 * 1024 * 1024);
    }
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../assets/icon.ico")
        .set("ProductName", "K0 Desk")
        .set("FileDescription", "K0 Desk")
        .compile()
        .expect("the icon goes into the program");
}
