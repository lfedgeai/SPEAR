//! Execute Dockerfile backend selection without building images or accessing the network.
//! 无需构建镜像或访问网络，直接执行 Dockerfile 的后端选择。
use std::process::{Command, Output};

const SMS: &str = include_str!("../deploy/docker/sms/Dockerfile");
const SPEARLET: &str = include_str!("../deploy/docker/spearlet/Dockerfile");
const UNIFIED: &str = include_str!("../deploy/docker/spear/Dockerfile");

fn select_backend(dockerfile: &str, backend: &str) -> Output {
    // Exercise the actual build branch; do not duplicate its selection logic in the test.
    // 执行真实构建分支，不在测试中复制后端选择逻辑。
    let (_, remainder) = dockerfile
        .split_once("case \"${WASM_BACKEND}\" in")
        .expect("Dockerfile backend selection");
    let (branches, _) = remainder.split_once("esac;").expect("case terminator");
    let script = format!(
        "set -eu; cargo_feature_args=''; case \"$WASM_BACKEND\" in{branches}esac; \
         printf '%s\\n' \"$cargo_feature_args\""
    );
    Command::new("sh")
        .args(["-c", &script])
        .env("WASM_BACKEND", backend)
        .output()
        .unwrap()
}

#[test]
fn sms_images_keep_durable_metadata_and_direct_uploads_for_each_backend() {
    for dockerfile in [SMS, UNIFIED] {
        for backend in ["wasmi", "wasmedge"] {
            let result = select_backend(dockerfile, backend);
            assert!(result.status.success(), "{:?}", result.stderr);
            assert_eq!(
                result.stdout,
                format!("--no-default-features --features {backend},rocksdb,sms-rustfs\n")
                    .into_bytes()
            );
            assert_eq!(result.stderr, b"");
        }
    }
}

#[test]
fn spearlet_images_select_only_the_requested_wasm_backend() {
    for (backend, features) in [("wasmi", "wasmi"), ("wasmedge", "wasmedge,rocksdb")] {
        let result = select_backend(SPEARLET, backend);
        assert!(result.status.success(), "{:?}", result.stderr);
        assert_eq!(
            result.stdout,
            format!("--no-default-features --features {features}\n").into_bytes()
        );
        assert_eq!(result.stderr, b"");
    }
}

#[test]
fn images_reject_unknown_backends_without_build_arguments() {
    for dockerfile in [SMS, SPEARLET, UNIFIED] {
        let result = select_backend(dockerfile, "invalid");
        assert_eq!(result.status.code(), Some(1));
        assert_eq!(result.stdout, b"");
        assert_eq!(result.stderr, b"unsupported WASM_BACKEND: invalid\n");
    }
}
