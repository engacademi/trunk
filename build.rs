fn main() {
    println!("cargo:rerun-if-changed=assets/brand/mark.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/brand/mark.ico");
        resource.set("ProductName", "Trunk");
        resource.set("CompanyName", "Eng Academi");
        resource.set("FileDescription", "Trunk simulation version control");
        resource.compile().expect("embed Windows application icon");
    }
}
