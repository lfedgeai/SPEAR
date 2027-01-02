//! Exercise suite dispatch without starting Docker or recursively invoking Cargo.
//! 不启动 Docker、不递归调用 Cargo，直接验证套件分发。
#![cfg(unix)]
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    process::{Command, Output},
};

struct Runner {
    root: tempfile::TempDir,
}

impl Runner {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("scripts")).unwrap();
        fs::create_dir(root.path().join("bin")).unwrap();
        fs::write(
            root.path().join("scripts/e2e.sh"),
            include_str!("../scripts/e2e.sh"),
        )
        .unwrap();
        // Only external commands are replaced; the real dispatcher remains unchanged.
        // 只替换外部命令，真实分发脚本保持不变。
        fs::write(
            root.path().join("bin/docker"),
            "#!/bin/bash\nprintf 'docker %s\\n' \"$*\" >> \"$E2E_TRACE\"\nexit \"${DOCKER_EXIT:-0}\"\n",
        )
        .unwrap();
        fs::set_permissions(
            root.path().join("bin/docker"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        fs::write(
            root.path().join("scripts/cargo.sh"),
            "printf 'cargo %s\\n' \"$*\" >> \"$E2E_TRACE\"\nexit \"${CARGO_EXIT:-0}\"\n",
        )
        .unwrap();
        Self { root }
    }

    fn run(&self, suites: &str, env: &[(&str, &str)]) -> Output {
        Command::new("bash")
            .arg(self.root.path().join("scripts/e2e.sh"))
            .env_clear()
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    self.root.path().join("bin").display(),
                    std::env::var("PATH").unwrap()
                ),
            )
            .env("E2E_SUITES", suites)
            .env("E2E_TRACE", self.root.path().join("trace"))
            .env("E2E_ARTIFACT_DIR", self.root.path().join("artifacts"))
            .envs(env.iter().copied())
            .output()
            .unwrap()
    }

    fn trace(&self) -> String {
        fs::read_to_string(self.root.path().join("trace")).unwrap_or_default()
    }
}

#[test]
fn default_suites_run_storage_and_native_acceptance_with_explicit_features() {
    let runner = Runner::new();
    let result = runner.run("auto", &[]);
    assert!(result.status.success(), "{:?}", result);
    assert_eq!(
        runner.trace(),
        "docker info\n\
         cargo test --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs --test rustfs_blobstore_e2e --test project_fs_upload_integration -- --ignored --nocapture --test-threads=1\n\
         cargo test --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs --test project_fs_daemon_integration -- --ignored --nocapture --test-threads=1\n"
    );
}

#[test]
fn image_suite_checks_the_requested_image_and_executes_ignored_acceptance() {
    let runner = Runner::new();
    let result = runner.run("image", &[("E2E_IMAGE", "spear:test")]);
    assert!(result.status.success(), "{:?}", result);
    assert_eq!(
        runner.trace(),
        "docker info\n\
         docker image inspect spear:test\n\
         cargo test --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs --test project_fs_image_e2e -- --ignored --nocapture --test-threads=1\n"
    );
}

#[test]
fn invalid_selection_fails_before_any_external_work() {
    for (suites, message) in [
        ("storage,unknown", "unknown suite / 未知套件: unknown\n"),
        ("storage,,image", "empty E2E suite / E2E 套件不能为空\n"),
        ("storage,", "empty E2E suite / E2E 套件不能为空\n"),
        (
            "image",
            "image suite requires E2E_IMAGE / 镜像套件需要 E2E_IMAGE\n",
        ),
        (
            "compose",
            "compose suite requires E2E_IMAGE / Compose 套件需要 E2E_IMAGE\n",
        ),
    ] {
        let runner = Runner::new();
        let result = runner.run(suites, &[]);
        assert_eq!(result.status.code(), Some(2));
        assert_eq!(result.stderr, message.as_bytes());
        assert_eq!(runner.trace(), "");
    }
}

#[test]
fn unavailable_docker_is_a_failure_not_a_skipped_success() {
    let runner = Runner::new();
    let result = runner.run("storage", &[("DOCKER_EXIT", "7")]);
    assert_eq!(result.status.code(), Some(7));
    assert_eq!(runner.trace(), "docker info\n");
}

#[test]
fn test_failure_survives_tee_and_stops_later_suites() {
    let runner = Runner::new();
    let result = runner.run("storage,project-fs", &[("CARGO_EXIT", "9")]);
    assert_eq!(result.status.code(), Some(9));
    assert_eq!(
        runner.trace(),
        "docker info\n\
         cargo test --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs --test rustfs_blobstore_e2e --test project_fs_upload_integration -- --ignored --nocapture --test-threads=1\n"
    );
    assert!(runner.root.path().join("artifacts/storage.log").is_file());
}
