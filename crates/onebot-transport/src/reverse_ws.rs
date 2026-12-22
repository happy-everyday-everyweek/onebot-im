//! OneBot v11 reverse WebSocket client.
//!
//! This is the OneBot implementation-side connector to an application endpoint.
//! It sends v11 handshake headers `X-Self-ID` and `X-Client-Role: API|Event|Universal`,
//! plus optional `Authorization: Bearer <token>`. API and Universal connections
//! receive application action requests and emit matching action responses. Event
//! and Universal connections push OneBot events to the application endpoint.

use crate::{dispatch_action, ActionHandler, SharedHandler};
use futures_util::{SinkExt, StreamExt};
use http::{HeaderValue, Request};
use serde_json::Value;
use std::time::Duration;
use tokio::{net::TcpStream, sync::broadcast, time::sleep};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, Message},
    MaybeTlsStream, WebSocketStream,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientRole {
    Api,
    Event,
    Universal,
}

impl ClientRole {
    pub fn as_header(self) -> &'static str {
        match self {
            Self::Api => "API",
            Self::Event => "Event",
            Self::Universal => "Universal",
        }
    }

    fn supports_api(self) -> bool {
        matches!(self, Self::Api | Self::Universal)
    }
    fn supports_events(self) -> bool {
        matches!(self, Self::Event | Self::Universal)
    }
}

#[derive(Debug, Clone)]
pub struct ReverseWsConfig {
    pub url: String,
    pub self_id: String,
    pub role: ClientRole,
    pub access_token: Option<String>,
    /// Minimum reconnect delay in v11 milliseconds; retries continue indefinitely.
    pub reconnect_interval: Duration,
    /// Optional cap for exponential backoff. If absent, delay remains fixed.
    pub max_reconnect_interval: Option<Duration>,
}

#[derive(Debug, thiserror::Error)]
pub enum ReverseWsError {
    #[error("invalid handshake header: {0}")]
    InvalidHeader(String),
    #[error("websocket error: {0}")]
    WebSocket(String),
    #[error("application message is not valid JSON: {0}")]
    InvalidJson(String),
}

/// Construct the v11 handshake request. Public for tests and custom connectors.
pub fn handshake_request(config: &ReverseWsConfig) -> Result<Request<()>, ReverseWsError> {
    // Let tungstenite generate the standard WebSocket upgrade headers, including
    // a fresh Sec-WebSocket-Key, before adding OneBot-specific headers.
    let mut req = config
        .url
        .as_str()
        .into_client_request()
        .map_err(|e| ReverseWsError::WebSocket(e.to_string()))?;
    req.headers_mut().insert(
        "x-self-id",
        HeaderValue::from_str(&config.self_id)
            .map_err(|e| ReverseWsError::InvalidHeader(e.to_string()))?,
    );
    req.headers_mut().insert(
        "x-client-role",
        HeaderValue::from_static(config.role.as_header()),
    );
    if let Some(token) = config.access_token.as_deref().filter(|t| !t.is_empty()) {
        req.headers_mut().insert(
            "authorization",
            HeaderValue::from_str(&format!("Bearer {token}"))
                .map_err(|e| ReverseWsError::InvalidHeader(e.to_string()))?,
        );
    }
    Ok(req)
}

/// Parse a v11 API message into request object. `echo` is arbitrary JSON and is
/// kept byte-for-byte at the value level for response correlation.
pub fn parse_api_message(raw: &str) -> Result<Value, ReverseWsError> {
    let value: Value =
        serde_json::from_str(raw).map_err(|e| ReverseWsError::InvalidJson(e.to_string()))?;
    if !value.is_object() || value.get("action").and_then(Value::as_str).is_none() {
        return Err(ReverseWsError::InvalidJson(
            "expected object with string action".into(),
        ));
    }
    Ok(value)
}

/// Dispatch a raw reverse-WebSocket API message without terminating the session on
/// malformed input. Valid JSON is sent through the common dispatcher so a valid
/// `echo` is preserved even when `action` is missing or invalid. Invalid JSON has
/// no safely recoverable echo and receives a transport-level 1400 response.
async fn dispatch_api_message(handler: &dyn ActionHandler, raw: &str) -> Value {
    match serde_json::from_str::<Value>(raw) {
        Ok(request) => dispatch_action(handler, &request).await,
        Err(_) => onebot_core::response::failed(
            onebot_core::response::retcode::HTTP_BAD_REQUEST,
            "malformed action request",
        ),
    }
}

/// Handle a reverse-WebSocket API message after validating its JSON envelope.
/// This compatibility helper returns a typed error for invalid JSON or a missing
/// string action; the live connection loop uses a tolerant dispatcher instead so
/// malformed messages receive a retcode without tearing down the connection.
pub async fn respond_to_api_message(
    handler: &dyn ActionHandler,
    raw: &str,
) -> Result<Value, ReverseWsError> {
    let request = parse_api_message(raw)?;
    Ok(dispatch_action(handler, &request).await)
}

fn retry_delay(
    current: Duration,
    configured: Duration,
    max: Option<Duration>,
    connection_was_established: bool,
) -> Duration {
    if connection_was_established || max.is_none() {
        return configured;
    }
    current
        .saturating_mul(2)
        .min(max.unwrap_or(configured).max(configured))
}

/// Reverse WebSocket connector. Reconnects forever at configured interval until
/// the returned task is aborted. API accepts action requests; Event pushes events;
/// Universal does both.
pub struct ReverseWsClient {
    config: ReverseWsConfig,
    handler: SharedHandler,
    events: broadcast::Sender<Value>,
}

impl ReverseWsClient {
    pub fn new(
        config: ReverseWsConfig,
        handler: SharedHandler,
        events: broadcast::Sender<Value>,
    ) -> Self {
        Self {
            config,
            handler,
            events,
        }
    }

    pub async fn run(self) {
        let mut delay = self.config.reconnect_interval;
        loop {
            let mut connected = false;
            if let Ok(request) = handshake_request(&self.config) {
                if let Ok((socket, _)) = connect_async(request).await {
                    connected = true;
                    let _ = self.session(socket).await;
                }
            }
            // v11 says retry forever at configured interval. Optional cap enables
            // polite bounded exponential backoff; default is fixed interval.
            sleep(delay).await;
            delay = retry_delay(
                delay,
                self.config.reconnect_interval,
                self.config.max_reconnect_interval,
                connected,
            );
        }
    }

    async fn session(
        &self,
        socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
    ) -> Result<(), ReverseWsError> {
        let (mut sink, mut stream) = socket.split();
        let mut events = self.events.subscribe();
        loop {
            tokio::select! {
                msg = stream.next() => {
                    let Some(msg) = msg else { return Ok(()); };
                    let msg = msg.map_err(|e| ReverseWsError::WebSocket(e.to_string()))?;
                    match msg {
                        Message::Text(raw) if self.config.role.supports_api() => {
                            let response = dispatch_api_message(&*self.handler, raw.as_str()).await;
                            sink.send(Message::Text(response.to_string())).await
                                .map_err(|e| ReverseWsError::WebSocket(e.to_string()))?;
                        }
                        Message::Close(_) => return Ok(()),
                        _ => {}
                    }
                }
                event = events.recv(), if self.config.role.supports_events() => {
                    match event {
                        Ok(event) => sink.send(Message::Text(event.to_string())).await
                            .map_err(|e| ReverseWsError::WebSocket(e.to_string()))?,
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => return Ok(()),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    fn cfg(role: ClientRole) -> ReverseWsConfig {
        ReverseWsConfig {
            url: "ws://127.0.0.1:9000/ws".into(),
            self_id: "123456".into(),
            role,
            access_token: Some("token".into()),
            reconnect_interval: Duration::from_millis(250),
            max_reconnect_interval: None,
        }
    }

    #[test]
    fn reverse_ws_handshake_contains_v11_headers_and_role() {
        let req = handshake_request(&cfg(ClientRole::Universal)).unwrap();
        assert_eq!(req.headers()["x-self-id"], "123456");
        assert_eq!(req.headers()["x-client-role"], "Universal");
        assert_eq!(req.headers()["authorization"], "Bearer token");
    }

    #[test]
    fn reverse_ws_handshake_contains_standard_upgrade_headers() {
        let req = handshake_request(&cfg(ClientRole::Universal)).unwrap();
        assert_eq!(req.method(), http::Method::GET);
        assert_eq!(req.uri().path(), "/ws");
        assert_eq!(req.headers()["host"], "127.0.0.1:9000");
        assert_eq!(req.headers()["connection"], "Upgrade");
        assert_eq!(req.headers()["upgrade"], "websocket");
        assert_eq!(req.headers()["sec-websocket-version"], "13");
        assert!(req.headers().contains_key("sec-websocket-key"));
    }

    #[test]
    fn reverse_ws_handshake_rejects_invalid_url_or_headers() {
        let mut config = cfg(ClientRole::Universal);
        config.url = "not a websocket URL".into();
        assert!(handshake_request(&config).is_err());

        config = cfg(ClientRole::Universal);
        config.self_id = "123\r\ninjected: value".into();
        assert!(matches!(
            handshake_request(&config),
            Err(ReverseWsError::InvalidHeader(_))
        ));

        config = cfg(ClientRole::Universal);
        config.access_token = Some("token\r\ninjected: value".into());
        assert!(matches!(
            handshake_request(&config),
            Err(ReverseWsError::InvalidHeader(_))
        ));
    }

    #[test]
    fn reverse_ws_empty_token_is_not_sent() {
        let mut config = cfg(ClientRole::Event);
        config.access_token = Some(String::new());
        let req = handshake_request(&config).unwrap();
        assert!(req.headers().get("authorization").is_none());
        assert_eq!(req.headers()["x-client-role"], "Event");
    }

    #[tokio::test]
    async fn reverse_ws_client_pushes_event_and_answers_app_action() {
        use async_trait::async_trait;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio_tungstenite::{
            accept_hdr_async,
            tungstenite::handshake::server::{Request as WsRequest, Response as WsResponse},
        };

        struct Handler(Arc<AtomicUsize>);
        #[async_trait]
        impl ActionHandler for Handler {
            async fn call(
                &self,
                action: &str,
                params: Value,
            ) -> Result<Value, crate::ActionFailure> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Ok(json!({"action": action, "params": params}))
            }
        }

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let accepted = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = accept_hdr_async(stream, |req: &WsRequest, resp: WsResponse| {
                assert_eq!(req.headers()["x-self-id"], "123456");
                assert_eq!(req.headers()["x-client-role"], "Universal");
                assert_eq!(req.headers()["authorization"], "Bearer token");
                Ok(resp)
            })
            .await
            .unwrap();
            // Event push from implementation to application.
            let event = ws.next().await.unwrap().unwrap().into_text().unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&event).unwrap()["post_type"],
                "message"
            );
            // Application sends a v11 action request; echo comes back unchanged.
            ws.send(Message::Text(
                json!({"action":"test_action","params":{"v":1},"echo":["tag",8]}).to_string(),
            ))
            .await
            .unwrap();
            let response = ws.next().await.unwrap().unwrap().into_text().unwrap();
            let response: Value = serde_json::from_str(&response).unwrap();
            assert_eq!(response["echo"], json!(["tag", 8]));
            assert_eq!(response["data"]["action"], "test_action");
        });

        let calls = Arc::new(AtomicUsize::new(0));
        let (events, _) = broadcast::channel(8);
        let mut config = cfg(ClientRole::Universal);
        config.url = format!("ws://{addr}/ws/universal");
        config.reconnect_interval = Duration::from_millis(100);
        let client = ReverseWsClient::new(config, Arc::new(Handler(calls.clone())), events.clone());
        let client_task = tokio::spawn(async move {
            client.run().await;
        });
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if events
                    .send(json!({
                        "post_type": "message",
                        "self_id": 123456,
                        "message": "hi"
                    }))
                    .is_ok()
                {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        tokio::time::timeout(Duration::from_secs(2), accepted)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        client_task.abort();
    }

    #[test]
    fn reverse_ws_protocol_message_preserves_arbitrary_echo() {
        let req = r#"{"action":"send_private_msg","params":{"user_id":1},"echo":{"n":9}}"#;
        let parsed = parse_api_message(req).unwrap();
        assert_eq!(parsed["echo"], json!({"n":9}));
    }

    #[test]
    fn reverse_ws_reconnect_interval_is_fixed_or_bounded_backoff() {
        let base = Duration::from_millis(250);
        assert_eq!(retry_delay(base, base, None, false), base);
        assert_eq!(
            retry_delay(base, base, Some(Duration::from_secs(2)), false),
            Duration::from_millis(500)
        );
        assert_eq!(
            retry_delay(
                Duration::from_secs(2),
                base,
                Some(Duration::from_secs(2)),
                false
            ),
            Duration::from_secs(2)
        );
        assert_eq!(
            retry_delay(
                Duration::from_secs(2),
                base,
                Some(Duration::from_secs(2)),
                true
            ),
            base
        );
    }

    #[test]
    fn reverse_ws_roles_are_v11_role_names() {
        assert_eq!(ClientRole::Api.as_header(), "API");
        assert_eq!(ClientRole::Event.as_header(), "Event");
        assert_eq!(ClientRole::Universal.as_header(), "Universal");
        assert!(ClientRole::Universal.supports_api());
        assert!(ClientRole::Universal.supports_events());
    }
}
