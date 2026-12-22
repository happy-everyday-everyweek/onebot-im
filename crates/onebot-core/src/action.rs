//! 动作分类与 OneBot v11 标准群荣誉投影。
//!
//! 任意可自定义荣誉由管理端/第一方 API 管理；OneBot v11 的
//! `get_group_honor_info` 只接受并返回标准定义的五种类型和 `all`。

use crate::ids::project_id;
use serde_json::{json, Map, Value};
use std::fmt;

/// 动作处理错误（携带应返回的 retcode）。
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum ActionError {
    /// 参数错误 / 目标不存在 → 本实现扩展 retcode 100。
    BadParam(String),
    /// 不支持的动作 → 本实现扩展 retcode 10002（不是 OneBot v11 标准码）。
    Unsupported,
    /// 频控 → 本实现扩展 retcode 103。
    RateLimited,
    /// 内部错误 → OneBot v11 WebSocket HTTP-error mapping uses 1400 for HTTP 400;
    /// this variant is an implementation extension only.
    Internal,
}

impl fmt::Display for ActionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ActionError::BadParam(m) => write!(f, "bad param: {m}"),
            ActionError::Unsupported => write!(f, "unsupported action"),
            ActionError::RateLimited => write!(f, "rate limited"),
            ActionError::Internal => write!(f, "internal error"),
        }
    }
}

impl std::error::Error for ActionError {}

/// 不实现的动作：QQ 客户端凭证类，自有平台无对应概念。
const UNSUPPORTED_ACTIONS: &[&str] = &["get_cookies", "get_csrf_token", "get_credentials"];

/// 判断动作是否不支持（返回本实现扩展错误）。
pub fn is_unsupported(action: &str) -> bool {
    UNSUPPORTED_ACTIONS.contains(&action)
}

/// 内置荣誉类型 key（OneBot v11 `get_group_honor_info` 标准限定的类型）。
const BUILTIN_HONOR_KEYS: &[&str] = &[
    "talkative",
    "performer",
    "legend",
    "strong_newbie",
    "emotion",
];

/// 群荣誉响应投影。输入 honors map 的 list/current 可用内部 string user_id；
/// 输出严格按 v11 schema 映射为数值 user_id 和标准字段。
pub fn honor_response(group_id: i64, type_: &str, honors: &Value) -> Result<Value, ActionError> {
    if honors.as_object().is_none() {
        return Err(ActionError::BadParam("honors not an object".into()));
    }

    let mut resp = Map::new();
    resp.insert("group_id".to_string(), json!(group_id));
    resp.insert("current_talkative".to_string(), json!({}));
    resp.insert("talkative_list".to_string(), json!([]));
    resp.insert("performer_list".to_string(), json!([]));
    resp.insert("legend_list".to_string(), json!([]));
    resp.insert("strong_newbie_list".to_string(), json!([]));
    resp.insert("emotion_list".to_string(), json!([]));

    match type_ {
        "all" => {
            for key in BUILTIN_HONOR_KEYS {
                fill_builtin(&mut resp, honors, key)?;
            }
        }
        t if BUILTIN_HONOR_KEYS.contains(&t) => fill_builtin(&mut resp, honors, t)?,
        other => {
            return Err(ActionError::BadParam(format!(
                "unsupported OneBot v11 honor type: {other}"
            )))
        }
    }

    Ok(Value::Object(resp))
}

fn fill_builtin(
    resp: &mut Map<String, Value>,
    honors: &Value,
    key: &str,
) -> Result<(), ActionError> {
    let entry = honors.get(key);
    if key == "talkative" {
        let current = entry
            .and_then(|v| v.get("current"))
            .map(normalize_current_talkative)
            .transpose()?
            .unwrap_or_else(|| json!({}));
        resp.insert("current_talkative".to_string(), current);
    }
    let list = entry
        .and_then(|v| v.get("list"))
        .map(normalize_honor_list)
        .transpose()?
        .unwrap_or_else(|| json!([]));
    let field = match key {
        "talkative" => "talkative_list",
        "performer" => "performer_list",
        "legend" => "legend_list",
        "strong_newbie" => "strong_newbie_list",
        "emotion" => "emotion_list",
        _ => return Ok(()),
    };
    resp.insert(field.to_string(), list);
    Ok(())
}

fn normalized_user_id(value: &Value) -> Result<i64, ActionError> {
    let text = match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => {
            return Err(ActionError::BadParam(
                "honor user_id is missing or invalid".into(),
            ))
        }
    };
    project_id(&text)
        .map_err(|_| ActionError::BadParam("honor user_id is not a positive int64".into()))
}

fn string_field(value: &Value, field: &str) -> String {
    value
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn normalize_current_talkative(value: &Value) -> Result<Value, ActionError> {
    let day_count = value
        .get("day_count")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .clamp(0, i32::MAX as i64);
    Ok(json!({
        "user_id": normalized_user_id(&value["user_id"] )?,
        "nickname": string_field(value, "nickname"),
        "avatar": string_field(value, "avatar"),
        "day_count": day_count,
    }))
}

fn normalize_honor_list(value: &Value) -> Result<Value, ActionError> {
    let entries = value
        .as_array()
        .ok_or_else(|| ActionError::BadParam("honor list is not an array".into()))?;
    let normalized = entries
        .iter()
        .map(|entry| {
            Ok(json!({
                "user_id": normalized_user_id(&entry["user_id"] )?,
                "nickname": string_field(entry, "nickname"),
                "avatar": string_field(entry, "avatar"),
                "description": string_field(entry, "description"),
            }))
        })
        .collect::<Result<Vec<_>, ActionError>>()?;
    Ok(Value::Array(normalized))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn honors() -> Value {
        json!({
            "talkative": {
                "current": { "user_id": "1", "nickname": "龙王", "avatar": "https://a/1", "day_count": 3 },
                "list": [{ "user_id": "1", "nickname": "龙王", "avatar": "https://a/1", "description": "连续发言" }]
            },
            "performer": { "list": [{ "user_id": "2", "nickname": "A", "avatar": "", "description": "活跃" }] },
            "legend": { "list": [] },
            "strong_newbie": { "list": [] },
            "emotion": { "list": [] },
            "custom.star_contributor": { "list": [{ "user_id": "3" }] }
        })
    }

    #[test]
    fn api_009_honor_talkative() {
        let r = honor_response(1001, "talkative", &honors()).unwrap();
        assert_eq!(r["group_id"], 1001);
        assert_eq!(r["current_talkative"]["user_id"], 1);
        assert_eq!(r["current_talkative"]["day_count"], 3);
        assert_eq!(r["current_talkative"]["avatar"], "https://a/1");
        assert_eq!(r["talkative_list"][0]["description"], "连续发言");
        assert_eq!(r["performer_list"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn api_010_honor_all() {
        let r = honor_response(1001, "all", &honors()).unwrap();
        assert_eq!(r["current_talkative"]["user_id"], 1);
        assert_eq!(r["talkative_list"].as_array().unwrap().len(), 1);
        assert_eq!(r["performer_list"].as_array().unwrap().len(), 1);
        assert!(r.get("custom_star_contributor_list").is_none());
        for v in r.as_object().unwrap().values() {
            assert!(!v.is_null(), "no field should be null");
        }
    }

    #[test]
    fn api_011_honor_bad_type() {
        assert!(honor_response(1001, "not_a_honor", &honors()).is_err());
    }

    #[test]
    fn api_012_honor_custom_type_is_not_v11_standard() {
        assert!(honor_response(1001, "custom.star_contributor", &honors()).is_err());
    }

    #[test]
    fn api_013_unregistered_honor_type() {
        assert!(honor_response(1001, "custom.not_registered", &honors()).is_err());
    }

    #[test]
    fn api_018_credential_actions_unsupported() {
        assert!(is_unsupported("get_cookies"));
        assert!(is_unsupported("get_csrf_token"));
        assert!(is_unsupported("get_credentials"));
        assert!(!is_unsupported("send_private_msg"));
        assert!(!is_unsupported("get_group_honor_info"));
    }
}
