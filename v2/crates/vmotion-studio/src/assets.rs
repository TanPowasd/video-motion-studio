//! Embedded `v2/studio-ui/dist` asset server over `wry` custom protocol `vmotion://localhost/...`.
//!
//! Zero localhost TCP port is required: all HTML, JS, CSS, SVG, and PNG bundles are compiled
//! directly into the `vmotion-studio` executable via `rust-embed`.

use rust_embed::RustEmbed;
use std::borrow::Cow;
use wry::http::{Request, Response, StatusCode, header};

/// Custom URL scheme registered with `wry` WebView2 (`vmotion://localhost/`).
pub const STUDIO_PROTOCOL_SCHEME: &str = "vmotion";

/// Initial URL loaded into the embedded Studio WebView.
pub const STUDIO_ENTRY_URL: &str = "vmotion://localhost/";

/// Compile-time embedded assets built from `v2/studio-ui/dist`.
#[derive(RustEmbed)]
#[folder = "../../studio-ui/dist"]
pub struct StudioUiAssets;

/// Return `true` if `index.html` is embedded in the compiled binary.
pub fn has_embedded_bundle() -> bool {
    StudioUiAssets::get("index.html").is_some()
}

/// List all embedded asset paths in sorted deterministic order.
pub fn list_embedded_paths() -> Vec<String> {
    let mut items: Vec<String> = StudioUiAssets::iter().map(|p| p.into_owned()).collect();
    items.sort();
    items
}

/// Resolve the MIME type for an embedded asset path.
pub fn mime_type_for_path(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".html") || lower.ends_with(".htm") {
        "text/html; charset=utf-8"
    } else if lower.ends_with(".js") || lower.ends_with(".mjs") {
        "application/javascript; charset=utf-8"
    } else if lower.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".json") {
        "application/json; charset=utf-8"
    } else if lower.ends_with(".wasm") {
        "application/wasm"
    } else if lower.ends_with(".woff2") {
        "font/woff2"
    } else if lower.ends_with(".ico") {
        "image/x-icon"
    } else {
        "application/octet-stream"
    }
}

/// Normalize an incoming custom-protocol URI path into a `rust-embed` asset key.
pub fn normalize_asset_path(uri_path: &str) -> String {
    let stripped = uri_path
        .split('?')
        .next()
        .unwrap_or(uri_path)
        .trim_start_matches('/');
    let decoded = percent_decode_basic(stripped);
    if decoded.is_empty() || decoded == "/" {
        return "index.html".to_owned();
    }
    if StudioUiAssets::get(&decoded).is_some() {
        return decoded;
    }
    // SPA fallback for extensionless routes while preserving 404s for missing asset files
    if !decoded.contains('.') {
        return "index.html".to_owned();
    }
    decoded
}

/// Serve a `wry` custom-protocol HTTP request from [`StudioUiAssets`].
pub fn serve_protocol_request(req: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let asset_key = normalize_asset_path(req.uri().path());
    if let Some(file) = StudioUiAssets::get(&asset_key) {
        let mime = mime_type_for_path(&asset_key);
        return build_response(StatusCode::OK, mime, file.data);
    }
    build_response(
        StatusCode::NOT_FOUND,
        "text/plain; charset=utf-8",
        Cow::Owned(format!("Embedded Studio asset not found: {asset_key}").into_bytes()),
    )
}

fn build_response(
    status: StatusCode,
    content_type: &'static str,
    body: Cow<'static, [u8]>,
) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(body)
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(b"internal response error")))
}

fn percent_decode_basic(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
