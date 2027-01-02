//! Native fixture diagnostics without Docker / 无需 Docker 的原生夹具诊断回归。
use super::Daemon;
use std::{path::Path, time::Duration};

fn local_sms(root: &Path) -> Daemon {
    Daemon::prepare(env!("CARGO_BIN_EXE_sms"), false, root, |grpc, http| {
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
backend = "local"
root = "./content"
[logging]
level = "warn"
"#
        )
    })
}

#[tokio::test]
async fn restart_and_stop_preserve_each_generation_outside_temporary_state() {
    let root = tempfile::tempdir().unwrap();
    let mut daemon = local_sms(root.path());
    let state = daemon.dir.path().to_path_buf();
    let artifacts = daemon.artifacts.clone();
    daemon.spawn().await;
    daemon.restart().await;
    let first = std::fs::read(artifacts.join("daemon-1.log")).unwrap();
    assert!(!first.is_empty());
    assert!(artifacts.join("daemon-2.log").is_file());
    daemon.stop().await;
    assert!(!state.exists());
    assert_eq!(
        std::fs::read(artifacts.join("daemon-1.log")).unwrap(),
        first
    );
    assert!(!std::fs::read(artifacts.join("daemon-2.log"))
        .unwrap()
        .is_empty());
    assert_eq!(std::fs::read_dir(&artifacts).unwrap().count(), 2);
}

#[tokio::test]
async fn startup_failure_retains_complete_output_after_unwinding() {
    let root = tempfile::tempdir().unwrap();
    let mut daemon = Daemon::prepare("/bin/echo", false, root.path(), |_, _| String::new());
    let state = daemon.dir.path().to_path_buf();
    let artifacts = daemon.artifacts.clone();
    // Echo exits before readiness; the real spawn path must fail, not return a daemon.
    // echo 在就绪前退出，真实启动路径必须失败，不能返回 daemon。
    let result = tokio::spawn(async move { daemon.spawn().await }).await;
    assert!(result.unwrap_err().is_panic());
    assert!(!state.exists());
    assert_eq!(
        std::fs::read(artifacts.join("daemon-1.log")).unwrap(),
        b"generation=1 binary=/bin/echo\n--config config.toml\n"
    );
}

#[tokio::test]
async fn panic_retains_logs_and_terminates_only_the_owned_child() {
    let root = tempfile::tempdir().unwrap();
    let mut daemon = local_sms(root.path());
    daemon.spawn().await;
    let pid = daemon.child.as_ref().unwrap().id().unwrap();
    let state = daemon.dir.path().to_path_buf();
    let artifacts = daemon.artifacts.clone();
    let first = std::fs::read(artifacts.join("daemon-1.log")).unwrap();
    assert!(!first.is_empty());
    let result = tokio::spawn(async move {
        let _owned = daemon;
        panic!("Injected scenario failure");
    })
    .await;
    assert!(result.unwrap_err().is_panic());
    assert!(!state.exists());
    assert_eq!(
        std::fs::read(artifacts.join("daemon-1.log")).unwrap(),
        first
    );
    // Poll this exact PID only; never search by port or process name.
    // 仅检查本测试持有的 PID，绝不按端口或进程名搜索。
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let alive = tokio::process::Command::new("kill")
                .args(["-0", &pid.to_string()])
                .output()
                .await
                .unwrap()
                .status
                .success();
            if !alive {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("Owned daemon was not reaped after panic");
}
