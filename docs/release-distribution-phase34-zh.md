# SPEAR 分发发布 Phase 3 与 Phase 4

> 历史阶段文档。该阶段已完成，本文仅保留实施背景、边界与验收记录，不作为当前实现或当前发布操作入口。

本文档描述 SPEAR 发布体系中的 Phase 3 与 Phase 4：

- Phase 3：把 `sms` 和 `spearlet` Docker image 发布到 GHCR
- Phase 4：把 `spear` Helm chart 发布到 OCI registry

这两个阶段建立的是正式分发通道；在当前仓库状态中，后续 Phase 5 已经基于这些分发通道把默认安装体验继续收口。

## 目标

在 Phase 2 的 GitHub Release 附件基础上，进一步提供两条标准分发路径：

- 容器用户可以直接从 GHCR 拉取 `spear-sms` / `spear-spearlet`
- Helm 用户可以直接从 OCI registry 拉取 `spear` chart

## 当前实现

当前 workflow：`.github/workflows/release.yaml`

在 push `vX.Y.Z` tag 时，除了 Phase 2 已有的二进制和 chart 附件上传之外，还会继续执行：

- 构建并推送 `sms` image 到 GHCR
- 构建并推送 `spearlet` image 到 GHCR
- 登录 GHCR 的 Helm OCI registry
- 把 `spear-<version>.tgz` 推送到 `oci://ghcr.io/<owner>/charts`

其中 `<owner>` 使用 GitHub repository owner 的小写形式。

## Docker image 产物

每次正式 release 会推送：

- `ghcr.io/<owner>/spear-sms:vX.Y.Z`
- `ghcr.io/<owner>/spear-sms:latest`
- `ghcr.io/<owner>/spear-spearlet:vX.Y.Z`
- `ghcr.io/<owner>/spear-spearlet:latest`

当前阶段使用单架构：

- `linux/amd64`

多架构属于后续增强项，不在当前阶段完成。

## Helm OCI chart 产物

每次正式 release 会推送：

- `oci://ghcr.io/<owner>/charts/spear --version X.Y.Z`

注意这里的规则是：

- Git tag 使用：`vX.Y.Z`
- Helm chart 版本使用：`X.Y.Z`

例如：

- Git tag：`v0.2.3`
- OCI chart：`oci://ghcr.io/<owner>/charts/spear --version 0.2.3`

## 使用方式

### 1. 拉取 Docker image

```bash
docker pull ghcr.io/<owner>/spear-sms:v0.2.3
docker pull ghcr.io/<owner>/spear-spearlet:v0.2.3
```

如果你需要跟随最新稳定 release，也可以使用：

```bash
docker pull ghcr.io/<owner>/spear-sms:latest
docker pull ghcr.io/<owner>/spear-spearlet:latest
```

### 2. 拉取 Helm chart

```bash
helm pull oci://ghcr.io/<owner>/charts/spear --version 0.2.3
```

也可以直接安装：

```bash
helm install spear oci://ghcr.io/<owner>/charts/spear \
  --version 0.2.3 \
  -n spear \
  --create-namespace
```

## 与 Phase 5 的关系

Phase 3/4 负责把正式分发通道建起来：

- GHCR image
- Helm OCI chart

Phase 5 则在此基础上继续把默认安装体验收口：

- `values.yaml` 默认指向正式 GHCR release 镜像
- `values-dev.yaml` 显式覆盖回本地开发镜像名

因此在当前仓库状态中：

- 正式安装可以直接使用默认 chart values
- 本地开发和 `kind` 验证继续通过 `values-dev.yaml` 走本地镜像

## 当前不做的事情

Phase 3/4 当前不做：

- 不做多架构 image
- 不做 image/chart 签名
- 不做 SBOM / provenance

这些事情放到后续增强阶段中完成。

## 验收标准

当一次 release 成功后，应至少满足：

1. GitHub Release 页面仍有：
   - `sms-linux-amd64`
   - `spearlet-linux-amd64`
   - `spear-<version>.tgz`
   - `SHA256SUMS`
2. GHCR 中存在：
   - `ghcr.io/<owner>/spear-sms:vX.Y.Z`
   - `ghcr.io/<owner>/spear-spearlet:vX.Y.Z`
3. OCI registry 中存在：
   - `oci://ghcr.io/<owner>/charts/spear --version X.Y.Z`
4. 用户可以：
   - `docker pull` 对应镜像
   - `helm pull` 对应 chart

## 下一步

Phase 3/4 完成后，下一步应继续关注增强项，例如：

- 多架构 image / chart 验证
- image/chart 签名
- SBOM / provenance
