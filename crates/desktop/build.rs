//! Set YINGKE_BUNDLE_WORKER to a completed worker binary to produce the
//! optional single-file distribution. Standard builds use a sibling executable.
fn main() {
    println!("cargo:rustc-check-cfg=cfg(standalone)");
    println!("cargo:rerun-if-env-changed=YINGKE_BUNDLE_WORKER");
    println!("cargo:rerun-if-changed=build.rs");
    if let Some(path) = std::env::var_os("YINGKE_BUNDLE_WORKER") {
        let exe = std::fs::canonicalize(path).expect("build yingke-mpv before bundling");
        println!("cargo:rerun-if-changed={}", exe.display());
        println!("cargo:rustc-env=YINGKE_WORKER_PATH={}", exe.display());
        println!("cargo:rustc-cfg=standalone");
    }
}
