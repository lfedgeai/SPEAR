//! Mounted Linux binary acceptance using the shared owned-resource fixture.
//! 挂载 Linux 二进制验收，复用共享的资源所有权夹具。
#[path = "common/image_resources.rs"]
mod resources;

use resources::{docker, Resources};
use std::path::PathBuf;
use std::time::Duration;

fn to_abs_path(p: PathBuf) -> PathBuf {
    if p.is_absolute() {
        return p;
    }
    std::env::current_dir().unwrap().join(p)
}

fn canonical_or_abs(p: PathBuf) -> PathBuf {
    if p.exists() {
        std::fs::canonicalize(&p).unwrap_or_else(|_| to_abs_path(p))
    } else {
        to_abs_path(p)
    }
}

fn target_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("CARGO_TARGET_DIR") {
        canonical_or_abs(PathBuf::from(dir))
    } else {
        canonical_or_abs(PathBuf::from("target"))
    }
}

fn binary_path(name: &str) -> PathBuf {
    // Prefer externally provided binary directory (Linux target) / 优先使用外部提供的二进制目录（Linux目标）
    if let Ok(dir) = std::env::var("E2E_BIN_DIR") {
        let mut p = PathBuf::from(dir);
        p.push(name);
        return canonical_or_abs(p);
    }
    // Fallback to debug / 回退到debug
    let mut p = target_dir();
    p.push("debug");
    p.push(name);
    canonical_or_abs(p)
}

fn build_dir_for_current_mode() -> PathBuf {
    if let Ok(dir) = std::env::var("E2E_BIN_DIR") {
        let mut p = PathBuf::from(dir);
        p.push("build");
        return canonical_or_abs(p);
    }
    let mut p = target_dir();
    p.push("debug");
    p.push("build");
    canonical_or_abs(p)
}

fn find_wasmedge_lib_dir() -> Option<PathBuf> {
    let build_dir = build_dir_for_current_mode();
    let entries = std::fs::read_dir(&build_dir).ok()?;
    for ent in entries.flatten() {
        let ty = ent.file_type().ok()?;
        if !ty.is_dir() {
            continue;
        }
        let name = ent.file_name().to_string_lossy().to_string();
        if !name.starts_with("wasmedge-sys-") {
            continue;
        }
        let standalone = ent.path().join("out").join("standalone");
        let s_entries = std::fs::read_dir(&standalone).ok()?;
        for s in s_entries.flatten() {
            let sty = s.file_type().ok()?;
            if !sty.is_dir() {
                continue;
            }
            let sname = s.file_name().to_string_lossy().to_string();
            if !sname.starts_with("WasmEdge-") {
                continue;
            }
            let lib64 = s.path().join("lib64");
            if lib64.exists() {
                return Some(canonical_or_abs(lib64));
            }
        }
    }
    None
}

fn write_spearlet_e2e_config(dir: &std::path::Path) -> PathBuf {
    let path = dir.join("spearlet.toml");
    let toml = r#"
[[spearlet.ai.backends]]
name = "stub_local"
api_profile = "stub"
provider_name = "internal"
base_url = ""
hosting = "local"
weight = 100
priority = 0
ops = ["chat_completions"]
features = []
transports = ["memory"]

[[spearlet.ai.backends]]
name = "stub_remote"
api_profile = "stub"
provider_name = "internal"
# Stub execution stays in memory; this endpoint only models remote hosting.
# Stub 仍在内存执行，此 endpoint 仅用于表达 remote hosting。
base_url = "http://stub.invalid"
hosting = "remote"
weight = 100
priority = 0
ops = ["chat_completions"]
features = []
transports = ["memory"]
"#;
    std::fs::write(&path, toml.trim_start()).unwrap();
    canonical_or_abs(path)
}

#[tokio::test]
#[ignore = "Requires Docker and Linux binaries / 需要 Docker 和 Linux 二进制"]
async fn e2e_spearlet_connects_to_sms_with_testcontainers() {
    assert!(
        cfg!(target_os = "linux") || std::env::var_os("E2E_BIN_DIR").is_some(),
        "Set E2E_BIN_DIR to Linux binaries / 请提供 Linux 二进制目录"
    );
    let mut owned = Resources::new().await;
    let sms = start(&mut owned, "sms").await;
    let sms_http = Resources::address(&sms, 8080).await;
    let sms_health = wait_json(&format!("http://{sms_http}/health"), |_| true).await;
    assert_eq!(sms_health["service"], "sms");
    assert_eq!(sms_health["status"], "healthy");

    let worker = start(&mut owned, "spearlet").await;
    let worker_http = Resources::address(&worker, 8080).await;
    let health = wait_json(&format!("http://{worker_http}/health"), |_| true).await;
    assert_eq!(health["service"], "spearlet");
    assert_eq!(health["status"], "healthy");
    let nodes = wait_json(&format!("http://{sms_http}/api/v1/nodes"), |body| {
        body["nodes"]
            .as_array()
            .is_some_and(|nodes| nodes.len() == 1 && nodes[0]["status"] == "online")
    })
    .await;
    println!("E2E_REGISTRATION {nodes}");
    for id in [&worker, &sms] {
        docker(&["stop", "--time", "10", id]).await;
        assert_eq!(
            docker(&["inspect", "--format", "{{.State.ExitCode}}", id]).await,
            "0"
        );
    }
    owned.finish().await;
}

async fn start(owned: &mut Resources, name: &str) -> String {
    let binary = binary_path(name);
    assert!(binary.is_file(), "Missing binary: {}", binary.display());
    let image = std::env::var("E2E_DOCKER_IMAGE").unwrap_or_else(|_| "debian:trixie-slim".into());
    let config = write_spearlet_e2e_config(&owned.artifacts);
    let mut options = vec![
        "-p".into(),
        "127.0.0.1::8080".into(),
        "--workdir".into(),
        "/tmp".into(),
        "--entrypoint".into(),
        format!("/usr/local/bin/{name}"),
        "-v".into(),
        format!("{}:/usr/local/bin/{name}:ro", binary.display()),
        "-v".into(),
        format!("{}:/etc/spearlet.toml:ro", config.display()),
    ];
    if std::env::var("WASM_BACKEND").unwrap_or_else(|_| "wasmi".into()) == "wasmedge" {
        let libs = std::env::var_os("E2E_WASMEDGE_LIB_DIR")
            .map(PathBuf::from)
            .or_else(find_wasmedge_lib_dir)
            .expect("Missing Linux WasmEdge lib64 directory");
        options.extend([
            "-v".into(),
            format!("{}:/opt/wasmedge/lib:ro", canonical_or_abs(libs).display()),
            "-e".into(),
            "LD_LIBRARY_PATH=/opt/wasmedge/lib".into(),
        ]);
    }
    let command = if name == "sms" {
        vec![
            "--grpc-addr",
            "0.0.0.0:50051",
            "--http-addr",
            "0.0.0.0:8080",
        ]
    } else {
        vec![
            "--config",
            "/etc/spearlet.toml",
            "--grpc-addr",
            "0.0.0.0:50052",
            "--http-addr",
            "0.0.0.0:8080",
            "--sms-grpc-addr",
            "sms:50051",
            "--sms-http-addr",
            "sms:8080",
        ]
    };
    owned
        .start(
            name,
            &image,
            &options.iter().map(String::as_str).collect::<Vec<_>>(),
            &command,
        )
        .await
}

async fn wait_json(url: &str, ready: impl Fn(&serde_json::Value) -> bool) -> serde_json::Value {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Ok(response) = client.get(url).send().await {
                if response.status().is_success() {
                    if let Ok(body) = response.json::<serde_json::Value>().await {
                        if ready(&body) {
                            return body;
                        }
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("Service readiness/registration timed out")
}
