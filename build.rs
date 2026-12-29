fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/icon.ico").set("ProductName", "ИИшница 1С").set("FileDescription", "ИИшница 1С: AI-помощник для Конфигуратора").set_language(0x0419);
    r.compile().expect("не удалось добавить значок и сведения о версии");
}
