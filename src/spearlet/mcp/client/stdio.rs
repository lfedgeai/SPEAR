use std::process::Stdio;

use rmcp::{
    model::CallToolRequestParam,
    service::ServiceExt,
    transport::{ConfigureCommandExt, TokioChildProcess},
};
use tokio::process::Command;

use crate::proto::sms::McpServerRecord;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ResolvedStdioConfig {
    command: String,
    args: Vec<String>,
    cwd: Option<String>,
    pub(super) env: Vec<(String, String)>,
}

impl ResolvedStdioConfig {
    pub(super) fn from_record(record: &McpServerRecord) -> Result<Self, String> {
        let stdio = record
            .stdio
            .as_ref()
            .ok_or_else(|| format!("mcp server {}: missing stdio config", record.server_id))?;
        let env = super::resolve_string_map(&stdio.env, "env")
            .map_err(|e| format!("mcp server {}: {}", record.server_id, e))?;

        Ok(Self {
            command: stdio.command.clone(),
            args: stdio.args.clone(),
            cwd: (!stdio.cwd.trim().is_empty()).then(|| stdio.cwd.clone()),
            env,
        })
    }
}

// Each stdio call gets a fresh child process today, so the adapter preserves the existing
// lifecycle semantics while moving the transport-specific code out of the dispatcher.
// 当前 stdio 调用仍保持“一次请求一个子进程”的语义，只是把 transport 细节从 dispatcher 中抽离出来。
pub(super) async fn list_tools(
    config: &ResolvedStdioConfig,
) -> Result<Vec<serde_json::Value>, String> {
    let cmd = Command::new(&config.command).configure(|command| {
        for arg in config.args.iter() {
            command.arg(arg);
        }
        if let Some(cwd) = config.cwd.as_ref() {
            command.current_dir(cwd);
        }
        for (key, value) in config.env.iter() {
            command.env(key, value);
        }
        command.stderr(Stdio::null());
    });

    let peer =
        ().serve(TokioChildProcess::new(cmd).map_err(|e| format!("spawn failed: {}", e))?)
            .await
            .map_err(|e| format!("connect failed: {}", e))?;

    let tools = peer
        .list_tools(Default::default())
        .await
        .map_err(|e| format!("list_tools failed: {}", e))?;

    let _ = peer.cancel().await;

    let value = serde_json::to_value(tools).map_err(|e| e.to_string())?;
    Ok(match value {
        serde_json::Value::Array(items) => items,
        serde_json::Value::Object(map) => map
            .get("tools")
            .and_then(|items| items.as_array())
            .cloned()
            .unwrap_or_default(),
        _ => Vec::new(),
    })
}

pub(super) async fn call_tool(
    config: &ResolvedStdioConfig,
    tool_name: &str,
    args_json: &str,
) -> Result<serde_json::Value, String> {
    let cmd = Command::new(&config.command).configure(|command| {
        for arg in config.args.iter() {
            command.arg(arg);
        }
        if let Some(cwd) = config.cwd.as_ref() {
            command.current_dir(cwd);
        }
        for (key, value) in config.env.iter() {
            command.env(key, value);
        }
        command.stderr(Stdio::null());
    });

    let peer =
        ().serve(TokioChildProcess::new(cmd).map_err(|e| format!("spawn failed: {}", e))?)
            .await
            .map_err(|e| format!("connect failed: {}", e))?;

    let args_val =
        serde_json::from_str::<serde_json::Value>(args_json).unwrap_or(serde_json::Value::Null);
    let args_obj = args_val.as_object().cloned();

    let output = peer
        .call_tool(CallToolRequestParam {
            name: tool_name.to_string().into(),
            arguments: args_obj,
        })
        .await
        .map_err(|e| format!("call_tool failed: {}", e))?;

    let _ = peer.cancel().await;
    serde_json::to_value(output).map_err(|e| e.to_string())
}
