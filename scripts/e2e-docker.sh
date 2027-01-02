#!/usr/bin/env bash
# The Rust fixture owns all Docker resources; this wrapper never removes named containers.
# 所有 Docker 资源由 Rust 夹具持有；此包装脚本绝不按名称删除容器。
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

OS="$(uname -s)"
WASM_BACKEND="${WASM_BACKEND:-wasmi}"
case "$WASM_BACKEND" in
  wasmi|wasmedge) ;;
  *) echo "unsupported WASM_BACKEND / 不支持的 WASM_BACKEND: $WASM_BACKEND" >&2; exit 2 ;;
esac
export WASM_BACKEND
if [[ "$OS" != Linux && -z "${E2E_BIN_DIR:-}" ]]; then
  if [[ "${E2E_LINUX:-0}" == 1 ]]; then
    exec make e2e-linux
  fi
  echo "set E2E_BIN_DIR to Linux binaries / 请设置 Linux 二进制目录" >&2
  exit 2
fi

docker info >/dev/null
features="$WASM_BACKEND,rocksdb,sms-rustfs"
if [[ -z "${E2E_BIN_DIR:-}" ]]; then
  bash scripts/cargo.sh build --locked -p spear-next --no-default-features \
    --features "$features" --bin sms --bin spearlet
fi
exec bash scripts/cargo.sh test --locked -p spear-next --no-default-features \
  --features "$features" --test testcontainers_e2e -- --ignored --nocapture --test-threads=1
