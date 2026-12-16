#![deny(missing_docs)]
//! Layer 3: Unified project session service shared across CLI, Compact MCP, and Studio:
//! dual TSX/JSON/Music/Model3D/NLE loader, debounced hot-reload, overrides + `oxc` AST write-back,
//! persistent undo journal, `AGENT_ON_HOLD` lock, Workspace Trust, Canvas Inbox, and visual audit.

/// Workspace version of `vmotion-service`.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn toolchain_smoke_notify() {
        let cfg = notify::Config::default();
        let _ = cfg;
    }
}
