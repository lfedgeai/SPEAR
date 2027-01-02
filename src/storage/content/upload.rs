//! Immutable direct-upload capabilities, separate from filesystem publication.
//! 不可变直传能力，与文件系统元数据发布分离。
use aws_sdk_s3::{presigning::PresigningConfig, types::ChecksumMode, Client};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use std::{collections::BTreeMap, fmt, time::Duration};
use uuid::Uuid;

/// Storage failures remain transport-independent; callers map their public protocol.
/// 存储错误保持传输无关，由调用方映射为公开协议。
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum UploadError {
    #[error("{0}")]
    InvalidInput(&'static str),
    #[error("Upload exceeds complete file limit")]
    TooLarge,
    #[error("{0}")]
    Unavailable(&'static str),
    #[error("Uploaded content not found")]
    NotFound,
    #[error("Storage did not return a verified SHA-256")]
    Unverified,
    #[error("Uploaded content does not match the frozen specification")]
    Mismatch,
}

/// Frozen content specification; the checksum is SHA-256 bytes, never an ETag.
/// 冻结的内容规格；校验值是 SHA-256 字节，不接受 ETag。
#[derive(Clone, Debug)]
pub struct UploadSpec {
    size: u64,
    sha256: [u8; 32],
    content_type: String,
}

impl UploadSpec {
    pub fn new(size: u64, sha256: [u8; 32], content_type: &str) -> Result<Self, UploadError> {
        if content_type.is_empty()
            || content_type.len() > 256
            || http::HeaderValue::from_str(content_type).is_err()
        {
            return Err(UploadError::InvalidInput("Invalid upload content type"));
        }
        Ok(Self {
            size,
            sha256,
            content_type: content_type.into(),
        })
    }
}

/// A bearer capability; Debug deliberately excludes the URL and signed headers.
/// bearer 能力；Debug 有意隐藏 URL 与签名请求头。
#[derive(Clone, Serialize)]
pub struct UploadTicket {
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub expires_in_secs: u64,
}

impl fmt::Debug for UploadTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UploadTicket")
            .field("expires_in_secs", &self.expires_in_secs)
            .finish_non_exhaustive()
    }
}

/// Only signs PUT and verifies HEAD; OpenDAL continues to own reads and deletion.
/// 仅负责 PUT 签名与 HEAD 验证；读取和删除继续由 OpenDAL 负责。
pub struct S3UploadStore {
    client: Client,
    bucket: String,
    prefix: String,
    max_file_bytes: u64,
}

impl S3UploadStore {
    pub fn new(
        client: Client,
        bucket: &str,
        prefix: &str,
        max_file_bytes: u64,
    ) -> Result<Self, UploadError> {
        if bucket.trim().is_empty()
            || super::validate_key(prefix).is_err()
            || max_file_bytes == 0
            || max_file_bytes > i64::MAX as u64
        {
            return Err(UploadError::InvalidInput(
                "Invalid direct upload configuration",
            ));
        }
        Ok(Self {
            client,
            bucket: bucket.into(),
            prefix: prefix.into(),
            max_file_bytes,
        })
    }

    /// Call only after the write session and content protection are durable.
    /// 仅在写会话及内容保护已持久化后调用。
    pub async fn prepare(
        &self,
        project: Uuid,
        content: Uuid,
        spec: &UploadSpec,
        expires: Duration,
    ) -> Result<UploadTicket, UploadError> {
        self.validate(spec)?;
        if expires.is_zero() || expires > Duration::from_secs(120) || expires.subsec_nanos() != 0 {
            return Err(UploadError::InvalidInput(
                "Upload ticket lifetime must be 1..120 seconds",
            ));
        }
        let signing = PresigningConfig::expires_in(expires)
            .map_err(|_| UploadError::InvalidInput("Invalid upload ticket lifetime"))?;
        let request = self
            .client
            .put_object()
            .bucket(&self.bucket)
            .key(self.key(project, content))
            .if_none_match("*")
            .checksum_sha256(STANDARD.encode(spec.sha256))
            .content_type(&spec.content_type)
            // Browsers cannot set Content-Length; HEAD enforces the frozen length.
            // 浏览器不能设置 Content-Length；冻结长度由 HEAD 强制校验。
            .presigned(signing)
            .await
            .map_err(|_| UploadError::Unavailable("Cannot sign content upload"))?;
        let headers = request
            .headers()
            .filter(|(name, _)| !name.eq_ignore_ascii_case("host"))
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        Ok(UploadTicket {
            url: request.uri().into(),
            headers,
            expires_in_secs: expires.as_secs(),
        })
    }

    /// Missing backend checksums fail closed; user metadata is not evidence.
    /// 后端缺少校验值时拒绝发布；用户自填 metadata 不能作为证据。
    pub async fn verify(
        &self,
        project: Uuid,
        content: Uuid,
        spec: &UploadSpec,
    ) -> Result<(), UploadError> {
        self.validate(spec)?;
        let object = self
            .client
            .head_object()
            .bucket(&self.bucket)
            .key(self.key(project, content))
            .checksum_mode(ChecksumMode::Enabled)
            .send()
            .await
            .map_err(|error| {
                if error
                    .as_service_error()
                    .is_some_and(|error| error.is_not_found())
                {
                    UploadError::NotFound
                } else {
                    UploadError::Unavailable("Cannot verify uploaded content")
                }
            })?;
        verify_metadata(
            spec,
            object.content_length(),
            object.checksum_sha256(),
            object.content_type(),
        )
    }

    fn validate(&self, spec: &UploadSpec) -> Result<(), UploadError> {
        if spec.size > self.max_file_bytes {
            return Err(UploadError::TooLarge);
        }
        Ok(())
    }

    fn key(&self, project: Uuid, content: Uuid) -> String {
        format!("{}/{project}/content/{content}", self.prefix)
    }
}

fn verify_metadata(
    spec: &UploadSpec,
    length: Option<i64>,
    checksum: Option<&str>,
    content_type: Option<&str>,
) -> Result<(), UploadError> {
    let checksum = checksum.ok_or(UploadError::Unverified)?;
    if length != i64::try_from(spec.size).ok()
        || checksum != STANDARD.encode(spec.sha256)
        || content_type != Some(spec.content_type.as_str())
    {
        return Err(UploadError::Mismatch);
    }
    Ok(())
}

#[cfg(test)]
#[path = "upload_tests.rs"]
mod tests;
