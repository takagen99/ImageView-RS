fn main() {
    slint_build::compile("ui/app.slint").expect("ui/app.slint compiles");
    // The app icon inside imageview.exe: Explorer, the taskbar and "Open with" show it.
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app.ico");
        res.set("FileDescription", "ImageView");
        res.set("ProductName", "ImageView");
        res.compile().expect("the Windows resources compile");
    }
}
