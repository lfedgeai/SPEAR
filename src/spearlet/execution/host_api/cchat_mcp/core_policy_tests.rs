//! Task opt-out controls discovery, injection, and dispatch at the host boundary.
//! Task 退出开关在宿主边界控制发现、注入和执行。

use super::*;
use crate::spearlet::{
    execution::runtime::{ResourcePoolConfig, RuntimeConfig, RuntimeType},
    mcp::{policy::McpToolCallCatalog, task_subset::parse_task_config},
};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Arc};

fn host(disabled: bool) -> DefaultHostApi {
    DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: Default::default(),
        global_environment: Default::default(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    })
    .with_instance_id("agent-1".into())
    .with_task_policy(
        "task-1".into(),
        Arc::new(parse_task_config(&HashMap::from([(
            "mcp.disable_builtin_core".into(),
            disabled.to_string(),
        )]))),
    )
}

#[test]
fn core_discovery_and_injection_follow_task_policy_without_external_registry() {
    for disabled in [false, true] {
        let api = host(disabled);
        let fd = api.cchat_create();
        let discovery: Value =
            serde_json::from_slice(&api.cchat_ctl_get_available_mcp_servers(fd).unwrap()).unwrap();
        assert_eq!(
            discovery,
            json!({
                "registry_available":false, "task_policy_applied":true,
                "session_mcp_enabled":false, "servers":[],
                "builtin_core_tools_available":!disabled,
            })
        );
        let snapshot = api.cchat_snapshot(fd).unwrap();
        let mut client = ScopedMcpClient::new();
        let injected = api.block_on(api.cchat_inject_mcp_tools(&snapshot, &mut client));
        assert_eq!(injected.snapshot.tools.len(), if disabled { 0 } else { 5 });
        if !disabled {
            let names: Vec<_> = api
                .cchat_builtin_tools()
                .into_iter()
                .map(|t| t.tool_name)
                .collect();
            assert_eq!(
                names,
                [
                    "mailbox.get_state",
                    "mailbox.list_messages",
                    "mailbox.get_message",
                    "mailbox.mark_read",
                    "mailbox.send",
                ]
            );
        }
        assert_eq!(api.cchat_close(fd), 0);
    }
}

#[test]
fn core_opt_out_cannot_be_overridden_by_guest_or_stale_tool_catalog() {
    let api = host(true);
    let fd = api.cchat_create();
    for value in [json!(true), json!(false)] {
        assert_eq!(
            api.cchat_ctl_set_param(fd, "mcp.disable_builtin_core".into(), value),
            -libc::EACCES
        );
    }
    let snapshot = api.cchat_snapshot(fd).unwrap();
    let mut catalog = McpToolCallCatalog::default();
    catalog.insert(
        "known_core_alias".into(),
        "core".into(),
        "mailbox.get_state".into(),
    );
    let mut client = ScopedMcpClient::new();
    assert_eq!(
        api.block_on(api.cchat_exec_mcp_tool(
            &snapshot,
            &mut client,
            &catalog,
            "known_core_alias",
            "{}",
        )),
        Err("Builtin core MCP is disabled for this task".into())
    );
    assert!(api.cchat_builtin_tools().is_empty());
}

#[test]
fn core_default_does_not_create_tools_without_trusted_identity() {
    let mut api = host(false);
    api.instance_id = None;
    let fd = api.cchat_create();
    let discovery: Value =
        serde_json::from_slice(&api.cchat_ctl_get_available_mcp_servers(fd).unwrap()).unwrap();
    assert_eq!(discovery["builtin_core_tools_available"], false);
    assert!(api.cchat_builtin_tools().is_empty());
}
