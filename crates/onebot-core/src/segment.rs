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
///
/// 兼容包装器仅演示数字型 ID 的 identity 映射，不能处理 opaque ID，且映射不持久化；
/// 生产调用应使用 [`to_v11_with_reply_mapping`] 注入 ID 映射器。
pub fn to_v11(segments: &Value) -> Result<Value, SegError> {
    to_v11_with_reply_mapping(segments, |id| id.parse::<i32>().ok())
}

/// 内部段数组 → v11 段数组，并由调用方映射 reply 消息 ID。
///
/// 映射闭包返回 v11 int32 message ID；OneBot v11 reply `data.id` 使用十进制字符串。
/// 返回 `None` 表示内部 ID 无法映射，结果为 `BadFormat`。
pub fn to_v11_with_reply_mapping<F>(
    segments: &Value,
    mut map_reply_id: F,
) -> Result<Value, SegError>
where
    F: FnMut(&str) -> Option<i32>,
{
    let arr = segments.as_array().ok_or(SegError::BadFormat)?;
    if arr.is_empty() {
        return Err(SegError::Empty);
    }
    let out: Vec<Value> = arr
        .iter()
        .map(|segment| convert_outbound(segment, &mut map_reply_id))
        .collect::<Result<_, _>>()?;
    Ok(Value::Array(out))
}

/// v11 段数组 → 内部段数组（入站，bot 收到事件）。
///
/// 兼容包装器只对字符串/整数做 identity stringify，不会查持久化映射；opaque ID
/// 请使用 [`from_v11_with_reply_mapping`] 注入 resolver。
pub fn from_v11(segments: &Value) -> Result<Value, SegError> {
    from_v11_with_reply_mapping(segments, |id| match id {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => n.as_i64().map(|value| value.to_string()),
        _ => None,
    })
}

/// v11 段数组 → 内部段数组，并由调用方解析 reply 消息 ID。
///
/// resolver 收到 v11 reply 段 `data.id` 的原始 JSON 值，返回内部 opaque ID；
/// 返回 `None` 表示无法解析，结果为 `BadFormat`。
pub fn from_v11_with_reply_mapping<F>(
    segments: &Value,
    mut resolve_reply_id: F,
) -> Result<Value, SegError>
where
    F: FnMut(&Value) -> Option<String>,
{
    let arr = segments.as_array().ok_or(SegError::BadFormat)?;
    if arr.is_empty() {
        return Err(SegError::Empty);
    }
    let out: Vec<Value> = arr
        .iter()
        .map(|segment| convert_inbound(segment, &mut resolve_reply_id))
        .collect::<Result<_, _>>()?;
    Ok(Value::Array(out))
}

fn convert_outbound<F>(seg: &Value, map_reply_id: &mut F) -> Result<Value, SegError>
where
    F: FnMut(&str) -> Option<i32>,
{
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
            let v11_id = map_reply_id(id).ok_or(SegError::BadFormat)?;
            json!({ "type": "reply", "data": { "id": v11_id.to_string() } })
        }
        "face" => json!({ "type": "face", "data": { "id": data["id"] } }),
        "location" => {
            let latitude = data["latitude"].as_f64().ok_or(SegError::BadFormat)?;
            let longitude = data["longitude"].as_f64().ok_or(SegError::BadFormat)?;
            let mut v11_data = serde_json::Map::new();
            v11_data.insert("lat".to_string(), json!(latitude.to_string()));
            v11_data.insert("lon".to_string(), json!(longitude.to_string()));
            if let Some(title) = data.get("title") {
                v11_data.insert("title".to_string(), title.clone());
            }
            if let Some(content) = data.get("content") {
                v11_data.insert("content".to_string(), content.clone());
            }
            json!({ "type": "location", "data": v11_data })
        }
        other => return Err(SegError::Unsupported(other.to_string())),
    };
    Ok(out)
}

fn convert_inbound<F>(seg: &Value, resolve_reply_id: &mut F) -> Result<Value, SegError>
where
    F: FnMut(&Value) -> Option<String>,
{
    let kind = seg_type(seg).ok_or(SegError::BadFormat)?;
    let data = seg_data(seg);
    let out = match kind {
        "text" => json!({ "type": "text", "data": { "text": data["text"] } }),
        "at" => {
            let qq = qq_to_string(&data).ok_or(SegError::BadFormat)?;
            if qq.is_empty() {
                return Err(SegError::BadFormat);
            }
            if qq == "all" {
                json!({ "type": "mention_all", "data": {} })
            } else if valid_user_id(&qq) {
                json!({ "type": "mention", "data": { "user_id": qq } })
            } else {
                return Err(SegError::BadFormat);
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
        "reply" => {
            let id = data
                .get("id")
                .filter(|value| !value.is_null())
                .ok_or(SegError::BadFormat)?;
            let internal_id = resolve_reply_id(id).ok_or(SegError::BadFormat)?;
            json!({ "type": "reply", "data": { "message_id": internal_id } })
        }
        "face" => json!({ "type": "face", "data": { "id": data["id"] } }),
        "location" => {
            let latitude = number_or_numeric_string(data.get("lat")).ok_or(SegError::BadFormat)?;
            let longitude = number_or_numeric_string(data.get("lon")).ok_or(SegError::BadFormat)?;
            let mut internal_data = serde_json::Map::new();
            internal_data.insert("latitude".to_string(), json!(latitude));
            internal_data.insert("longitude".to_string(), json!(longitude));
            if let Some(title) = data.get("title") {
                internal_data.insert("title".to_string(), title.clone());
            }
            if let Some(content) = data.get("content") {
                internal_data.insert("content".to_string(), content.clone());
            }
            json!({ "type": "location", "data": internal_data })
        }
        "json" => json!({ "type": "text", "data": { "text": "[json]" } }),
        "xml" => json!({ "type": "text", "data": { "text": "[xml]" } }),
        "forward" => json!({ "type": "text", "data": { "text": "[合并转发]" } }),
        "share" => json!({ "type": "text", "data": { "text": "[share]" } }),
        // 未知段：原样透传，不丢弃
        other => json!({ "type": other, "data": data }),
    };
    Ok(out)
}

fn number_or_numeric_string(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse::<f64>().ok(),
        _ => None,
    }
}

/// 将 v11 `at` 段的 `qq` 字段统一转为字符串（可能是数字或字符串）。
fn qq_to_string(data: &Value) -> Option<String> {
    match data.get("qq") {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) if n.is_u64() || n.is_i64() => Some(n.to_string()),
        _ => None,
    }
}

fn valid_user_id(id: &str) -> bool {
    !id.is_empty() && id.parse::<i64>().is_ok_and(|value| value > 0)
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
    fn seg_005b_at_missing_or_invalid_qq_rejected() {
        for inp in [
            json!([{ "type": "at", "data": {} }]),
            json!([{ "type": "at", "data": { "qq": "" } }]),
            json!([{ "type": "at", "data": { "qq": "not-a-user-id" } }]),
            json!([{ "type": "at", "data": { "qq": 1.5 } }]),
        ] {
            assert_eq!(from_v11(&inp), Err(SegError::BadFormat));
        }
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
    fn seg_008b_location_maps_v11_lat_lon() {
        let internal = json!([{
            "type": "location",
            "data": {
                "latitude": 31.2,
                "longitude": 121.5,
                "title": "Shanghai",
                "content": "China"
            }
        }]);
        let v11 = to_v11(&internal).unwrap();
        assert_eq!(
            v11,
            json!([{
                "type": "location",
                "data": {
                    "lat": "31.2",
                    "lon": "121.5",
                    "title": "Shanghai",
                    "content": "China"
                }
            }])
        );
        let back = from_v11(&v11).unwrap();
        assert_eq!(back, internal);
    }

    #[test]
    fn seg_008c_location_accepts_v11_numeric_strings() {
        let v11 = json!([{
            "type": "location",
            "data": { "lat": "31.2", "lon": "121.5" }
        }]);
        let internal = from_v11(&v11).unwrap();
        assert_eq!(internal[0]["data"]["latitude"], 31.2);
        assert_eq!(internal[0]["data"]["longitude"], 121.5);
    }

    #[test]
    fn seg_009_reply_projection() {
        let inp = json!([{ "type": "reply", "data": { "message_id": "internal-1" } }]);
        let out =
            to_v11_with_reply_mapping(&inp, |id| (id == "internal-1").then_some(12345)).unwrap();
        assert_eq!(out, json!([{ "type": "reply", "data": { "id": "12345" } }]));
        let back = from_v11_with_reply_mapping(&out, |id| {
            (id == &json!("12345")).then(|| "internal-1".to_string())
        })
        .unwrap();
        assert_eq!(back, inp);
    }

    #[test]
    fn seg_009b_numeric_reply_mapping() {
        let inp = json!([{ "type": "reply", "data": { "message_id": "internal-2" } }]);
        let out =
            to_v11_with_reply_mapping(&inp, |id| (id == "internal-2").then_some(12345)).unwrap();
        let back = from_v11_with_reply_mapping(&out, |id| {
            (id == &json!("12345")).then(|| "internal-2".to_string())
        })
        .unwrap();
        assert_eq!(back, inp);
    }

    #[test]
    fn seg_009c_reply_mapping_missing_id_fails() {
        let inp = json!([{ "type": "reply", "data": { "message_id": "opaque-id" } }]);
        assert_eq!(
            to_v11_with_reply_mapping(&inp, |_| None),
            Err(SegError::BadFormat)
        );
        let v11 = json!([{ "type": "reply", "data": { "id": "12345" } }]);
        assert_eq!(
            from_v11_with_reply_mapping(&v11, |_| None),
            Err(SegError::BadFormat)
        );
    }

    #[test]
    fn seg_009d_numeric_reply_wrappers_remain_compatible() {
        let inp = json!([{ "type": "reply", "data": { "message_id": "12345" } }]);
        let out = to_v11(&inp).unwrap();
        assert_eq!(out, json!([{ "type": "reply", "data": { "id": "12345" } }]));
        assert_eq!(from_v11(&out).unwrap(), inp);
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
