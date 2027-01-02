//! Real binary lifecycle and public control clients, without in-process services.
//! 真实可执行文件生命周期与公开控制客户端，不使用进程内服务替身。
use super::client::{Endpoint, ACCESS, BUCKET, SECRET};
use std::{io::Write, net::TcpListener, path::PathBuf, process::Stdio, time::Duration};
use tokio::{
    process::{Child, Command},
    time::timeout,
};

pub struct Daemon {
    child: Option<Child>,
    dir: tempfile::TempDir,
    binary: &'static str,
    pub endpoint: Endpoint,
    credentials: bool,
    artifacts: PathBuf,
    generation: usize,
}

impl Daemon {
    pub async fn sms(endpoint: &str) -> Self {
        Self::start(env!("CARGO_BIN_EXE_sms"), true, |grpc, http| {
            format!(
                r#"
enable_web_admin = false
[grpc]
addr = "{grpc}"
[http]
addr = "{http}"
[database]
db_type = "rocksdb"
path = "./metadata"
[project_fs.storage]
backend = "s3"
bucket = "{BUCKET}"
prefix = "project-fs"
region = "us-east-1"
endpoint = "{endpoint}"
allow_http = true
[logging]
level = "warn"
"#
            )
        })
        .await
    }

    pub async fn spearlet(sms: &Self, name: &str) -> Self {
        Self::start(env!("CARGO_BIN_EXE_spearlet"), false, |grpc, http| {
            format!(
                r#"
[spearlet]
node_name = "{name}"
sms_grpc_addr = "{sms_grpc}"
sms_http_addr = "{sms_http}"
auto_register = true
[spearlet.grpc]
addr = "{grpc}"
[spearlet.http.server]
addr = "{http}"
[spearlet.storage]
backend = "memory"
data_dir = "./objects"
max_cache_size_mb = 16
max_object_size = 1048576
[spearlet.ai.discovery.ollama]
enabled = false
[spearlet.logging]
level = "warn"
"#,
                sms_grpc = sms.endpoint.grpc,
                sms_http = sms.endpoint.http
            )
        })
        .await
    }

    async fn start(
        binary: &'static str,
        credentials: bool,
        config: impl FnOnce(&str, &str) -> String,
    ) -> Self {
        let root = std::env::var_os("E2E_ARTIFACT_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let mut daemon = Self::prepare(binary, credentials, &root, config);
        daemon.spawn().await;
        daemon
    }

    /// Keep diagnostics outside the disposable config/database directory.
    /// 将诊断日志放在可自动清理的配置和数据库目录之外。
    fn prepare(
        binary: &'static str,
        credentials: bool,
        artifacts_root: &std::path::Path,
        config: impl FnOnce(&str, &str) -> String,
    ) -> Self {
        let grpc = TcpListener::bind("127.0.0.1:0").unwrap();
        let http = TcpListener::bind("127.0.0.1:0").unwrap();
        let artifacts = artifacts_root.join(format!("native-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&artifacts).unwrap();
        println!("Native daemon artifacts: {}", artifacts.display());
        let daemon = Self {
            child: None,
            dir: tempfile::tempdir().unwrap(),
            binary,
            credentials,
            artifacts,
            generation: 0,
            endpoint: Endpoint {
                grpc: grpc.local_addr().unwrap().to_string(),
                http: http.local_addr().unwrap().to_string(),
            },
        };
        std::fs::write(
            daemon.dir.path().join("config.toml"),
            config(&daemon.endpoint.grpc, &daemon.endpoint.http),
        )
        .unwrap();
        drop((grpc, http));
        daemon
    }

    async fn spawn(&mut self) {
        self.generation += 1;
        let path = self
            .artifacts
            .join(format!("daemon-{}.log", self.generation));
        // Write directly to retained artifacts, including startup failures and unwinding.
        // 直接写入持久保留的制品，覆盖启动失败与 panic 展开的情况。
        let mut log = std::fs::File::create_new(&path).unwrap();
        writeln!(log, "generation={} binary={}", self.generation, self.binary).unwrap();
        let mut command = Command::new(self.binary);
        // Children never inherit user configuration or object-store credentials.
        // 子进程不继承用户配置或对象存储凭证。
        for (key, _) in std::env::vars_os() {
            if ["SMS_", "SPEARLET_", "AWS_"]
                .iter()
                .any(|prefix| key.to_string_lossy().starts_with(prefix))
            {
                command.env_remove(key);
            }
        }
        command
            .current_dir(self.dir.path())
            .env("HOME", self.dir.path())
            .args(["--config", "config.toml"])
            .stdout(Stdio::from(log.try_clone().unwrap()))
            .stderr(Stdio::from(log))
            .kill_on_drop(true);
        if self.credentials {
            command
                .env("AWS_ACCESS_KEY_ID", ACCESS)
                .env("AWS_SECRET_ACCESS_KEY", SECRET);
        }
        self.child = Some(command.spawn().unwrap());
        let ready = tokio::select! {
            result = self.endpoint.ready() => result.is_ok(),
            _ = self.child.as_mut().unwrap().wait() => false,
        };
        assert!(
            ready,
            "Daemon did not become ready; log: {}\n{}",
            path.display(),
            std::fs::read_to_string(&path).unwrap()
        );
    }

    pub async fn restart(&mut self) {
        // Kill only our child, then reopen the same RocksDB path.
        // 只终止本测试子进程，然后重新打开同一 RocksDB 路径。
        self.child.take().unwrap().kill().await.unwrap();
        self.spawn().await;
    }

    pub async fn stop(mut self) {
        let mut child = self.child.take().unwrap();
        assert!(Command::new("kill")
            .args(["-TERM", &child.id().unwrap().to_string()])
            .status()
            .await
            .unwrap()
            .success());
        assert_eq!(
            timeout(Duration::from_secs(10), child.wait())
                .await
                .unwrap()
                .unwrap()
                .code(),
            Some(0)
        );
    }
}

#[path = "project_fs_daemon_tests.rs"]
mod tests;
