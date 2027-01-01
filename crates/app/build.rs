fn main() {
    println!("cargo:rerun-if-changed=assets/flow.rc");
    println!("cargo:rerun-if-changed=assets/flow.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let version = std::env::var("CARGO_PKG_VERSION").unwrap();
        let words = [format!("FLOW_NUMBERS={},0", version.replace('.', ",")), format!("FLOW_VERSION=\"{version}\"")];
        embed_resource::compile("assets/flow.rc", words).manifest_optional().unwrap();
    }
}
