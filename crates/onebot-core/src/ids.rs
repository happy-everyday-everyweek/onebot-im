//! ID 投影：内部字符串 ID ↔ OneBot v11 数字 ID。
//!
//! v11 的 `user_id`/`group_id` 是 int64，`message_id` 是 int32（更窄）。
//! 内部一律用字符串，投影时转数字，`message_id` 需掩码并维护反查表。

use std::collections::{HashMap, VecDeque};
use std::fmt;

/// ID 投影错误。
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum IdError {
    /// 非数字 ID（含空串、负数、含非数字字符）。
    NonNumeric,
    /// 超出 int64 范围。
    Overflow,
}

impl fmt::Display for IdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IdError::NonNumeric => write!(f, "non-numeric id"),
            IdError::Overflow => write!(f, "id overflows int64"),
        }
    }
}

impl std::error::Error for IdError {}

/// 投影用户/群 ID：内部字符串 → v11 int64。
///
/// 要求内部 ID 为纯十进制数字、正数、且不超过 int64 上限。
pub fn project_id(internal: &str) -> Result<i64, IdError> {
    if internal.is_empty() || !internal.bytes().all(|b| b.is_ascii_digit()) {
        return Err(IdError::NonNumeric);
    }
    let value: i64 = internal.parse().map_err(|_| IdError::Overflow)?;
    if value <= 0 {
        return Err(IdError::NonNumeric);
    }
    Ok(value)
}

/// 投影 message_id：内部 int64 → v11 int32（取低 31 位，保证非负）。
pub fn project_message_id(internal: i64) -> i32 {
    (internal & 0x7FFF_FFFF) as i32
}

/// message_id 反查表：v11 int32 → 内部字符串。
///
/// 因 v11 `message_id` 仅 int32，多个内部 ID 掩码后可能碰撞，
/// 写入时顺延 +1 直到空位；容量满后按插入顺序淘汰最旧。
#[derive(Debug)]
pub struct MessageIdMapper {
    capacity: usize,
    index: HashMap<i32, String>,
    order: VecDeque<i32>,
}

impl MessageIdMapper {
    /// 创建反查表，容量为 `capacity`（超期按最旧淘汰）。
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            index: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    /// 写入一个内部 message_id，返回其 v11 投影值。
    ///
    /// 若掩码值已被占用，顺延 +1（仍在 31 位非负范围内）直到空位。
    pub fn insert(&mut self, internal_id: i64) -> i32 {
        let mut masked = project_message_id(internal_id);
        while self.index.contains_key(&masked) {
            masked = (masked + 1) & 0x7FFF_FFFF;
        }
        self.index.insert(masked, internal_id.to_string());
        self.order.push_back(masked);
        if self.order.len() > self.capacity {
            if let Some(old) = self.order.pop_front() {
                self.index.remove(&old);
            }
        }
        masked
    }

    /// 反查：v11 message_id → 内部字符串。未找到返回 `None`。
    pub fn lookup(&self, v11_id: i32) -> Option<&str> {
        self.index.get(&v11_id).map(String::as_str)
    }

    /// 当前表内条目数。
    pub fn len(&self) -> usize {
        self.index.len()
    }

    /// 表是否为空。
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_001_project_user_id() {
        assert_eq!(project_id("123456789"), Ok(123456789));
    }

    #[test]
    fn id_002_int64_boundary() {
        assert_eq!(project_id("9223372036854775807"), Ok(i64::MAX));
    }

    #[test]
    fn id_003_non_numeric_rejected() {
        assert_eq!(project_id("user_abc"), Err(IdError::NonNumeric));
        assert_eq!(project_id(""), Err(IdError::NonNumeric));
    }

    #[test]
    fn id_004_message_id_mask() {
        let internal: i64 = 0x1_0000_0001;
        let v11 = project_message_id(internal);
        assert_eq!(v11, 0x0000_0001);
        assert!(v11 >= 0, "masked value must stay non-negative");
    }

    #[test]
    fn id_005_message_id_collision_shift() {
        let mut mapper = MessageIdMapper::new(100);
        let base: i64 = 0x1_0000_0001;
        let first = mapper.insert(base);
        // 与 first 掩码相同，顺延 +1
        let second = mapper.insert(base + 1);
        assert_eq!(first, 1);
        assert_eq!(second, 2);
        // 两者均可反查
        assert_eq!(mapper.lookup(1), Some("4294967297"));
        assert_eq!(mapper.lookup(2), Some("4294967298"));
    }

    #[test]
    fn id_006_message_id_lookup_failure() {
        let mapper = MessageIdMapper::new(100);
        assert_eq!(mapper.lookup(12345), None);
    }

    #[test]
    fn id_007_lru_eviction() {
        let mut mapper = MessageIdMapper::new(2);
        mapper.insert(1); // v11 1
        mapper.insert(2); // v11 2
        mapper.insert(3); // v11 3 → 淘汰 v11 1
        assert_eq!(mapper.lookup(1), None);
        assert_eq!(mapper.lookup(2), Some("2"));
        assert_eq!(mapper.lookup(3), Some("3"));
        // 容量恒定为 2
        assert_eq!(mapper.len(), 2);
        assert!(!mapper.is_empty());
    }
}
