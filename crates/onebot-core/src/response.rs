//! 响应构造：OneBot v11 动作响应。
//!
//! `echo` 规则：请求带非空 echo → 响应原样返回；空串或无 echo → 不返回该字段。

use serde_json::{json, Map, Value};

/// retcode 取值（规格 §6.2 定死）。
pub mod retcode {
    pub const OK: i64 = 0;
    pub const BAD_PARAM: i64 = 100;
    pub const OPERATION_FAILED: i64 = 102;
    pub const RATE_LIMITED: i64 = 103;
    pub const INTERNAL: i64 = 1400;
}

/// 构造成功响应。
pub fn ok(data: Value) -> Value {
    json!({
        "status": "ok",
        "retcode": retcode::OK,
        "data": data,
    })
}

/// 构造失败响应。
pub fn failed(retcode: i64, message: &str) -> Value {
    json!({
        "status": "failed",
        "retcode": retcode,
        "data": Value::Null,
        "message": message,
    })
}

/// 按 echo 规则附加 echo 字段。
///
/// 仅当 echo 为非空字符串时附加，否则不返回该字段（不是 null）。
pub fn with_echo(resp: Value, echo: Option<&str>) -> Value {
    let echo = echo.filter(|e| !e.is_empty());
    match echo {
        Some(e) => {
            let mut obj = resp.as_object().cloned().unwrap_or_else(Map::new);
            obj.insert("echo".to_string(), Value::String(e.to_string()));
            Value::Object(obj)
        }
        None => resp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_001_success_format() {
        let r = ok(json!({ "message_id": 123 }));
        assert_eq!(r["status"], "ok");
        assert_eq!(r["retcode"], 0);
        assert_eq!(r["data"]["message_id"], 123);
    }

    #[test]
    fn api_002_echo_returned() {
        let r = with_echo(ok(json!({})), Some("abc123"));
        assert_eq!(r["echo"], "abc123");
    }

    #[test]
    fn api_003_empty_echo_omitted() {
        let r = with_echo(ok(json!({})), Some(""));
        assert!(r.get("echo").is_none());
    }

    #[test]
    fn api_004_no_echo_omitted() {
        let r = with_echo(ok(json!({})), None);
        assert!(r.get("echo").is_none());
    }

    #[test]
    fn api_005_unsupported_action() {
        let r = failed(10002, "unsupported action: get_cookies");
        assert_eq!(r["retcode"], 10002);
        assert_eq!(r["status"], "failed");
    }

    #[test]
    fn api_006_missing_param() {
        let r = failed(100, "missing required param: message");
        assert_eq!(r["retcode"], 100);
    }
}
