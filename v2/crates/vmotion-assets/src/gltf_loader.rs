//! glTF 2.0 / `.glb` 3D Scene Importer directly targeting `vmotion-core` `RtMesh`, `RtMaterial`, and `RtInstance`.
//!
//! Supports full node hierarchy transforms, indexed/non-indexed triangle primitives, automatic smooth
//! vertex normal generation when normals are omitted, and PBR + `KHR_materials_transmission` +
//! `KHR_materials_ior` + `KHR_materials_emissive_strength` optical glass mapping!

use crate::error::AssetError;
use glam::{Mat4, Vec3};
use std::path::Path;
use vmotion_core::{HdrColor, RtInstance, RtMaterial, RtMesh, RtVertex};

/// Imported glTF 2.0 scene ready to merge into `vmotion_core::RayTraceScene`.
#[derive(Debug, Clone)]
pub struct LoadedGltfScene {
    /// Unique meshes extracted from the glTF document (ready for hardware BLAS caching).
    pub meshes: Vec<RtMesh>,
    /// Mapped PBR / glass / emissive materials.
    pub materials: Vec<RtMaterial>,
    /// Placed world-space instances honoring the full glTF node hierarchy.
    pub instances: Vec<RtInstance>,
}

impl LoadedGltfScene {
    /// Merge this loaded glTF scene into an existing mesh/material/instance set with a root `world_transform`.
    pub fn append_into(
        &self,
        world_transform: Mat4,
        out_meshes: &mut Vec<RtMesh>,
        out_materials: &mut Vec<RtMaterial>,
        out_instances: &mut Vec<RtInstance>,
    ) {
        let mat_base = out_materials.len() as u32;
        out_meshes.extend(self.meshes.iter().cloned());
        out_materials.extend(self.materials.iter().copied());
        for inst in &self.instances {
            out_instances.push(RtInstance {
                mesh_id: inst.mesh_id,
                transform: world_transform * inst.transform,
                material_index: mat_base + inst.material_index,
                mask: inst.mask,
            });
        }
    }
}

/// Import a `.glb` or `.gltf` file from disk using `base_mesh_id` to namespace BLAS cache IDs.
pub fn load_gltf_file(
    path: impl AsRef<Path>,
    base_mesh_id: u64,
) -> Result<LoadedGltfScene, AssetError> {
    let (doc, buffers, _images) =
        gltf::import(path.as_ref()).map_err(|e| AssetError::Gltf(e.to_string()))?;
    convert_gltf_document(&doc, &buffers, base_mesh_id)
}

/// Import a self-contained binary `.glb` (or embedded-URI `.gltf`) from memory bytes.
pub fn load_gltf_bytes(bytes: &[u8], base_mesh_id: u64) -> Result<LoadedGltfScene, AssetError> {
    let (doc, buffers, _images) =
        gltf::import_slice(bytes).map_err(|e| AssetError::Gltf(e.to_string()))?;
    convert_gltf_document(&doc, &buffers, base_mesh_id)
}

fn convert_gltf_document(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    base_mesh_id: u64,
) -> Result<LoadedGltfScene, AssetError> {
    // 1. Convert all glTF materials (+ index 0 fallback if document has no materials)
    let mut materials: Vec<RtMaterial> = doc.materials().map(convert_material).collect();
    if materials.is_empty() {
        materials.push(RtMaterial::diffuse(HdrColor::new(0.72, 0.72, 0.75, 1.0), 0.45));
    }

    // 2. Convert every (mesh_idx, prim_idx) into a hardware-BLAS-ready `RtMesh`
    let mut meshes = Vec::new();
    let mut prim_lookup: Vec<Vec<(u64, u32)>> = Vec::new();
    let mut next_mesh_id = base_mesh_id;

    for mesh in doc.meshes() {
        let mut prim_entries = Vec::new();
        for prim in mesh.primitives() {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let reader = prim.reader(|buf| Some(&buffers[buf.index()].0));
            let Some(pos_iter) = reader.read_positions() else {
                continue;
            };
            let positions: Vec<Vec3> = pos_iter.map(Vec3::from).collect();
            if positions.is_empty() {
                continue;
            }

            let indices: Vec<u32> = match reader.read_indices() {
                Some(idx) => idx.into_u32().collect(),
                None => (0..positions.len() as u32).collect(),
            };
            if indices.len() < 3 || !indices.len().is_multiple_of(3) {
                continue;
            }

            let normals: Vec<Vec3> = match reader.read_normals() {
                Some(n_iter) => n_iter.map(|n| Vec3::from(n).normalize_or_zero()).collect(),
                None => compute_smooth_normals(&positions, &indices),
            };
            let uvs: Vec<[f32; 2]> = match reader.read_tex_coords(0) {
                Some(uv_iter) => uv_iter.into_f32().collect(),
                None => vec![[0.0, 0.0]; positions.len()],
            };

            let vertices: Vec<RtVertex> = (0..positions.len())
                .map(|i| {
                    let n = normals.get(i).copied().unwrap_or(Vec3::Y);
                    let uv = uvs.get(i).copied().unwrap_or([0.0, 0.0]);
                    RtVertex::new(positions[i], n, uv[0], uv[1])
                })
                .collect();

            let mesh_id = next_mesh_id;
            next_mesh_id = next_mesh_id.wrapping_add(1);
            let mat_idx = prim.material().index().unwrap_or(0) as u32;
            meshes.push(RtMesh::new(mesh_id, 1, vertices, indices));
            prim_entries.push((mesh_id, mat_idx));
        }
        prim_lookup.push(prim_entries);
    }

    // 3. Walk scene node hierarchy to produce world-transformed `RtInstance`s
    let mut instances = Vec::new();
    let default_scene = doc.default_scene().or_else(|| doc.scenes().next());
    if let Some(scene) = default_scene {
        for root in scene.nodes() {
            visit_node(&root, Mat4::IDENTITY, &prim_lookup, &mut instances);
        }
    } else {
        for (mesh_idx, prims) in prim_lookup.iter().enumerate() {
            let _ = mesh_idx;
            for &(mesh_id, mat_idx) in prims {
                instances.push(RtInstance::new(mesh_id, Mat4::IDENTITY, mat_idx));
            }
        }
    }

    Ok(LoadedGltfScene {
        meshes,
        materials,
        instances,
    })
}

fn visit_node(
    node: &gltf::Node<'_>,
    parent: Mat4,
    prim_lookup: &[Vec<(u64, u32)>],
    out: &mut Vec<RtInstance>,
) {
    let local = Mat4::from_cols_array_2d(&node.transform().matrix());
    let world = parent * local;

    if let Some(mesh) = node.mesh()
        && let Some(prims) = prim_lookup.get(mesh.index())
    {
        for &(mesh_id, mat_idx) in prims {
            out.push(RtInstance::new(mesh_id, world, mat_idx));
        }
    }

    for child in node.children() {
        visit_node(&child, world, prim_lookup, out);
    }
}

fn convert_material(mat: gltf::Material<'_>) -> RtMaterial {
    let pbr = mat.pbr_metallic_roughness();
    let base = pbr.base_color_factor();
    let metallic = pbr.metallic_factor();
    let roughness = pbr.roughness_factor();
    let em = mat.emissive_factor();
    let em_strength = mat.emissive_strength().unwrap_or(1.0);
    let has_em = em[0] > 1e-4 || em[1] > 1e-4 || em[2] > 1e-4;

    let transmission = mat
        .transmission()
        .map(|t| t.transmission_factor())
        .unwrap_or(0.0);
    let ior = mat.ior().unwrap_or(1.5);

    if transmission > 0.1 {
        let mut m = RtMaterial::glass(
            HdrColor::new(base[0], base[1], base[2], 1.0),
            ior,
            roughness,
        );
        m.params0[3] = transmission.clamp(0.0, 1.0);
        return m;
    }

    if has_em {
        return RtMaterial::emissive(
            HdrColor::new(em[0], em[1], em[2], 1.0),
            em_strength,
            None,
        );
    }

    let mut out = if metallic > 0.5 {
        RtMaterial::metal(HdrColor::new(base[0], base[1], base[2], 1.0), roughness)
    } else {
        RtMaterial::diffuse(HdrColor::new(base[0], base[1], base[2], 1.0), roughness)
    };
    out.params0[0] = metallic.clamp(0.0, 1.0);
    out.params0[2] = ior.clamp(1.01, 3.0);
    out
}

fn compute_smooth_normals(positions: &[Vec3], indices: &[u32]) -> Vec<Vec3> {
    let mut accum = vec![Vec3::ZERO; positions.len()];
    for tri in indices.chunks_exact(3) {
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;
        if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
            continue;
        }
        let n = (positions[i1] - positions[i0]).cross(positions[i2] - positions[i0]);
        accum[i0] += n;
        accum[i1] += n;
        accum[i2] += n;
    }
    accum
        .into_iter()
        .map(|n| {
            let len = n.length();
            if len > 1e-7 { n / len } else { Vec3::Y }
        })
        .collect()
}

/// Build a self-contained binary glTF 2.0 (`.glb`) buffer from any `RtMesh` + `RtMaterial`
/// (useful for deterministic unit testing and round-trip glTF verification).
pub fn build_minimal_glb_bytes(mesh: &RtMesh, material_json: &str) -> Vec<u8> {
    let mut bin = Vec::new();
    let pos_offset = 0usize;
    let mut min_p = [f32::INFINITY; 3];
    let mut max_p = [f32::NEG_INFINITY; 3];
    for v in &mesh.vertices {
        for k in 0..3 {
            min_p[k] = min_p[k].min(v.position[k]);
            max_p[k] = max_p[k].max(v.position[k]);
            bin.extend_from_slice(&v.position[k].to_le_bytes());
        }
    }
    let pos_len = bin.len();

    let norm_offset = bin.len();
    for v in &mesh.vertices {
        for k in 0..3 {
            bin.extend_from_slice(&v.normal[k].to_le_bytes());
        }
    }
    let norm_len = bin.len() - norm_offset;

    let idx_offset = bin.len();
    for &idx in &mesh.indices {
        bin.extend_from_slice(&idx.to_le_bytes());
    }
    let idx_len = bin.len() - idx_offset;

    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }

    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"extensionsUsed":["KHR_materials_transmission","KHR_materials_ior"],"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0}}],"materials":[{mat}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1}},"indices":2,"material":0}}]}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":{vc},"type":"VEC3","min":[{minx},{miny},{minz}],"max":[{maxx},{maxy},{maxz}]}},{{"bufferView":1,"componentType":5126,"count":{vc},"type":"VEC3"}},{{"bufferView":2,"componentType":5125,"count":{ic},"type":"SCALAR"}}],"bufferViews":[{{"buffer":0,"byteOffset":{po},"byteLength":{pl}}},{{"buffer":0,"byteOffset":{no},"byteLength":{nl}}},{{"buffer":0,"byteOffset":{io},"byteLength":{il}}}],"buffers":[{{"byteLength":{bl}}}]}}"#,
        mat = material_json,
        vc = mesh.vertices.len(),
        ic = mesh.indices.len(),
        minx = min_p[0],
        miny = min_p[1],
        minz = min_p[2],
        maxx = max_p[0],
        maxy = max_p[1],
        maxz = max_p[2],
        po = pos_offset,
        pl = pos_len,
        no = norm_offset,
        nl = norm_len,
        io = idx_offset,
        il = idx_len,
        bl = bin.len(),
    );

    let mut json_bytes = json.into_bytes();
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }

    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total_len);
    glb.extend_from_slice(&0x4654_6C67u32.to_le_bytes()); // "glTF"
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());

    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F_534Au32.to_le_bytes()); // "JSON"
    glb.extend_from_slice(&json_bytes);

    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x004E_4942u32.to_le_bytes()); // "BIN\0"
    glb.extend_from_slice(&bin);
    glb
}
