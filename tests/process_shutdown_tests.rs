//! Exercise the container stop signal against both ready binaries.
//! 对两个已就绪的真实进程验证容器停机信号。
#![cfg(unix)]

use std::{net::TcpListener, process::Stdio, time::Duration};
use tokio::{process::Command, time::timeout};

#[tokio::test]
async fn sigterm_drains_ready_sms() {
    verify_exit(
        env!("CARGO_BIN_EXE_sms"),
        &["--db-type", "memory", "--disable-web-admin"],
    )
    .await;
}

#[tokio::test]
async fn sigterm_drains_ready_spearlet() {
    verify_exit(
        env!("CARGO_BIN_EXE_spearlet"),
        &["--storage-backend", "memory", "--auto-register", "false"],
    )
    .await;
}

async fn verify_exit(binary: &str, args: &[&str]) {
    let dir = tempfile::tempdir().unwrap();
    let port = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = port.local_addr().unwrap();
    let mut cmd = Command::new(binary);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("SMS_")
            || name.to_string_lossy().starts_with("SPEARLET_")
        {
            cmd.env_remove(name);
        }
    }
    cmd.current_dir(dir.path())
        .env("HOME", dir.path())
        .args(args)
        .args(["--grpc-addr", "127.0.0.1:0", "--http-addr"])
        .arg(addr.to_string())
        .stdout(Stdio::null())
        .kill_on_drop(true);
    drop(port);
    let mut process = cmd.spawn().unwrap();
    let client = reqwest::Client::new();
    timeout(Duration::from_secs(15), async {
        loop {
            assert_eq!(process.try_wait().unwrap(), None);
            if client
                .get(format!("http://{addr}/readyz"))
                .send()
                .await
                .is_ok_and(|r| r.status() == 200)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    // POSIX kill targets only our live child; a default signal exit has no exit code.
    // POSIX kill 仅发送给仍存活的子进程；默认信号终止不会返回正常退出码。
    let pid = process.id().unwrap();
    assert!(Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .await
        .unwrap()
        .success());
    let status = timeout(Duration::from_secs(8), process.wait())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(status.code(), Some(0));
    assert!(TcpListener::bind(addr).is_ok());
}
