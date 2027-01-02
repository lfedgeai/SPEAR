//! Linux image topology; the business scenario stays in project_fs_scenario.
//! Linux 镜像拓扑；业务场景保留在 project_fs_scenario。
use super::{
    client::{self, Endpoint, ACCESS, BUCKET, SECRET},
    resources::{docker, Resources},
};
use serde_json::Value;

pub struct Cluster {
    resources: Resources,
    sms: String,
    workers: [String; 2],
    pub endpoint: Endpoint,
    pub worker_endpoints: [Endpoint; 2],
}

impl Cluster {
    pub async fn start(image: &str) -> Self {
        let resources = Resources::new().await;
        let metadata: Value =
            serde_json::from_str(&docker(&["image", "inspect", image]).await).unwrap();
        let metadata = &metadata[0];
        assert_eq!(metadata["Os"], "linux");
        assert_eq!(metadata["Config"]["User"], "10001:10001");
        assert_eq!(metadata["Config"]["WorkingDir"], "/var/lib/spear");
        assert!(!metadata["Config"]["Env"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| { v.as_str().unwrap().starts_with("CARGO_HTTP_CAINFO=") }));
        // Record immutable identity, not the mutable input tag or build secrets.
        // 记录不可变身份，而非可变输入标签或构建密钥。
        let image_id = metadata["Id"].as_str().unwrap().to_owned();
        std::fs::write(
            resources.artifacts.join("image.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "id": image_id, "os": metadata["Os"], "architecture": metadata["Architecture"],
            }))
            .unwrap(),
        )
        .unwrap();
        Self::launch(resources, &image_id).await
    }

    async fn launch(mut resources: Resources, image: &str) -> Self {
        let rustfs_image =
            std::env::var("E2E_RUSTFS_IMAGE").unwrap_or_else(|_| "rustfs/rustfs:latest".into());
        let rustfs = resources
            .start(
                "rustfs",
                &rustfs_image,
                &[
                    "-p",
                    "127.0.0.1::9000",
                    "-e",
                    &format!("RUSTFS_ACCESS_KEY={ACCESS}"),
                    "-e",
                    &format!("RUSTFS_SECRET_KEY={SECRET}"),
                ],
                &["/data"],
            )
            .await;
        client::bucket(&format!(
            "http://{}",
            Resources::address(&rustfs, 9000).await
        ))
        .await;
        let (sms, endpoint) = start_sms(&mut resources, image).await;
        let mut workers = Vec::new();
        let mut endpoints = Vec::new();
        for label in ["a", "b"] {
            let (worker, endpoint) = start_worker(&mut resources, image, label).await;
            endpoints.push(endpoint);
            workers.push(worker);
        }
        for id in std::iter::once(&sms).chain(workers.iter()) {
            docker(&[
                "exec",
                id,
                "sh",
                "-c",
                "test \"$(id -u)\" = 10001 && test \"$PWD\" = /var/lib/spear && test -w . \
                 && test ! -e /run/secrets/cargo_ca && test ! -e /run/build-trust/ca.pem",
            ])
            .await;
        }
        Self {
            resources,
            sms,
            workers: workers.try_into().unwrap(),
            endpoint,
            worker_endpoints: endpoints.try_into().ok().unwrap(),
        }
    }

    pub async fn restart_sms(&mut self) {
        docker(&["kill", "--signal", "KILL", &self.sms]).await;
        docker(&["start", &self.sms]).await;
        // Restart can reassign published ports; never reuse cached host addresses.
        // 重启可能重新分配映射端口，绝不复用缓存的宿主机地址。
        self.endpoint = mapped_endpoint(&self.sms, 50051).await;
        self.endpoint.ready().await.expect("SMS restart timed out");
    }

    pub async fn finish(self) {
        for id in self.workers.iter().chain(std::iter::once(&self.sms)) {
            docker(&["stop", "--time", "10", id]).await;
            assert_eq!(
                docker(&["inspect", "--format", "{{.State.ExitCode}}", id]).await,
                "0"
            );
        }
        let result_path = self.resources.artifacts.join("result.json");
        self.resources.finish().await;
        std::fs::write(
            result_path,
            b"{\"status\":\"passed\",\"sms_restart\":true,\"graceful_exit\":true}\n",
        )
        .unwrap();
    }
}

async fn start_sms(resources: &mut Resources, image: &str) -> (String, Endpoint) {
    let sms = resources
        .start(
            "sms",
            image,
            &[
                "-p",
                "127.0.0.1::50051",
                "-p",
                "127.0.0.1::8080",
                "-e",
                &format!("AWS_ACCESS_KEY_ID={ACCESS}"),
                "-e",
                &format!("AWS_SECRET_ACCESS_KEY={SECRET}"),
                "-e",
                "SMS_PROJECT_FS_STORAGE_BACKEND=s3",
                "-e",
                &format!("SMS_PROJECT_FS_S3_BUCKET={BUCKET}"),
                "-e",
                "SMS_PROJECT_FS_S3_PREFIX=project-fs",
                "-e",
                "SMS_PROJECT_FS_S3_REGION=us-east-1",
                "-e",
                "SMS_PROJECT_FS_S3_ENDPOINT=http://rustfs:9000",
                "-e",
                "SMS_PROJECT_FS_S3_ALLOW_HTTP=true",
            ],
            &[
                "sms",
                "--grpc-addr",
                "0.0.0.0:50051",
                "--http-addr",
                "0.0.0.0:8080",
                "--db-type",
                "rocksdb",
                "--db-path",
                "./metadata",
            ],
        )
        .await;
    let endpoint = mapped_endpoint(&sms, 50051).await;
    endpoint.ready().await.expect("SMS readiness timed out");
    (sms, endpoint)
}

async fn start_worker(resources: &mut Resources, image: &str, label: &str) -> (String, Endpoint) {
    let worker = resources
        .start(
            label,
            image,
            &[
                "-p",
                "127.0.0.1::50052",
                "-p",
                "127.0.0.1::8080",
                "-e",
                &format!("SPEARLET_NODE_NAME=filesystem-{label}"),
            ],
            &[
                "spearlet",
                "--grpc-addr",
                "0.0.0.0:50052",
                "--http-addr",
                "0.0.0.0:8080",
                "--sms-grpc-addr",
                "sms:50051",
                "--sms-http-addr",
                "sms:8080",
            ],
        )
        .await;
    let endpoint = mapped_endpoint(&worker, 50052).await;
    endpoint
        .ready()
        .await
        .expect("Spearlet readiness timed out");
    (worker, endpoint)
}

async fn mapped_endpoint(id: &str, grpc: u16) -> Endpoint {
    Endpoint {
        grpc: Resources::address(id, grpc).await,
        http: Resources::address(id, 8080).await,
    }
}
