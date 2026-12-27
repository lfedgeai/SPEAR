# SPEAR 发布校验 Phase 6

> 历史阶段文档。该阶段已完成，本文仅保留实施背景、边界与验收记录，不作为当前实现或当前发布操作入口。

本文档描述 SPEAR 发布体系的 Phase 6：补齐发布后校验，让一次带 tag 的正式 release 不再只要求“发布动作成功”，而是要求“发布产物能够再次被下载、校验和渲染”。

## 目标

Phase 6 解决的是“publish job 成功”和“用户真的能消费这些产物”之间的落差。

本阶段完成后，每次正式 release 还会额外执行一个 smoke validation job，用来：

- 从 GitHub Release 页面把附件重新下载回来
- 对已发布二进制和 chart 包重新校验 `SHA256SUMS`
- 校验 GHCR 中对应的容器镜像 tag 确实存在
- 校验 Helm OCI chart 可以再次被拉取并重新渲染

## Workflow 范围

- GitHub Actions workflow：`.github/workflows/release.yaml`
- 校验 job：`release-smoke`
- 触发方式：push `vX.Y.Z` tag

这个 smoke validation job 会在发布 job 已经完成以下动作之后再执行：

- 创建 GitHub Release
- 上传二进制附件
- 推送容器镜像
- 推送 Helm OCI chart

## 校验内容

### 1. GitHub Release 附件

smoke job 会从当前 release tag 下载这些附件：

- `sms-linux-amd64-gnu`
- `sms-linux-arm64-gnu`
- `spearlet-linux-amd64-gnu`
- `spearlet-linux-arm64-gnu`
- `spear-<version>.tgz`
- `SHA256SUMS`

随后执行：

```bash
sha256sum -c SHA256SUMS
```

这样可以确认上传到 GitHub Release 的文件确实存在且内容没有变化。

### 2. GHCR 镜像可用性

smoke job 会检查：

- `ghcr.io/<owner>/spear-sms:vX.Y.Z`
- `ghcr.io/<owner>/spear-spearlet:vX.Y.Z`

并确认这两个镜像 tag 都暴露了多架构 manifest，至少包含：

- `linux/amd64`
- `linux/arm64`

### 3. Helm OCI chart 可用性

smoke job 会重新拉取：

```bash
helm pull oci://ghcr.io/<owner>/charts/spear --version X.Y.Z
```

然后再次对下载下来的 chart 包执行：

```bash
helm template spear ./spear-<version>.tgz
```

这样可以确认 pushed OCI chart 可以被消费，并且渲染后仍指向当前 release 的镜像 tag。

## Public Visibility 说明

Phase 6 校验的是：workflow token 可以重新读取这些发布产物，并且 registry 里的对象确实存在。

如果你还希望外部匿名用户不登录就能直接执行同样的 pull 命令，那么对应的 GHCR package 必须在 GitHub 的 package settings 里配置为 `Public`。

这个 visibility 属于组织/package 层面的设置，不是 workflow 自己可以自动修改的内容。

## 手工验证

release 成功后，维护者还可以继续执行这些手工检查：

```bash
helm pull oci://ghcr.io/lfedgeai/charts/spear --version 0.2.3
docker buildx imagetools inspect ghcr.io/lfedgeai/spear-sms:v0.2.3
docker buildx imagetools inspect ghcr.io/lfedgeai/spear-spearlet:v0.2.3
```

如果 package 已经设为 public，外部用户也应该能够直接执行：

```bash
docker pull ghcr.io/lfedgeai/spear-sms:v0.2.3
docker pull ghcr.io/lfedgeai/spear-spearlet:v0.2.3
helm pull oci://ghcr.io/lfedgeai/charts/spear --version 0.2.3
```

## 失败含义

- 附件下载失败，通常说明 GitHub Release 没有正确创建出来
- checksum 校验失败，说明上传的附件集不完整或已损坏
- 镜像 manifest 校验失败，说明 GHCR 发布步骤没有完整完成
- Helm OCI pull 或 render 失败，说明 chart push 不完整，或者当前 release 默认值已经不能稳定渲染

## 与其他 Phase 的关系

- Phase 5 让正式安装路径可以直接被消费
- Phase 6 证明已发布的 release 可以再次被消费
- Phase 7 把这些 release 产物扩展到多种 Linux 架构

后续还值得继续补充的增强项包括：

- image/chart 签名
- SBOM / provenance
- 更完整的运行时 smoke 环境，例如真正的 `kind` 安装验证
