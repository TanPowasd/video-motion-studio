//! Layer 1 Asset Importers, HarfBuzz CJK/Latin Typography, and `taffy` Flex/Grid Layout.

pub mod error;
pub mod gltf_loader;
pub mod image_loader;
pub mod layout;
pub mod lut;
pub mod text;

pub use error::AssetError;
pub use gltf_loader::{LoadedGltfScene, build_minimal_glb_bytes, load_gltf_bytes, load_gltf_file};
pub use image_loader::{
    generate_studio_hdri, load_hdri_bytes, load_hdri_file, load_image_bytes, load_image_file,
};
pub use layout::{ComputedRect, LayoutNode, solve_layout};
pub use lut::{generate_cyber_teal_orange_lut, load_cube_lut_file, load_cube_lut_str};
pub use text::{FontFamily, TextAlign, TextBounds, TextEngine, TextStyle, TypographyOptions};

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use taffy::prelude::*;
    use vmotion_core::{HdrColor, RtMesh};

    #[test]
    fn gltf_glb_binary_roundtrip_preserves_geometry_and_optical_glass_material() {
        let src_mesh = RtMesh::crystal_octahedron(1, 0.85, 1.4);
        let glass_mat_json = r#"{
            "name": "SapphireGlass",
            "pbrMetallicRoughness": {
                "baseColorFactor": [0.45, 0.88, 1.0, 1.0],
                "metallicFactor": 0.0,
                "roughnessFactor": 0.05
            },
            "extensions": {
                "KHR_materials_transmission": { "transmissionFactor": 1.0 },
                "KHR_materials_ior": { "ior": 1.62 }
            }
        }"#;
        let glb = build_minimal_glb_bytes(&src_mesh, glass_mat_json);
        let loaded = load_gltf_bytes(&glb, 5000).unwrap();

        assert_eq!(loaded.meshes.len(), 1);
        assert_eq!(loaded.instances.len(), 1);
        assert_eq!(loaded.meshes[0].id, 5000);
        assert_eq!(loaded.meshes[0].vertices.len(), src_mesh.vertices.len());
        assert_eq!(loaded.meshes[0].indices.len(), src_mesh.indices.len());

        let mat = loaded.materials[0];
        assert!((mat.params0[2] - 1.62).abs() < 1e-3, "IOR should be 1.62");
        assert!((mat.params0[3] - 1.0).abs() < 1e-3, "transmission should be 1.0");
    }

    #[test]
    fn studio_hdri_and_png_image_decode_cleanly() {
        let hdri = generate_studio_hdri(77, 128, 64, 1.2);
        assert_eq!(hdri.rgba32f.len(), 128 * 64 * 4);
        assert!(
            hdri.rgba32f.iter().copied().fold(0.0f32, f32::max) > 3.0,
            "studio HDRI must contain true HDR > 1.0 softbox highlights"
        );

        // Encode an in-memory 4x4 PNG and verify `load_image_bytes` roundtrip
        let mut png_bytes = Vec::new();
        let img = image::RgbaImage::from_fn(4, 4, |x, y| {
            image::Rgba([(x * 60) as u8, (y * 60) as u8, 220, 255])
        });
        img.write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .unwrap();

        let decoded = load_image_bytes(&png_bytes, 99).unwrap();
        assert_eq!((decoded.width, decoded.height), (4, 4));
        assert_eq!(decoded.rgba8.len(), 64);
        assert_eq!(decoded.rgba8[2], 220);
    }

    #[test]
    fn harfbuzz_cjk_latin_text_shaping_rasterizes_and_deduplicates_glyphs() {
        let engine = TextEngine::new();
        let mut bitmaps = Vec::new();
        let mut glyphs = Vec::new();
        let style = TextStyle {
            font_size: 36.0,
            line_height: 46.0,
            family: FontFamily::SansSerif,
            color: HdrColor::new(0.2, 2.2, 2.8, 1.0),
            shadow: None,
            ..Default::default()
        };

        engine.layout_text(
            "Vmotion v2 光学玻璃路径追踪",
            40.0,
            40.0,
            800.0,
            200.0,
            &style,
            &mut bitmaps,
            &mut glyphs,
        );
        assert!(!glyphs.is_empty(), "must produce placed CJK + Latin glyphs");
        assert!(!bitmaps.is_empty(), "first pass must emit glyph bitmaps");
        let first_bitmap_count = bitmaps.len();

        // Second identical layout call must emit ZERO new bitmaps (steady-state GPU atlas cache hit!)
        let mut bitmaps2 = Vec::new();
        let mut glyphs2 = Vec::new();
        engine.layout_text(
            "Vmotion v2 光学玻璃路径追踪",
            40.0,
            40.0,
            800.0,
            200.0,
            &style,
            &mut bitmaps2,
            &mut glyphs2,
        );
        assert_eq!(glyphs2.len(), glyphs.len());
        assert_eq!(
            bitmaps2.len(),
            0,
            "cached glyphs must not be re-emitted on subsequent frames (first={first_bitmap_count})"
        );

        // Editorial typography: wide tracking, vertical layout, cipher reveal, stagger & rotated pivot
        let mut ed_bmps = Vec::new();
        let mut ed_glyphs = Vec::new();
        let bounds = engine
            .layout_editorial_text(
                "EXOPLANETARY",
                100.0,
                100.0,
                1200.0,
                120.0,
                &style,
                &TypographyOptions {
                    italic: true,
                    letter_spacing_px: 18.0,
                    rotation_rad: -0.12,
                    stagger_progress: Some(0.85),
                    slide_px: 24.0,
                    tracking_spread_px: 12.0,
                    ..Default::default()
                },
                &mut ed_bmps,
                &mut ed_glyphs,
            )
            .expect("editorial layout should produce bounds");
        assert!(bounds.width() > 300.0, "wide tracking should expand bounds");
        assert!(
            ed_glyphs.iter().all(|g| (g.xform[0] + 0.12).abs() < 1e-4),
            "all rotated editorial glyphs must share rotation_rad & group pivot"
        );

        let mut vert_glyphs = Vec::new();
        let v_bounds = engine
            .layout_editorial_text(
                "大地の閾",
                40.0,
                80.0,
                100.0,
                600.0,
                &style,
                &TypographyOptions {
                    vertical: true,
                    letter_spacing_px: 8.0,
                    ..Default::default()
                },
                &mut ed_bmps,
                &mut vert_glyphs,
            )
            .expect("vertical CJK layout should produce bounds");
        assert!(v_bounds.height() > v_bounds.width(), "vertical CJK must be taller than wide");
    }

    #[test]
    fn taffy_flex_layout_computes_exact_hud_rects() {
        let root = LayoutNode::column(
            "root",
            16.0,
            24.0,
            vec![
                LayoutNode::leaf(
                    "header",
                    Style {
                        size: Size {
                            width: percent(1.0),
                            height: length(64.0),
                        },
                        ..Default::default()
                    },
                ),
                LayoutNode::row(
                    "body",
                    20.0,
                    0.0,
                    vec![
                        LayoutNode::leaf(
                            "left",
                            Style {
                                flex_grow: 1.0,
                                ..Default::default()
                            },
                        ),
                        LayoutNode::leaf(
                            "right",
                            Style {
                                size: Size {
                                    width: length(320.0),
                                    height: auto(),
                                },
                                ..Default::default()
                            },
                        ),
                    ],
                )
                .with_style(|s| {
                    s.flex_grow = 1.0;
                    s.size.width = percent(1.0);
                }),
            ],
        )
        .with_style(|s| {
            s.size = Size {
                width: length(1920.0),
                height: length(1080.0),
            };
        });

        let rects = solve_layout(&root, 1920.0, 1080.0).unwrap();
        let header = rects["header"];
        let left = rects["left"];
        let right = rects["right"];
        assert!((header.x - 24.0).abs() < 0.5);
        assert!((header.width - 1872.0).abs() < 0.5);
        assert!((right.width - 320.0).abs() < 0.5);
        assert!((left.width - (1872.0 - 320.0 - 20.0)).abs() < 0.5);
        let _ = Vec3::ZERO;
    }

    #[test]
    fn parses_adobe_cube_3d_lut_and_generates_filmic_lut() {
        let cube = r#"
# Minimal 2x2x2 identity .cube 3D LUT
TITLE "Identity2"
LUT_3D_SIZE 2
0.0 0.0 0.0
1.0 0.0 0.0
0.0 1.0 0.0
1.0 1.0 0.0
0.0 0.0 1.0
1.0 0.0 1.0
0.0 1.0 1.0
1.0 1.0 1.0
"#;
        let parsed = load_cube_lut_str(cube, 10, 1.0).unwrap();
        assert_eq!(parsed.size, 2);
        assert_eq!(parsed.rgba32f.len(), 8 * 4);
        assert!((parsed.rgba32f[4] - 1.0).abs() < 1e-6); // (R=1,G=0,B=0)

        let film = generate_cyber_teal_orange_lut(11, 17, 0.85);
        assert_eq!(film.size, 17);
        assert_eq!(film.rgba32f.len(), 17 * 17 * 17 * 4);
    }

    #[test]
    fn text_engine_discovers_fonts_from_directory_safely() {
        let engine = TextEngine::new();
        let root = std::env::temp_dir().join(format!(
            "vmotion_v2_font_dir_test_{}",
            std::process::id()
        ));
        let sub = root.join("nested");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&sub).unwrap();
        // Write non-font + dummy font-extension files to verify filtering & graceful handling
        std::fs::write(root.join("readme.txt"), b"ignore").unwrap();
        std::fs::write(root.join("a.TTF"), b"not-a-real-ttf").unwrap();
        std::fs::write(sub.join("b.otf"), b"not-a-real-otf").unwrap();
        std::fs::write(sub.join("c.ttc"), b"not-a-real-ttc").unwrap();

        let count = engine.load_fonts_from_dir(&root);
        assert_eq!(count, 3, "should scan .ttf/.otf/.ttc recursively and ignore .txt");
        assert_eq!(engine.load_fonts_from_dir(root.join("missing")), 0);

        let _ = std::fs::remove_dir_all(&root);
    }
}
