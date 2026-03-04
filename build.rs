fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/logo.ico");
        res.set_toolkit_path("/usr/bin");
        if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86") {
            res.set_windres_path("i686-w64-mingw32-windres");
        } else {
            res.set_windres_path("x86_64-w64-mingw32-windres");
        }
        res.compile().unwrap();
    }
}
