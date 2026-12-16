fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("app.ico");
        resource.set("FileDescription", "文件夹图标工坊");
        resource.set("ProductName", "文件夹图标工坊");
        resource.set("LegalCopyright", "Folder11 icon community");
        if let Err(error) = resource.compile() {
            println!("cargo:warning=Windows resource compilation skipped: {error}");
        }
    }
    println!("cargo:rerun-if-changed=app.ico");
}
