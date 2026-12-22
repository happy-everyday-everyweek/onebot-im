//! Shared OneBot v11 access-token checks.

use axum::http::{header::AUTHORIZATION, HeaderMap};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthError {
    Missing,
    Invalid,
}

/// Authenticate HTTP/forward WebSocket requests. An empty configured token disables auth.
/// Supports the standard Bearer header and legacy `access_token` query parameter.
pub fn authenticate(
    configured: Option<&str>,
    headers: &HeaderMap,
    query: Option<&str>,
) -> Result<(), AuthError> {
    let Some(expected) = configured.filter(|s| !s.is_empty()) else {
        return Ok(());
    };

    let header_token = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let query_token = query.and_then(|q| {
        serde_urlencoded::from_str::<HashMap<String, String>>(q)
            .ok()
            .and_then(|m| m.get("access_token").cloned())
    });
    let supplied = header_token.or(query_token.as_deref());
    match supplied {
        None => Err(AuthError::Missing),
        Some(token) if token == expected => Ok(()),
        Some(_) => Err(AuthError::Invalid),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_disabled_when_unconfigured() {
        assert_eq!(authenticate(None, &HeaderMap::new(), None), Ok(()));
        assert_eq!(authenticate(Some(""), &HeaderMap::new(), None), Ok(()));
    }

    #[test]
    fn missing_is_distinct_from_invalid() {
        assert_eq!(
            authenticate(Some("secret"), &HeaderMap::new(), None),
            Err(AuthError::Missing)
        );
        let mut h = HeaderMap::new();
        h.insert(AUTHORIZATION, "Bearer wrong".parse().unwrap());
        assert_eq!(
            authenticate(Some("secret"), &h, None),
            Err(AuthError::Invalid)
        );
    }

    #[test]
    fn bearer_and_query_are_supported() {
        let mut h = HeaderMap::new();
        h.insert(AUTHORIZATION, "Bearer secret".parse().unwrap());
        assert_eq!(authenticate(Some("secret"), &h, None), Ok(()));
        assert_eq!(
            authenticate(
                Some("secret"),
                &HeaderMap::new(),
                Some("access_token=secret")
            ),
            Ok(())
        );
    }
}
