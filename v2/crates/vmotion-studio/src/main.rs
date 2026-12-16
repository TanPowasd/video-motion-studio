#![deny(missing_docs)]
//! Layer 4: Hybrid native desktop Studio shell (`winit` + zero-copy `wgpu` viewport + `wry`
//! embedded WebView2 UI + `cpal` real-time audio master clock).

fn main() {
    let _version = vmotion_service::CRATE_VERSION;
    let _wry_ver = wry::webview_version();
    println!("Vmotion Studio v{} (bootstrap)", env!("CARGO_PKG_VERSION"));
}

#[cfg(test)]
mod tests {
    #[test]
    fn toolchain_smoke_wry_rfd_rust_embed() {
        // Verify wry, rfd, and rust_embed link cleanly on x86_64-pc-windows-gnu
        let _webview = wry::webview_version();
        let _dialog = rfd::FileDialog::new();
        let _ty = std::any::type_name::<rust_embed::EmbeddedFile>();
        assert!(!_ty.is_empty());
    }
}
