//! Own only this run's Docker IDs; preserve diagnostics before removing resources.
//! 只持有本次运行的 Docker ID；移除资源前保留诊断信息。
use std::{path::PathBuf, process::Command, time::Duration};
use tokio::time::timeout;

pub struct Resources {
    network: String,
    containers: Vec<(String, String)>,
    pub artifacts: PathBuf,
}

pub async fn docker(args: &[&str]) -> String {
    let output = timeout(
        Duration::from_secs(60),
        tokio::process::Command::new("docker")
            .args(args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .expect("Docker command timed out")
    .expect("Docker command could not start");
    assert!(
        output.status.success(),
        "Docker {} failed: {}",
        args[0],
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

impl Resources {
    pub async fn new() -> Self {
        docker(&["info"]).await;
        let name = format!("spear-e2e-{}", uuid::Uuid::new_v4().simple());
        let root = std::env::var_os("E2E_ARTIFACT_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let artifacts = root.join(&name);
        std::fs::create_dir_all(&artifacts).unwrap();
        println!("E2E artifacts: {}", artifacts.display());
        let network = docker(&["network", "create", "--label", "spear.e2e=true", &name]).await;
        Self {
            network,
            containers: Vec::new(),
            artifacts,
        }
    }

    pub async fn start(
        &mut self,
        alias: &str,
        image: &str,
        options: &[&str],
        command: &[&str],
    ) -> String {
        let mut args = vec![
            "create",
            "--network",
            &self.network,
            "--network-alias",
            alias,
            "--label",
            "spear.e2e=true",
        ];
        args.extend_from_slice(options);
        args.push(image);
        args.extend_from_slice(command);
        let id = docker(&args).await;
        // Record ownership before starting: failed readiness still triggers cleanup.
        // 启动前记录所有权：就绪失败仍会触发清理。
        self.containers.push((alias.to_owned(), id.clone()));
        docker(&["start", &id]).await;
        id
    }

    pub async fn address(id: &str, port: u16) -> String {
        let address = docker(&["port", id, &format!("{port}/tcp")]).await;
        assert!(address.starts_with("127.0.0.1:"), "{address}");
        address
    }

    pub async fn finish(mut self) {
        self.save_logs();
        while let Some((_, id)) = self.containers.last() {
            docker(&["rm", "-f", "-v", id]).await;
            self.containers.pop();
        }
        docker(&["network", "rm", &self.network]).await;
        self.network.clear();
    }

    fn save_logs(&self) {
        for (alias, id) in &self.containers {
            for (suffix, args) in [
                ("log", vec!["logs", id]),
                // Inspect only state; full container metadata contains environment secrets.
                // 只检查状态；完整容器元数据包含环境密钥。
                (
                    "state.json",
                    vec!["inspect", "--format", "{{json .State}}", id],
                ),
            ] {
                match Command::new("docker").args(args).output() {
                    Ok(output) => {
                        let mut bytes = output.stdout;
                        bytes.extend(output.stderr);
                        if let Err(error) =
                            std::fs::write(self.artifacts.join(format!("{alias}.{suffix}")), bytes)
                        {
                            eprintln!("Could not save {alias} diagnostics: {error}");
                        }
                    }
                    Err(error) => eprintln!("Could not collect {alias} diagnostics: {error}"),
                }
            }
        }
    }
}

impl Drop for Resources {
    fn drop(&mut self) {
        if self.network.is_empty() {
            return;
        }
        // Unwind cleanup is best-effort; the normal finish path checks every deletion.
        // panic 清理尽力执行；正常 finish 路径会检查每次删除结果。
        self.save_logs();
        for (_, id) in self.containers.iter().rev() {
            cleanup(&["rm", "-f", "-v", id]);
        }
        cleanup(&["network", "rm", &self.network]);
    }
}

fn cleanup(args: &[&str]) {
    match Command::new("docker").args(args).output() {
        Ok(output) if output.status.success() => {}
        Ok(output) => eprintln!(
            "Docker cleanup failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ),
        Err(error) => eprintln!("Docker cleanup failed: {error}"),
    }
}
