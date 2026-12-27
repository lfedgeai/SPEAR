//! Storage failures without application or protocol dependencies.
//! 不依赖应用领域或协议的存储错误。

/// KV failures retain their underlying cause; missing keys are `Ok(None)`.
/// KV 错误保留底层原因；键不存在通过 `Ok(None)` 表达。
#[derive(Debug, thiserror::Error)]
pub enum KvError {
    /// Invalid operation parameters / 无效操作参数。
    #[error("Invalid request: {0}")]
    InvalidArgument(String),
    /// Invalid backend configuration / 无效后端配置。
    #[error("Configuration error: {0}")]
    Configuration(String),
    /// An operation the backend cannot provide / 后端不支持的操作。
    #[error("Unsupported storage operation: {0}")]
    Unsupported(&'static str),
    /// Backend and worker failures, not record decoding failures.
    /// 后端与工作线程故障，不是记录解码失败。
    #[error("Storage error: {context}: {source}")]
    Backend {
        context: &'static str,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    /// Invalid persisted bytes or serialization failure / 持久字节无效或序列化失败。
    #[error("Serialization error: {context}: {source}")]
    Codec {
        context: &'static str,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

impl KvError {
    /// Attach backend context without discarding the error source.
    /// 附加后端上下文，不丢弃错误来源。
    pub fn backend(
        context: &'static str,
        source: impl std::error::Error + Send + Sync + 'static,
    ) -> Self {
        Self::Backend {
            context,
            source: Box::new(source),
        }
    }

    /// Attach codec context without formatting away the original cause.
    /// 附加编解码上下文，不将原始原因仅格式化为字符串。
    pub fn codec(
        context: &'static str,
        source: impl std::error::Error + Send + Sync + 'static,
    ) -> Self {
        Self::Codec {
            context,
            source: Box::new(source),
        }
    }
}
