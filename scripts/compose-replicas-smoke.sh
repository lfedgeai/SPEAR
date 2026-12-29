#!/usr/bin/env bash
# Verify a running multi-worker stack without changing it / 只读验证运行中的多节点栈。
set -euo pipefail

expected=${1:?Usage: bash scripts/compose-replicas-smoke.sh COUNT}
root=$(cd "$(dirname "$0")/.." && pwd)
compose=(docker compose -f "$root/deploy/docker/compose.local.yaml")
workers=$("${compose[@]}" ps --status running -q spearlet)
count=$(printf '%s\n' "$workers" | awk 'NF {n++} END {print n+0}')
if [[ "$count" != "$expected" || "$count" -lt 2 ]]; then
  echo "Expected $expected running workers (minimum 2), found $count / 运行节点数量不符" >&2
  exit 1
fi

# Use curl already present in RustFS on the Compose network / 使用 Compose 网络内 RustFS 自带的 curl。
fetch=("${compose[@]}" exec -T rustfs curl -fsS --max-time 5)
nodes=$("${fetch[@]}" http://sms:8080/api/v1/nodes)
while read -r worker; do
  host=$(docker inspect --format '{{.Config.Hostname}}' "$worker")
  ip=$(docker inspect --format '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$worker")
  # Ignore retired identities still waiting for heartbeat expiry / 忽略心跳尚未过期的旧节点身份。
  port=$(jq -er --arg host "$host" --arg ip "$ip" '
    [.nodes[] | select(.metadata.name == $host and .ip_address == $ip and .status == "online")]
    | select(length == 1) | .[0].http_port' <<< "$nodes")
  "${fetch[@]}" "http://$ip:$port/health" </dev/null | jq -e '.service == "spearlet" and .status == "healthy"' >/dev/null
  printf '%s %s:%s healthy\n' "$host" "$ip" "$port"
done <<< "$workers"
