# SPEAR 正式安装 Phase 5

> 历史阶段文档。该阶段已完成，本文仅保留实施背景、边界与验收记录，不作为当前实现或当前发布操作入口。

本文档描述 SPEAR 发布体系中的 Phase 5：在已有的 GitHub Release、GHCR image 和 Helm OCI chart 基础上，把正式安装体验收口成一条可以直接使用的默认路径。

## 目标

Phase 5 的核心目标不是新增新的分发通道，而是让“正式 release 怎么安装”变得清晰且可直接执行。

在当前仓库状态中：

- `values.yaml` 默认指向正式 release 镜像
- `values-dev.yaml` 明确覆盖回本地开发镜像
- 正式 Helm 安装不再要求额外 `--set image.repository/tag`
- 本地开发和 `kind` 验证路径继续保持不变

## 当前默认值

当前 Helm 默认镜像值为：

- `sms.image.repository = ghcr.io/lfedgeai/spear-sms`
- `sms.image.tag = v0.2.3`
- `spearlet.image.repository = ghcr.io/lfedgeai/spear-spearlet`
- `spearlet.image.tag = v0.2.3`

这意味着正式 chart 默认值已经和 Phase 3/4 的正式分发产物对齐。

## 本地开发路径如何保持可用

`values-dev.yaml` 当前会显式覆盖：

- `sms.image.repository = spear-sms`
- `sms.image.tag = latest`
- `spearlet.image.repository = spear-spearlet`
- `spearlet.image.tag = latest`

因此：

- 正式安装默认使用 GHCR release 镜像
- 本地开发和 `kind` 验证继续使用你本机 build/load 的镜像

这两条路径现在已经解耦，不再互相影响。

## 正式安装方式

### 1. 直接拉取 Docker image

```bash
docker pull ghcr.io/lfedgeai/spear-sms:v0.2.3
docker pull ghcr.io/lfedgeai/spear-spearlet:v0.2.3
```

如果你希望跟随最新稳定 release，也可以使用：

```bash
docker pull ghcr.io/lfedgeai/spear-sms:latest
docker pull ghcr.io/lfedgeai/spear-spearlet:latest
```

### 2. 直接安装 Helm OCI chart

```bash
helm install spear oci://ghcr.io/lfedgeai/charts/spear \
  --version 0.2.3 \
  -n spear \
  --create-namespace
```

如果你只想先拉下来检查：

```bash
helm pull oci://ghcr.io/lfedgeai/charts/spear --version 0.2.3
helm show values oci://ghcr.io/lfedgeai/charts/spear --version 0.2.3
```

### 3. 安装 dev 路径

如果你的目标不是正式安装，而是本地开发或本地 `kind` 验证，请继续使用源码仓库里的 dev overlay：

```bash
helm upgrade --install spear deploy/helm/spear \
  -n spear \
  --create-namespace \
  -f deploy/helm/spear/values-dev.yaml
```

这条路径会继续使用本地开发镜像，而不是 GHCR release 镜像。

## 版本规则

当前规则仍然保持一致：

- Git tag：`vX.Y.Z`
- Docker image tag：`vX.Y.Z`
- Helm chart version：`X.Y.Z`
- `values.yaml` 默认 image tag：`vX.Y.Z`

例如：

- Git tag：`v0.2.3`
- Docker image：`ghcr.io/lfedgeai/spear-sms:v0.2.3`
- OCI chart：`oci://ghcr.io/lfedgeai/charts/spear --version 0.2.3`

## release workflow 的保护

当前 release workflow 会额外校验：

- `Cargo.toml` 版本
- `Chart.yaml version`
- `Chart.yaml appVersion`
- `values.yaml` 里的默认 image repository
- `values.yaml` 里的默认 image tag

这些值都必须与当前 release 的 Git tag 保持一致。

这样可以避免出现下面这种问题：

- Release 页面是一个版本
- OCI chart 是另一个版本
- Helm 默认值又指向第三个镜像 tag

## 当前状态

Phase 5 完成后，仓库里的安装路径已经分成两条明确主线：

### 正式安装

- GHCR image
- Helm OCI chart
- `values.yaml` 默认值直接可用

### 本地开发

- Docker Compose
- `kind + Helm`
- `values-dev.yaml` 显式覆盖本地开发镜像

## 下一步

在当前阶段之后，更值得继续做的是增强项，而不是继续大改默认安装逻辑。

接下来的两个增强阶段已经由后续发布文档覆盖：

- Phase 6：[release-validation-phase6-zh.md](./release-validation-phase6-zh.md)
- Phase 7：[release-multiarch-phase7-zh.md](./release-multiarch-phase7-zh.md)

后面仍值得继续补充的增强项包括：

- image/chart 签名
- SBOM / provenance
