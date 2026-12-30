fn main() {
    println!("cargo:rerun-if-changed=assets/flow.rc");
    println!("cargo:rerun-if-changed=assets/flow.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/flow.rc", embed_resource::NONE).manifest_optional().unwrap();
    }
}
