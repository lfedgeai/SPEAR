#!/usr/bin/env bash
set -euo pipefail

# Run the real Compose topology under a unique project and random loopback ports.
# 使用唯一项目和随机回环端口运行真实 Compose 拓扑。

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

: "${E2E_IMAGE:?Set E2E_IMAGE to a local unified runtime image / 请指定本地统一运行时镜像}"
command -v python3 >/dev/null
docker info >/dev/null
docker image inspect "$E2E_IMAGE" >/dev/null
docker image inspect "${E2E_RUSTFS_IMAGE:-rustfs/rustfs:latest}" >/dev/null

# Ignore inherited development project names, URLs and master keys.
# 忽略继承的开发项目名、URL 和主密钥。
COMPOSE_PROJECT_NAME="spear-e2e-$(python3 -c 'import uuid; print(uuid.uuid4().hex)')"
COMPOSE_FILE="$ROOT_DIR/deploy/docker/compose.local.yaml"
COMPOSE_OVERRIDE_FILE="$ROOT_DIR/deploy/docker/compose.e2e.yaml"
SMS_CREDENTIAL_MASTER_KEY="compose-e2e-${COMPOSE_PROJECT_NAME}"
RUSTFS_ACCESS_KEY="e2e-access"
RUSTFS_SECRET_KEY="e2e-secret-${COMPOSE_PROJECT_NAME}"
export COMPOSE_PROJECT_NAME COMPOSE_FILE COMPOSE_OVERRIDE_FILE
export SMS_CREDENTIAL_MASTER_KEY RUSTFS_ACCESS_KEY RUSTFS_SECRET_KEY
compose=(docker compose --env-file /dev/null -p "$COMPOSE_PROJECT_NAME" -f "$COMPOSE_FILE" -f "$COMPOSE_OVERRIDE_FILE")
artifacts="${E2E_ARTIFACT_DIR:-${TMPDIR:-/tmp}}/$COMPOSE_PROJECT_NAME"
mkdir -p "$artifacts"
printf '%s\n' "$COMPOSE_PROJECT_NAME" > "$artifacts/project.txt"
echo "Compose E2E artifacts / Compose E2E 产物: $artifacts"
"${compose[@]}" config --quiet

cleanup() {
  local status=$?
  trap - EXIT
  set +e
  "${compose[@]}" logs --no-color > "$artifacts/compose.log" 2>&1
  "${compose[@]}" ps --all --format json > "$artifacts/state.json" 2>&1
  "${compose[@]}" down --volumes --timeout 10 > "$artifacts/cleanup.log" 2>&1
  local cleanup_status=$?
  if [[ $cleanup_status != 0 ]]; then
    cat "$artifacts/cleanup.log" >&2
    if [[ $status == 0 ]]; then status=$cleanup_status; fi
  fi
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

"${compose[@]}" up -d --no-build --pull never
SMS_BASE_URL="http://$("${compose[@]}" port sms 8081)"
RUSTFS_BASE_URL="http://$("${compose[@]}" port rustfs 9000)"
export SMS_BASE_URL RUSTFS_BASE_URL
python3 scripts/compose-credentials-smoke.py create | tee "$artifacts/credentials-before.json"
bash scripts/compose-rustfs-smoke.sh | tee "$artifacts/objects.json"
"${compose[@]}" restart sms
# Docker may assign a new host port on restart / Docker 重启时可能重新分配宿主机端口。
SMS_BASE_URL="http://$("${compose[@]}" port sms 8081)"
python3 scripts/compose-credentials-smoke.py recover | tee "$artifacts/credentials-after.json"
