//! OneBot v11 HTTP API endpoint (`/:action` or `/:action/`).
//!
//! v11 status semantics: missing token=401, invalid token=403, unsupported
//! Content-Type=406, malformed body=400, unknown action=404, action result=200.

use crate::{
    auth::{authenticate, AuthError},
    ActionHandler,
};
use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};

#[derive(Clone)]
pub struct HttpState {
    pub handler: Arc<dyn ActionHandler>,
    pub access_token: Option<String>,
}

/// Router with `/:action` GET/POST endpoints (also accepts a trailing slash).
pub fn router(handler: Arc<dyn ActionHandler>, access_token: Option<String>) -> Router {
    let state = HttpState {
        handler,
        access_token,
    };
    Router::new()
        .route("/:action", get(get_action).post(post_action))
        .route("/:action/", get(get_action).post(post_action))
        .with_state(state)
}

fn authenticate_request(state: &HttpState, headers: &HeaderMap, uri: &Uri) -> Result<(), Response> {
    match authenticate(state.access_token.as_deref(), headers, uri.query()) {
        Ok(()) => Ok(()),
        Err(AuthError::Missing) => Err(StatusCode::UNAUTHORIZED.into_response()),
        Err(AuthError::Invalid) => Err(StatusCode::FORBIDDEN.into_response()),
    }
}

async fn get_action(
    State(state): State<HttpState>,
    Path(action): Path<String>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    if let Err(response) = authenticate_request(&state, &headers, &uri) {
        return response;
    }
    if !state.handler.supports_action(&action) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut params = match uri.query() {
        Some(raw) => match serde_urlencoded::from_str::<HashMap<String, String>>(raw) {
            Ok(map) => map,
            Err(_) => return StatusCode::BAD_REQUEST.into_response(),
        },
        None => HashMap::new(),
    };
    params.remove("access_token");
    dispatch_http(&*state.handler, &action, strings_to_object(params)).await
}

async fn post_action(
    State(state): State<HttpState>,
    Path(action): Path<String>,
    headers: HeaderMap,
    uri: Uri,
    body: Bytes,
) -> Response {
    if let Err(response) = authenticate_request(&state, &headers, &uri) {
        return response;
    }
    if !state.handler.supports_action(&action) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim();
    let params = if content_type.eq_ignore_ascii_case("application/json") {
        match serde_json::from_slice::<Value>(&body) {
            Ok(Value::Object(obj)) => Value::Object(obj),
            Ok(_) | Err(_) => return StatusCode::BAD_REQUEST.into_response(),
        }
    } else if content_type.eq_ignore_ascii_case("application/x-www-form-urlencoded") {
        match serde_urlencoded::from_bytes::<HashMap<String, String>>(&body) {
            Ok(mut map) => {
                map.remove("access_token");
                strings_to_object(map)
            }
            Err(_) => return StatusCode::BAD_REQUEST.into_response(),
        }
    } else {
        return StatusCode::NOT_ACCEPTABLE.into_response();
    };
    dispatch_http(&*state.handler, &action, params).await
}

fn strings_to_object(params: HashMap<String, String>) -> Value {
    Value::Object(
        params
            .into_iter()
            .map(|(k, v)| (k, Value::String(v)))
            .collect(),
    )
}

async fn dispatch_http(handler: &dyn ActionHandler, action: &str, params: Value) -> Response {
    match handler.call(action, params).await {
        Ok(data) => Json(onebot_core::response::ok(data)).into_response(),
        Err(e) if e.retcode == 1404 => StatusCode::NOT_FOUND.into_response(),
        Err(e) => Json(onebot_core::response::failed(e.retcode, &e.message)).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ActionFailure, ActionHandler};
    use async_trait::async_trait;
    use axum::{body::Body, http::Request};
    use std::sync::{Arc, Mutex};
    use tower::ServiceExt;

    type RecordedCalls = Arc<Mutex<Vec<(String, Value)>>>;

    struct EchoHandler {
        calls: RecordedCalls,
    }

    #[async_trait]
    impl ActionHandler for EchoHandler {
        async fn call(&self, action: &str, params: Value) -> Result<Value, ActionFailure> {
            self.calls
                .lock()
                .unwrap()
                .push((action.into(), params.clone()));
            if action == "fails" {
                return Err(ActionFailure::new(100, "operation failed"));
            }
            Ok(params)
        }

        fn supports_action(&self, action: &str) -> bool {
            action != "does_not_exist"
        }
    }

    fn app() -> (Router, RecordedCalls) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let h = EchoHandler {
            calls: calls.clone(),
        };
        (router(Arc::new(h), Some("secret".into())), calls)
    }

    #[tokio::test]
    async fn http_post_json_dispatches_action() {
        let (app, calls) = app();
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/send_private_msg")
                    .header("authorization", "Bearer secret")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"user_id":7,"message":"hi"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let calls = calls.lock().unwrap();
        assert_eq!(calls[0].0, "send_private_msg");
        assert_eq!(calls[0].1["user_id"], 7);
    }

    #[tokio::test]
    async fn get_action_accepts_query_token_and_trailing_slash() {
        let (app, calls) = app();
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/get_login_info/?access_token=secret&verbose=true")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let calls = calls.lock().unwrap();
        assert_eq!(calls[0].1["verbose"], "true");
        assert!(calls[0].1.get("access_token").is_none());
    }

    #[tokio::test]
    async fn auth_missing_and_invalid_statuses_match_v11() {
        let (app, _) = app();
        let missing = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/get_login_info")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::UNAUTHORIZED);
        let invalid = app
            .oneshot(
                Request::builder()
                    .uri("/get_login_info")
                    .header("authorization", "Bearer no")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(invalid.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn unsupported_content_type_and_malformed_json_statuses() {
        let (app, _) = app();
        let unsupported = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/send_private_msg")
                    .header("authorization", "Bearer secret")
                    .header("content-type", "text/plain")
                    .body(Body::from("hi"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unsupported.status(), StatusCode::NOT_ACCEPTABLE);
        let malformed = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/send_private_msg")
                    .header("authorization", "Bearer secret")
                    .header("content-type", "application/json")
                    .body(Body::from("{"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(malformed.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn unknown_action_is_404_but_operation_failure_is_200() {
        let (app, _) = app();
        let unknown = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/does_not_exist")
                    .header("authorization", "Bearer secret")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
        let failed = app
            .oneshot(
                Request::builder()
                    .uri("/fails")
                    .header("authorization", "Bearer secret")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(failed.status(), StatusCode::OK);
        let body = axum::body::to_bytes(failed.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap()["retcode"],
            100
        );
    }
}
