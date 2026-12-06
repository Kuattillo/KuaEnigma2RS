fn main() {
    // El recurso solo tiene sentido al compilar para Windows; en Linux/Docker no se toca.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico");
    res.set("ProductName", "KuaEnigma2 RS");
    res.set("FileDescription", "KuaEnigma2 RS — visor de canales Enigma2");
    res.set("CompanyName", "Kuattillo");
    res.set("LegalCopyright", "MIT");
    res.set("OriginalFilename", "KuaEnigma2RS.exe");
    res.set("InternalName", "KuaEnigma2RS");
    res.set("FileVersion", env!("CARGO_PKG_VERSION"));
    res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
    res.compile().expect("no se pudo incrustar el icono en el ejecutable");
}
