//! Shared immutable content access, separate from domain metadata.
//! 共享不可变内容访问，与领域元数据分离。
use bytes::{Bytes, BytesMut};
use futures::TryStreamExt;
use opendal::{services, Error, ErrorKind, Lister, Operator};
use std::{path::PathBuf, time::Duration};

#[cfg(test)]
mod tests;

// Direct upload uses the existing SDK only for signing and verified metadata.
// 直传仅使用现有 SDK 签名并读取经过验证的元数据。
#[cfg(feature = "sms-rustfs")]
pub mod upload;

/// Backend settings only; callers own bucket and namespace isolation.
/// 仅包含后端配置；调用方负责 bucket 与命名空间隔离。
pub struct S3ContentConfig<'a> {
    pub bucket: &'a str,
    pub prefix: &'a str,
    pub region: &'a str,
    pub endpoint: Option<&'a str>,
    pub allow_http: bool,
}

/// Objects-specific authentication and transport settings / Objects 专用认证与传输配置。
pub struct S3ContentOptions<'a> {
    pub access_key: &'a str,
    pub secret_key: &'a str,
    pub path_style: bool,
    pub connect_timeout: Duration,
    pub operation_timeout: Duration,
}

#[derive(Clone)]
pub struct ContentStore {
    operator: Operator,
    local_root: Option<PathBuf>,
}

impl ContentStore {
    pub async fn local(root: &str) -> opendal::Result<Self> {
        tokio::fs::create_dir_all(root).await.map_err(io_error)?;
        let root = tokio::fs::canonicalize(root).await.map_err(io_error)?;
        let staging = root.join(".staging");
        let backend = services::Fs::default()
            .root(&root.to_string_lossy())
            .atomic_write_dir(&staging.to_string_lossy());
        Ok(Self {
            operator: Operator::new(backend)?.finish(),
            local_root: Some(root),
        })
    }

    pub fn s3(config: S3ContentConfig<'_>) -> opendal::Result<Self> {
        Self::s3_with_options(
            config,
            S3ContentOptions {
                access_key: "",
                secret_key: "",
                path_style: true,
                connect_timeout: Duration::from_secs(30),
                operation_timeout: Duration::from_secs(30),
            },
        )
    }

    pub fn s3_with_options(
        config: S3ContentConfig<'_>,
        options: S3ContentOptions<'_>,
    ) -> opendal::Result<Self> {
        if config
            .endpoint
            .is_some_and(|url| url.starts_with("http://"))
            && !config.allow_http
        {
            return Err(Error::new(
                ErrorKind::ConfigInvalid,
                "HTTP content endpoint is disabled",
            ));
        }
        let mut backend = services::S3::default()
            .bucket(config.bucket)
            .root(config.prefix)
            .region(config.region);
        if let Some(endpoint) = config.endpoint {
            backend = backend.endpoint(endpoint);
        }
        if options.access_key.is_empty() != options.secret_key.is_empty() {
            return Err(Error::new(
                ErrorKind::ConfigInvalid,
                "S3 credentials must be configured together",
            ));
        }
        if !options.access_key.is_empty() {
            backend = backend
                .access_key_id(options.access_key)
                .secret_access_key(options.secret_key);
        }
        if !options.path_style {
            backend = backend.enable_virtual_host_style();
        }
        let client = opendal::raw::HttpClient::with(
            reqwest_opendal::Client::builder()
                .connect_timeout(options.connect_timeout)
                .build()
                .map_err(|e| {
                    Error::new(ErrorKind::ConfigInvalid, "Invalid S3 HTTP client").set_source(e)
                })?,
        );
        Ok(Self {
            operator: Operator::new(backend)?
                .layer(opendal::layers::HttpClientLayer::new(
                    opendal::raw::HttpClient::with(StrictRangeClient(client)),
                ))
                .layer(opendal::layers::TimeoutLayer::new().with_timeout(options.operation_timeout))
                .layer(opendal::layers::ConcurrentLimitLayer::new(32))
                .finish(),
            local_root: None,
        })
    }

    /// Full-object callers provide a trusted, bounded metadata length.
    /// 全对象读取的调用者提供经过校验且有界的元数据长度。
    pub async fn read_all(&self, key: &str, size: u64) -> opendal::Result<Vec<u8>> {
        validate_key(key)?;
        let capacity = usize::try_from(size)
            .map_err(|_| Error::new(ErrorKind::Unexpected, "Content size exceeds address space"))?;
        let mut result = Vec::new();
        result.try_reserve_exact(capacity).map_err(|e| {
            Error::new(ErrorKind::Unexpected, "Content allocation failed").set_source(e)
        })?;
        while (result.len() as u64) < size {
            let offset = result.len() as u64;
            let chunk = self
                .read(key, offset, (size - offset).min(1024 * 1024))
                .await?;
            result.extend_from_slice(&chunk);
        }
        Ok(result)
    }

    pub async fn size(&self, key: &str) -> opendal::Result<u64> {
        validate_key(key)?;
        Ok(self.operator.stat(key).await?.content_length())
    }

    /// Return only after local bytes and directory entries are durable.
    /// 仅在本地字节与目录项持久化后返回。
    pub async fn put(&self, key: &str, bytes: Bytes) -> opendal::Result<()> {
        validate_key(key)?;
        self.operator.write(key, bytes).await?;
        if let Some(root) = &self.local_root {
            let file = root.join(key);
            tokio::task::spawn_blocking(move || {
                std::fs::File::open(&file)?.sync_all()?;
                let mut parent = file.parent();
                while let Some(path) = parent {
                    std::fs::File::open(path)?.sync_all()?;
                    parent = path.parent();
                }
                Ok::<_, std::io::Error>(())
            })
            .await
            .map_err(|error| {
                Error::new(ErrorKind::Unexpected, "Content sync task failed").set_source(error)
            })?
            .map_err(io_error)?;
        }
        Ok(())
    }

    /// Read an exact bounded range, never a full download followed by slicing.
    /// 精确读取有界范围，不先完整下载再切片。
    pub async fn read(&self, key: &str, offset: u64, length: u64) -> opendal::Result<Bytes> {
        validate_key(key)?;
        let end = offset
            .checked_add(length)
            .ok_or_else(|| Error::new(ErrorKind::RangeNotSatisfied, "Content range overflow"))?;
        if length > 16 * 1024 * 1024 {
            return Err(Error::new(
                ErrorKind::RangeNotSatisfied,
                "Content read exceeds 16 MiB",
            ));
        }
        if length == 0 {
            return Ok(Bytes::new());
        }
        let reader = self.operator.reader(key).await?;
        let mut stream = reader.into_bytes_stream(offset..end).await?;
        let mut bytes = BytesMut::with_capacity(length as usize);
        while let Some(chunk) = stream.try_next().await.map_err(io_error)? {
            if chunk.len() > length as usize - bytes.len() {
                return Err(Error::new(
                    ErrorKind::Unexpected,
                    "Content range response is oversized",
                ));
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.len() != length as usize {
            return Err(Error::new(
                ErrorKind::Unexpected,
                "Content range response is incomplete",
            ));
        }
        Ok(bytes.freeze())
    }

    pub async fn delete(&self, key: &str) -> opendal::Result<()> {
        validate_key(key)?;
        self.operator.delete(key).await
    }

    /// A lazy lister bounds each backend page instead of collecting the namespace.
    /// 惰性枚举限制每个后端页，不收集整个命名空间。
    pub async fn list(&self, prefix: &str) -> opendal::Result<Lister> {
        if !prefix.is_empty() {
            validate_key(prefix.trim_end_matches('/'))?;
        }
        self.operator
            .lister_with(prefix)
            .recursive(true)
            .limit(256)
            .await
    }
}

fn validate_key(key: &str) -> opendal::Result<()> {
    if key.is_empty()
        || key
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || key.contains('\\')
        || key.contains('\0')
    {
        return Err(Error::new(ErrorKind::Unexpected, "Invalid content key"));
    }
    Ok(())
}

fn io_error(error: std::io::Error) -> Error {
    let kind = if error.kind() == std::io::ErrorKind::NotFound {
        ErrorKind::NotFound
    } else {
        ErrorKind::Unexpected
    };
    Error::new(kind, "Content I/O operation failed").set_source(error)
}

/// Reject servers that ignore Range before consuming their response body.
/// 在消费响应体前拒绝忽略 Range 的服务器。
#[derive(Default)]
struct StrictRangeClient(opendal::raw::HttpClient);

impl opendal::raw::HttpFetch for StrictRangeClient {
    async fn fetch(
        &self,
        request: http::Request<opendal::Buffer>,
    ) -> opendal::Result<http::Response<opendal::raw::HttpBody>> {
        let range = request
            .headers()
            .get(http::header::RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("bytes="))
            .and_then(|value| value.split_once('-'))
            .and_then(|(start, end)| Some((start.parse::<u64>().ok()?, end.parse::<u64>().ok()?)));
        let response = self.0.fetch(request).await?;
        if let Some((start, end)) = range.filter(|_| response.status().is_success()) {
            let expected = end.checked_sub(start).and_then(|n| n.checked_add(1));
            let size = response
                .headers()
                .get(http::header::CONTENT_LENGTH)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<u64>().ok());
            let actual = response
                .headers()
                .get(http::header::CONTENT_RANGE)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.strip_prefix("bytes "))
                .and_then(|value| value.split_once('/'));
            let valid = actual.is_some_and(|(bounds, total)| {
                bounds == format!("{start}-{end}")
                    && total.parse::<u64>().is_ok_and(|total| total > end)
            });
            if response.status() != http::StatusCode::PARTIAL_CONTENT || !valid || size != expected
            {
                return Err(Error::new(
                    ErrorKind::Unexpected,
                    "Invalid S3 range response",
                ));
            }
        }
        Ok(response)
    }
}
