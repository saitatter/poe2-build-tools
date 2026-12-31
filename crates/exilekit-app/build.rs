// SPDX-License-Identifier: AGPL-3.0-only
fn main() {
    println!("cargo:rerun-if-changed=exilekit.rc");
    println!("cargo:rerun-if-changed=../../packaging/exilekit.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile_for("exilekit.rc", ["exilekit-app"], embed_resource::NONE).manifest_required().expect("compile the ExileKit window icon");
    }
}
