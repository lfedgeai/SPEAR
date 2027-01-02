# SPEAR 本地 Docker Compose 快速指南

本文档描述如何在本地使用 Docker Compose 启动一套默认的 SPEAR 开发与验证环境。

当前这条路径适合：

- 第一次接触 SPEAR
- 想最快速启动一套本地可访问栈
- 想先验证 `sms`、`spearlet`、浏览器 Console 和 Web Admin

默认拓扑会启动：

- `rustfs`
- `sms`
- `spearlet`

如果叠加 HTTPS overlay，还会额外启动：

- `https-proxy`

## 前置依赖

请先确保本机已经安装并可正常运行：

- `docker`
- `docker compose`

可选自检命令：

```bash
docker version
docker compose version
```

## 启动默认本地栈

```bash
docker compose -f deploy/docker/compose.local.yaml up -d --build
```

这个命令会构建并启动默认 HTTP 本地栈。

如果你想让 `spearlet` 改为 Wasmi backend，可以在启动前指定：

```bash
WASM_BACKEND=wasmi docker compose -f deploy/docker/compose.local.yaml up -d --build
```

如果还想把 `spearlet` Docker target 一起切到更轻量的 `runtime`，可以再叠加：

```bash
WASM_BACKEND=wasmi SPEARLET_BUILD_TARGET=runtime docker compose -f deploy/docker/compose.local.yaml up -d --build
```

如果你更偏向 `make` 入口，本地代码构建和统一镜像构建现在都支持同一个 backend 变量：

```bash
make build WASM_BACKEND=wasmi
make image-spear WASM_BACKEND=wasmi
```

本地 Compose 启动现在也有对应的 `make` 入口：

```bash
make compose-up
make compose-up-wasmi
make compose-up-https-wasmi
```

其中：

- `make compose-up` 默认跟随当前 `WASM_BACKEND`，默认值现在是 `wasmi`
- `make compose-up-wasmi` 会同时带上 `WASM_BACKEND=wasmi`，并默认把 `SPEARLET_BUILD_TARGET` 设为更轻的 `runtime`
- `compose` 栈里的 `sms` 与 `spearlet` 现在都会跟随同一个 `WASM_BACKEND` 编译，避免同一仓库 crate 在 Docker 构建时出现 backend feature 不一致
- 如果你希望 `wasmi` 也构建带 `node + llama-server` 的更完整镜像，可以显式覆盖，例如 `make compose-up-wasmi SPEARLET_BUILD_TARGET=runtime_with_node_and_llama`

### 统一镜像存储

[统一 Dockerfile](../deploy/docker/spear/Dockerfile) 同时包含 `sms` 和 `spearlet`。两个后端分支都显式禁用 Cargo 默认 feature，仅启用指定 Wasm 后端及 `rocksdb,sms-rustfs`；因此 SMS 的持久化元数据和 S3/RustFS 直接上传能力不再依赖 crate 的默认 feature。

运行时使用 `10001:10001` 身份，以 `/var/lib/spear` 为工作目录，并提供可写的数据、本地模型和日志目录。每个服务实例应在 `/var/lib/spear` 挂载独立持久化卷，不要让多个 SMS 进程共用同一 RocksDB 目录。已有数据不会迁移或删除。

```bash
make image-spear WASM_BACKEND=wasmi SPEAR_IMAGE_TARGET=runtime
bash scripts/cargo.sh test --locked --test docker_image_contracts
```

契约测试直接执行各 Dockerfile 的真实 shell 分支，覆盖 Wasmi、WasmEdge 和非法后端，精确校验 Cargo 参数，无需下载镜像。测试通过不能替代 Linux 镜像构建或真实 daemon 验收。

### 企业 Cargo CA

经批准的企业网关可能签发依赖下载的 TLS 证书，宿主机已信任其 CA，但构建镜像尚未信任。此时通过可选 BuildKit secret 提供已经受信任的**公开 CA 证书**，不能提供私钥或未经验证的服务端证书：

```bash
docker build --platform linux/arm64 --target runtime \
  --build-arg WASM_BACKEND=wasmi --build-arg USE_CARGO_MIRROR=0 \
  --secret id=cargo_ca,src="$CARGO_CA_PEM" \
  -f deploy/docker/spear/Dockerfile -t spear:local .
```

Cargo 步骤在临时文件系统中合并镜像正常 CA 包与此 secret，仅对该步骤设置 `CARGO_HTTP_CAINFO`。证书校验始终开启；不提交证书、不将证书复制到镜像层，也不安装到运行时。不传 secret 时保持正常信任行为。此选项覆盖 Cargo 下载，不覆盖无关的 Node/CMake 下载或运行时 HTTPS 信任。

构建阶段默认并行两个 Cargo 任务，以限制本地 Docker 虚拟机内存使用；较大构建机可通过 `--build-arg CARGO_BUILD_JOBS=N` 调整并行度。

## 调整本地节点数

```bash
make compose-up SPEARLET_REPLICAS=3
make compose-up SPEARLET_REPLICAS=2
curl -fsS http://127.0.0.1:18080/api/v1/nodes
bash scripts/compose-replicas-smoke.sh 2  # 注册后运行，需要 jq
```

所有 `compose-up` 变体都接受期望节点数（默认 `1`，`0` 表示不启动工作节点）。再次执行同一目标并传入新数量即可扩缩容。单节点保留原有节点名、宿主机端口和 `spearlet-data` 命名卷；其他数量会自动加载[多副本配置](../deploy/docker/compose.replicas.yaml)，需要 Docker Compose 2.24.4 或更高版本。

多节点模式下，每个节点使用自己的容器 hostname 和 IP 注册，不发布宿主机端口。请通过 SMS 查看各节点，下文的 SPEARlet 宿主机健康检查地址仅适用于单节点。工作节点文件保存在容器可写层，删除或重建该容器时会丢失。重建后的节点身份可能改变，旧节点在心跳过期前仍可能显示在线。恢复单节点时会重新挂载原命名卷。SMS 和 RustFS 保留原数据。

## 默认访问地址

- Console: <http://127.0.0.1:18080/console>
- SMS Health: <http://127.0.0.1:18080/health>
- Swagger UI: <http://127.0.0.1:18080/swagger-ui/>
- Web Admin: <http://127.0.0.1:18082/>
- SPEARlet Health: <http://127.0.0.1:18081/health>

## 快速验证

### SMS 存储与权限

SMS 使用 UID/GID `10001:10001` 运行，以 `/var/lib/sms` 为工作目录，并在此挂载 `sms-data` 数据卷。SMS 镜像设置该工作目录，Compose 也显式声明，因此已有镜像同样能使用。

Objects 与 ProjectFS 现在默认共用 RustFS 服务，但使用**独立 bucket**：`sms-objects` 与 `sms-project-fs`。ProjectFS 内容键为 `projects/<project_id>/content/<content_id>`。一次性服务 `rustfs-init` 使用 RustFS 镜像自带的 curl，通过 AWS SigV4 创建缺失的 bucket，保留已有 bucket，并在初始化失败或 bucket 同名时阻止 SMS 启动。此配置下 ProjectFS 不创建本地内容目录；元数据和执行日志仍保存在 `sms-data`。

升级到支持环境配置的 ProjectFS 后端时，需要重建 SMS：

```bash
docker compose -f deploy/docker/compose.local.yaml up -d --build sms
```

HTTPS 部署需保留启动时使用的 `-f deploy/docker/compose.https.yaml` overlay。首次启动不要使用 `--no-deps`，必须先完成 bucket 初始化。无需删除任何数据卷。

ProjectFS 使用 `SMS_PROJECT_FS_STORAGE_BACKEND=s3`、必填的 `SMS_PROJECT_FS_S3_BUCKET`，以及可选的 `SMS_PROJECT_FS_S3_PREFIX`（默认 `projects`）、`SMS_PROJECT_FS_S3_REGION`（默认 `us-east-1`）、`SMS_PROJECT_FS_S3_ENDPOINT`、`SMS_PROJECT_FS_S3_ALLOW_HTTP`（默认 `false`）。Compose 显式允许内部 HTTP endpoint。凭证通过 `AWS_ACCESS_KEY_ID` / `AWS_SECRET_ACCESS_KEY` 提供，由 Compose 注入同一组 RustFS 凭证，应用代码不会从 Objects 配置复制。部署初始化拒绝同名 bucket；使用同一凭证的独立 bucket 是命名空间隔离，不是凭证级权限隔离。

若在 Compose 中显式使用本地存储，设置 `SMS_PROJECT_FS_STORAGE_BACKEND=local`，根目录为 `/var/lib/sms/project-fs`。在 Compose 外还需设置 `SMS_PROJECT_FS_LOCAL_ROOT`。未配置存储的裸 SMS 保留本地开发默认值。显式 TOML 文件按现有 SMS 优先级覆盖环境配置；挂载配置应包含 `[project_fs.storage]`，并使用容器内绝对配置文件路径。

**已有本地内容不会自动迁移。** 非空部署切换前，应停止写入，迁移并校验不可变内容键，同时保留 KV 元数据；也可以继续使用旧后端。此前 Compose 默认路径为 `/var/lib/sms/data/sms/project-fs`，继续读取时须选择 `local` 并将 `SMS_PROJECT_FS_LOCAL_ROOT` 设置为该准确路径。不要通过删除数据卷或元数据代替迁移。

Helm chart 同样默认启用持久化的托管 RustFS、独立 bucket、ProjectFS 前缀 `projects` 和 ProjectFS bucket 初始化容器，可通过 `sms.config.projectFs` 覆盖。外部 S3 服务需设置 endpoint，并通过 `sms.extraEnv` 提供 AWS 凭证（推荐 Secret 引用），bucket 由基础设施预先创建。全本地 Helm 部署需设置 `rustfs.enabled=false`、`sms.config.objectStorage.backend=local_fs`、`sms.config.projectFs.backend=local`。修改命名空间同样需要遵循迁移注意事项。

### 接口检查

可以直接执行：

```bash
curl -fsS http://127.0.0.1:18080/health
curl -I -fsS http://127.0.0.1:18080/console
curl -I -fsS http://127.0.0.1:18082/
curl -fsS http://127.0.0.1:18081/health
```

如果主链路正常，通常可以观察到：

- `sms /health` 返回 `healthy`
- `spearlet /health` 返回 `healthy`
- Console 与 Web Admin 返回 `200 OK`

## 查看服务状态

```bash
docker compose -f deploy/docker/compose.local.yaml ps
```

查看日志：

```bash
docker compose -f deploy/docker/compose.local.yaml logs -f
```

## 停止与清理

停止：

```bash
docker compose -f deploy/docker/compose.local.yaml down
# or / 或者
make compose-down
```

清理本地数据：

```bash
docker compose -f deploy/docker/compose.local.yaml down -v
# or / 或者
make compose-down-v
```

## HTTPS 本地访问

如果你希望浏览器页面通过 HTTPS 暴露，可以叠加本地 HTTPS overlay：

```bash
docker compose \
  -f deploy/docker/compose.local.yaml \
  -f deploy/docker/compose.https.yaml \
  up -d --build
```

对应的 Wasmi 版本命令为：

```bash
WASM_BACKEND=wasmi docker compose \
  -f deploy/docker/compose.local.yaml \
  -f deploy/docker/compose.https.yaml \
  up -d --build
```

默认 HTTPS 地址：

- Web Admin: <https://127.0.0.1:18443/admin>
- Console: <https://127.0.0.1:18444/console>

HTTPS 的完整说明请参考：

- [deploy/docker/README-https.md](../deploy/docker/README-https.md)

## 什么时候用 Docker，什么时候用 Kind

- `Docker Compose`
  - 更适合第一次上手和最快速的本地验证
- `kind + Helm`
  - 更适合验证 Kubernetes 部署路径

如果你想在本地 Kubernetes 环境里验证 Helm，请参考：

- [本地 Kind + Helm 快速指南](./kind-local-helm-guide-zh.md)
