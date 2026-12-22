//! OneBot v11 ID validation and explicit message-ID aliases.
//!
//! OneBot v11 uses int32 message IDs in ordinary message events/actions, but int64
//! message IDs in recall notice events. No mask/hash algorithm is prescribed by
//! the protocol. Production aliases must be allocated and persisted by the host
//! storage layer; this module only validates and records explicit aliases.

use std::collections::HashMap;
use std::fmt;

#[derive(Debug, PartialEq, Eq, Clone)]
pub enum IdError {
    NonNumeric,
    OutOfRange,
    AliasConflict,
}

impl fmt::Display for IdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IdError::NonNumeric => write!(f, "non-numeric id"),
            IdError::OutOfRange => write!(f, "id is out of range"),
            IdError::AliasConflict => write!(f, "message id alias is already assigned"),
        }
    }
}

impl std::error::Error for IdError {}

/// Project an internal positive decimal user/group/self ID into OneBot v11 int64.
pub fn project_id(internal: &str) -> Result<i64, IdError> {
    if internal.is_empty() || !internal.bytes().all(|b| b.is_ascii_digit()) {
        return Err(IdError::NonNumeric);
    }
    let value: i64 = internal.parse().map_err(|_| IdError::OutOfRange)?;
    if value <= 0 {
        return Err(IdError::OutOfRange);
    }
    Ok(value)
}

/// Validate a message ID as the int32 used by v11 message events and message APIs.
/// This does not apply to recall notice `message_id`, which is int64.
pub fn project_message_id(internal: &str) -> Result<i32, IdError> {
    if internal.is_empty() || !internal.bytes().all(|b| b.is_ascii_digit()) {
        return Err(IdError::NonNumeric);
    }
    let value: i64 = internal.parse().map_err(|_| IdError::OutOfRange)?;
    i32::try_from(value).map_err(|_| IdError::OutOfRange)
}

/// A process-local cache for aliases allocated by a durable store.
///
/// It never invents aliases, hashes IDs, evicts entries, or claims persistence.
/// The durable database is the source of truth and must hydrate this cache after
/// startup. `remember` rejects collisions instead of silently reassigning IDs.
#[derive(Debug, Default)]
pub struct MessageIdMapper {
    by_v11: HashMap<i32, String>,
    by_internal: HashMap<String, i32>,
}

impl MessageIdMapper {
    pub fn new() -> Self {
        Self::default()
    }

    /// Remember an alias explicitly allocated by the durable host store.
    pub fn remember(&mut self, internal_id: impl Into<String>, v11_id: i32) -> Result<(), IdError> {
        let internal_id = internal_id.into();
        if let Some(existing) = self.by_v11.get(&v11_id) {
            if existing != &internal_id {
                return Err(IdError::AliasConflict);
            }
        }
        if let Some(existing) = self.by_internal.get(&internal_id) {
            if *existing != v11_id {
                return Err(IdError::AliasConflict);
            }
        }
        self.by_v11.insert(v11_id, internal_id.clone());
        self.by_internal.insert(internal_id, v11_id);
        Ok(())
    }

    /// Resolve a v11 message/action int32 ID to the internal opaque ID.
    pub fn lookup_internal(&self, v11_id: i32) -> Option<&str> {
        self.by_v11.get(&v11_id).map(String::as_str)
    }

    /// Resolve an internal opaque ID to its persisted v11 int32 alias.
    pub fn lookup_v11(&self, internal_id: &str) -> Option<i32> {
        self.by_internal.get(internal_id).copied()
    }

    pub fn len(&self) -> usize {
        self.by_v11.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_v11.is_empty()
    }
}

/// Validate a recall-notice ID according to the v11 int64 field type.
pub fn project_recall_notice_message_id(value: &str) -> Result<i64, IdError> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(IdError::NonNumeric);
    }
    value.parse::<i64>().map_err(|_| IdError::OutOfRange)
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
    fn id_004_message_id_int32_boundary_validated_without_masking() {
        assert_eq!(project_message_id("2147483647"), Ok(i32::MAX));
        assert_eq!(project_message_id("2147483648"), Err(IdError::OutOfRange));
    }

    #[test]
    fn id_005_explicit_alias_collision_is_rejected() {
        let mut mapper = MessageIdMapper::new();
        mapper.remember("message/a", 17).unwrap();
        assert_eq!(
            mapper.remember("message/b", 17),
            Err(IdError::AliasConflict)
        );
        assert_eq!(mapper.lookup_internal(17), Some("message/a"));
    }

    #[test]
    fn id_006_message_id_alias_lookup_failure() {
        let mapper = MessageIdMapper::new();
        assert_eq!(mapper.lookup_internal(12345), None);
    }

    #[test]
    fn id_007_aliases_do_not_evict_or_claim_lru() {
        let mut mapper = MessageIdMapper::new();
        for i in 0..10_001 {
            mapper.remember(format!("message/{i}"), i).unwrap();
        }
        assert_eq!(mapper.lookup_internal(0), Some("message/0"));
        assert_eq!(mapper.len(), 10_001);
    }

    #[test]
    fn recall_notice_message_id_uses_int64() {
        assert_eq!(
            project_recall_notice_message_id("3000000000"),
            Ok(3_000_000_000)
        );
    }
}
