//! OneBot v11 HTTP POST event delivery.
//!
//! The signature is computed by `onebot-core::sign::sign` over the exact raw body
//! bytes; the body is never parsed/re-serialized before signing or sending.

use reqwest::{Client, StatusCode};
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct WebhookConfig {
    pub url: String,
    pub secret: Option<String>,
    /// `None` means no request timeout, matching v11 timeout=0.
    pub timeout: Option<Duration>,
    /// v11 requires this header to identify the bot account generating the event.
    pub self_id: String,
}

/// The response body is exposed byte-for-byte: HTTP POST v11 receivers may return
/// an event-specific quick-operation JSON object (or an empty/204 response). It is
/// not an action response envelope; the caller decides whether/how to parse and
/// execute that quick operation for the originating event.
#[derive(Debug)]
pub struct WebhookResponse {
    pub status: StatusCode,
    pub body: bytes::Bytes,
}

#[derive(Debug, thiserror::Error)]
pub enum WebhookError {
    #[error("invalid webhook URL: {0}")]
    InvalidUrl(String),
    #[error("HTTP client error: {0}")]
    Client(String),
}

/// Build a JSON body from a value and sign/send the exact resulting bytes.
/// For callers already holding serialized bytes, use [`Webhook::deliver_raw`].
pub struct Webhook {
    config: WebhookConfig,
    client: Client,
}

impl Webhook {
    pub fn new(config: WebhookConfig) -> Result<Self, WebhookError> {
        let mut builder = Client::builder();
        if let Some(timeout) = config.timeout {
            builder = builder.timeout(timeout);
        }
        let client = builder
            .build()
            .map_err(|e| WebhookError::Client(e.to_string()))?;
        Ok(Self { config, client })
    }

    /// Deliver a JSON event. HTTP POST v11 uses event JSON as the request body,
    /// with X-Self-ID and optional X-Signature headers.
    pub async fn deliver(&self, event: &Value) -> Result<WebhookResponse, WebhookError> {
        let body = serde_json::to_vec(event).map_err(|e| WebhookError::Client(e.to_string()))?;
        self.deliver_raw(&body).await
    }

    /// Deliver already-serialized raw bytes without changing them. The returned
    /// response body is also kept raw for the caller's quick-operation handling.
    pub async fn deliver_raw(&self, raw_body: &[u8]) -> Result<WebhookResponse, WebhookError> {
        let mut req = self
            .client
            .post(&self.config.url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header("X-Self-ID", &self.config.self_id)
            .body(raw_body.to_vec());
        if let Some(secret) = &self.config.secret {
            let signature = onebot_core::sign::sign(secret, raw_body);
            req = req.header("X-Signature", signature);
        }
        let response = req
            .send()
            .await
            .map_err(|e| WebhookError::Client(e.to_string()))?;
        let status = response.status();
        let body = response
            .bytes()
            .await
            .map_err(|e| WebhookError::Client(e.to_string()))?;
        Ok(WebhookResponse { status, body })
    }

    pub fn config(&self) -> &WebhookConfig {
        &self.config
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn raw_body_signature_and_self_id_are_sent() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = stream.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                bytes.extend_from_slice(&buf[..n]);
                if bytes.windows(4).any(|w| w == b"\r\n\r\n") {
                    // Keep reading until Content-Length bytes have arrived.
                    let s = String::from_utf8_lossy(&bytes);
                    let header_end = s.find("\r\n\r\n").unwrap() + 4;
                    let len = s
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse::<usize>().ok())
                                .flatten()
                        })
                        .unwrap_or(0);
                    if bytes.len() >= header_end + len {
                        break;
                    }
                }
            }
            let captured = String::from_utf8_lossy(&bytes).to_string();
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 14\r\nConnection: close\r\n\r\n{\"reply\":\"ok\"}").await.unwrap();
            captured
        });
        let config = WebhookConfig {
            url: format!("http://{addr}/hook"),
            secret: Some("secret".into()),
            timeout: Some(Duration::from_secs(2)),
            self_id: "1234".into(),
        };
        let hook = Webhook::new(config).unwrap();
        let raw = br#"{"a": 1}"#;
        let response = hook.deliver_raw(raw).await.unwrap();
        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(response.body.as_ref(), br#"{"reply":"ok"}"#);
        let captured = server.await.unwrap();
        let (headers, body) = captured.split_once("\r\n\r\n").unwrap();
        let headers: std::collections::HashMap<_, _> = headers
            .lines()
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.to_ascii_lowercase(), value.trim()))
            .collect();
        assert_eq!(headers.get("x-self-id").copied(), Some("1234"));
        assert_eq!(
            headers.get("content-type").copied(),
            Some("application/json")
        );
        let signature = onebot_core::sign::sign("secret", raw);
        assert_eq!(
            headers.get("x-signature").copied(),
            Some(signature.as_str())
        );
        assert_eq!(body.as_bytes(), raw);
    }
}
