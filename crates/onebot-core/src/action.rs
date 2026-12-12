//! 动作分类与群荣誉投影。
//!
//! 动作分类遵循 architecture.md §5.4：有对应概念 → 实现；无对应概念且不可定义
//! → 不实现（返回 10002）。群荣誉为可配置注册表，投影到 v11 响应字段。

use serde_json::{json, Map, Value};
use std::fmt;

/// 动作处理错误（携带应返回的 retcode）。
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum ActionError {
    /// 参数错误 / 目标不存在 → 100。
    BadParam(String),
    /// 不支持的动作 → 10002。
    Unsupported,
    /// 频控 → 103。
    RateLimited,
    /// 内部错误 → 1400。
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

/// 判断动作是否不支持（返回 10002）。
pub fn is_unsupported(action: &str) -> bool {
    UNSUPPORTED_ACTIONS.contains(&action)
}

/// 内置荣誉类型 key（与 v11 `get_group_honor_info` 的 type 参数对齐）。
const BUILTIN_HONOR_KEYS: &[&str] = &[
    "talkative",
    "performer",
    "legend",
    "strong_newbie",
    "emotion",
];

/// 校验自定义荣誉 key：`[a-z][a-z0-9_]{0,31}`。
fn valid_custom_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 32
        && key.bytes().enumerate().all(|(i, b)| {
            (i == 0 && b.is_ascii_lowercase())
                || (i > 0 && (b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'))
        })
}

/// 群荣誉响应投影。
///
/// 输入：
/// - `group_id`：v11 群号（已为数字）
/// - `type`：v11 type 参数（内置五种 / all / custom.<key>）
/// - `honors`：内部荣誉数据，`{ "<key>": { "current": ..., "list": [...] }, ... }`
///
/// 输出：按 v11 原文字段名的响应；未覆盖字段返回空数组/空对象（不返回 null）。
pub fn honor_response(group_id: i64, type_: &str, honors: &Value) -> Result<Value, ActionError> {
    let _ = honors
        .as_object()
        .ok_or(ActionError::BadParam("honors not an object".into()))?;

    let mut resp = Map::new();
    resp.insert("group_id".to_string(), json!(group_id));
    // 内置五种字段，默认空
    resp.insert("current_talkative".to_string(), json!({}));
    resp.insert("talkative_list".to_string(), json!([]));
    resp.insert("performer_list".to_string(), json!([]));
    resp.insert("legend_list".to_string(), json!([]));
    resp.insert("strong_newbie_list".to_string(), json!([]));
    resp.insert("emotion_list".to_string(), json!([]));

    match type_ {
        "all" => {
            for key in BUILTIN_HONOR_KEYS {
                fill_builtin(&mut resp, honors, key);
            }
        }
        t if BUILTIN_HONOR_KEYS.contains(&t) => {
            fill_builtin(&mut resp, honors, t);
        }
        t if t.starts_with("custom.") => {
            let key = &t["custom.".len()..];
            if !valid_custom_key(key) {
                return Err(ActionError::BadParam(format!("invalid honor key: {key}")));
            }
            // 语法合法但未在注册表中 → 未注册，返回 100
            if !honors
                .as_object()
                .map(|o| o.contains_key(t))
                .unwrap_or(false)
            {
                return Err(ActionError::BadParam(format!(
                    "unregistered honor type: {t}"
                )));
            }
            let list = honors
                .get(t)
                .and_then(|v| v.get("list"))
                .cloned()
                .unwrap_or_else(|| json!([]));
            resp.insert(format!("custom_{key}_list"), list);
        }
        other => {
            return Err(ActionError::BadParam(format!(
                "unknown honor type: {other}"
            )))
        }
    }

    Ok(Value::Object(resp))
}

fn fill_builtin(resp: &mut Map<String, Value>, honors: &Value, key: &str) {
    let entry = honors.get(key);
    if key == "talkative" {
        let current = entry
            .and_then(|v| v.get("current"))
            .cloned()
            .unwrap_or_else(|| json!({}));
        resp.insert("current_talkative".to_string(), current);
    }
    let list = entry
        .and_then(|v| v.get("list"))
        .cloned()
        .unwrap_or_else(|| json!([]));
    let field = match key {
        "talkative" => "talkative_list",
        "performer" => "performer_list",
        "legend" => "legend_list",
        "strong_newbie" => "strong_newbie_list",
        "emotion" => "emotion_list",
        _ => return,
    };
    resp.insert(field.to_string(), list);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn honors() -> Value {
        json!({
            "talkative": { "current": { "user_id": "1", "nickname": "龙王" }, "list": [{ "user_id": "1" }] },
            "performer": { "list": [{ "user_id": "2" }] },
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
        assert_eq!(r["current_talkative"]["user_id"], "1");
        assert_eq!(r["talkative_list"].as_array().unwrap().len(), 1);
        // 其余类型为空数组
        assert_eq!(r["performer_list"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn api_010_honor_all() {
        let r = honor_response(1001, "all", &honors()).unwrap();
        assert_eq!(r["current_talkative"]["user_id"], "1");
        assert_eq!(r["talkative_list"].as_array().unwrap().len(), 1);
        assert_eq!(r["performer_list"].as_array().unwrap().len(), 1);
        // 无 null 字段
        for v in r.as_object().unwrap().values() {
            assert!(!v.is_null(), "no field should be null");
        }
    }

    #[test]
    fn api_011_honor_bad_type() {
        assert_eq!(
            honor_response(1001, "not_a_honor", &honors()),
            Err(ActionError::BadParam(
                "unknown honor type: not_a_honor".into()
            ))
        );
    }

    #[test]
    fn api_012_honor_custom() {
        let r = honor_response(1001, "custom.star_contributor", &honors()).unwrap();
        assert_eq!(
            r["custom_star_contributor_list"].as_array().unwrap().len(),
            1
        );
        // 标准五字段为空
        assert_eq!(r["talkative_list"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn api_013_honor_custom_unregistered() {
        let r = honor_response(1001, "custom.not_registered", &honors());
        assert!(r.is_err(), "unregistered custom honor must be rejected");
    }

    #[test]
    fn api_013b_honor_custom_invalid_key() {
        assert!(honor_response(1001, "custom.BadKey!", &honors()).is_err());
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
