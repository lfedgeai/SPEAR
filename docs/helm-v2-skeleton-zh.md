# SPEAR Helm V2 Skeleton

本文档描述当前仓库中新重建的 Helm skeleton。它的目标不是一次性覆盖所有生产特性，而是先建立一套边界清晰、结构稳定、便于后续扩展的部署基础。

## 目标

- 让 `deploy/helm/spear` 重新成为唯一的 Helm 入口
- 明确 `Compose` 与 `Helm` 的职责分工：Compose 用于本地开发，Helm 用于 Kubernetes 部署
- 保持配置命名尽量贴近运行时真实配置，避免模板层和应用层长期漂移
- 先建立可维护 skeleton，再按需求逐步补 Ingress、PDB、NetworkPolicy、HPA、监控等能力

## 当前结构

- `deploy/helm/spear/Chart.yaml`
  - Chart 元数据
- `deploy/helm/spear/values.yaml`
  - 通用默认值；当前默认指向正式 release 的 GHCR 镜像
- `deploy/helm/spear/values-dev.yaml`
  - 本地或轻量集群验证的覆盖值；默认内置 `rustfs`，并显式覆盖回本地开发镜像名
- `deploy/helm/spear/values-dev-https.yaml`
  - dev HTTPS 叠加层；默认通过 Ingress 暴露 `/console` 与 `/admin`
- `deploy/helm/spear/templates/_helpers.tpl`
  - 公共命名与标签 helper
- `deploy/helm/spear/templates/ingress.yaml`
  - 可选的 HTTPS / 入口层模板
- `deploy/helm/spear/templates/rustfs-*`
  - dev 默认启用的内置对象存储组件
- `deploy/helm/spear/templates/sms-*`
  - SMS 的 ConfigMap、Service、StatefulSet
- `deploy/helm/spear/templates/spearlet-*`
  - SPEARlet 的 ConfigMap、Service、Workload
- `deploy/helm/spear/templates/NOTES.txt`
  - 安装后的基础访问提示

## 设计选择

### SMS 使用 StatefulSet

- SMS 当前默认仍带有本地状态目录语义，例如数据库、对象目录、执行日志目录
- 因此 skeleton 先选择 `StatefulSet + PVC/emptyDir`，避免误导为“天然无状态可横向扩”
- `sms.replicaCount` 虽然已经暴露，但默认仍建议保持单副本，直到后续状态架构明确

### SPEARlet 同时支持 Deployment / DaemonSet

- `DaemonSet` 更适合每节点代理或本地缓存场景
- `Deployment` 更适合开发、轻量验证、或受控的 worker 副本模式
- skeleton 通过 `spearlet.workload.kind` 在两者之间切换

### ConfigMap 承载稳定配置，Env 只保留当前实际需要的动态值

- `config.toml` 由 ConfigMap 生成，用于承载稳定的结构化配置
- `SPEARLET_NODE_NAME`、`SPEARLET_ADVERTISE_IP` 这类依赖运行时上下文的值通过 Downward API env 注入
- dev 内置 `rustfs` 使用便捷默认账号，仅用于本地体验对齐
- 正式 Secret（例如 OpenAI key、生产对象存储密钥）后续仍建议在真实需求出现时通过 Secret / External Secret 接入

### dev 默认内置 RustFS

- `values-dev.yaml` 默认启用内置 `rustfs`
- 这样 Helm 的 dev 拓扑会更接近当前 `docker compose`：`rustfs + sms + spearlet`
- 这条路径的目标是让本地验证体验尽量一致，而不是提前定义生产对象存储方案
- 为了不影响正式安装默认值，`values-dev.yaml` 还会把镜像仓库和 tag 显式覆盖回本地开发使用的 `spear-sms:latest` 与 `spear-spearlet:latest`

### 默认值指向正式 release 镜像

- `values.yaml` 当前默认使用 `ghcr.io/lfedgeai/spear-sms:v0.2.3`
- `values.yaml` 当前默认使用 `ghcr.io/lfedgeai/spear-spearlet:v0.2.3`
- 这让正式 Helm 安装可以直接使用默认值，而不需要再额外 `--set` image repository 和 tag

### HTTPS 通过 Ingress 提供

- Compose 下的 HTTPS 是通过单独的 Caddy overlay 提供
- Helm 下不再内置单独代理容器，而是采用更标准的 `Ingress + TLS termination`
- 为了保持体验接近，当前仓库提供 `values-dev-https.yaml` 作为 dev HTTPS 叠加层，角色上类似 `compose.https.yaml`
- 入口路由约定：
  - `/admin` -> SMS Web Admin 端口
  - `/` 及其余路径 -> SMS HTTP 端口，因此 `/console`、`/api/*`、`/swagger-ui` 都会继续按同源方式工作

### 当前刻意不做的事情

- 不保留尚未实际使用的命名覆盖、全局标签、调度与镜像拉取扩展钩子
- 不在 skeleton 阶段加入 HPA
- 不在 skeleton 阶段加入 PDB / NetworkPolicy / ServiceMonitor
- 不在 skeleton 阶段把所有 AI / 对象存储 / K8s runtime 细节都模板化

这些能力不是不需要，而是应在 skeleton 稳定之后分 PR 增量引入，避免再次把 chart 变成难以维护的大杂烩。

## Values 边界

### `sms`

- 负责控制面工作负载
- 关键字段：
  - `sms.image.*`
  - `sms.service.*`
  - `sms.persistence.*`
  - `sms.config.database.*`
  - `sms.config.objectStorage.*`
  - `sms.extraEnv`

### `rustfs`

- 负责 dev 场景下的内置对象存储
- 关键字段：
  - `rustfs.enabled`
  - `rustfs.image.*`
  - `rustfs.service.*`
  - `rustfs.persistence.*`
  - `rustfs.auth.*`

### `spearlet`

- 负责节点运行时工作负载
- 关键字段：
  - `spearlet.workload.kind`
  - `spearlet.workload.replicaCount`
  - `spearlet.persistence.type`
  - `spearlet.config.smsGrpcAddr`
  - `spearlet.config.smsHttpAddr`
  - `spearlet.config.storage.*`

## 使用方式

渲染默认模板：

```bash
helm template spear deploy/helm/spear
```

使用 dev overlay：

```bash
helm template spear deploy/helm/spear \
  -f deploy/helm/spear/values-dev.yaml
```

安装到集群：

```bash
helm upgrade --install spear deploy/helm/spear \
  -f deploy/helm/spear/values-dev.yaml \
  -n spear --create-namespace
```

dev overlay 下，`sms` 默认会切到 `rustfs` 对象存储，并自动指向 chart 内置的 RustFS Service。

使用 dev HTTPS overlay：

```bash
helm template spear deploy/helm/spear \
  -f deploy/helm/spear/values-dev.yaml \
  -f deploy/helm/spear/values-dev-https.yaml
```

安装 dev + HTTPS：

```bash
helm upgrade --install spear deploy/helm/spear \
  -f deploy/helm/spear/values-dev.yaml \
  -f deploy/helm/spear/values-dev-https.yaml \
  -n spear --create-namespace
```

启用 dev HTTPS 前，请确保：

- 集群中已经有可用的 Ingress Controller
- 已创建 `spear-dev-tls` 这个 TLS Secret，或者把 `values-dev-https.yaml` 里的 secret 名称改成你自己的值
- 本地 hosts / DNS 能把 `spear.local` 指向 Ingress 入口

## 后续建议

建议按下面顺序继续演进：

1. 增加 Secret 接入约定
2. 增加 Ingress
3. 增加 PDB / NetworkPolicy
4. 增加监控暴露与 ServiceMonitor
5. 评估 SMS 的状态存储模型，再决定是否推进真正的高可用

## 当前状态

这个 Helm V2 skeleton 的定位是“干净的新起点”，不是“已完成的生产 Helm 方案”。

当前仓库刻意只保留通用 values 与 dev overlay，没有保留 prod overlay。
这是因为当前还没有确定生产环境下是否内置对象存储、Ingress、监控与安全策略的最终边界，过早提供 `values-prod.yaml` 只会制造误导。

如果后续继续演进，建议保持以下原则：

- 不让模板结构领先于实际运行时能力
- 不在 values 中复制一份与应用配置完全不同的命名体系
- 不把 Secret、Ingress、监控、扩缩容一次性全部硬塞进首个版本
