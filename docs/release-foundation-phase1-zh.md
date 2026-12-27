# SPEAR 发布基线 Phase 1

> 历史阶段文档。该阶段已完成，本文仅保留实施背景、边界与验收记录，不作为当前实现或当前发布操作入口。

本文档定义 SPEAR 发布体系的 Phase 1：先统一版本基线、artifact 命名和发布边界，再进入后续的 GitHub Release、Docker image 和 Helm OCI 分发实现。

## 目标

- 统一仓库内版本基线，避免 `Cargo.toml`、Helm chart、GitHub Release 各自漂移
- 明确 SPEAR 对外发布的 artifact 边界
- 明确 dev 本地镜像命名与正式 release 命名的职责分工
- 为 Phase 2 到 Phase 4 提供稳定前提，而不是一次性把整个发布系统做重

## 当前基线

- GitHub 已存在的发布版本：`v0.2.2`
- 当前准备中的下一版发布：`v0.2.3`
- 在进入新的正式 release 之前，仓库内部版本字段先对齐到 `0.2.3`

当前已对齐的内部版本字段：

- `Cargo.toml` -> `0.2.3`
- `deploy/helm/spear/Chart.yaml` `version` -> `0.2.3`
- `deploy/helm/spear/Chart.yaml` `appVersion` -> `0.2.3`

## Artifact 边界

Phase 1 先明确 SPEAR 的对外发布边界，不在这一阶段完成所有自动化。

### 1. 二进制产物

- `sms`
- `spearlet`

这两个产物继续作为 GitHub Release 的二进制附件存在。

### 2. Docker 镜像

- `spear-sms`
- `spear-spearlet`

这两个镜像是后续 Phase 3 的正式容器发布对象。

### 3. Helm chart

- chart 名称：`spear`

这一个 chart 是后续 Phase 2 和 Phase 4 的 Helm 发布对象。

### 4. 第三方依赖组件

- `rustfs` 继续视为上游组件，不纳入 SPEAR 自己的 release artifact

这样可以保持发布边界清晰，避免把 dev 便捷依赖和正式发布产物混在一起。

## 版本规则

### Git tag

- 对外正式版本统一使用 `vX.Y.Z`
- 当前准备中的目标版本为 `v0.2.3`
- 后续新 release 必须从这个版本继续递增，而不是再回退到 `0.1.x`

### Cargo 版本

- `Cargo.toml` 中的包版本应与当前 release 基线保持一致
- 如无特殊需要，Rust 包版本跟随 GitHub Release 主版本推进

### Helm chart 版本

- `Chart.yaml version` 表示 chart 自身版本
- `Chart.yaml appVersion` 表示默认对应的 SPEAR 应用版本
- 在当前阶段，两者都统一对齐到 `0.2.3`

后续如果 chart 与应用版本演进节奏分离，再单独讨论是否拆开。

## 本地开发镜像与正式发布镜像的边界

当前仓库里的 Helm dev 与 kind 指南仍然使用本地开发镜像名：

- `spear-sms:latest`
- `spear-spearlet:latest`

这条路径继续保留，用于：

- 本地 Docker build
- 本地 kind 验证
- 不依赖外部 registry 的开发闭环

Phase 1 刻意不做下面这些事情：

- 不把 Helm 默认镜像仓库直接改成 `ghcr.io/...`
- 不把默认 tag 切成尚未发布的正式版本
- 不让本地开发路径强依赖外部镜像仓库

这些变更放到后续 phase 中完成：

- Phase 2：GitHub Release 最小闭环
- Phase 3：Docker image 发布到 GHCR
- Phase 4：Helm chart 正式分发（推荐 OCI）

## 当前约定

在 Phase 1 完成后，仓库内应遵循以下约定：

1. 发布线继续从 `v0.2.2` 往 `v0.2.3` 推进
2. SPEAR 自己维护的正式 artifact 只有三类：
   - `sms` / `spearlet` 二进制
   - `spear-sms` / `spear-spearlet` 镜像
   - `spear` Helm chart
3. `rustfs` 不进入 SPEAR 自己的 release artifact 范围
4. 本地开发路径继续允许使用本地镜像名和 `latest`
5. 正式 registry、镜像推送和 Helm OCI 发布放到后续 phase

## Phase 1 完成标准

满足下面条件即可认为 Phase 1 完成：

- 仓库内部版本基线已统一到 `0.2.3`
- 发布 artifact 的命名和边界已文档化
- 本地开发路径与正式发布路径的职责边界已文档化
- 后续 phase 的推进顺序已明确

## 下一步

建议紧接着进入 Phase 2，只做最小 release 闭环：

- tag 触发 GitHub Release
- 构建 `sms` / `spearlet`
- 打包 `spear` Helm chart
- 把二进制和 chart `.tgz` 作为 release asset 上传
