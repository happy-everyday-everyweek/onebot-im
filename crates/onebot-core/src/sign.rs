//! HTTP POST 上报签名：HMAC-SHA1。
//!
//! 签名对象是**原始 body 字节**，不是解析后重新序列化的 JSON。
//! 格式：`"sha1=" + hex(hmac_sha1(secret, body_bytes))`，置于 `X-Signature` 头。

use hmac::{Hmac, Mac};
use sha1::Sha1;

type HmacSha1 = Hmac<Sha1>;

/// 计算签名，返回 `"sha1=<hex>"`。
pub fn sign(secret: &str, body: &[u8]) -> String {
    let mut mac = HmacSha1::new_from_slice(secret.as_bytes())
        .expect("HMAC accepts any key length");
    mac.update(body);
    let bytes = mac.finalize().into_bytes();
    format!("sha1={}", hex::encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conn_008_sign_depends_on_raw_bytes() {
        let secret = "testsecret";
        // 语义等价但字节不同（字段后多一个空格）
        let body_a = br#"{"a":1}"#;
        let body_b = br#"{"a": 1}"#;
        assert_ne!(
            sign(secret, body_a),
            sign(secret, body_b),
            "signature must depend on exact bytes"
        );
        // 相同字节 → 相同签名
        assert_eq!(sign(secret, body_a), sign(secret, body_a));
    }

    #[test]
    fn conn_008_known_vector() {
        // RFC 2202 / 标准 HMAC-SHA1 测试向量
        let s = sign("key", b"The quick brown fox jumps over the lazy dog");
        assert_eq!(s, "sha1=de7c9b85b8b78aa6bc8a7a36f70a90701c9db4d9");
    }

    #[test]
    fn conn_008_prefix_and_hex() {
        let s = sign("k", b"x");
        assert!(s.starts_with("sha1="));
        assert_eq!(s.len(), "sha1=".len() + 40, "sha1 hex is 40 chars");
    }
}
