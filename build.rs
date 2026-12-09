//! Gives the .exe its icon, name and version, as shown by Task Manager and Explorer.
fn main() {
    println!("cargo:rerun-if-changed=ui/icon.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("ui/icon.ico");
    r.set("FileDescription", "BlurDesk");
    r.set("ProductName", "BlurDesk");
    r.set("CompanyName", "BlurDesk contributors");
    r.compile().expect("the Windows SDK resource compiler (rc.exe) is needed");
}
