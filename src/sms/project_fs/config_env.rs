//! Independent deployment overrides, without borrowing Objects settings.
//! 独立部署配置覆盖，不借用 Objects 配置。
use super::config::{ContentStorage, ProjectFsConfig};
use tonic::Status;

impl ProjectFsConfig {
    /// Apply storage environment settings below explicit TOML configuration.
    /// 应用存储环境配置，优先级低于显式 TOML 配置。
    pub(crate) fn apply_storage_env(
        &mut self,
        get: impl Fn(&str) -> Option<String>,
    ) -> Result<(), Status> {
        let Some(backend) = get("SMS_PROJECT_FS_STORAGE_BACKEND") else {
            return Ok(());
        };
        let required = |name| {
            get(name)
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| Status::invalid_argument(format!("Missing {name}")))
        };
        self.storage = match backend.as_str() {
            "local" => ContentStorage::Local {
                root: required("SMS_PROJECT_FS_LOCAL_ROOT")?,
            },
            "s3" => ContentStorage::S3 {
                bucket: required("SMS_PROJECT_FS_S3_BUCKET")?,
                prefix: get("SMS_PROJECT_FS_S3_PREFIX").unwrap_or_else(|| "projects".into()),
                region: get("SMS_PROJECT_FS_S3_REGION").unwrap_or_else(|| "us-east-1".into()),
                endpoint: get("SMS_PROJECT_FS_S3_ENDPOINT").filter(|value| !value.is_empty()),
                allow_http: get("SMS_PROJECT_FS_S3_ALLOW_HTTP")
                    .map(|value| value.parse::<bool>())
                    .transpose()
                    .map_err(|_| Status::invalid_argument("Invalid SMS_PROJECT_FS_S3_ALLOW_HTTP"))?
                    .unwrap_or(false),
            },
            _ => {
                return Err(Status::invalid_argument(
                    "SMS_PROJECT_FS_STORAGE_BACKEND must be local or s3",
                ))
            }
        };
        self.validate()
    }
}
