# SPEAR 0.3.0 安装与升级

## 全新安装

`v0.3.0` 发布后，在新命名空间安装，并确保默认 StorageClass 能为 PVC 提供存储。在测试环境之外使用前，先核对卷大小、凭证和网络暴露范围。

```bash
helm install spear oci://ghcr.io/lfedgeai/charts/spear --version 0.3.0 \
  --namespace spear --create-namespace --wait --timeout 10m
kubectl -n spear get pods,pvc
```

SMS 与 Spearlet 镜像标签均为 `v0.3.0`，支持 Linux amd64 和 arm64。GitHub Release 也提供两种架构的 GNU Linux 二进制及 `SHA256SUMS` 校验清单。二进制使用 Cargo 默认的 Wasmi 后端；发布镜像使用 Dockerfile 默认的 WasmEdge 后端。

## 从 0.2.3 升级

Helm 默认配置中，SMS 元数据从 sled 切换到 RocksDB，Objects 从本地文件切换到持久化 RustFS。ProjectFS 使用独立 S3 bucket（`sms-project-fs`，与 `sms-objects` 分开）。修改 Helm values 不会转换数据库，也不会搬迁已有内容。

1. 导出当前 Helm values 和 manifest，确认实际使用的后端、卷、bucket 和前缀，并停止写入。备份元数据、对象、项目文件及访问它们所需的凭证。修改现有部署前，先验证副本能恢复。
2. 用数据副本在隔离命名空间演练，不要挂载在线卷，也不要让 RocksDB 打开 sled 数据目录。如果无法验证受支持的元数据迁移路径和已有记录，**请让原部署继续运行 0.2.3**，另建空环境评估 0.3.0。
3. 切换对象存储时，按原键复制并校验内容，同时保留对应元数据。ProjectFS 后端选项见[存储指南](./docker-local-guide-zh.md)。重启后检查旧项目文件、旧对象以及新数据的写入和读取；仅凭 Pod 健康不足以确认迁移成功。
4. 验证恢复的副本后再切换。验收前保留旧部署和备份。单独执行 Helm rollback 不会回退存储变更；不要把删除 PVC 作为升级步骤。
