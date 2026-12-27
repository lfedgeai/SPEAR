#!/bin/sh
# Provision independent namespaces without changing existing data.
# 创建独立命名空间，不修改已有数据。
set -eu

: "${RUSTFS_ENDPOINT:?}" "${RUSTFS_ACCESS_KEY:?}" "${RUSTFS_SECRET_KEY:?}"
: "${OBJECTS_BUCKET:?}" "${PROJECT_FS_BUCKET:?}"
if [ "$OBJECTS_BUCKET" = "$PROJECT_FS_BUCKET" ]; then
  echo "Objects and ProjectFS require different buckets / Objects 与 ProjectFS 必须使用不同 bucket" >&2
  exit 1
fi

# Use the curl shipped in RustFS, with standard AWS SigV4 authentication.
# 使用 RustFS 自带的 curl，通过标准 AWS SigV4 认证。
s3() {
  curl --fail --silent --show-error --connect-timeout 3 --max-time 10 \
    --aws-sigv4 "aws:amz:${RUSTFS_REGION:-us-east-1}:s3" \
    --user "$RUSTFS_ACCESS_KEY:$RUSTFS_SECRET_KEY" "$@"
}

ensure_bucket() {
  s3 --head --output /dev/null "$RUSTFS_ENDPOINT/$1" \
    || s3 --request PUT "$RUSTFS_ENDPOINT/$1"
}

# Bound readiness retries; authentication and provisioning errors remain visible.
# 限制就绪重试次数，保留认证与初始化错误信息。
attempt=0
until ensure_bucket "$OBJECTS_BUCKET" && ensure_bucket "$PROJECT_FS_BUCKET"
do
  attempt=$((attempt + 1))
  if [ "$attempt" -ge 30 ]; then
    echo "RustFS bucket initialization failed / RustFS bucket 初始化失败" >&2
    exit 1
  fi
  sleep 2
done
