//! Gives the two Windows programs their icon, version and manifest, on Windows as well as from Linux.
const PROGRAMS: [(&str, &str); 2] = [("trunk", "Trunk command line"), ("trunk-gui", "Trunk")];

fn main() {
    println!("cargo:rerun-if-changed=assets/brand/mark.ico");
    println!("cargo:rerun-if-changed=packaging/windows/trunk.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    for (program, description) in PROGRAMS {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_language(0x1009) // English, Canada
            .set_icon("assets/brand/mark.ico")
            .set_manifest_file("packaging/windows/trunk.manifest")
            .set("ProductName", "Trunk")
            .set("CompanyName", "Eng Academi")
            .set("FileDescription", description)
            .set("OriginalFilename", &format!("{program}.exe"));
        resource
            .compile_for(program)
            .expect("the icon, version and manifest of the Windows program");
    }
}
