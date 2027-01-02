#!/usr/bin/env bash
# Select isolated suites explicitly; missing prerequisites are failures, not passes.
# 显式选择隔离套件；缺少前置条件是失败，而非通过。
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

E2E_SUITES="${E2E_SUITES:-auto}"
if [[ "$E2E_SUITES" == "auto" ]]; then
  E2E_SUITES="storage,project-fs"
fi

if [[ "${1:-}" == "--list" ]]; then
  printf '%s\n' \
    'storage: RustFS BlobStore and immutable upload contracts / RustFS 存储与不可变上传契约' \
    'project-fs: native SMS and two Spearlets / 原生 SMS 与两个 Spearlet' \
    'image: Linux runtime image; requires E2E_IMAGE / Linux 运行时镜像，需 E2E_IMAGE' \
    'docker: isolated Linux mounted-binary connectivity / 隔离的 Linux 挂载二进制连通性' \
    'compose: isolated Compose smoke; requires E2E_IMAGE / 隔离 Compose 冒烟，需 E2E_IMAGE'
  exit 0
elif [[ $# -ne 0 ]]; then
  echo "usage: E2E_SUITES=storage,project-fs,image bash scripts/e2e.sh [--list]" >&2
  exit 2
fi

# Validate the whole selection before starting any expensive or stateful work.
# 开始任何耗时或有状态操作前，先校验整个套件选择。
if [[ "$E2E_SUITES" == ,* || "$E2E_SUITES" == *, || "$E2E_SUITES" == *,,* ]]; then
  echo "empty E2E suite / E2E 套件不能为空" >&2
  exit 2
fi
IFS=',' read -r -a suites <<<"$E2E_SUITES"
for suite in "${suites[@]}"; do
  case "$suite" in
    storage|project-fs|image|docker|compose) ;;
    *) echo "unknown suite / 未知套件: $suite" >&2; exit 2 ;;
  esac
  if [[ "$suite" == image && -z "${E2E_IMAGE:-}" ]]; then
    echo "image suite requires E2E_IMAGE / 镜像套件需要 E2E_IMAGE" >&2
    exit 2
  fi
  if [[ "$suite" == compose && -z "${E2E_IMAGE:-}" ]]; then
    echo "compose suite requires E2E_IMAGE / Compose 套件需要 E2E_IMAGE" >&2
    exit 2
  fi
  if [[ "$suite" == docker && "$(uname -s)" != Linux && "${E2E_LINUX:-0}" != 1 && -z "${E2E_BIN_DIR:-}" ]]; then
    echo "docker suite requires Linux binaries; use image or E2E_LINUX=1 / 需要 Linux 二进制，请选 image 或设置 E2E_LINUX=1" >&2
    exit 2
  fi
done

docker info >/dev/null
E2E_ARTIFACT_DIR="${E2E_ARTIFACT_DIR:-$(mktemp -d "${TMPDIR:-/tmp}/spear-e2e.XXXXXX")}"
mkdir -p "$E2E_ARTIFACT_DIR"
export E2E_ARTIFACT_DIR
echo "E2E artifacts / E2E 产物: $E2E_ARTIFACT_DIR"
cargo_args=(test --locked -p spear-next --no-default-features --features wasmi,rocksdb,sms-rustfs)
test_args=(-- --ignored --nocapture --test-threads=1)

run_suite() {
  local suite="$1"
  case "$suite" in
    storage)
      bash scripts/cargo.sh "${cargo_args[@]}" \
        --test rustfs_blobstore_e2e --test project_fs_upload_integration "${test_args[@]}"
      ;;
    project-fs)
      bash scripts/cargo.sh "${cargo_args[@]}" \
        --test project_fs_daemon_integration "${test_args[@]}"
      ;;
    image)
      docker image inspect "$E2E_IMAGE" >/dev/null
      bash scripts/cargo.sh "${cargo_args[@]}" \
        --test project_fs_image_e2e "${test_args[@]}"
      ;;
    docker) bash scripts/e2e-docker.sh ;;
    compose) bash scripts/e2e-compose-rustfs.sh ;;
  esac
}

for suite in "${suites[@]}"; do
  run_suite "$suite" 2>&1 | tee "$E2E_ARTIFACT_DIR/$suite.log"
done
