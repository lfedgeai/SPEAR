//! Serialization and key helpers / 序列化及键辅助函数。
use super::*;
// Explicitly import serde traits to avoid namespace conflicts
// 明确导入 serde trait 以避免命名空间冲突
use serde::{Deserialize, Serialize};

/// Serialize a value to bytes / 将值序列化为字节
pub fn serialize<T: Serialize>(value: &T) -> Result<KvValue, KvError> {
    serde_json::to_vec(value).map_err(|e| KvError::codec("Failed to serialize value", e))
}

/// Deserialize bytes to a value / 将字节反序列化为值
pub fn deserialize<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T, KvError> {
    serde_json::from_slice(bytes).map_err(|e| KvError::codec("Failed to deserialize value", e))
}

/// Generate key for node info / 生成节点信息的键
pub fn node_key(uuid: &Uuid) -> KvKey {
    format!("node:{}", uuid)
}

/// Generate key for node resource / 生成节点资源的键
pub fn resource_key(uuid: &Uuid) -> KvKey {
    format!("resource:{}", uuid)
}

/// Generate key prefix for nodes / 生成节点的键前缀
pub fn node_prefix() -> &'static str {
    "node:"
}

/// Generate key prefix for resources / 生成资源的键前缀
pub fn resource_prefix() -> &'static str {
    "resource:"
}

/// Extract UUID from node key / 从节点键中提取UUID
pub fn extract_uuid_from_node_key(key: &str) -> Result<Uuid, KvError> {
    if let Some(uuid_str) = key.strip_prefix("node:") {
        Uuid::parse_str(uuid_str).map_err(|e| KvError::codec("Invalid UUID in node key", e))
    } else {
        Err(KvError::InvalidArgument("Invalid node key format".into()))
    }
}

/// Extract UUID from resource key / 从资源键中提取UUID
pub fn extract_uuid_from_resource_key(key: &str) -> Result<Uuid, KvError> {
    if let Some(uuid_str) = key.strip_prefix("resource:") {
        Uuid::parse_str(uuid_str).map_err(|e| KvError::codec("Invalid UUID in resource key", e))
    } else {
        Err(KvError::InvalidArgument(
            "Invalid resource key format".into(),
        ))
    }
}
