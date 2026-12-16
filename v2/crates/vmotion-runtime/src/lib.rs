#![deny(missing_docs)]
//! Layer 2: Embedded `oxc` TSX/TS compiler + `oxc_resolver` + `rquickjs` (QuickJS-NG) deterministic
//! scripting engine, binary `<Canvas>` draw stream, `<PythonLayer>` SHM worker, and `<WebLayer>`
//! offscreen WebView2 bridge.

/// Workspace version of `vmotion-runtime`.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn toolchain_smoke_oxc_rquickjs_memmap2() {
        // 1. Verify oxc parses TSX cleanly
        let alloc = oxc::allocator::Allocator::default();
        let src = "export const x: number = 21 + 21;";
        let parsed = oxc::parser::Parser::new(&alloc, src, oxc::span::SourceType::tsx()).parse();
        assert!(parsed.diagnostics.is_empty());

        // 2. Verify oxc_resolver constructs cleanly
        let _resolver = oxc_resolver::Resolver::default();

        // 3. Verify rquickjs compiles, links, and evaluates JS cleanly on windows-gnu
        let rt = rquickjs::Runtime::new().unwrap();
        let ctx = rquickjs::Context::full(&rt).unwrap();
        let val: i32 = ctx.with(|ctx| ctx.eval("21 + 21")).unwrap();
        assert_eq!(val, 42);

        // 4. Verify memmap2 anonymous mapping works
        let mut mmap = memmap2::MmapMut::map_anon(64).unwrap();
        mmap[0] = 0x5A;
        assert_eq!(mmap[0], 0x5A);
    }
}
