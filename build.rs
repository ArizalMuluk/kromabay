fn main() {
    println!("cargo:rerun-if-changed=assets/icons/kromabay.ico");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icons/kromabay.ico");
        res.set("ProductName", "Kromabay");
        res.set("FileDescription", "Kromabay - Color Grading Studio");
        if let Err(e) = res.compile() {
            eprintln!("Warning: gagal menyematkan Windows icon resource: {e}");
        }
    }
}
