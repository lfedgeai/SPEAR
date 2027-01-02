//! Exercise the public runtime with an isolated kubectl, never a live cluster.
//! 使用隔离 kubectl 验证公开运行时入口，绝不连接真实集群。
#![cfg(unix)]

use serde_json::{json, Value};
use spear_next::spearlet::execution::{
    instance::{InstanceConfig, InstanceResourceLimits, NetworkConfig},
    runtime::{
        ExecutionContext, ExecutionMode, ExecutionStatus, KubernetesRuntime, ResourcePoolConfig,
        Runtime, RuntimeConfig, RuntimeExecutionError, RuntimeType,
    },
    ExecutionError,
};
use std::{collections::HashMap, os::unix::fs::PermissionsExt, path::Path, time::Duration};

async fn run_case(case: &str) {
    let dir = tempfile::tempdir().unwrap();
    let executable = dir.path().join("kubectl");
    std::fs::write(&executable, include_str!("fixtures/kubectl.sh")).unwrap();
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = std::env::join_paths(std::iter::once(dir.path().to_path_buf()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .unwrap();
    // PATH belongs to this child only, so concurrent tests cannot reach this fake.
    // PATH 仅属于此子进程，并行测试不会误用这个 fake。
    let output = tokio::time::timeout(
        Duration::from_secs(15),
        tokio::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "kubernetes_subprocess_case",
                "--ignored",
                "--nocapture",
            ])
            .env("PATH", path)
            .env("KUBE_TEST_CASE", case)
            .env("KUBE_TEST_DIR", dir.path())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[tokio::test]
async fn query_error_is_not_reported_as_completed() {
    run_case("query_error").await;
}

#[tokio::test]
async fn cleanup_error_does_not_hide_query_error() {
    run_case("query_and_cleanup_error").await;
}

#[tokio::test]
async fn timeout_still_reports_failed_and_cleans_up() {
    run_case("timeout").await;
}

#[tokio::test]
async fn success_preserves_complete_log_bytes() {
    run_case("success").await;
}

#[tokio::test]
async fn nonempty_environment_round_trips_special_characters() {
    run_case("environment").await;
}

#[tokio::test]
async fn apply_error_does_not_poll_or_report_success() {
    run_case("apply_error").await;
}

#[tokio::test]
#[ignore = "Invoked only by isolated parent cases / 仅供隔离父测试调用"]
async fn kubernetes_subprocess_case() {
    let case = std::env::var("KUBE_TEST_CASE").unwrap();
    let dir = std::env::var("KUBE_TEST_DIR").unwrap();
    let mut config = RuntimeConfig {
        runtime_type: RuntimeType::Kubernetes,
        settings: HashMap::new(),
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    };
    let mut headers = HashMap::new();
    if case == "environment" {
        config
            .global_environment
            .insert("TEST".into(), "quote \" slash \\ newline\n雪".into());
        headers.insert("trace".into(), "line one\nline two:\t'quoted'\r\n".into());
    }
    let runtime = KubernetesRuntime::new(&config).unwrap();
    let instance = runtime
        .create_instance(&InstanceConfig {
            task_id: "task".into(),
            artifact_id: "artifact".into(),
            runtime_type: RuntimeType::Kubernetes,
            runtime_config: HashMap::from([("image".into(), json!("nginx:latest"))]),
            task_config: HashMap::new(),
            artifact: None,
            environment: HashMap::new(),
            resource_limits: InstanceResourceLimits::default(),
            network_config: NetworkConfig::default(),
            max_concurrent_requests: 1,
            request_timeout_ms: 5000,
        })
        .await
        .unwrap();
    let execution_id = uuid::Uuid::new_v4().to_string();
    let result = runtime
        .execute(
            &instance,
            ExecutionContext {
                execution_id: execution_id.clone(),
                function_name: "main".into(),
                payload: vec![],
                headers,
                timeout_ms: if case == "timeout" { 200 } else { 5000 },
                execution_mode: ExecutionMode::Sync,
                wait: true,
                context_data: HashMap::new(),
                completion_tx: None,
            },
        )
        .await;
    let expected_calls = match case.as_str() {
        "query_error" | "query_and_cleanup_error" => {
            match result {
                Err(ExecutionError::RuntimeError { message }) => {
                    assert_eq!(message, "kubectl command failed: query denied\n");
                }
                other => panic!("Query failure became {other:?}"),
            }
            "apply\nget\ndelete\n"
        }
        "apply_error" => {
            assert!(
                matches!(result, Err(ExecutionError::RuntimeError { ref message })
                if message == "kubectl command failed: apply rejected\n")
            );
            "apply\n"
        }
        "timeout" => {
            let response = result.unwrap();
            assert_eq!(response.execution_status, ExecutionStatus::Failed);
            assert!(matches!(
                response.error,
                Some(RuntimeExecutionError::ExecutionTimeout { timeout_ms: 200 })
            ));
            "apply\nget\ndelete\n"
        }
        _ => {
            let response = result.unwrap();
            assert_eq!(response.execution_status, ExecutionStatus::Completed);
            assert_eq!(response.data, b"line one\r\nline two\n\n");
            assert!(response.error.is_none());
            if case == "environment" {
                verify_manifest(Path::new(&dir), &execution_id);
            }
            "apply\nget\nlogs\ndelete\n"
        }
    };
    assert_eq!(
        std::fs::read_to_string(Path::new(&dir).join("calls")).unwrap(),
        expected_calls
    );
    // The manifest must be removed even when apply fails.
    // 即使 apply 失败，也必须移除临时清单。
    let manifest_path = std::fs::read_to_string(Path::new(&dir).join("manifest-path")).unwrap();
    assert!(!Path::new(&manifest_path).exists());
}

fn verify_manifest(dir: &Path, execution_id: &str) {
    let actual: Value =
        serde_json::from_slice(&std::fs::read(dir.join("manifest")).unwrap()).unwrap();
    // Independent batch/v1 schema and BASE defaults, including every emitted field.
    // 独立 batch/v1 结构与 BASE 默认值，覆盖每个输出字段。
    assert_eq!(
        actual,
        json!({
            "apiVersion": "batch/v1", "kind": "Job",
            "metadata": {
                "name": format!("spear-job-{execution_id}"), "namespace": "default",
                "labels": {"app": "spear-execution", "execution-id": execution_id}
            },
            "spec": {
                "completionMode": "NonIndexed", "parallelism": 1, "completions": 1,
                "activeDeadlineSeconds": 3600, "backoffLimit": 3, "ttlSecondsAfterFinished": 300,
                "template": {
                    "metadata": {"labels": {"app": "spear-execution", "execution-id": execution_id}},
                    "spec": {
                        "restartPolicy": "Never", "serviceAccountName": "default",
                        "securityContext": {"runAsNonRoot": true, "runAsUser": 1000, "runAsGroup": 1000, "fsGroup": 1000},
                        "dnsPolicy": "ClusterFirst", "hostNetwork": false, "hostPID": false, "hostIPC": false,
                        "containers": [{
                            "name": "executor", "image": "nginx:latest", "imagePullPolicy": "IfNotPresent",
                            "command": ["/bin/sh", "-c"],
                            "args": ["echo 'Execution started'; sleep 10; echo 'Execution completed'"],
                            "env": [
                                {"name": "TEST", "value": "quote \" slash \\ newline\n雪"},
                                {"name": "HEADER_TRACE", "value": "line one\nline two:\t'quoted'\r\n"}
                            ],
                            "resources": {
                                "requests": {"cpu": "100m", "memory": "128Mi", "ephemeral-storage": "1Gi"},
                                "limits": {"cpu": "500m", "memory": "512Mi", "ephemeral-storage": "2Gi"}
                            },
                            "securityContext": {
                                "allowPrivilegeEscalation": false, "readOnlyRootFilesystem": true,
                                "capabilities": {"drop": ["ALL"]}
                            }
                        }]
                    }
                }
            }
        })
    );
}
