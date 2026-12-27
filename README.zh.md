# SPEAR Next

SPEAR Next 是 SPEAR 核心平台的 Rust/async 实现。
它提供控制面、节点运行时、浏览器 Console，以及 Web Admin，用于运行和管理 task / execution 类工作负载。

English README: [README.md](./README.md)

## SPEAR 是什么

SPEAR 适合下面这类场景：

- 在中心控制面注册和管理任务
- 在节点侧运行 workload
- 通过浏览器访问 endpoint、会话和流式结果
- 通过 Web UI 运维文件、执行记录和 AI backend

这个仓库里的两个核心服务是：

- **SMS**：控制面、元数据服务、HTTP/gRPC 网关、Console 托管服务、Web Admin 托管服务
- **SPEARlet**：节点侧 agent 与执行运行时，连接到 SMS 并实际运行 workload

## 为什么用 SPEAR

- 把控制面、节点运行时、Console 和 Web Admin 放在同一套系统里，便于本地验证和统一运维
- 同时提供浏览器入口、HTTP/gRPC API 与节点侧执行链路，适合 task / execution 类工作负载
- 本地默认可以直接用 Docker Compose 跑通，也可以用 `kind + Helm` 验证 Kubernetes 部署路径
- 仓库内提供较完整的架构、API、实现与排障文档，便于后续扩展和维护

## 30 秒快速开始

对第一次接触 SPEAR 的使用者，最推荐的方式就是直接用 Docker Compose 启动：

```bash
docker compose -f deploy/docker/compose.local.yaml up -d --build
```

启动后先验证：

```bash
curl -fsS http://127.0.0.1:18080/health
curl -I -fsS http://127.0.0.1:18080/console
curl -I -fsS http://127.0.0.1:18082/
```

如果主链路正常，建议先打开：

- Console：`http://127.0.0.1:18080/console`
- Web Admin：`http://127.0.0.1:18082/`

详细步骤见：[docs/docker-local-guide-zh.md](./docs/docker-local-guide-zh.md)

## 架构

![SPEAR 架构](docs/diagrams/spear-architecture.png)

一个典型请求链路是：

1. 用户从 Console、API 或 endpoint gateway 发起请求
2. SMS 负责元数据、任务、路由和会话状态
3. SPEARlet 在节点上执行 workload
4. 结果、流式数据、日志和状态再回到 SMS

## 首次上手

### 前置依赖

- Docker
- Docker Compose v2，也就是 `docker compose`

### 本地部署路径

- `Docker Compose`
  - 适合第一次上手和最快速的本地验证
  - 详细说明见：[docs/docker-local-guide-zh.md](./docs/docker-local-guide-zh.md)
- `kind + Helm`
  - 适合在本地 Kubernetes 环境中验证 Helm 部署路径
  - 详细说明见：[docs/kind-local-helm-guide-zh.md](./docs/kind-local-helm-guide-zh.md)

### 正式 Release 路径

- `GHCR 上的 Docker image`
  - 适合直接拉取已发布的 `sms` / `spearlet` 容器镜像
  - 多架构发布说明见：[docs/release-multiarch-phase7-zh.md](./docs/release-multiarch-phase7-zh.md)
- `GHCR OCI 上的 Helm chart`
  - 适合使用正式默认值直接安装已发布 chart
  - 详细说明见：[docs/release-installation-phase5-zh.md](./docs/release-installation-phase5-zh.md)
  - 发布后校验说明见：[docs/release-validation-phase6-zh.md](./docs/release-validation-phase6-zh.md)

当前推荐边界：

- `Docker Compose` 是默认本地开发与验证入口
- `kind + Helm` 用于本地 Kubernetes 部署验证
- 生产部署边界仍在持续演进，当前仓库优先保证本地开发与本地 K8s 验证体验

## WASM 运行时后端

仓库现在支持两个编译期 Wasm runtime backend：

- `wasmi` 现在是本地构建、镜像构建和 Compose 路径的默认 backend
- `wasmedge` 仍然支持，可以显式用于本地构建、测试和 Docker 镜像生成

常用入口：

```bash
make build-wasmi
make test
make test WASM_BACKEND=wasmi FEATURES=rocksdb
make image-spear WASM_BACKEND=wasmi
make compose-up-wasmi
WASM_BACKEND=wasmi docker compose -f deploy/docker/compose.local.yaml up -d --build
WASM_BACKEND=wasmi SPEARLET_BUILD_TARGET=runtime docker compose -f deploy/docker/compose.local.yaml up -d --build
```

说明：

- `make test` 现在默认会复用 `test-wasmedge` 和 `test-wasmi` 两套 Rust 测试，再执行一轮共享的前端测试
- 如果显式传入 `FEATURES=...`，`make test` 会按选中的 `WASM_BACKEND` 执行，而不是强制双 backend
- 本地构建 `wasmi` 的 Compose 镜像时，通常建议同时使用更轻的 `SPEARLET_BUILD_TARGET=runtime`
- 更详细的运行时说明见：[docs/wasm-runtime-usage-zh.md](./docs/wasm-runtime-usage-zh.md)

## 用 Docker Compose 运行

### HTTP 部署

最短命令：

```bash
docker compose -f deploy/docker/compose.local.yaml up -d --build
```

默认访问地址：

- Console：`http://127.0.0.1:18080/console`
- SMS API / health：`http://127.0.0.1:18080/health`
- SMS Swagger：`http://127.0.0.1:18080/swagger-ui/`
- Web Admin：`http://127.0.0.1:18082/`
- SPEARlet health：`http://127.0.0.1:18081/health`

停止：

```bash
docker compose -f deploy/docker/compose.local.yaml down
```

清理本地数据：

```bash
docker compose -f deploy/docker/compose.local.yaml down -v
```

更完整的 Docker 本地指南：

- [docs/docker-local-guide-zh.md](./docs/docker-local-guide-zh.md)

### HTTPS 部署

SPEAR 支持通过本地 HTTPS overlay 暴露浏览器页面。
当前仓库推荐的本地模式是：内部服务仍走 HTTP，由 Caddy 做 TLS 终止。这也是这里的最佳实践实现方式。

同时启动 HTTP 基础栈和 HTTPS overlay：

```bash
docker compose \
  -f deploy/docker/compose.local.yaml \
  -f deploy/docker/compose.https.yaml \
  up -d --build
```

默认 HTTPS 地址：

- Web Admin：`https://127.0.0.1:18443/admin`
- Console：`https://127.0.0.1:18444/console`

HTTPS 详细说明：

- [deploy/docker/README-https.md](./deploy/docker/README-https.md)

### Compose 会启动哪些服务

- `sms`：控制面和浏览器入口
- `spearlet`：节点运行时
- `https-proxy`：当叠加 `compose.https.yaml` 时启用的 Caddy TLS 入口

## 如何确认启动成功

最小验证闭环：

```bash
curl -fsS http://127.0.0.1:18080/health
curl -fsS http://127.0.0.1:18081/health
```

如果返回 `healthy`，并且下面两个页面可以打开，通常说明本地栈已经可用：

- Console：`http://127.0.0.1:18080/console`
- Web Admin：`http://127.0.0.1:18082/`

## 启动后先看什么

服务启动后，建议先访问：

- **Console**：确认浏览器入口和 endpoint/session 是否可连接
- **Web Admin**：查看 nodes、tasks、files、executions、AI backends

第一次使用 SPEAR 的推荐顺序是：

1. 启动 Compose 栈
2. 打开 Web Admin
3. 上传文件或注册任务
4. 打开 Console，连接 endpoint 或 execution

## 仓库里最值得先看的目录

- `src/apps/sms`：SMS 二进制入口
- `src/apps/spearlet`：SPEARlet 二进制入口
- `web-admin/`：管理端前端源码
- `web-console/`：控制台前端源码
- `deploy/docker/`：本地 Docker Compose 部署文件
- `docs/`：架构、使用和设计文档
- `examples/*.rs`：本机 Rust 示例，使用 `cargo run --example <名称>` 运行
- `examples/guests/`：由 Spearlet 运行的 guest 示例；使用 `make guest-examples` 构建，或直接上传 `prebuilt/` 中的 `.wasm`

## 文档与入口

- 当前模块职责、扩展入口与架构检查：[模块职责表](./docs/module-owners-zh.md)
- 文档索引：[docs/INDEX.md](./docs/INDEX.md)
- Docker 本地快速指南：[docs/docker-local-guide-zh.md](./docs/docker-local-guide-zh.md)
- Kind + Helm 本地快速指南：[docs/kind-local-helm-guide-zh.md](./docs/kind-local-helm-guide-zh.md)
- 正式 Release 安装：[docs/release-installation-phase5-zh.md](./docs/release-installation-phase5-zh.md)
- Web Admin 概览：[docs/web-admin-overview-zh.md](./docs/web-admin-overview-zh.md)
- Web Admin 使用指南：[docs/web-admin-ui-guide-zh.md](./docs/web-admin-ui-guide-zh.md)
- Console 概览：[docs/spear-console-overview-zh.md](./docs/spear-console-overview-zh.md)
- Samples 构建指南：[docs/samples-build-guide-zh.md](./docs/samples-build-guide-zh.md)
- HTTPS 部署说明：[deploy/docker/README-https.md](./deploy/docker/README-https.md)

## 开发与贡献

如果你准备继续开发或修改代码，建议先看：

- 文档索引：[docs/INDEX.md](./docs/INDEX.md)
- 仓库中的部署与验证脚本：[scripts/README.md](./scripts/README.md)
- Samples 与示例：[examples/guests/README-zh.md](./examples/guests/README-zh.md)

在这个仓库中，本地验证通常优先走：

1. Docker Compose
2. `kind + Helm`
3. 对应模块测试与文档更新

## License

Apache-2.0，见 [LICENSE](./LICENSE)。
