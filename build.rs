// Embute o ícone e as informações de versão no .exe (só no Windows).
fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "kbview");
        res.set("FileDescription", "kbview - overlay de teclado e mouse");
        res.set("LegalCopyright", "kbview");
        res.compile().expect("falha ao embutir o icone (instale o Windows SDK / Build Tools do Visual Studio)");
    }
}
