//! S3 backend assembly and storage-error adaptation, without write-session orchestration.
//! S3 后端装配与存储错误适配，不编排写会话。
use tonic::Status;

#[cfg(feature = "sms-rustfs")]
use {
    super::config::{ContentStorage, ProjectFsConfig},
    crate::storage::content::upload::{S3UploadStore, UploadError},
    std::{sync::Arc, time::Duration},
    uuid::Uuid,
};

#[cfg(feature = "sms-rustfs")]
pub(super) async fn configured(
    config: &ProjectFsConfig,
) -> Result<Option<Arc<S3UploadStore>>, Status> {
    let ContentStorage::S3 {
        bucket,
        prefix,
        region,
        endpoint,
        allow_http,
    } = &config.storage
    else {
        return Ok(None);
    };
    if let Some(endpoint) = endpoint {
        let url = reqwest::Url::parse(endpoint)
            .map_err(|_| Status::invalid_argument("Invalid upload endpoint"))?;
        if !(url.scheme() == "https" || (*allow_http && url.scheme() == "http"))
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(Status::invalid_argument("Unsafe upload endpoint"));
        }
    }
    let sdk = aws_config::defaults(aws_config::BehaviorVersion::latest())
        .region(aws_sdk_s3::config::Region::new(region.clone()))
        .timeout_config(
            aws_config::timeout::TimeoutConfig::builder()
                .connect_timeout(Duration::from_secs(5))
                .operation_timeout(Duration::from_secs(config.close_timeout_secs))
                .build(),
        )
        .load()
        .await;
    let mut builder = aws_sdk_s3::config::Builder::from(&sdk).force_path_style(true);
    if let Some(endpoint) = endpoint {
        builder = builder.endpoint_url(endpoint);
    }
    Ok(Some(Arc::new(
        S3UploadStore::new(
            aws_sdk_s3::Client::from_conf(builder.build()),
            bucket,
            prefix,
            config.max_write_buffer_bytes as u64,
        )
        .map_err(upload_status)?,
    )))
}

pub(super) fn unsupported() -> Status {
    Status::failed_precondition("Direct writes require an S3 backend and sms-rustfs")
}

#[cfg(feature = "sms-rustfs")]
pub(super) fn parse_id(value: &str) -> Result<Uuid, Status> {
    Uuid::parse_str(value).map_err(|_| Status::invalid_argument("Invalid upload identity"))
}

/// Preserve RPC semantics at the application boundary, not in shared storage.
/// 在应用边界保留 RPC 语义，不让共享存储依赖 RPC。
#[cfg(feature = "sms-rustfs")]
pub(super) fn upload_status(error: UploadError) -> Status {
    let code = match &error {
        UploadError::InvalidInput(_) => tonic::Code::InvalidArgument,
        UploadError::TooLarge => tonic::Code::ResourceExhausted,
        UploadError::Unavailable(_) => tonic::Code::Unavailable,
        UploadError::NotFound => tonic::Code::NotFound,
        UploadError::Unverified => tonic::Code::FailedPrecondition,
        UploadError::Mismatch => tonic::Code::Aborted,
    };
    Status::new(code, error.to_string())
}

#[cfg(all(test, feature = "sms-rustfs"))]
#[path = "uploads_tests.rs"]
mod tests;
