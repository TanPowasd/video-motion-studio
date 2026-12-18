//! 4-byte-aligned glTF 2.0 binary chunk buffer, bufferView, and accessor builder.

use serde_json::{Map, Value, json};

pub(crate) const COMP_UNSIGNED_SHORT: u32 = 5123;
pub(crate) const COMP_UNSIGNED_INT: u32 = 5125;
pub(crate) const COMP_FLOAT: u32 = 5126;

pub(crate) const TARGET_ARRAY_BUFFER: u32 = 34962;
pub(crate) const TARGET_ELEMENT_ARRAY_BUFFER: u32 = 34963;

pub(crate) struct BinBuilder {
    pub(crate) data: Vec<u8>,
    pub(crate) buffer_views: Vec<Value>,
    pub(crate) accessors: Vec<Value>,
}

impl BinBuilder {
    pub(crate) fn new() -> Self {
        Self {
            data: Vec::with_capacity(64 * 1024),
            buffer_views: Vec::new(),
            accessors: Vec::new(),
        }
    }

    fn align4(&mut self) {
        while !self.data.len().is_multiple_of(4) {
            self.data.push(0);
        }
    }

    pub(crate) fn push_bytes(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        self.align4();
        let offset = self.data.len();
        self.data.extend_from_slice(bytes);
        let mut bv = Map::new();
        bv.insert("buffer".into(), json!(0));
        bv.insert("byteOffset".into(), json!(offset));
        bv.insert("byteLength".into(), json!(bytes.len()));
        if let Some(t) = target {
            bv.insert("target".into(), json!(t));
        }
        let idx = self.buffer_views.len();
        self.buffer_views.push(Value::Object(bv));
        idx
    }

    pub(crate) fn push_f32_scalar(&mut self, values: &[f32], min_max: Option<(f32, f32)>) -> usize {
        let bv = self.push_bytes(bytemuck::cast_slice(values), None);
        let mut acc = Map::new();
        acc.insert("bufferView".into(), json!(bv));
        acc.insert("componentType".into(), json!(COMP_FLOAT));
        acc.insert("count".into(), json!(values.len()));
        acc.insert("type".into(), json!("SCALAR"));
        if let Some((mn, mx)) = min_max {
            acc.insert("min".into(), json!([mn]));
            acc.insert("max".into(), json!([mx]));
        }
        let idx = self.accessors.len();
        self.accessors.push(Value::Object(acc));
        idx
    }

    pub(crate) fn push_f32_vec2(&mut self, values: &[f32], target: Option<u32>) -> usize {
        let bv = self.push_bytes(bytemuck::cast_slice(values), target);
        let idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": COMP_FLOAT,
            "count": values.len() / 2,
            "type": "VEC2"
        }));
        idx
    }

    pub(crate) fn push_f32_vec3(
        &mut self,
        values: &[f32],
        target: Option<u32>,
        min_max: Option<([f32; 3], [f32; 3])>,
    ) -> usize {
        let bv = self.push_bytes(bytemuck::cast_slice(values), target);
        let mut acc = Map::new();
        acc.insert("bufferView".into(), json!(bv));
        acc.insert("componentType".into(), json!(COMP_FLOAT));
        acc.insert("count".into(), json!(values.len() / 3));
        acc.insert("type".into(), json!("VEC3"));
        if let Some((mn, mx)) = min_max {
            acc.insert("min".into(), json!(mn));
            acc.insert("max".into(), json!(mx));
        }
        let idx = self.accessors.len();
        self.accessors.push(Value::Object(acc));
        idx
    }

    pub(crate) fn push_f32_vec4(&mut self, values: &[f32], target: Option<u32>) -> usize {
        let bv = self.push_bytes(bytemuck::cast_slice(values), target);
        let idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": COMP_FLOAT,
            "count": values.len() / 4,
            "type": "VEC4"
        }));
        idx
    }

    pub(crate) fn push_u16_vec4(&mut self, values: &[u16], target: u32) -> usize {
        let bv = self.push_bytes(bytemuck::cast_slice(values), Some(target));
        let idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": COMP_UNSIGNED_SHORT,
            "count": values.len() / 4,
            "type": "VEC4"
        }));
        idx
    }

    pub(crate) fn push_u32_indices(&mut self, indices: &[u32]) -> usize {
        let bv = self.push_bytes(bytemuck::cast_slice(indices), Some(TARGET_ELEMENT_ARRAY_BUFFER));
        let idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": COMP_UNSIGNED_INT,
            "count": indices.len(),
            "type": "SCALAR"
        }));
        idx
    }

    pub(crate) fn push_f32_mat4(&mut self, values: &[f32]) -> usize {
        let bv = self.push_bytes(bytemuck::cast_slice(values), None);
        let idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": COMP_FLOAT,
            "count": values.len() / 16,
            "type": "MAT4"
        }));
        idx
    }
}
