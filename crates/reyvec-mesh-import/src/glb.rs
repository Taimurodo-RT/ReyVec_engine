//! Запись `.glb`: двоичный раздел с данными и JSON с описанием.

use serde_json::{Value, json};

#[derive(Default)]
pub struct Glb {
    data: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Glb {
    /// Кусок данных как есть (картинка); ответ — номер куска.
    pub fn bytes(&mut self, bytes: &[u8]) -> usize {
        while !self.data.len().is_multiple_of(4) {
            self.data.push(0);
        }
        self.views.push(json!({
            "buffer": 0, "byteOffset": self.data.len(), "byteLength": bytes.len(),
        }));
        self.data.extend_from_slice(bytes);
        self.views.len() - 1
    }

    /// Числа по `N` на запись; `range` — записать наименьшее и наибольшее (glTF требует
    /// их у мест вершин и времени анимации).
    pub fn floats<const N: usize>(&mut self, rows: &[[f32; N]], range: bool) -> usize {
        let bytes: Vec<u8> = rows
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let kind = match N {
            1 => "SCALAR",
            2 => "VEC2",
            3 => "VEC3",
            4 => "VEC4",
            _ => "MAT4",
        };
        let view = self.bytes(&bytes);
        let mut accessor = json!({
            "bufferView": view, "componentType": 5126, "count": rows.len(), "type": kind,
        });
        if range {
            let edge = |start: f32, pick: fn(f32, f32) -> f32| -> Vec<f32> {
                (0..N)
                    .map(|k| rows.iter().fold(start, |m, r| pick(m, r[k])))
                    .collect()
            };
            accessor["min"] = json!(edge(f32::INFINITY, f32::min));
            accessor["max"] = json!(edge(f32::NEG_INFINITY, f32::max));
        }
        self.accessors.push(accessor);
        self.accessors.len() - 1
    }

    pub fn indices(&mut self, list: &[u32]) -> usize {
        let bytes: Vec<u8> = list.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.bytes(&bytes);
        self.accessors.push(json!({
            "bufferView": view, "componentType": 5125, "count": list.len(), "type": "SCALAR",
        }));
        self.accessors.len() - 1
    }

    pub fn joints(&mut self, list: &[[u16; 4]]) -> usize {
        let bytes: Vec<u8> = list
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let view = self.bytes(&bytes);
        self.accessors.push(json!({
            "bufferView": view, "componentType": 5123, "count": list.len(), "type": "VEC4",
        }));
        self.accessors.len() - 1
    }

    /// Готовый файл; `root` — остальной JSON (узлы, сетки, материалы…).
    pub fn finish(self, mut root: Value) -> Result<Vec<u8>, String> {
        root["asset"] = json!({ "version": "2.0", "generator": "ReyVec IsoClay" });
        root["bufferViews"] = Value::Array(self.views);
        root["accessors"] = Value::Array(self.accessors);
        pack_glb(root, self.data)
    }
}

/// Файл `.glb` из описания и двоичного раздела.
pub fn pack_glb(mut root: Value, mut data: Vec<u8>) -> Result<Vec<u8>, String> {
    while !data.len().is_multiple_of(4) {
        data.push(0);
    }
    if data.is_empty() {
        if let Some(root) = root.as_object_mut() {
            root.remove("buffers");
        }
    } else {
        root["buffers"] = json!([{ "byteLength": data.len() }]);
    }
    let mut text = serde_json::to_vec(&root).map_err(|e| e.to_string())?;
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let total = 12 + 8 + text.len() + 8 + data.len();
    let size = |n: usize| {
        u32::try_from(n)
            .map(u32::to_le_bytes)
            .map_err(|_| "модель больше 4 ГБ".to_string())
    };
    let mut out = Vec::with_capacity(total);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend(size(total)?);
    out.extend(size(text.len())?);
    out.extend(b"JSON");
    out.extend(text);
    out.extend(size(data.len())?);
    out.extend(b"BIN\0");
    out.extend(data);
    Ok(out)
}
