//! Handle-based ProjectFS tools; models cannot select identity / 句柄式 ProjectFS 工具；模型不可选择身份。
use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

use super::provider::BuiltinToolContext;
use crate::proto::sms::FsOpenMode;
use crate::spearlet::{
    config::SpearletConfig,
    task_files::{ProjectFilesRuntime, TaskFilesClient},
};

#[derive(Debug, Clone)]
pub struct FilesBuiltinDomain {
    config: Option<SpearletConfig>,
    runtime: Arc<ProjectFilesRuntime>,
}

impl FilesBuiltinDomain {
    pub fn new(config: Option<SpearletConfig>, runtime: Arc<ProjectFilesRuntime>) -> Self {
        Self { config, runtime }
    }

    pub fn tools(&self, ctx: &BuiltinToolContext) -> Vec<Value> {
        if ctx.task_id.as_deref().unwrap_or("").trim().is_empty()
            || ctx.execution_id.as_deref().unwrap_or("").trim().is_empty()
        {
            return Vec::new();
        }
        vec![
            tool("list", "List one directory rooted at /. / 列出根为 / 的一个目录。",
                json!({"path":{"type":"string"},"after_name":{"type":"string"},"limit":{"type":"integer","minimum":1,"maximum":64}}), &["path"]),
            tool("stat", "Inspect a file or directory. / 查看文件或目录。",
                json!({"path":{"type":"string"}}), &["path"]),
            tool("mkdir", "Create a directory. / 创建目录。",
                json!({"path":{"type":"string"}}), &["path"]),
            tool("move", "Move without overwriting. / 移动且不覆盖。",
                json!({"path":{"type":"string"},"destination":{"type":"string"}}), &["path","destination"]),
            tool("remove", "Delete a file or empty directory. / 删除文件或空目录。",
                json!({"path":{"type":"string"}}), &["path"]),
            tool("open", "Open a pinned read or buffered write handle; only close saves writes. / 打开固定版本读句柄或缓冲写句柄；仅 close 保存写入。",
                json!({"path":{"type":"string"},"mode":{"enum":["read","create","replace","append"]},"expected_revision":{"type":"integer","minimum":0},"expected_content_revision":{"type":"integer","minimum":0}}), &["path","mode"]),
            tool("read", "Read up to 8192 bytes from an open read handle. / 从已打开读句柄读取最多 8192 字节。",
                json!({"handle_id":{"type":"string"},"offset":{"type":"integer","minimum":0},"length":{"type":"integer","minimum":0,"maximum":8192}}), &["handle_id"]),
            tool("write", "Buffer up to 8192 bytes; retry identical bytes at the same offset. / 缓冲最多 8192 字节；重试须使用同一偏移与字节。",
                json!({"handle_id":{"type":"string"},"offset":{"type":"integer","minimum":0},"encoding":{"enum":["utf8","base64"]},"content":{"type":"string","maxLength":10924}}), &["handle_id","offset","encoding","content"]),
            tool("close", "Save buffered writes. If unconfirmed, retry this handle, never reopen/replay append. / 保存缓冲写入；未确认时重试同一句柄，禁止重新打开并重放 append。",
                json!({"handle_id":{"type":"string"}}), &["handle_id"]),
            tool("abort", "Release without saving; cannot undo a published close. / 释放但不保存；不能撤销已发布的 close。",
                json!({"handle_id":{"type":"string"}}), &["handle_id"]),
        ]
    }

    pub async fn call_tool(
        &self,
        ctx: BuiltinToolContext,
        tool: &str,
        arguments: &str,
    ) -> Result<Value, String> {
        let client = TaskFilesClient::new(
            self.config.as_ref(),
            ctx.task_id.as_deref(),
            ctx.execution_id.as_deref(),
            self.runtime.clone(),
        )
        .map_err(|error| error.to_string())?;
        match tool {
            "files.list" => {
                let args: ListArgs = decode(arguments)?;
                if args.limit > 64 {
                    return Err("limit must not exceed 64".into());
                }
                serde_json::to_value(
                    client
                        .list(&args.path, &args.after_name, args.limit)
                        .await
                        .map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())
            }
            "files.stat" | "files.mkdir" | "files.remove" => {
                let args: StatArgs = decode(arguments)?;
                match tool {
                    "files.stat" => value(client.stat(&args.path).await),
                    "files.mkdir" => value(client.mkdir(&args.path).await),
                    _ => value(client.remove(&args.path).await),
                }
            }
            "files.move" => {
                let args: MoveArgs = decode(arguments)?;
                value(client.move_entry(&args.path, &args.destination).await)
            }
            "files.open" => {
                let args: OpenArgs = decode(arguments)?;
                let mode = match args.mode.as_str() {
                    "read" => FsOpenMode::Read,
                    "create" => FsOpenMode::Create,
                    "replace" => FsOpenMode::Replace,
                    "append" => FsOpenMode::Append,
                    _ => return Err("Invalid open mode".into()),
                };
                // Read and write versions are explicit contracts, never aliases.
                // 读写版本是显式契约，绝不互为兼容别名。
                let expected = if mode == FsOpenMode::Read {
                    if args.expected_content_revision.is_some() {
                        return Err("Read requires expected_revision".into());
                    }
                    args.expected_revision
                } else {
                    if args.expected_revision.is_some() {
                        return Err("Write requires expected_content_revision".into());
                    }
                    args.expected_content_revision
                };
                value(client.open(&args.path, mode, expected).await)
            }
            "files.read" => {
                let args: ReadArgs = decode(arguments)?;
                let length = args.length.unwrap_or(4096);
                if length > 8192 {
                    return Err("length must not exceed 8192".to_string());
                }
                let result = client
                    .read(&args.handle_id, args.offset, length)
                    .await
                    .map_err(|e| e.to_string())?;
                let (encoding, content) = match String::from_utf8(result.data.clone()) {
                    Ok(text) => ("utf8", text),
                    Err(_) => (
                        "base64",
                        base64::engine::general_purpose::STANDARD.encode(&result.data),
                    ),
                };
                Ok(json!({"encoding":encoding,"content":content,
                    "bytes_read":result.data.len(),"next_offset":args.offset + result.data.len() as u64}))
            }
            "files.write" => {
                let args: WriteArgs = decode(arguments)?;
                // Bound decoding before allocation, then check decoded bytes / 分配前限制解码输入，再校验解码后的字节数。
                if args.content.len() > 10924 {
                    return Err("content exceeds the transfer limit".into());
                }
                let data = match args.encoding.as_str() {
                    "utf8" => args.content.into_bytes(),
                    "base64" => base64::engine::general_purpose::STANDARD
                        .decode(&args.content)
                        .map_err(|_| "Invalid base64 content")?,
                    _ => return Err("Invalid content encoding".into()),
                };
                if data.len() > 8192 {
                    return Err("content exceeds the transfer limit".into());
                }
                value(client.write(&args.handle_id, args.offset, data).await)
            }
            "files.close" | "files.abort" => {
                let args: HandleArgs = decode(arguments)?;
                if tool == "files.abort" {
                    return value(client.abort(&args.handle_id).await);
                }
                let settings = client.settings().await.map_err(|e| e.to_string())?;
                match client
                    .close(&args.handle_id, settings.close_timeout_secs)
                    .await
                {
                    Ok(entry) => value(Ok(entry)),
                    Err(error) => Ok(
                        json!({"status":"close_unconfirmed","handle_id":args.handle_id,
                        "error":error.to_string(),"instruction":"Retry files.close with this handle_id; do not reopen or replay writes."}),
                    ),
                }
            }
            _ => Err(format!("unknown file tool: {tool}")),
        }
    }
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({"name":format!("files.{name}"),"description":description,
        "inputSchema":{"type":"object","additionalProperties":false,"properties":properties,"required":required}})
}

fn value<T: serde::Serialize>(result: Result<T, tonic::Status>) -> Result<Value, String> {
    serde_json::to_value(result.map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

fn decode<T: for<'de> Deserialize<'de>>(value: &str) -> Result<T, String> {
    // Permit escaped binary/text payloads without unbounded JSON allocations.
    // 允许转义后的二进制/文本载荷，同时限制 JSON 分配大小。
    if value.len() > 65536 {
        return Err("File arguments exceed 65536 bytes".into());
    }
    serde_json::from_str(if value.trim().is_empty() { "{}" } else { value })
        .map_err(|_| "Invalid file arguments".to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    path: String,
    #[serde(default)]
    after_name: String,
    #[serde(default)]
    limit: u32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatArgs {
    path: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    handle_id: String,
    #[serde(default)]
    offset: u64,
    length: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenArgs {
    path: String,
    mode: String,
    expected_revision: Option<u64>,
    expected_content_revision: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveArgs {
    path: String,
    destination: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HandleArgs {
    handle_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteArgs {
    handle_id: String,
    offset: u64,
    encoding: String,
    content: String,
}
