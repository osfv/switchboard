fn main() {
    println!("cargo:rerun-if-changed=assets/switchboard.rc");
    println!("cargo:rerun-if-changed=assets/switchboard.ico");
    println!("cargo:rerun-if-changed=assets/switchboard.manifest");
    embed_resource::compile("assets/switchboard.rc", embed_resource::NONE)
        .manifest_required()
        .expect("Building Windows resources requires the Windows SDK");
}
