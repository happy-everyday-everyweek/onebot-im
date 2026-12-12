//! 事件映射：OneBot v11 事件 → 内部事件。
//!
//! 内部信封：id / time / type / detail_type / sub_type / self / body。
//! 必填字段（user_id、群消息的 group_id、self_id）缺失时拒绝事件。

use serde_json::{json, Map, Value};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

/// 事件映射错误。
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum EventError {
    /// 事件不是 JSON 对象。
    BadFormat,
    /// 缺少必填字段（携带字段名）。
    MissingField(String),
    /// ID 投影失败。
    BadId,
}

impl fmt::Display for EventError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EventError::BadFormat => write!(f, "event is not a json object"),
            EventError::MissingField(name) => write!(f, "missing required field: {name}"),
            EventError::BadId => write!(f, "id projection failed"),
        }
    }
}

impl std::error::Error for EventError {}

/// 生成一个伪唯一 ID（事件 message_id 缺失时的兜底，无需 uuid 依赖）。
fn gen_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{t:032x}{n:016x}")
}

fn now_secs() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// v11 事件 → 内部事件。
pub fn to_internal(v11: &Value) -> Result<Value, EventError> {
    let obj = v11.as_object().ok_or(EventError::BadFormat)?;

    let post_type = obj
        .get("post_type")
        .and_then(Value::as_str)
        .ok_or_else(|| EventError::MissingField("post_type".to_string()))?;

    let (type_, detail_type) = match post_type {
        "message" => (
            "message",
            obj.get("message_type")
                .and_then(Value::as_str)
                .unwrap_or("private"),
        ),
        "notice" => (
            "notice",
            obj.get("notice_type").and_then(Value::as_str).unwrap_or(""),
        ),
        "request" => (
            "request",
            obj.get("request_type")
                .and_then(Value::as_str)
                .unwrap_or(""),
        ),
        "meta_event" => (
            "meta",
            obj.get("meta_event_type")
                .and_then(Value::as_str)
                .unwrap_or(""),
        ),
        _ => return Err(EventError::BadFormat),
    };

    // self：机器人账号标识，必须有 self_id
    let self_id = obj
        .get("self_id")
        .ok_or_else(|| EventError::MissingField("self_id".into()))?;
    let self_id_str = self_id
        .as_str()
        .map(String::from)
        .or_else(|| self_id.as_i64().map(|n| n.to_string()))
        .ok_or(EventError::BadId)?;

    // 消息事件必须有 user_id
    if type_ == "message" && !obj.contains_key("user_id") {
        return Err(EventError::MissingField("user_id".into()));
    }
    // 群消息必须有 group_id
    if type_ == "message" && detail_type == "group" && !obj.contains_key("group_id") {
        return Err(EventError::MissingField("group_id".into()));
    }

    let mut body: Map<String, Value> = Map::new();
    // 透传原事件中除信封字段外的所有字段
    for (k, v) in obj {
        if matches!(
            k.as_str(),
            "post_type"
                | "self_id"
                | "time"
                | "message_type"
                | "notice_type"
                | "request_type"
                | "meta_event_type"
        ) {
            continue;
        }
        body.insert(k.clone(), v.clone());
    }

    // message_id 兜底
    let message_id = match obj.get("message_id") {
        Some(v) if !v.is_null() => v.clone(),
        _ => Value::String(gen_id()),
    };
    body.insert("message_id".to_string(), message_id);

    // user_id / group_id 投影为字符串
    if let Some(uid) = obj.get("user_id") {
        let s = uid.as_i64().map(|n| n.to_string()).unwrap_or_default();
        body.insert("user_id".to_string(), Value::String(s));
    }
    if let Some(gid) = obj.get("group_id") {
        let s = gid.as_i64().map(|n| n.to_string()).unwrap_or_default();
        body.insert("group_id".to_string(), Value::String(s));
    }

    // message：字符串转 text 段，数组用段转换（失败则透传）
    if let Some(msg) = obj.get("message") {
        let converted = match msg {
            Value::String(s) => json!([{ "type": "text", "data": { "text": s } }]),
            Value::Array(_) => crate::segment::from_v11(msg).unwrap_or_else(|_| msg.clone()),
            other => other.clone(),
        };
        body.insert("message".to_string(), converted);
    }

    // sender.nickname 兜底：缺失时用 user_id
    if let Some(sender) = obj.get("sender").and_then(Value::as_object) {
        let mut sender = sender.clone();
        let uid = obj.get("user_id").and_then(Value::as_i64).unwrap_or(0);
        let nick_missing = sender
            .get("nickname")
            .map(|v| v.is_null() || v.as_str().is_some_and(|s| s.is_empty()))
            .unwrap_or(true);
        if nick_missing {
            sender.insert("nickname".to_string(), Value::String(uid.to_string()));
        }
        body.insert("sender".to_string(), Value::Object(sender));
    }

    Ok(json!({
        "id": gen_id(),
        "time": obj.get("time").and_then(Value::as_i64).map(|t| t as f64).unwrap_or_else(now_secs),
        "type": type_,
        "detail_type": detail_type,
        "sub_type": obj.get("sub_type").cloned().unwrap_or_else(|| Value::String(String::new())),
        "self": { "platform": "onebot-im", "user_id": self_id_str },
        "body": Value::Object(body),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn private_msg() -> Value {
        json!({
            "time": 1700000000, "self_id": 10000,
            "post_type": "message", "message_type": "private",
            "sub_type": "friend", "message_id": 1234,
            "user_id": 10001,
            "message": [{ "type": "text", "data": { "text": "hi" } }],
            "sender": { "user_id": 10001, "nickname": "张三" }
        })
    }

    #[test]
    fn evt_001_private_message() {
        let out = to_internal(&private_msg()).unwrap();
        assert_eq!(out["type"], "message");
        assert_eq!(out["detail_type"], "private");
        assert_eq!(out["self"]["user_id"], "10000");
        assert_eq!(out["self"]["platform"], "onebot-im");
        assert_eq!(out["body"]["user_id"], "10001");
    }

    #[test]
    fn evt_002_group_message() {
        let mut e = private_msg();
        e["message_type"] = json!("group");
        e["group_id"] = json!(20001);
        let out = to_internal(&e).unwrap();
        assert_eq!(out["detail_type"], "group");
        assert_eq!(out["body"]["group_id"], "20001");
    }

    #[test]
    fn evt_003_missing_user_id_rejected() {
        let mut e = private_msg();
        e.as_object_mut().unwrap().remove("user_id");
        assert_eq!(
            to_internal(&e),
            Err(EventError::MissingField("user_id".into()))
        );
    }

    #[test]
    fn evt_004_missing_message_id_fallback() {
        let mut e = private_msg();
        e.as_object_mut().unwrap().remove("message_id");
        let out = to_internal(&e).unwrap();
        assert!(out["body"]["message_id"].is_string());
        assert!(!out["body"]["message_id"].as_str().unwrap().is_empty());
    }

    #[test]
    fn evt_005_missing_nickname_fallback() {
        let mut e = private_msg();
        e["sender"] = json!({ "user_id": 10001 });
        let out = to_internal(&e).unwrap();
        assert_eq!(out["body"]["sender"]["nickname"], "10001");
    }

    #[test]
    fn evt_006_lifecycle() {
        let e = json!({
            "time": 1700000000, "self_id": 10000,
            "post_type": "meta_event", "meta_event_type": "lifecycle",
            "sub_type": "connect"
        });
        let out = to_internal(&e).unwrap();
        assert_eq!(out["type"], "meta");
        assert_eq!(out["detail_type"], "lifecycle");
    }

    #[test]
    fn evt_007_heartbeat() {
        let e = json!({
            "time": 1700000000, "self_id": 10000,
            "post_type": "meta_event", "meta_event_type": "heartbeat"
        });
        let out = to_internal(&e).unwrap();
        assert_eq!(out["type"], "meta");
        assert_eq!(out["detail_type"], "heartbeat");
    }

    #[test]
    fn evt_008_notice_group_increase() {
        let e = json!({
            "time": 1700000000, "self_id": 10000,
            "post_type": "notice", "notice_type": "group_increase",
            "sub_type": "approve", "group_id": 20001, "user_id": 10001
        });
        let out = to_internal(&e).unwrap();
        assert_eq!(out["type"], "notice");
        assert_eq!(out["detail_type"], "group_increase");
    }
}
