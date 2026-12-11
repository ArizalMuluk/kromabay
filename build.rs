fn main() {
    println!("cargo:rerun-if-changed=assets/icons/lumagrade.ico");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icons/lumagrade.ico");
        res.set("ProductName", "Lumagrade");
        res.set("FileDescription", "Lumagrade — Color Grading Studio");
        if let Err(e) = res.compile() {
            eprintln!("Warning: gagal menyematkan Windows icon resource: {e}");
        }
    }
}
