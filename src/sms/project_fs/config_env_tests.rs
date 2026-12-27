//! Storage selection contracts without process-global environment mutation.
//! 不修改进程全局环境的存储选择契约测试。
use super::config::{ContentStorage, ProjectFsConfig};
use crate::sms::config::{CliArgs, SmsConfig};
use clap::Parser;
use serde_json::json;

fn configure(values: &[(&str, &str)]) -> Result<ProjectFsConfig, tonic::Status> {
    let mut config = ProjectFsConfig::default();
    config.apply_storage_env(|name| {
        values
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.to_string())
    })?;
    Ok(config)
}

#[test]
fn project_fs_env_preserves_standalone_defaults_without_selector() {
    let config = configure(&[
        ("SMS_OBJECT_STORAGE_BACKEND", "rustfs"),
        ("SMS_OBJECT_STORAGE_RUSTFS_BUCKET", "sms-objects"),
    ])
    .unwrap();
    assert_eq!(
        serde_json::to_value(config.storage).unwrap(),
        json!({"backend":"local", "root":"./data/sms/project-fs"})
    );
}

#[test]
fn project_fs_env_s3_namespace_is_independent_with_secure_defaults() {
    let config = configure(&[
        ("SMS_PROJECT_FS_STORAGE_BACKEND", "s3"),
        ("SMS_PROJECT_FS_S3_BUCKET", "sms-project-fs"),
        ("SMS_OBJECT_STORAGE_RUSTFS_BUCKET", "sms-objects"),
    ])
    .unwrap();
    assert_eq!(
        serde_json::to_value(config.storage).unwrap(),
        json!({
            "backend":"s3", "bucket":"sms-project-fs", "prefix":"projects",
            "region":"us-east-1", "endpoint":null, "allow_http":false
        })
    );
    assert_eq!(config.max_write_buffer_bytes, 16 * 1024 * 1024);
}

#[test]
fn project_fs_env_honors_explicit_s3_and_local_settings() {
    let config = configure(&[
        ("SMS_PROJECT_FS_STORAGE_BACKEND", "s3"),
        ("SMS_PROJECT_FS_S3_BUCKET", "custom-fs"),
        ("SMS_PROJECT_FS_S3_PREFIX", "tenant/projects"),
        ("SMS_PROJECT_FS_S3_REGION", "eu-west-1"),
        ("SMS_PROJECT_FS_S3_ENDPOINT", "http://rustfs:9000"),
        ("SMS_PROJECT_FS_S3_ALLOW_HTTP", "true"),
    ])
    .unwrap();
    assert_eq!(
        serde_json::to_value(config.storage).unwrap(),
        json!({
            "backend":"s3", "bucket":"custom-fs", "prefix":"tenant/projects",
            "region":"eu-west-1", "endpoint":"http://rustfs:9000", "allow_http":true
        })
    );
    let config = configure(&[
        ("SMS_PROJECT_FS_STORAGE_BACKEND", "local"),
        ("SMS_PROJECT_FS_LOCAL_ROOT", "/var/lib/sms/project-fs"),
        ("SMS_PROJECT_FS_S3_BUCKET", "unused"),
    ])
    .unwrap();
    assert_eq!(
        serde_json::to_value(config.storage).unwrap(),
        json!({"backend":"local", "root":"/var/lib/sms/project-fs"})
    );
}

#[test]
fn project_fs_env_rejects_incomplete_or_invalid_selection() {
    for values in [
        vec![("SMS_PROJECT_FS_STORAGE_BACKEND", "rustfs")],
        vec![("SMS_PROJECT_FS_STORAGE_BACKEND", "")],
        vec![("SMS_PROJECT_FS_STORAGE_BACKEND", "local")],
        vec![
            ("SMS_PROJECT_FS_STORAGE_BACKEND", "local"),
            ("SMS_PROJECT_FS_LOCAL_ROOT", " "),
        ],
        vec![
            ("SMS_PROJECT_FS_STORAGE_BACKEND", "s3"),
            ("SMS_OBJECT_STORAGE_RUSTFS_BUCKET", "sms-objects"),
        ],
        vec![
            ("SMS_PROJECT_FS_STORAGE_BACKEND", "s3"),
            ("SMS_PROJECT_FS_S3_BUCKET", ""),
        ],
    ] {
        assert_eq!(
            configure(&values).unwrap_err().code(),
            tonic::Code::InvalidArgument
        );
    }
    for (field, value) in [
        ("SMS_PROJECT_FS_S3_PREFIX", "../objects"),
        ("SMS_PROJECT_FS_S3_PREFIX", ""),
        ("SMS_PROJECT_FS_S3_REGION", ""),
        ("SMS_PROJECT_FS_S3_ALLOW_HTTP", "yes"),
    ] {
        assert_eq!(
            configure(&[
                ("SMS_PROJECT_FS_STORAGE_BACKEND", "s3"),
                ("SMS_PROJECT_FS_S3_BUCKET", "sms-project-fs"),
                (field, value),
            ])
            .unwrap_err()
            .code(),
            tonic::Code::InvalidArgument
        );
    }
}

#[test]
fn project_fs_env_cli_integration_and_toml_priority() {
    const CHILD: &str = "SPEAR_FS_CONFIG_TEST_CHILD";
    if let Ok(mode) = std::env::var(CHILD) {
        let root = std::env::var("SMS_HOME").unwrap();
        let file = format!("{root}/config.toml");
        let args = CliArgs::parse_from(["sms", "--config", &file]);
        let config = SmsConfig::load_with_cli(&args).unwrap();
        if mode == "file" {
            assert!(matches!(config.project_fs.storage,
                ContentStorage::Local { root } if root == "/explicit/local"));
        } else {
            assert_eq!(
                serde_json::to_value(config.project_fs.storage).unwrap(),
                json!({
                    "backend":"s3", "bucket":"sms-project-fs", "prefix":"projects",
                    "region":"us-east-1", "endpoint":"http://rustfs:9000", "allow_http":true
                })
            );
            assert_eq!(config.object_storage.rustfs.bucket, "sms-objects");
        }
        return;
    }
    // Isolate environment changes in child processes / 在子进程中隔离环境变更。
    for mode in ["env", "file"] {
        let root = tempfile::tempdir().unwrap();
        if mode == "file" {
            std::fs::write(
                root.path().join("config.toml"),
                "[project_fs.storage]\nbackend = \"local\"\nroot = \"/explicit/local\"\n",
            )
            .unwrap();
        }
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        for (name, _) in std::env::vars().filter(|(key, _)| key.starts_with("SMS_")) {
            command.env_remove(name);
        }
        let status = command.args(["--exact",
            "sms::project_fs::config_env_tests::project_fs_env_cli_integration_and_toml_priority",
            "--nocapture"])
            .env(CHILD, mode)
            .env("SMS_HOME", root.path())
            .env("SMS_OBJECT_STORAGE_BACKEND", "rustfs")
            .env("SMS_OBJECT_STORAGE_RUSTFS_BUCKET", "sms-objects")
            .env("SMS_PROJECT_FS_STORAGE_BACKEND", "s3")
            .env("SMS_PROJECT_FS_S3_BUCKET", "sms-project-fs")
            .env("SMS_PROJECT_FS_S3_ENDPOINT", "http://rustfs:9000")
            .env("SMS_PROJECT_FS_S3_ALLOW_HTTP", "true")
            .status().unwrap();
        assert!(status.success(), "Configuration child {mode} failed");
    }
}
