fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon.ico");
        res.set("ProductName", "Vector Dekorin");
        res.set("FileDescription", "Vector Dekorin — Desktop Vector Graphics Editor");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Failed to embed Windows icon: {}", e);
        }
    }
}
