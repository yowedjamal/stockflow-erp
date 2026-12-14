fn main() {
    println!("cargo:rerun-if-changed=stockflow.rc");
    println!("cargo:rerun-if-changed=../../assets/brand/stockflow.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("stockflow.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
