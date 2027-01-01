fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/icon.ico").set("ProductName", "Dz Download Manager").set("FileDescription", "Dz Download Manager");
    r.compile().expect("icon resource");
}
