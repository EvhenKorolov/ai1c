fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/icon.ico").set("ProductName", "AI-помощник 1С").set("FileDescription", "AI-помощник для Конфигуратора 1С").set_language(0x0419);
    r.compile().expect("не удалось добавить значок и сведения о версии");
}
