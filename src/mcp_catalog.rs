//! Shared builtin capability metadata and creation defaults.
//! 共享内建能力元数据与创建默认值。

use std::collections::HashMap;

pub const CORE_ID: &str = "core";
pub const ENABLED: &str = "mcp.enabled";
pub const DEFAULT_IDS: &str = "mcp.default_enabled_server_ids";
pub const ALLOWED_IDS: &str = "mcp.allowed_server_ids";

/// Metadata only; execution remains in the Spearlet provider.
/// 仅描述元数据；执行仍由 Spearlet provider 承担。
pub struct BuiltinDescriptor {
    pub server_id: &'static str,
    pub display_name: &'static str,
    pub enabled_by_default: bool,
}

pub const CORE: BuiltinDescriptor = BuiltinDescriptor {
    server_id: CORE_ID,
    display_name: "Core Builtin",
    enabled_by_default: true,
};
pub const BUILTINS: &[BuiltinDescriptor] = &[CORE];

pub fn is_builtin(id: &str) -> bool {
    BUILTINS.iter().any(|provider| provider.server_id == id)
}

/// Materialize defaults only at task creation; explicit false and empty lists survive.
/// 仅在创建 Task 时物化默认值；保留显式 false 与空列表。
pub fn apply_creation_defaults(config: &mut HashMap<String, String>) {
    let defaults: Vec<_> = BUILTINS
        .iter()
        .filter(|provider| provider.enabled_by_default)
        .map(|provider| provider.server_id)
        .collect();
    config
        .entry(ENABLED.into())
        .or_insert_with(|| "true".into());
    let selected = config
        .entry(DEFAULT_IDS.into())
        .or_insert_with(|| serde_json::to_string(&defaults).expect("string list"))
        .clone();
    config.entry(ALLOWED_IDS.into()).or_insert(selected);
}
