//! OneBot v11 forward WebSocket server: `/api`, `/event`, `/` (Universal).
//!
//! `/api` accepts `{action, params?, echo?}` and returns one response with the
//! original arbitrary JSON echo value. `/event` only pushes JSON events. `/`
//! combines both roles on one connection.

use crate::{
    auth::{authenticate, AuthError},
    dispatch_action, ActionHandler, SharedHandler,
};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::broadcast;

#[derive(Clone)]
struct WsState {
    handler: SharedHandler,
    access_token: Option<String>,
    events: broadcast::Sender<Value>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Api,
    Event,
    Universal,
}

/// Build v11 forward-WebSocket routes `/api`, `/event` and `/`.
pub fn router(
    handler: Arc<dyn ActionHandler>,
    access_token: Option<String>,
    events: broadcast::Sender<Value>,
) -> Router {
    let state = WsState {
        handler,
        access_token,
        events,
    };
    Router::new()
        .route("/api", get(api_endpoint))
        .route("/api/", get(api_endpoint))
        .route("/event", get(event_endpoint))
        .route("/event/", get(event_endpoint))
        .route("/", get(universal_endpoint))
        .with_state(state)
}

async fn api_endpoint(
    ws: WebSocketUpgrade,
    State(state): State<WsState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    endpoint(ws, state, headers, uri, Role::Api)
}

async fn event_endpoint(
    ws: WebSocketUpgrade,
    State(state): State<WsState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    endpoint(ws, state, headers, uri, Role::Event)
}

async fn universal_endpoint(
    ws: WebSocketUpgrade,
    State(state): State<WsState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    endpoint(ws, state, headers, uri, Role::Universal)
}

fn endpoint(
    ws: WebSocketUpgrade,
    state: WsState,
    headers: HeaderMap,
    uri: Uri,
    role: Role,
) -> Response {
    match authenticate(state.access_token.as_deref(), &headers, uri.query()) {
        Ok(()) => {
            // Subscribe before completing the handshake so events sent immediately
            // after connect are not lost before the session task starts.
            let events = state.events.subscribe();
            ws.on_upgrade(move |socket| session(socket, state, role, events))
                .into_response()
        }
        Err(AuthError::Missing) => StatusCode::UNAUTHORIZED.into_response(),
        Err(AuthError::Invalid) => StatusCode::FORBIDDEN.into_response(),
    }
}

enum Incoming {
    Client(Option<Result<Message, axum::Error>>),
    Event(Result<Value, broadcast::error::RecvError>),
}

async fn session(
    socket: WebSocket,
    state: WsState,
    role: Role,
    mut events: broadcast::Receiver<Value>,
) {
    let (mut sink, mut stream) = socket.split();
    loop {
        let next = tokio::select! {
            incoming = stream.next() => Incoming::Client(incoming),
            event = events.recv(), if role != Role::Api => Incoming::Event(event),
        };
        match next {
            Incoming::Client(Some(Ok(Message::Text(text)))) if role != Role::Event => {
                let response = match serde_json::from_str::<Value>(text.as_str()) {
                    Ok(request) => dispatch_action(&*state.handler, &request).await,
                    Err(_) => onebot_core::response::failed(1400, "malformed action request"),
                };
                if sink
                    .send(Message::Text(response.to_string()))
                    .await
                    .is_err()
                {
                    break;
                }
            }
            Incoming::Client(Some(Ok(Message::Close(_))))
            | Incoming::Client(None)
            | Incoming::Client(Some(Err(_))) => break,
            Incoming::Client(Some(Ok(_))) => {}
            Incoming::Event(Ok(event)) => {
                if sink.send(Message::Text(event.to_string())).await.is_err() {
                    break;
                }
            }
            Incoming::Event(Err(broadcast::error::RecvError::Lagged(_))) => continue,
            Incoming::Event(Err(broadcast::error::RecvError::Closed)) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::router;
    use crate::{ActionFailure, ActionHandler};
    use async_trait::async_trait;
    use axum::http::StatusCode;
    use futures_util::{SinkExt, StreamExt};
    use serde_json::{json, Value};
    use std::sync::Arc;
    use tokio::sync::broadcast;
    use tokio_tungstenite::{connect_async, tungstenite::Message as ClientMessage};

    struct TestHandler;
    #[async_trait]
    impl ActionHandler for TestHandler {
        async fn call(&self, action: &str, params: Value) -> Result<Value, ActionFailure> {
            Ok(json!({ "action": action, "params": params }))
        }

        fn supports_action(&self, action: &str) -> bool {
            action != "does_not_exist"
        }
    }

    async fn test_server() -> (
        String,
        tokio::task::JoinHandle<()>,
        broadcast::Sender<Value>,
    ) {
        let (tx, _) = broadcast::channel(16);
        let app = router(Arc::new(TestHandler), Some("secret".into()), tx.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("ws://{addr}"), task, tx)
    }

    #[tokio::test]
    async fn ws_universal_demuxes_events_and_echo_responses() {
        let (base, task, events) = test_server().await;
        let (mut socket, _) = connect_async(format!("{base}/?access_token=secret"))
            .await
            .unwrap();
        events
            .send(json!({ "post_type": "message", "message": "hello" }))
            .unwrap();
        let event = socket.next().await.unwrap().unwrap().into_text().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&event).unwrap()["post_type"],
            "message"
        );

        socket
            .send(ClientMessage::Text(
                json!({ "action": "ping", "params": { "x": 1 }, "echo": { "id": 7 } }).to_string(),
            ))
            .await
            .unwrap();
        let response = socket.next().await.unwrap().unwrap().into_text().unwrap();
        let response: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(response["echo"], json!({ "id": 7 }));
        assert_eq!(response["data"]["action"], "ping");
        task.abort();
    }

    #[tokio::test]
    async fn ws_event_role_does_not_execute_incoming_action() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct Count(Arc<AtomicUsize>);
        #[async_trait]
        impl ActionHandler for Count {
            async fn call(&self, _: &str, _: Value) -> Result<Value, ActionFailure> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Ok(Value::Null)
            }
        }
        let calls = Arc::new(AtomicUsize::new(0));
        let (events, _) = broadcast::channel(4);
        let app = router(Arc::new(Count(calls.clone())), None, events);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let (mut socket, _) = connect_async(format!("ws://{addr}/event")).await.unwrap();
        socket
            .send(ClientMessage::Text(
                json!({ "action": "ignored" }).to_string(),
            ))
            .await
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        task.abort();
    }

    #[tokio::test]
    async fn ws_api_unknown_action_returns_1404_after_upgrade() {
        let (base, task, _) = test_server().await;
        let (mut socket, _) = connect_async(format!("{base}/api?access_token=secret"))
            .await
            .unwrap();
        socket
            .send(ClientMessage::Text(
                json!({ "action": "does_not_exist", "echo": null }).to_string(),
            ))
            .await
            .unwrap();
        let response = socket.next().await.unwrap().unwrap().into_text().unwrap();
        let response: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(response["status"], "failed");
        assert_eq!(response["retcode"], 1404);
        assert_eq!(response["echo"], Value::Null);
        task.abort();
    }

    #[tokio::test]
    async fn ws_malformed_action_returns_1400() {
        let (base, task, _) = test_server().await;
        let (mut socket, _) = connect_async(format!("{base}/api?access_token=secret"))
            .await
            .unwrap();
        socket
            .send(ClientMessage::Text("{".to_owned()))
            .await
            .unwrap();
        let response = socket.next().await.unwrap().unwrap().into_text().unwrap();
        let response: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(response["status"], "failed");
        assert_eq!(response["retcode"], 1400);
        task.abort();
    }

    #[tokio::test]
    async fn ws_missing_token_is_rejected_before_upgrade() {
        let (base, task, _) = test_server().await;
        let err = connect_async(format!("{base}/api")).await.unwrap_err();
        match err {
            tokio_tungstenite::tungstenite::Error::Http(response) => {
                assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            }
            other => panic!("expected HTTP handshake error, got {other:?}"),
        }
        task.abort();
    }
}
