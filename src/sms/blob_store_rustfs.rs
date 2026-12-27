//! RustFS construction; AWS handles bucket provisioning only, OpenDAL handles content.
//! RustFS 构造；AWS 仅负责建桶，OpenDAL 负责内容访问。
use crate::sms::blob_store::{BlobStoreError, BlobStoreStatus, KvBlobStore, SharedBlobStore};
use crate::sms::config::RustfsObjectStorageConfig;
use crate::sms::object_consumers::ObjectConsumerRepository;
use crate::storage::content::{ContentStore, S3ContentConfig, S3ContentOptions};
use aws_config::timeout::TimeoutConfig;
use aws_config::BehaviorVersion;
use aws_sdk_s3::config::{Builder as S3ConfigBuilder, Credentials, Region};
use aws_sdk_s3::error::ProvideErrorMetadata;
use aws_sdk_s3::operation::create_bucket::CreateBucketError;
use aws_sdk_s3::operation::head_bucket::HeadBucketError;
use std::sync::Arc;
use std::time::Duration;

pub async fn rustfs_blob_store(
    config: &RustfsObjectStorageConfig,
    consumers: Arc<ObjectConsumerRepository>,
    max_upload_bytes: u64,
) -> anyhow::Result<SharedBlobStore> {
    let prefix = config.root.trim().trim_matches('/');
    anyhow::ensure!(
        prefix.is_empty()
            || prefix
                .split('/')
                .all(|s| !s.is_empty() && s != "." && s != "..")
                && !prefix.contains(['\\', '\0']),
        "Invalid Objects namespace"
    );
    let provisioner = AwsRustfsObjectClient::from_config(config).await?;
    provisioner
        .ensure_bucket(config.create_bucket_if_missing)
        .await?;
    let content = ContentStore::s3_with_options(
        S3ContentConfig {
            bucket: config.bucket.trim(),
            prefix,
            region: config.region.trim(),
            endpoint: Some(config.endpoint.trim()),
            allow_http: true,
        },
        S3ContentOptions {
            access_key: config.access_key.trim(),
            secret_key: config.secret_key.trim(),
            path_style: config.path_style,
            connect_timeout: Duration::from_millis(config.connect_timeout_ms),
            operation_timeout: Duration::from_millis(
                config.read_timeout_ms.max(config.write_timeout_ms),
            ),
        },
    )?;
    Ok(Arc::new(
        KvBlobStore::open(
            content,
            consumers,
            "blobs/".into(),
            BlobStoreStatus {
                backend: "rustfs-blobstore".into(),
                healthy: true,
                message: format!("OpenDAL RustFS bucket={} root={prefix}", config.bucket),
            },
            max_upload_bytes,
        )
        .await?,
    ))
}

/// AWS SDK based S3-compatible RustFS object client.
/// 基于 AWS SDK 的 S3-compatible RustFS 对象 client。
#[derive(Debug, Clone)]
struct AwsRustfsObjectClient {
    bucket: String,
    client: aws_sdk_s3::Client,
}

impl AwsRustfsObjectClient {
    /// Build the AWS SDK client used to talk to RustFS.
    /// 构建用于访问 RustFS 的 AWS SDK client。
    async fn from_config(config: &RustfsObjectStorageConfig) -> anyhow::Result<Self> {
        anyhow::ensure!(
            !config.endpoint.trim().is_empty(),
            "object_storage.rustfs.endpoint must not be empty"
        );
        anyhow::ensure!(
            !config.bucket.trim().is_empty(),
            "object_storage.rustfs.bucket must not be empty"
        );

        let timeout_config = TimeoutConfig::builder()
            .connect_timeout(Duration::from_millis(config.connect_timeout_ms))
            .operation_attempt_timeout(Duration::from_millis(
                config.read_timeout_ms.max(config.write_timeout_ms),
            ))
            .build();

        let mut loader = aws_config::defaults(BehaviorVersion::latest())
            .endpoint_url(config.endpoint.trim().to_string())
            .region(Region::new(config.region.trim().to_string()))
            .timeout_config(timeout_config);

        if !config.access_key.trim().is_empty() || !config.secret_key.trim().is_empty() {
            anyhow::ensure!(
                !config.access_key.trim().is_empty() && !config.secret_key.trim().is_empty(),
                "object_storage.rustfs.access_key and secret_key must be configured together"
            );
            loader = loader.credentials_provider(Credentials::new(
                config.access_key.trim(),
                config.secret_key.trim(),
                None,
                None,
                "sms-rustfs-blobstore",
            ));
        }

        let shared_config = loader.load().await;
        let s3_config = S3ConfigBuilder::from(&shared_config)
            .force_path_style(config.path_style)
            .build();

        Ok(Self {
            bucket: config.bucket.trim().to_string(),
            client: aws_sdk_s3::Client::from_conf(s3_config),
        })
    }
}

impl AwsRustfsObjectClient {
    async fn ensure_bucket(&self, create_if_missing: bool) -> Result<(), BlobStoreError> {
        match self.client.head_bucket().bucket(&self.bucket).send().await {
            Ok(_) => Ok(()),
            Err(error) if is_head_bucket_not_found(&error) && create_if_missing => {
                self.client
                    .create_bucket()
                    .bucket(&self.bucket)
                    .send()
                    .await
                    .map_err(map_create_bucket_error)?;
                Ok(())
            }
            Err(error) => Err(map_head_bucket_error(error)),
        }
    }
}

fn is_service_not_found<E>(error: &E) -> bool
where
    E: ProvideErrorMetadata,
{
    matches!(error.code(), Some(code) if matches!(code, "NotFound" | "NoSuchBucket" | "NoSuchKey" | "404"))
}

fn map_head_bucket_error(error: aws_sdk_s3::error::SdkError<HeadBucketError>) -> BlobStoreError {
    if error
        .as_service_error()
        .map(is_service_not_found)
        .unwrap_or(false)
    {
        BlobStoreError::NotFound
    } else {
        BlobStoreError::Internal
    }
}

fn is_head_bucket_not_found(error: &aws_sdk_s3::error::SdkError<HeadBucketError>) -> bool {
    error
        .as_service_error()
        .map(is_service_not_found)
        .unwrap_or(false)
}

fn map_create_bucket_error(
    _error: aws_sdk_s3::error::SdkError<CreateBucketError>,
) -> BlobStoreError {
    BlobStoreError::Internal
}

#[cfg(test)]
mod provisioning_tests;
#[cfg(test)]
mod range_tests;
#[cfg(test)]
mod tests;
