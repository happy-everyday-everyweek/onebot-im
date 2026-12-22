//! OneBot v11 transport adapters.
//!
//! Semantics follow the saved v11 specification, especially arbitrary JSON `echo`
//! values (including empty strings and null), forward WS roles/paths, HTTP status
//! codes, reverse WS role headers, and raw-byte webhook signatures.

pub mod auth;
pub mod forward_ws;
pub mod http;
pub mod reverse_ws;
pub mod webhook;

use async_trait::async_trait;
use serde_json::Value;
use std::sync::Arc;

/// Application-facing action callback. Implementations decide which actions exist
/// and connect them to the platform's domain services. Use retcode 1404 for an
/// unknown action (HTTP transport maps it to HTTP 404); other operation failures
/// remain HTTP 200 with a OneBot response body.
#[async_trait]
pub trait ActionHandler: Send + Sync + 'static {
    /// Execute a known v11 action.
    async fn call(&self, action: &str, params: Value) -> Result<Value, ActionFailure>;

    /// Whether this endpoint exists. The default advertises all actions and lets
    /// `call` return retcode 1404; concrete handlers should override this for exact
    /// HTTP 404 behavior. WebSocket always reports failures as response retcodes.
    fn supports_action(&self, _action: &str) -> bool {
        true
    }
}

#[derive(Debug, Clone)]
pub struct ActionFailure {
    pub retcode: i64,
    pub message: String,
}

impl ActionFailure {
    pub fn new(retcode: i64, message: impl Into<String>) -> Self {
        Self {
            retcode,
            message: message.into(),
        }
    }
}

#[async_trait]
impl<F, Fut> ActionHandler for F
where
    F: Fn(String, Value) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<Value, ActionFailure>> + Send,
{
    async fn call(&self, action: &str, params: Value) -> Result<Value, ActionFailure> {
        (self)(action.to_owned(), params).await
    }
}

pub type SharedHandler = Arc<dyn ActionHandler>;

/// Shared call/echo logic. OneBot v11 `echo` is any JSON value and is returned
/// unchanged whenever present (including `null` and the empty string).
pub async fn dispatch_action(handler: &dyn ActionHandler, request: &Value) -> Value {
    let action = request.get("action").and_then(Value::as_str);
    let params = request
        .get("params")
        .cloned()
        .unwrap_or_else(|| Value::Object(Default::default()));
    if !params.is_object() {
        return onebot_core::response::with_echo(
            onebot_core::response::failed(
                onebot_core::response::retcode::HTTP_BAD_REQUEST,
                "params must be an object",
            ),
            request.get("echo"),
        );
    }
    let Some(action) = action else {
        return onebot_core::response::with_echo(
            onebot_core::response::failed(
                onebot_core::response::retcode::HTTP_BAD_REQUEST,
                "missing or invalid action",
            ),
            request.get("echo"),
        );
    };
    let response = if !handler.supports_action(action) {
        onebot_core::response::failed(1404, "unknown action")
    } else {
        match handler.call(action, params).await {
            Ok(data) => onebot_core::response::ok(data),
            Err(e) => onebot_core::response::failed(e.retcode, &e.message),
        }
    };
    onebot_core::response::with_echo(response, request.get("echo"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn echo_preserves_all_json_values() {
        for echo in [
            json!(null),
            json!(""),
            json!(17),
            json!(true),
            json!({"id": "x"}),
        ] {
            let req = json!({"action":"test", "echo": echo});
            let r = onebot_core::response::with_echo(
                onebot_core::response::ok(json!(null)),
                req.get("echo"),
            );
            assert_eq!(r["echo"], req["echo"]);
        }
    }

    #[test]
    fn missing_echo_is_omitted() {
        let r = onebot_core::response::with_echo(onebot_core::response::ok(json!(null)), None);
        assert!(r.get("echo").is_none());
    }
}
