// exe にアイコンとバージョン情報を埋め込む
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "A2Sync");
        res.set("FileDescription", "A2Sync - A.I.VOICE2 Editor に歌ってもらうための補助ツール");
        res.set("LegalCopyright", "7ewd");
        if let Err(e) = res.compile() {
            println!("cargo:warning=アイコンを埋め込めませんでした: {e}");
        }
    }
}
