//! Build script ensuring `v2/studio-ui/dist/index.html` is present before `rust-embed` compiles.

use std::path::PathBuf;

fn main() {
    let manifest_dir = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dist_dir = manifest_dir.join("../../studio-ui/dist");
    let index_html = dist_dir.join("index.html");

    println!("cargo:rerun-if-changed=../../studio-ui/dist/index.html");
    println!("cargo:rerun-if-changed=../../studio-ui/dist/assets");

    if !index_html.is_file() {
        eprintln!(
            "error[vmotion-studio]: embedded studio-ui bundle missing at '{}'.",
            index_html.display()
        );
        eprintln!(
            "hint: run `npm install && npm run build` inside `v2/studio-ui` before compiling `vmotion-studio`."
        );
        std::process::exit(1);
    }
}
