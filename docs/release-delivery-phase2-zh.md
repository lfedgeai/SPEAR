# SPEAR 发布交付 Phase 2

> 历史阶段文档。该阶段已完成，本文仅保留实施背景、边界与验收记录，不作为当前实现或当前发布操作入口。

本文档描述 SPEAR 发布体系的 Phase 2：基于现有 `v0.2.2` 发布线继续推进，并以即将发布的 `v0.2.3` 作为当前示例版本，建立最小可用的 GitHub Release 交付闭环。

## 目标

Phase 2 只解决“正式 release 能稳定产出什么”这个问题，不提前引入 Docker registry 发布和 Helm OCI 分发。

本阶段完成后，推送版本 tag 时会自动：

- 校验 tag 与仓库内部版本是否一致
- 构建 `sms` 和 `spearlet` release 二进制
- 对 Helm chart 执行 `lint`
- 打包 `spear` Helm chart
- 生成 release 附件的 `SHA256SUMS`
- 创建 GitHub Release 并上传这些附件

## 触发条件

- GitHub Actions workflow：`.github/workflows/release.yaml`
- 触发方式：push `vX.Y.Z` tag

例如：

```bash
git tag v0.2.3
git push origin v0.2.3
```

## Workflow 分工

SPEAR 现在有意把常规 CI 和正式 release workflow 分开：

- `.github/workflows/core-build.yaml`
  - 在 PR 上运行
  - 在 `main` 分支 push 时运行
  - 支持手动 `workflow_dispatch`
- `.github/workflows/release.yaml`
  - 只在 push `vX.Y.Z` tag 时运行

这样做的目的是避免正式 release tag 再次触发通用 build-and-test workflow，从而减少发版过程中的重复 run。

## 版本对齐规则

workflow 在真正构建 release 之前，会先检查以下版本字段是否与 tag 对齐：

- `Cargo.toml` 的 `version`
- `deploy/helm/spear/Chart.yaml` 的 `version`
- `deploy/helm/spear/Chart.yaml` 的 `appVersion`

如果 tag 是 `v0.2.3`，那么这些字段都必须是 `0.2.3`。

这样可以避免出现下面这种常见问题：

- GitHub Release 显示一个版本
- Helm chart 是另一个版本
- 二进制内部版本又是第三个版本

## Release 附件

当前 Phase 2 的 GitHub Release 会上传这些文件：

- `sms-linux-amd64`
- `spearlet-linux-amd64`
- `spear-<version>.tgz`
- `SHA256SUMS`

其中：

- `sms-linux-amd64`
  - Linux AMD64 的 `sms` release 二进制
- `spearlet-linux-amd64`
  - Linux AMD64 的 `spearlet` release 二进制
- `spear-<version>.tgz`
  - 通过 `helm package deploy/helm/spear` 打包出的 chart，例如 `spear-0.2.3.tgz`
- `SHA256SUMS`
  - 当前 release 附件的 SHA256 校验和

## 当前范围

Phase 2 刻意只覆盖最小 release 闭环，当前不做：

- Docker image 推送到 GHCR
- Helm chart 推送到 OCI registry
- 多架构二进制或多架构镜像
- 签名、SBOM、provenance
- 自动生成复杂 changelog

这些内容分别留给后续 phase。

## 使用方式

### 1. 下载二进制

用户可以从 GitHub Release 页面直接下载：

- `sms-linux-amd64`
- `spearlet-linux-amd64`

下载后可自行放到 Linux 主机上并赋予执行权限：

```bash
chmod +x sms-linux-amd64 spearlet-linux-amd64
```

### 2. 下载 Helm chart

用户可以从 GitHub Release 页面下载：

- `spear-<version>.tgz`

然后直接安装：

```bash
helm upgrade --install spear ./spear-0.2.3.tgz \
  -n spear \
  --create-namespace \
  -f deploy/helm/spear/values-dev.yaml
```

如果是在其他目录执行，也可以直接使用下载后的本地文件路径。

### 3. 校验附件

可以用 `SHA256SUMS` 做完整性校验：

```bash
sha256sum -c SHA256SUMS
```

## 本地验证

在真正 push tag 之前，建议本地至少执行：

```bash
make build-release
helm lint deploy/helm/spear
helm package deploy/helm/spear --destination /tmp/spear-release
```

如果你要提前检查版本是否对齐，可以确认：

- `Cargo.toml` 版本
- `Chart.yaml version`
- `Chart.yaml appVersion`

都已经与下一个计划发布的 tag 保持一致。

## 与后续 Phase 的关系

Phase 2 完成后，发布体系会进入一个“可下载、可安装，但还没有正式 registry 分发”的状态。

下一步建议：

- Phase 3：发布 `spear-sms` / `spear-spearlet` Docker image 到 GHCR
- Phase 4：把 Helm chart 发布到 OCI registry
