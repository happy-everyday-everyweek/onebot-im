//! 响应构造：OneBot v11 动作响应。
//!
//! `echo` is optional and, when present in a WebSocket action request, is any JSON value
//! returned unchanged; missing echo is the only case where the response omits it.
use serde_json::{json, Map, Value};

/// Retcode values. 100/102/103 and 20001 are implementation extensions;
/// 1400/1401/1403/1404 are v11 WebSocket mappings of HTTP 400/401/403/404.
pub mod retcode {
    /// Common OneBot result code.
    pub const OK: i64 = 0;
    /// Implementation extension: bad action parameters (not assigned by OneBot v11).
    pub const BAD_PARAM: i64 = 100;
    /// Implementation extension: operation failure (not assigned by OneBot v11).
    pub const OPERATION_FAILED: i64 = 102;
    /// Implementation extension: rate limiting (not assigned by OneBot v11).
    pub const RATE_LIMITED: i64 = 103;
    /// OneBot v11 WebSocket transport/protocol error mapped from HTTP 400.
    pub const HTTP_BAD_REQUEST: i64 = 1400;
    /// OneBot v11 WebSocket transport/protocol error mapped from HTTP 401.
    pub const HTTP_UNAUTHORIZED: i64 = 1401;
    /// OneBot v11 WebSocket transport/protocol error mapped from HTTP 403.
    pub const HTTP_FORBIDDEN: i64 = 1403;
    /// OneBot v11 WebSocket transport/protocol error mapped from HTTP 404.
    pub const HTTP_NOT_FOUND: i64 = 1404;
    /// Implementation extension: internal server error (not assigned by OneBot v11).
    pub const INTERNAL: i64 = 20001;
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
/// 仅当请求对象实际包含 `echo` 时附加；所有 JSON 类型（包括 null、空字符串、false、0）
/// 均按原值返回。请求缺少该字段时才省略 echo。
pub fn with_echo(resp: Value, echo: Option<&Value>) -> Value {
    match echo {
        Some(e) => {
            let mut obj = resp.as_object().cloned().unwrap_or_else(Map::new);
            obj.insert("echo".to_string(), e.clone());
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
        let echo = json!({ "request": 7 });
        let r = with_echo(ok(json!({})), Some(&echo));
        assert_eq!(r["echo"], echo);
    }

    #[test]
    fn api_003_empty_echo_returned() {
        let echo = json!("");
        let r = with_echo(ok(json!({})), Some(&echo));
        assert_eq!(r["echo"], "");
    }

    #[test]
    fn api_004_no_echo_omitted() {
        let r = with_echo(ok(json!({})), None);
        assert!(r.get("echo").is_none());
    }

    #[test]
    fn api_019_echo_preserves_any_json_value() {
        for echo in [json!(null), json!(false), json!(0), json!([1, "x"])] {
            let r = with_echo(ok(json!({})), Some(&echo));
            assert_eq!(r["echo"], echo);
        }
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
