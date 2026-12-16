#![deny(missing_docs)]
//! Layer 1: AI-native 3D modeling, smooth SDF sculpting, procedural rigging/auto-skinning,
//! analytical 2-Bone IK, Morph targets, and lossless glTF 2.0 (`.glb`) + Blender `.py` export.

/// Workspace version of `vmotion-model3d`.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn crate_version_is_populated() {
        assert!(!super::CRATE_VERSION.is_empty());
    }
}
