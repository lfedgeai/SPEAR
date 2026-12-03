use std::collections::HashMap;

/// A structured log line written into an execution archive.
/// 写入 execution archive 的结构化日志行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveLogLine {
    /// Event timestamp in milliseconds since Unix epoch. / Unix epoch 毫秒时间戳。
    pub ts_ms: Option<u64>,
    /// Logical stream name such as `system`, `stdout`, or `wasm`. / 逻辑日志流名称，例如 `system`、`stdout` 或 `wasm`。
    pub stream: Option<String>,
    /// Log severity level. / 日志级别。
    pub level: Option<String>,
    /// Human-readable message payload. / 面向人的消息正文。
    pub message: String,
}

/// A binary or structured artifact attached to an execution archive.
/// 挂到 execution archive 上的二进制或结构化产物。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveArtifact {
    /// Relative artifact path inside the execution archive. / execution archive 内的相对产物路径。
    pub path: String,
    /// MIME type of the artifact if known. / 如果已知则记录 MIME 类型。
    pub content_type: Option<String>,
    /// Optional content encoding such as `gzip`. / 可选内容编码，例如 `gzip`。
    pub content_encoding: Option<String>,
    /// Artifact-scoped metadata. / 产物级元数据。
    pub metadata: HashMap<String, String>,
    /// Raw artifact body. / 原始产物内容。
    pub body: Vec<u8>,
}

/// Archive append acknowledgement returned by the concrete backend.
/// 具体后端返回的 archive 追加确认结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveAppendResult {
    /// Last acknowledged sequence number. / 最后确认的序号。
    pub acked_seq: u64,
    /// Next sequence number the caller should use. / 调用方下一次应使用的序号。
    pub next_seq: u64,
    /// Whether the backend truncated stored data. / 后端是否发生截断。
    pub truncated: bool,
    /// Number of accepted lines in this append call. / 本次追加成功接收的日志行数。
    pub accepted: u64,
}

/// Execution archive persistence errors.
/// execution archive 持久化错误。
#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    /// Backend is temporarily unavailable or returned a runtime failure.
    /// 后端暂时不可用或返回运行时失败。
    #[error("archive backend unavailable: {message}")]
    Unavailable { message: String },

    /// Requested capability is intentionally not implemented by this backend.
    /// 当前后端有意未实现该能力。
    #[error("archive operation not supported: {operation}")]
    NotSupported { operation: String },

    /// IO failure from a local or remote archive backend.
    /// 本地或远端 archive backend 产生的 IO 失败。
    #[error("archive io error: {0}")]
    Io(#[from] std::io::Error),

    /// Serialization or codec failure while preparing archive payloads.
    /// 在准备 archive 载荷时发生序列化或编解码失败。
    #[error("archive serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

impl From<ArchiveError> for super::ExecutionError {
    fn from(value: ArchiveError) -> Self {
        match value {
            ArchiveError::Unavailable { message } => Self::RuntimeError { message },
            ArchiveError::NotSupported { operation } => Self::NotSupported { operation },
            ArchiveError::Io(error) => Self::Io(error),
            ArchiveError::Serialization(error) => Self::Serialization(error),
        }
    }
}

/// Unified writer for execution-scoped logs and artifacts.
/// 面向 execution 作用域日志与产物的统一写入接口。
#[async_trait::async_trait]
pub trait ExecutionArchiveWriter: Send + Sync + std::fmt::Debug {
    /// Append ordered log lines for one execution.
    /// 为单个 execution 追加有序日志行。
    async fn append_logs(
        &self,
        execution_id: &str,
        next_seq: u64,
        lines: Vec<ArchiveLogLine>,
    ) -> Result<ArchiveAppendResult, ArchiveError>;

    /// Persist one execution-scoped artifact.
    /// 持久化一个 execution 作用域的产物。
    async fn put_artifact(
        &self,
        execution_id: &str,
        artifact: ArchiveArtifact,
    ) -> Result<(), ArchiveError>;

    /// Finalize one execution archive so later readers can treat it as complete.
    /// 结束一个 execution archive，使读取方能够将其视为已完成。
    async fn finalize(&self, execution_id: &str) -> Result<(), ArchiveError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_error_maps_to_execution_error() {
        let error = super::super::ExecutionError::from(ArchiveError::NotSupported {
            operation: "put_artifact".to_string(),
        });
        match error {
            super::super::ExecutionError::NotSupported { operation } => {
                assert_eq!(operation, "put_artifact");
            }
            other => panic!("unexpected error mapping: {other:?}"),
        }
    }
}
