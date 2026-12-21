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

/// 生成一个伪唯一事件 envelope ID（无需 uuid 依赖）。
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

fn v11_int32_id(value: &Value) -> Option<i32> {
    let value = match value {
        Value::Number(number) => number.as_i64()?,
        Value::String(text) => text.parse::<i64>().ok()?,
        _ => return None,
    };
    crate::ids::project_message_id(&value.to_string()).ok()
}

/// v11 事件 → 内部事件。
///
/// 兼容包装器仅对普通消息事件的数字 message_id 做 identity 映射；生产调用应使用
/// [`to_internal_with_message_id_mapping`] 查询持久化别名存储。
pub fn to_internal(v11: &Value) -> Result<Value, EventError> {
    to_internal_with_message_id_mapping(v11, |id| Some(id.to_string()))
}

/// v11 事件 → 内部事件，并通过宿主提供的解析器把 int32 v11 message_id 映射为
/// 内部消息 ID。解析失败或返回空 ID 时拒绝事件。群撤回通知使用 int64 字段，
/// 按协议严格校验后直接转成十进制字符串，不经过此解析器。
pub fn to_internal_with_message_id_mapping<F>(
    v11: &Value,
    mut resolve_message_id: F,
) -> Result<Value, EventError>
where
    F: FnMut(i32) -> Option<String>,
{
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

    // self：机器人账号标识，v11 wire field is a positive int64.
    let self_id = obj
        .get("self_id")
        .and_then(Value::as_i64)
        .ok_or_else(|| EventError::MissingField("self_id".into()))?;
    crate::ids::project_id(&self_id.to_string()).map_err(|_| EventError::BadId)?;
    let self_id_str = self_id.to_string();

    // v11 user/group IDs are positive int64 JSON numbers. Validate when present;
    // message events additionally require the corresponding user/group fields.
    let user_id = obj.get("user_id");
    if type_ == "message" && user_id.is_none() {
        return Err(EventError::MissingField("user_id".into()));
    }
    if let Some(value) = user_id {
        let id = value.as_i64().ok_or(EventError::BadId)?;
        crate::ids::project_id(&id.to_string()).map_err(|_| EventError::BadId)?;
    }

    let group_id = obj.get("group_id");
    if type_ == "message" && detail_type == "group" && group_id.is_none() {
        return Err(EventError::MissingField("group_id".into()));
    }
    if let Some(value) = group_id {
        let id = value.as_i64().ok_or(EventError::BadId)?;
        crate::ids::project_id(&id.to_string()).map_err(|_| EventError::BadId)?;
    }

    let mut body: Map<String, Value> = Map::new();
    // 透传原事件中除信封字段和待规范化 message_id 外的所有字段。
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
                | "message_id"
        ) {
            continue;
        }
        body.insert(k.clone(), v.clone());
    }

    // 普通消息的 message_id 必须是 int32 并由 alias resolver 解析。
    // group_recall 通知使用独立的 int64 message_id 字段；其他事件不合成该字段。
    if type_ == "message" {
        let raw_message_id = obj
            .get("message_id")
            .ok_or_else(|| EventError::MissingField("message_id".into()))?;
        let message_id = raw_message_id
            .as_i64()
            .and_then(|id| crate::ids::project_message_id(&id.to_string()).ok())
            .ok_or(EventError::BadId)?;
        let internal_id = resolve_message_id(message_id)
            .filter(|id| !id.is_empty())
            .ok_or(EventError::BadId)?;
        body.insert("message_id".to_string(), Value::String(internal_id));
    // Recall notices use an independent int64 message_id; other notices do not
    // synthesize or reinterpret this field.
    } else if type_ == "notice"
        && matches!(detail_type, "group_recall" | "friend_recall")
    {
        let raw_message_id = obj
            .get("message_id")
            .ok_or_else(|| EventError::MissingField("message_id".into()))?;
        let message_id = raw_message_id
            .as_i64()
            .and_then(|id| crate::ids::project_recall_notice_message_id(&id.to_string()).ok())
            .ok_or(EventError::BadId)?;
        body.insert(
            "message_id".to_string(),
            Value::String(message_id.to_string()),
        );
    }

    // user_id / group_id 投影为字符串
    if let Some(uid) = obj.get("user_id") {
        let s = uid.as_i64().map(|n| n.to_string()).unwrap_or_default();
        body.insert("user_id".to_string(), Value::String(s));
    }
    if let Some(gid) = obj.get("group_id") {
        let s = gid.as_i64().map(|n| n.to_string()).unwrap_or_default();
        body.insert("group_id".to_string(), Value::String(s));
    }

    // message：字符串转 text 段；段数组中的 reply IDs 使用同一别名 resolver。
    if let Some(msg) = obj.get("message") {
        let converted = match msg {
            Value::String(s) => json!([{ "type": "text", "data": { "text": s } }]),
            Value::Array(_) => {
                crate::segment::from_v11_with_reply_mapping(msg, |raw_id| {
                    let id = v11_int32_id(raw_id)?;
                    resolve_message_id(id)
                })
                .map_err(|_| EventError::BadId)?
            }
            other => other.clone(),
        };
        body.insert("message".to_string(), converted);
    }

    // sender.nickname fallback and nested sender.user_id normalization.
    if let Some(sender) = obj.get("sender").and_then(Value::as_object) {
        let mut sender = sender.clone();
        let uid = obj.get("user_id").and_then(Value::as_i64).unwrap_or(0);
        if let Some(sender_user_id) = sender.get("user_id") {
            let id = sender_user_id.as_i64().ok_or(EventError::BadId)?;
            crate::ids::project_id(&id.to_string()).map_err(|_| EventError::BadId)?;
            sender.insert("user_id".to_string(), Value::String(id.to_string()));
        }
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
    fn evt_004_message_id_is_resolved_to_internal_string() {
        let out = to_internal_with_message_id_mapping(&private_msg(), |id| {
            (id == 1234).then(|| "opaque/message-1234".to_string())
        })
        .unwrap();
        assert_eq!(out["body"]["message_id"], "opaque/message-1234");
        assert!(out["body"]["message_id"].is_string());
    }

    #[test]
    fn evt_004b_message_id_identity_wrapper_is_numeric_only() {
        let out = to_internal(&private_msg()).unwrap();
        assert_eq!(out["body"]["message_id"], "1234");

        let mut e = private_msg();
        e["message_id"] = json!("opaque/from-v11");
        assert_eq!(to_internal(&e), Err(EventError::BadId));
    }

    #[test]
    fn evt_004c_missing_or_out_of_range_message_id_is_rejected() {
        let mut e = private_msg();
        e.as_object_mut().unwrap().remove("message_id");
        assert_eq!(
            to_internal(&e),
            Err(EventError::MissingField("message_id".into()))
        );

        e = private_msg();
        e["message_id"] = json!(i32::MAX as i64 + 1);
        assert_eq!(to_internal(&e), Err(EventError::BadId));
    }

    #[test]
    fn evt_004d_unknown_message_alias_is_rejected() {
        assert_eq!(
            to_internal_with_message_id_mapping(&private_msg(), |_| None),
            Err(EventError::BadId)
        );
    }

    #[test]
    fn evt_004e_reply_segment_uses_same_message_id_resolver() {
        let mut e = private_msg();
        e["message"] = json!([
            { "type": "reply", "data": { "id": 5678 } },
            { "type": "text", "data": { "text": "reply" } }
        ]);
        let out = to_internal_with_message_id_mapping(&e, |id| match id {
            1234 => Some("opaque/1234".to_string()),
            5678 => Some("opaque/5678".to_string()),
            _ => None,
        })
        .unwrap();
        assert_eq!(out["body"]["message"][0]["data"]["message_id"], "opaque/5678");
    }

    #[test]
    fn evt_004f_unknown_reply_alias_is_rejected() {
        let mut e = private_msg();
        e["message"] = json!([
            { "type": "reply", "data": { "id": 5678 } }
        ]);
        assert_eq!(
            to_internal_with_message_id_mapping(&e, |id| {
                (id == 1234).then(|| "opaque/1234".to_string())
            }),
            Err(EventError::BadId)
        );
    }

    #[test]
    fn evt_004g_group_recall_notice_keeps_int64_message_id_as_string() {
        let e = json!({
            "time": 1700000000, "self_id": 10000,
            "post_type": "notice", "notice_type": "group_recall",
            "group_id": 20001, "user_id": 10001, "operator_id": 10002,
            "message_id": 3000000000i64
        });
        let out = to_internal(&e).unwrap();
        assert_eq!(out["body"]["message_id"], "3000000000");
        assert!(out["body"]["message_id"].is_string());
    }

    #[test]
    fn evt_004g2_friend_recall_notice_keeps_int64_message_id_as_string() {
        let e = json!({
            "time": 1700000000, "self_id": 10000,
            "post_type": "notice", "notice_type": "friend_recall",
            "user_id": 10001, "message_id": 3000000000i64
        });
        let out = to_internal(&e).unwrap();
        assert_eq!(out["body"]["message_id"], "3000000000");
    }

    #[test]
    fn evt_004h_invalid_group_recall_message_id_is_rejected() {
        let mut e = json!({
            "time": 1700000000, "self_id": 10000,
            "post_type": "notice", "notice_type": "group_recall",
            "group_id": 20001, "user_id": 10001, "operator_id": 10002,
            "message_id": 3000000000i64
        });
        e["message_id"] = json!("3000000000");
        assert_eq!(to_internal(&e), Err(EventError::BadId));

        e.as_object_mut().unwrap().remove("message_id");
        assert_eq!(
            to_internal(&e),
            Err(EventError::MissingField("message_id".into()))
        );
    }

    #[test]
    fn evt_004i_other_notice_does_not_invent_message_id() {
        let e = json!({
            "time": 1700000000, "self_id": 10000,
            "post_type": "notice", "notice_type": "group_increase",
            "sub_type": "approve", "group_id": 20001, "user_id": 10001
        });
        let out = to_internal(&e).unwrap();
        assert!(out["body"].get("message_id").is_none());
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
