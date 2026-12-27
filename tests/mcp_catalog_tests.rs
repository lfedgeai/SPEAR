//! Shared creation defaults preserve explicit task policy.
//! 共享创建默认值保留 Task 的显式策略。

use spear_next::mcp_catalog::{apply_creation_defaults, ALLOWED_IDS, DEFAULT_IDS, ENABLED};
use spear_next::spearlet::mcp::task_subset::{parse_task_config, task_default_session_params};
use std::collections::HashMap;

#[test]
fn creation_defaults_enable_only_core_and_are_idempotent() {
    let mut config = HashMap::new();
    apply_creation_defaults(&mut config);
    assert_eq!(
        config,
        HashMap::from([
            (ENABLED.into(), "true".into()),
            (DEFAULT_IDS.into(), "[\"core\"]".into()),
            (ALLOWED_IDS.into(), "[\"core\"]".into()),
        ])
    );
    let original = config.clone();
    apply_creation_defaults(&mut config);
    assert_eq!(config, original);
    let session = task_default_session_params(&parse_task_config(&config));
    assert!(session.enabled);
    assert_eq!(session.server_ids, vec!["core"]);
}

#[test]
fn explicit_disabled_empty_and_external_policies_are_not_overwritten() {
    // Config omission differs from an explicit empty list.
    // 配置缺省不同于显式空列表。
    for (enabled, selected, allowed, expected) in [
        ("false", "[\"core\"]", "[\"core\"]", vec![]),
        ("true", "[]", "[\"core\"]", vec![]),
        ("true", "[\"core\"]", "[]", vec![]),
        ("true", "[\"remote\"]", "[\"remote\"]", vec!["remote"]),
    ] {
        let mut config = HashMap::from([
            (ENABLED.into(), enabled.into()),
            (DEFAULT_IDS.into(), selected.into()),
            (ALLOWED_IDS.into(), allowed.into()),
        ]);
        let original = config.clone();
        apply_creation_defaults(&mut config);
        assert_eq!(config, original);
        assert_eq!(
            task_default_session_params(&parse_task_config(&config)).server_ids,
            expected
        );
    }
    // Reading an old task does not apply new-task defaults.
    // 读取旧 Task 时不应用新建默认值。
    assert!(!parse_task_config(&HashMap::new()).enabled);
}
