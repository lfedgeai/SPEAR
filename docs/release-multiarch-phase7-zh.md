# SPEAR 多架构发布 Phase 7

> 历史阶段文档。该阶段已完成，本文仅保留实施背景、边界与验收记录，不作为当前实现或当前发布操作入口。

本文档描述 SPEAR 发布体系的 Phase 7：把正式 release 产物从单一 Linux 架构扩展到更广泛的 Linux 多架构分发基线。

## 目标

Phase 7 的目标是在不改变 chart 安装路径的前提下，让正式 release 同时覆盖主流的 Linux x86_64 和 ARM64 环境。

本阶段完成后，一次带 tag 的 release 会发布：

- `sms` 的多架构 GHCR 镜像
- `spearlet` 的多架构 GHCR 镜像
- 同时覆盖 `amd64` 和 `arm64` 的 Linux GNU release 二进制

## Workflow 中的变化

GitHub Actions workflow：`.github/workflows/release.yaml`

Phase 7 主要增加两类发布扩展：

### 1. 多架构容器镜像

release workflow 现在会把这些 image tag 作为 manifest list 发布，并包含：

- `linux/amd64`
- `linux/arm64`

发布的 tag 包括：

- `ghcr.io/<owner>/spear-sms:vX.Y.Z`
- `ghcr.io/<owner>/spear-sms:latest`
- `ghcr.io/<owner>/spear-spearlet:vX.Y.Z`
- `ghcr.io/<owner>/spear-spearlet:latest`

### 2. 多架构 Linux release 二进制

release workflow 现在会额外构建并上传：

- `sms-linux-amd64-gnu`
- `sms-linux-arm64-gnu`
- `spearlet-linux-amd64-gnu`
- `spearlet-linux-arm64-gnu`

这些二进制分别来自：

- `x86_64-unknown-linux-gnu`
- `aarch64-unknown-linux-gnu`

交叉编译目标配置位于 `Cross.toml`。

## 为什么先做 GNU 二进制

Phase 7 刻意先落到 GNU Linux 二进制，而不是一上来就推进 musl / 静态二进制。

这样做是为了让第一次多架构扩展尽量贴近当前运行时假设，特别是：

- `rocksdb`
- `WasmEdge`
- 构建链中的其他原生依赖

这样可以把扩展范围控制得更小、更稳。

## 不变的部分

Phase 7 不会改变：

- 正式 Helm chart 安装路径
- `values.yaml` 里的默认 release 镜像名
- `values-dev.yaml` 里的本地开发覆盖逻辑
- release 版本一致性校验规则

chart 的安装方式与以前完全一致；Phase 7 只是扩展了同一个 image tag 与 release asset 集合所覆盖的架构。

## 使用示例

### 拉取多架构镜像

```bash
docker pull ghcr.io/lfedgeai/spear-sms:v0.2.3
docker pull ghcr.io/lfedgeai/spear-spearlet:v0.2.3
```

在 package 可拉取的前提下，容器运行时会根据宿主机架构自动选择正确的镜像变体。

### 下载 Linux 二进制

根据目标主机架构选择对应 release 附件：

- `sms-linux-amd64-gnu` 适用于 Linux x86_64
- `sms-linux-arm64-gnu` 适用于 Linux ARM64
- `spearlet-linux-amd64-gnu` 适用于 Linux x86_64
- `spearlet-linux-arm64-gnu` 适用于 Linux ARM64

下载之后：

```bash
chmod +x sms-linux-amd64-gnu spearlet-linux-amd64-gnu
```

### 使用 Helm OCI 安装

Phase 7 不会改变 chart 的拉取和安装命令：

```bash
helm pull oci://ghcr.io/lfedgeai/charts/spear --version 0.2.3
helm upgrade --install spear ./spear-0.2.3.tgz -n spear --create-namespace
```

## 当前边界

Phase 7 刻意只做到这层多架构基线：

- 仅覆盖 Linux
- 仅提供 GNU release 二进制
- 容器镜像仅覆盖 `amd64` 与 `arm64`

本阶段暂时不包括：

- macOS 二进制
- Windows 二进制
- musl / 静态 release 二进制
- 已签名附件
- SBOM / provenance

## 与其他 Phase 的关系

- Phase 6 负责证明 release 产物可以再次被消费
- Phase 7 负责扩大同一份 release 能覆盖的 Linux 运行环境
- 后续 phase 可以继续补签名、SBOM、provenance 和更完整的运行时验证
