//! 消息段双向转换：内部段数组 ↔ OneBot v11 段数组。
//!
//! 内部模型按 OneBot v12 形状（mention / voice / 段数组），v11 在其上投影。
//! 未知段：出站拒绝（上层映射为 `10005`），入站原样透传。

use serde_json::{json, Value};
use std::fmt;

/// 段转换错误。
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum SegError {
    /// 空消息（段数组为空）。
    Empty,
    /// 段类型不被支持（出站时返回，上层映射为 10005）。
    Unsupported(String),
    /// 段结构非法（如 data 非对象、必填字段缺失或类型错误）。
    BadFormat,
}

impl fmt::Display for SegError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SegError::Empty => write!(f, "empty message"),
            SegError::Unsupported(t) => write!(f, "unsupported segment: {t}"),
            SegError::BadFormat => write!(f, "bad segment format"),
        }
    }
}

impl std::error::Error for SegError {}

fn seg_type(seg: &Value) -> Option<&str> {
    seg.get("type").and_then(Value::as_str)
}

fn seg_data(seg: &Value) -> Value {
    seg.get("data").cloned().unwrap_or_else(|| json!({}))
}

/// 内部段数组 → v11 段数组（出站，bot 发消息）。
pub fn to_v11(segments: &Value) -> Result<Value, SegError> {
    let arr = segments.as_array().ok_or(SegError::BadFormat)?;
    if arr.is_empty() {
        return Err(SegError::Empty);
    }
    let out: Vec<Value> = arr.iter().map(convert_outbound).collect::<Result<_, _>>()?;
    Ok(Value::Array(out))
}

/// v11 段数组 → 内部段数组（入站，bot 收到事件）。
pub fn from_v11(segments: &Value) -> Result<Value, SegError> {
    let arr = segments.as_array().ok_or(SegError::BadFormat)?;
    if arr.is_empty() {
        return Err(SegError::Empty);
    }
    let out: Vec<Value> = arr.iter().map(convert_inbound).collect::<Result<_, _>>()?;
    Ok(Value::Array(out))
}

fn convert_outbound(seg: &Value) -> Result<Value, SegError> {
    let kind = seg_type(seg).ok_or(SegError::BadFormat)?;
    let data = seg_data(seg);
    let out = match kind {
        "text" => json!({ "type": "text", "data": { "text": data["text"] } }),
        "mention" => json!({
            "type": "at",
            "data": { "qq": data["user_id"] }
        }),
        "mention_all" => json!({ "type": "at", "data": { "qq": "all" } }),
        "image" => {
            let file = data
                .get("url")
                .filter(|v| v.as_str().is_some_and(|s| !s.is_empty()))
                .cloned()
                .unwrap_or_else(|| data["file_id"].clone());
            json!({ "type": "image", "data": { "file": file } })
        }
        "voice" => json!({
            "type": "record",
            "data": { "file": data["file_id"] }
        }),
        "video" => json!({
            "type": "video",
            "data": { "file": data["file_id"] }
        }),
        "file" => json!({
            "type": "file",
            "data": { "file": data["file_id"], "name": data["name"] }
        }),
        "reply" => {
            let id = data["message_id"].as_str().ok_or(SegError::BadFormat)?;
            let num: i64 = id.parse().map_err(|_| SegError::BadFormat)?;
            json!({ "type": "reply", "data": { "id": num } })
        }
        "face" => json!({ "type": "face", "data": { "id": data["id"] } }),
        "location" => json!({
            "type": "location",
            "data": {
                "latitude": data["latitude"],
                "longitude": data["longitude"],
                "title": data["title"],
                "content": data["content"],
            }
        }),
        other => return Err(SegError::Unsupported(other.to_string())),
    };
    Ok(out)
}

fn convert_inbound(seg: &Value) -> Result<Value, SegError> {
    let kind = seg_type(seg).ok_or(SegError::BadFormat)?;
    let data = seg_data(seg);
    let out = match kind {
        "text" => json!({ "type": "text", "data": { "text": data["text"] } }),
        "at" => {
            let qq = qq_to_string(&data);
            match qq {
                Some(q) if q == "all" => json!({ "type": "mention_all", "data": {} }),
                Some(q) if !q.is_empty() => json!({
                    "type": "mention",
                    "data": { "user_id": q }
                }),
                _ => json!({ "type": "mention", "data": { "user_id": "" } }),
            }
        }
        "image" => json!({
            "type": "image",
            "data": { "file_id": data["file"] }
        }),
        "record" => json!({
            "type": "voice",
            "data": { "file_id": data["file"] }
        }),
        "video" => json!({
            "type": "video",
            "data": { "file_id": data["file"] }
        }),
        "file" => json!({
            "type": "file",
            "data": { "file_id": data["file"], "name": data["name"] }
        }),
        "reply" => json!({
            "type": "reply",
            "data": { "message_id": data["id"].to_string() }
        }),
        "face" => json!({ "type": "face", "data": { "id": data["id"] } }),
        "json" => json!({ "type": "text", "data": { "text": "[json]" } }),
        "xml" => json!({ "type": "text", "data": { "text": "[xml]" } }),
        "forward" => json!({ "type": "text", "data": { "text": "[合并转发]" } }),
        "share" => json!({ "type": "text", "data": { "text": "[share]" } }),
        // 未知段：原样透传，不丢弃
        other => json!({ "type": other, "data": data }),
    };
    Ok(out)
}

/// 将 v11 `at` 段的 `qq` 字段统一转为字符串（可能是数字或字符串）。
fn qq_to_string(data: &Value) -> Option<String> {
    match data.get("qq") {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seg_001_text_passthrough() {
        let inp = json!([{ "type": "text", "data": { "text": "你好" } }]);
        let out = to_v11(&inp).unwrap();
        assert_eq!(out, json!([{ "type": "text", "data": { "text": "你好" } }]));
    }

    #[test]
    fn seg_002_mention_to_at() {
        let inp = json!([{ "type": "mention", "data": { "user_id": "10001" } }]);
        let out = to_v11(&inp).unwrap();
        assert_eq!(out, json!([{ "type": "at", "data": { "qq": "10001" } }]));
    }

    #[test]
    fn seg_003_mention_all_to_at_all() {
        let inp = json!([{ "type": "mention_all", "data": {} }]);
        let out = to_v11(&inp).unwrap();
        assert_eq!(out, json!([{ "type": "at", "data": { "qq": "all" } }]));
    }

    #[test]
    fn seg_004_at_all_inbound() {
        let inp = json!([{ "type": "at", "data": { "qq": "all" } }]);
        let out = from_v11(&inp).unwrap();
        assert_eq!(out, json!([{ "type": "mention_all", "data": {} }]));
    }

    #[test]
    fn seg_005_at_numeric_inbound() {
        let inp = json!([{ "type": "at", "data": { "qq": 10001 } }]);
        let out = from_v11(&inp).unwrap();
        assert_eq!(
            out,
            json!([{ "type": "mention", "data": { "user_id": "10001" } }])
        );
    }

    #[test]
    fn seg_006_image_outbound() {
        let inp = json!([{ "type": "image", "data": { "file_id": "f123" } }]);
        let out = to_v11(&inp).unwrap();
        assert_eq!(
            out,
            json!([{ "type": "image", "data": { "file": "f123" } }])
        );
    }

    #[test]
    fn seg_007_image_url_priority() {
        let inp = json!([{
            "type": "image",
            "data": { "file_id": "f123", "url": "http://x/1.png" }
        }]);
        let out = to_v11(&inp).unwrap();
        assert_eq!(
            out,
            json!([{ "type": "image", "data": { "file": "http://x/1.png" } }])
        );
    }

    #[test]
    fn seg_008_voice_record_roundtrip() {
        let internal = json!([{ "type": "voice", "data": { "file_id": "r1" } }]);
        let v11 = to_v11(&internal).unwrap();
        assert_eq!(v11, json!([{ "type": "record", "data": { "file": "r1" } }]));
        let back = from_v11(&v11).unwrap();
        assert_eq!(back, internal);
    }

    #[test]
    fn seg_009_reply_projection() {
        let inp = json!([{ "type": "reply", "data": { "message_id": "12345" } }]);
        let out = to_v11(&inp).unwrap();
        assert_eq!(out, json!([{ "type": "reply", "data": { "id": 12345 } }]));
    }

    #[test]
    fn seg_010_unknown_outbound_rejected() {
        let inp = json!([{ "type": "unknown_xyz", "data": {} }]);
        let err = to_v11(&inp).unwrap_err();
        assert!(matches!(err, SegError::Unsupported(_)));
    }

    #[test]
    fn seg_011_unknown_inbound_passthrough() {
        let inp = json!([{ "type": "custom", "data": { "a": 1 } }]);
        let out = from_v11(&inp).unwrap();
        assert_eq!(out, json!([{ "type": "custom", "data": { "a": 1 } }]));
    }

    #[test]
    fn seg_012_json_downgrade() {
        let inp = json!([{ "type": "json", "data": { "data": "{}" } }]);
        let out = from_v11(&inp).unwrap();
        assert_eq!(
            out,
            json!([{ "type": "text", "data": { "text": "[json]" } }])
        );
    }

    #[test]
    fn seg_013_empty_rejected() {
        assert_eq!(to_v11(&json!([])), Err(SegError::Empty));
        assert_eq!(from_v11(&json!([])), Err(SegError::Empty));
    }

    #[test]
    fn seg_014_mixed_preserves_order() {
        let inp = json!([
            { "type": "text", "data": { "text": "a" } },
            { "type": "mention", "data": { "user_id": "1" } },
            { "type": "text", "data": { "text": "b" } }
        ]);
        let out = to_v11(&inp).unwrap();
        let types: Vec<&str> = out
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["type"].as_str().unwrap())
            .collect();
        assert_eq!(types, vec!["text", "at", "text"]);
    }
}
