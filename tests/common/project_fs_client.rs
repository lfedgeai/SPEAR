//! Public clients shared by native-process and release-image acceptance.
//! 原生进程与发布镜像验收共用的公开客户端。
use spear_next::proto::{sms::*, spearlet::*};
use std::time::Duration;
use tokio::time::timeout;
use tonic::transport::Channel;

pub const ACCESS: &str = "projectfs-daemon";
pub const SECRET: &str = "projectfs-daemon-secret";
pub const BUCKET: &str = "projectfs-daemon";
pub type Files = project_file_system_service_client::ProjectFileSystemServiceClient<Channel>;

#[derive(Clone)]
pub struct Endpoint {
    pub grpc: String,
    pub http: String,
}

impl Endpoint {
    pub async fn channel(&self) -> Channel {
        Channel::from_shared(format!("http://{}", self.grpc))
            .unwrap()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(40))
            .connect()
            .await
            .unwrap()
    }

    pub async fn ready(&self) -> Result<(), tokio::time::error::Elapsed> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        timeout(Duration::from_secs(30), async {
            loop {
                if client
                    .get(format!("http://{}/readyz", self.http))
                    .send()
                    .await
                    .is_ok_and(|response| response.status() == 200)
                {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
    }
}

pub async fn register(sms: &Endpoint, project: &str, bytes: Vec<u8>, name: &str) -> String {
    // Upload the guest through the public catalog; never use host file URLs.
    // 通过公开目录上传 guest，绝不使用宿主机文件 URL。
    let uploaded: serde_json::Value = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap()
        .post(format!("http://{}/api/v1/objects", sms.http))
        .header("content-type", "application/wasm")
        .body(bytes)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(uploaded["success"], true, "{uploaded}");
    let key = uploaded["key"].as_str().unwrap().to_string();
    let registered = task_service_client::TaskServiceClient::new(sms.channel().await)
        .register_task(RegisterTaskRequest {
            name: name.into(),
            project_id: project.into(),
            // Both workers need authoritative assignments before invoking the guest.
            // 调用 guest 前，两个工作节点都需要取得权威分配。
            desired_replicas: 2,
            scheduling_strategy: TaskSchedulingStrategy::Spread as i32,
            executable: Some(TaskExecutable {
                r#type: ExecutableType::Wasm as i32,
                reference: Some(TaskExecutableReference {
                    target: Some(task_executable_reference::Target::Object(
                        TaskObjectReference { key },
                    )),
                }),
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .unwrap()
        .into_inner();
    assert!(registered.success, "{registered:?}");
    registered.task_id
}

pub async fn reconcile(channel: Channel, task: &str) {
    let result = instance_service_client::InstanceServiceClient::new(channel)
        .reconcile_task_assignments_now(ReconcileTaskAssignmentsNowRequest {
            task_id: task.into(),
        })
        .await
        .unwrap()
        .into_inner();
    assert!(result.accepted, "{result:?}");
}

pub async fn invoke(channel: Channel, task: String, function: &str) -> InvokeResponse {
    invocation_service_client::InvocationServiceClient::new(channel)
        .invoke(InvokeRequest {
            task_id: task,
            function_name: function.into(),
            execution_id: uuid::Uuid::new_v4().to_string(),
            invocation_id: uuid::Uuid::new_v4().to_string(),
            mode: ExecutionMode::Sync as i32,
            timeout_ms: 30_000,
            ..Default::default()
        })
        .await
        .unwrap()
        .into_inner()
}

pub fn path(identity: &FsIdentity, path: &str) -> FsPathRequest {
    FsPathRequest {
        identity: Some(identity.clone()),
        path: path.into(),
    }
}

pub async fn read(files: &mut Files, identity: &FsIdentity, path: &str) -> Vec<u8> {
    let opened = files
        .open(FsOpenRequest {
            identity: Some(identity.clone()),
            path: path.into(),
            mode: FsOpenMode::Read as i32,
            expected_revision: None,
        })
        .await
        .unwrap()
        .into_inner();
    let handle = FsHandleRequest {
        identity: Some(identity.clone()),
        handle_id: opened.handle_id,
    };
    let bytes = files
        .read(FsReadRequest {
            handle: Some(handle.clone()),
            offset: 0,
            length: 64,
        })
        .await
        .unwrap()
        .into_inner()
        .data;
    files.close_read(handle).await.unwrap();
    bytes
}

pub async fn bucket(endpoint: &str) {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    timeout(Duration::from_secs(30), async {
        loop {
            if http
                .get(endpoint)
                .send()
                .await
                .is_ok_and(|r| matches!(r.status().as_u16(), 200 | 403))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("RustFS startup timed out");
    let client = aws_sdk_s3::Client::from_conf(
        aws_sdk_s3::config::Builder::new()
            .behavior_version_latest()
            .region(aws_sdk_s3::config::Region::new("us-east-1"))
            .credentials_provider(aws_sdk_s3::config::Credentials::new(
                ACCESS, SECRET, None, None, "e2e-test",
            ))
            .endpoint_url(endpoint)
            .force_path_style(true)
            .build(),
    );
    client.create_bucket().bucket(BUCKET).send().await.unwrap();
}
