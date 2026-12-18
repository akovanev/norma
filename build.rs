//! Puts Norma's icon into the Windows executable. Nothing to do elsewhere:
//! on macOS the app sets its icon as it starts (`app/icon.rs`).

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon/norma.rc");
    println!("cargo:rerun-if-changed=assets/icon/norma.ico");
    // Only when building on Windows, where the resource compiler is.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/icon/norma.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("the icon is compiled into the executable");
    }
}
